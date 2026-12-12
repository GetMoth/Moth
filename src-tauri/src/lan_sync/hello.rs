use super::*;

use std::collections::BTreeMap;

use anyhow::{ensure, Context, Result};
use moth_core::events::chunk::{seal, SyncKey, MAX_CHUNK_BYTES, NONCE_LEN};
use moth_core::events::frame::CLIENT_NONCE_LEN;
use moth_core::sync_compat::SyncLevel;
use moth_core::events::lan::{may_take, nonce_to_hex, peer_holds_more_of_ours, plan_offers, worth_opening, Hello, FORGOTTEN, MAX_DEVICES, PROTOCOL};
use moth_core::events::DeviceId;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::device_sync::{begin, have_up_to, pending_events, random_bytes, take_chunk, Report, Taken};
use crate::session_events;

fn number(v: &Value, field: &str) -> Result<u64> {
    v.get(field).and_then(Value::as_u64).with_context(|| format!("missing {field}"))
}

/// The highest sequence number held of every device whose events are in the log.
pub(super) fn held_by_device(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut stmt = conn.prepare("SELECT device, max(seq) FROM (SELECT device, seq FROM event_log UNION ALL SELECT device, seq FROM event_held) GROUP BY device")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn hello_of(conn: &Connection, own: &DeviceId, nonce: Option<&[u8; CLIENT_NONCE_LEN]>) -> Result<Value> {
    Ok(serde_json::to_value(Hello { proto: PROTOCOL, device: own.as_str().to_string(), nonce: nonce.map(nonce_to_hex).unwrap_or_default(), held: held_for_hello(conn)?, live: None, probe: false, sync: Some(SyncLevel::THIS_BUILD) })?)
}

/// The hello of a conversation that is going ahead: the same, plus the game this device is recording, so the peer can show it. Refusals never carry it.
pub(super) fn hello_with_live(conn: &Connection, own: &DeviceId, nonce: Option<&[u8; CLIENT_NONCE_LEN]>) -> Result<Value> {
    let mut hello = hello_of(conn, own, nonce)?;
    if let Some(live) = crate::peer_live::own(conn).unwrap_or(None) {
        hello["live"] = serde_json::to_value(live)?;
    }
    Ok(hello)
}

/// What the hello claims to hold: forgotten devices and their pre-log streams count as fully held, so the peer does not resend them.
pub(super) fn held_for_hello(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut held = held_by_device(conn)?;
    for id in crate::sync_peers::forgotten_ids(conn)? {
        held.insert(format!("origin-{id}"), FORGOTTEN);
        held.insert(id, FORGOTTEN);
    }
    Ok(held)
}

/// Seals what this device holds of `device` after `after` for the peer.
pub(super) fn chunk_for(conn: &Connection, key: &SyncKey, device: &DeviceId, after: u64) -> Result<Option<(Value, Vec<u8>, usize)>> {
    let events = pending_events(conn, device, after)?;
    let Some(last) = events.last().map(|e| e.id.seq) else { return Ok(None) };
    let blob = seal(key, random_bytes::<NONCE_LEN>(), device, after + 1, last, &events).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Some((json!({"device": device.as_str(), "first": after + 1, "last": last}), blob, events.len())))
}

/// Sends the peer every device's events it lacks, this device's own and those relayed from others, then says it is done.
/// Each device's first chunk always goes; more follow until the peer is caught up, while the frames stay within
/// what any receiver's `gather` takes (`MAX_DEVICES`) and half the connection's time is left for the other way.
pub(super) fn offer(conn: &Connection, key: &SyncKey, wire: &mut Wire, mine: &BTreeMap<String, u64>, hello: &Hello, report: &mut Report) -> Result<()> {
    let offers = plan_offers(mine, &hello.held, &hello.device);
    let mut frames = 0;
    for (n, (device, mut after)) in offers.iter().cloned().enumerate() {
        let Ok(device) = DeviceId::new(device) else { continue };
        while let Some((header, blob, count)) = chunk_for(conn, key, &device, after)? {
            let last = header.get("last").and_then(Value::as_u64).unwrap_or(after);
            wire.send(&header, &blob)?;
            frames += 1;
            log::debug!("chunk sent peer_of={} range={} events={count}", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(after + 1, last));
            report.exported += count;
            let others_left = offers.len() - n - 1;
            if last <= after || frames + others_left >= MAX_DEVICES || wire.half_spent() {
                break;
            }
            after = last;
        }
    }
    wire.send(&json!({"done": true}), &[])
}

pub(super) fn take(conn: &Connection, key: &SyncKey, own: &DeviceId, header: &Value, blob: Vec<u8>, report: &mut Report) -> Result<()> {
    let device = DeviceId::new(header.get("device").and_then(Value::as_str).unwrap_or(""))?;
    if crate::device_sync::is_ours(conn, own, &device) {
        return Ok(());
    }
    ensure!(may_take(&device, own), "a chunk of a device that is not shared");
    if crate::sync_peers::is_forgotten(conn, device.as_str()) {
        return Ok(());
    }
    let (first, last) = (number(header, "first")?, number(header, "last")?);
    if blob.is_empty() || !worth_opening(have_up_to(conn, &device)?, first, last) {
        return Ok(());
    }
    ensure!(blob.len() <= MAX_CHUNK_BYTES, "chunk too big");
    let imported = match take_chunk(conn, key, &device, first, last, &blob, report)? {
        Taken::Imported(imported) => imported,
        Taken::Refused(why) => {
            crate::device_sync::record_refusal(first, last, &why);
            return Ok(());
        }
        Taken::Paused => return Ok(()),
    };
    if moth_core::events::sessions::owner_of(device.as_str()) != device.as_str() && imported.added > 0 {
        log::info!("pre-log history taken stream={} events={}", moth_core::diag_log::short_id(device.as_str()), imported.added);
    }
    report.imported += imported.added;
    Ok(())
}

/// Reads the peer's chunks up to its closing message.
pub(super) fn gather(conn: &Connection, key: &SyncKey, wire: &mut Wire, own: &DeviceId, report: &mut Report) -> Result<()> {
    for _ in 0..=MAX_DEVICES {
        let (header, blob) = wire.receive()?;
        if header.get("done").and_then(Value::as_bool).unwrap_or(false) {
            report.applied += crate::device_sync::apply_pending_sets(conn)?;
            return Ok(());
        }
        take(conn, key, own, &header, blob, report)?;
    }
    anyhow::bail!("the other device sent too many chunks")
}

/// A peer that holds more of this device's own stream than this device does means another install writes
/// under this id (a copied data folder) or this one went back to an older file: the same case the folder
/// transport calls a shared id, so this install takes a new id and says so instead of failing the pass.
pub(super) fn leave_shared_id(conn: &Connection, own: DeviceId, hello: &Hello) -> Result<DeviceId> {
    if !peer_holds_more_of_ours(&own, have_up_to(conn, &own)?, &hello.held) {
        return Ok(own);
    }
    crate::device_sync::switch_shared_id(conn, own)
}

pub(super) fn open_pass(conn: &Connection) -> Result<(crate::device_sync::PassGuard, DeviceId)> {
    let pass = begin(conn)?;
    Ok((pass, session_events::device_id(conn)?))
}
