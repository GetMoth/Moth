use super::*;

use std::net::TcpStream;

use anyhow::{Context, Result};
use moth_core::events::chunk::SyncKey;
use moth_core::events::frame::{Direction, CHALLENGE_LEN};
use moth_core::events::lan::{nonce_from_hex, parse_hello, peer_forgot_us, Hello};
use moth_core::events::DeviceId;
use rusqlite::Connection;
use serde_json::Value;

use crate::device_sync::{begin, finish, random_bytes, Report};
use crate::session_events;

/// The accepting side of one connection: sends a challenge, then answers a client that proves it holds
/// the key by sealing every message with it. Anything that does not open is dropped without a reply.
pub fn serve(conn: &Connection, key: &SyncKey, stream: TcpStream) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), None, None)
}

/// `serve`, also answering a cover request from the art folder `art`.
pub fn serve_in(conn: &Connection, key: &SyncKey, stream: TcpStream, art: &std::path::Path) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), Some(art), None)
}

/// `serve_in`, also answering a request for the optional service keys held in `data_dir` (`lan_keys`).
pub fn serve_in_with_keys(conn: &Connection, key: &SyncKey, stream: TcpStream, art: &std::path::Path, data_dir: &std::path::Path, wiping: &crate::wiping::Wiping) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), Some(art), Some((data_dir, wiping)))
}

pub(super) fn serve_within(conn: &Connection, key: &SyncKey, stream: TcpStream, limits: Limits, art: Option<&std::path::Path>, secrets: Option<(&std::path::Path, &crate::wiping::Wiping)>) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=lan role=accept");
    let result = serve_one(conn, key, stream, limits, art, secrets);
    crate::device_sync::log_pass("lan-accept", &result, started);
    result
}

fn serve_one(conn: &Connection, key: &SyncKey, stream: TcpStream, limits: Limits, art: Option<&std::path::Path>, secrets: Option<(&std::path::Path, &crate::wiping::Wiping)>) -> Result<Report> {
    let challenge = random_bytes::<CHALLENGE_LEN>();
    let mut wire = Wire::within(stream, key, challenge, Direction::ToClient, limits)?;
    wire.put(&challenge)?;
    let own = session_events::device_id(conn)?;

    let (first, first_blob) = wire.receive_hello(limits.hello)?;
    if crate::lan_dates::is_request(&first) {
        crate::lan_dates::answer(conn, &mut wire, &first, &first_blob, secrets.map(|s| s.0), secrets.map_or(&crate::wiping::Wiping::default(), |s| s.1))?;
        return Ok(Report::default());
    }
    if crate::lan_covers::is_request(&first) {
        crate::lan_covers::answer(conn, &mut wire, &first, art)?;
        return Ok(Report::default());
    }
    if crate::lan_keys::is_request(&first) {
        crate::lan_keys::answer(conn, &mut wire, &first, secrets.map(|s| s.0), secrets.map_or(&crate::wiping::Wiping::default(), |s| s.1))?;
        return Ok(Report::default());
    }
    let hello = match parse_hello(&first, &own) {
        Ok(hello) => hello,
        Err(refusal) => {
            if let Some(nonce) = first.get("nonce").and_then(Value::as_str).and_then(nonce_from_hex) {
                wire.bind(nonce);
                if let Ok(ours) = hello_of(conn, &own, None) {
                    let _ = wire.send(&ours, &[]);
                }
            }
            return Err(anyhow::anyhow!(refusal));
        }
    };
    let nonce = nonce_from_hex(&hello.nonce).context("the other device sent no nonce")?;
    wire.bind(nonce);
    if crate::sync_peers::is_forgotten(conn, &hello.device) || peer_forgot_us(&own, &hello.held) {
        wire.send(&hello_of(conn, &own, None)?, &[])?;
        return Ok(Report::default());
    }
    crate::sync_peers::note_level(conn, &hello.device, hello.sync);
    if hello.probe {
        crate::peer_live::heard(&hello.device, hello.live.clone());
        wire.send(&hello_with_live(conn, &own, None)?, &[])?;
        return Ok(Report::default());
    }
    let _pass = match begin(conn) {
        Ok(pass) => pass,
        Err(busy) => {
            if let Ok(ours) = hello_with_live(conn, &own, None) {
                let _ = wire.send(&ours, &[]);
            }
            return Err(busy);
        }
    };
    let own = leave_shared_id(conn, session_events::device_id(conn)?, &hello)?;
    crate::peer_live::heard(&hello.device, hello.live.clone());
    let mut report = Report::default();
    let exchanged = answer(conn, key, &mut wire, &own, &hello, &mut report);
    finish(conn, &report)?;
    exchanged?;
    crate::sync_peers::note_reached(conn, &hello.device, &held_by_device(conn)?);
    Ok(report)
}

fn answer(conn: &Connection, key: &SyncKey, wire: &mut Wire, own: &DeviceId, hello: &Hello, report: &mut Report) -> Result<()> {
    wire.send(&hello_with_live(conn, own, None)?, &[])?;
    gather(conn, key, wire, own, report)?;
    offer(conn, key, wire, &held_by_device(conn)?, hello, report)
}
