use std::path::Path;

use anyhow::Result;
use moth_core::events::chunk::{chunk_name, seal, SyncKey, MAX_CHUNK_BYTES, MAX_EVENTS, NONCE_LEN};
use moth_core::events::{DeviceId, Event};
use rusqlite::{Connection, OptionalExtension};

use crate::session_events;
use super::*;

pub(crate) fn exported_up_to(conn: &Connection, out_key: &str) -> Result<u64> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [out_key], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| t.parse().ok()).unwrap_or(0))
}

pub(crate) fn record_export(conn: &Connection, out_key: &str, last: u64) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![out_key, last.to_string()])?;
    Ok(())
}

/// A batch stays well under the chunk size cap, so one big backlog is sent as several chunks.
pub(super) const MAX_BATCH_BYTES: usize = MAX_CHUNK_BYTES / 4 * 3;

/// This device's events after `after`, oldest first, at most one chunk's worth.
pub(crate) fn pending_events(conn: &Connection, own: &DeviceId, after: u64) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 AND seq > ?2 AND seq < coalesce((SELECT min(seq) FROM event_held WHERE device = ?1), 9223372036854775807) ORDER BY seq LIMIT ?3")?;
    let mut events = Vec::new();
    let mut bytes = 0;
    for text in stmt.query_map(rusqlite::params![own.as_str(), after as i64, MAX_EVENTS as i64], |r| r.get::<_, String>(0))? {
        let text = text?;
        if text.len() + 1 > MAX_BATCH_BYTES {
            log::warn!("event too large for a chunk was left out of sync bytes={}", text.len());
            continue;
        }
        bytes += text.len() + 1;
        if bytes > MAX_BATCH_BYTES && !events.is_empty() {
            break;
        }
        events.push(serde_json::from_str(&text)?);
    }
    Ok(events)
}

pub(super) const PRELOG_OUT_KEY: &str = "sync_out_prelog";

/// Sends this device's own events and, once, its pre-log history stream, each under its own folder.
pub(super) fn export_all(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId) -> Result<usize> {
    let sent = export(conn, root, key, own, OUT_KEY)?;
    let Some(stream) = session_events::existing_prelog_stream(conn)? else { return Ok(sent) };
    let history = export(conn, root, key, &stream, PRELOG_OUT_KEY)?;
    if history > 0 {
        log::info!("pre-log history sent stream={} events={history}", moth_core::diag_log::short_id(stream.as_str()));
    }
    Ok(sent + history)
}

pub(super) fn export(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId, base: &str) -> Result<usize> {
    let dir = devices_dir(root).join(own.as_str());
    let out_key = out_key(base, key);
    let mut out = exported_up_to(conn, &out_key)?;
    if out > 0 && !chunk_files(&dir).iter().any(|(_, last, _)| *last == out) {
        out = 0;
    }
    anyhow::ensure!(real_dir(root), "{} is not there", root.display());
    let events = pending_events(conn, own, out)?;
    let Some(last) = events.last().map(|e| e.id.seq) else {
        return Ok(0);
    };
    let first = out + 1;
    let bytes = seal(key, random_bytes::<NONCE_LEN>(), own, first, last, &events).map_err(|e| anyhow::anyhow!("{e}"))?;
    ensure_stream_dir(root, own)?;
    let name = chunk_name(first, last);
    sweep_temp_files(&dir);
    write_chunk_file(&dir, &name, &bytes)?;
    record_export(conn, &out_key, last)?;
    log::debug!("chunk sent range={} events={}", moth_core::diag_log::range(first, last), events.len());
    Ok(events.len())
}
