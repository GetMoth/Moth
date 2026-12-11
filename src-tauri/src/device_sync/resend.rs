use std::path::Path;

use anyhow::Result;
use moth_core::events::DeviceId;
use rusqlite::Connection;

use crate::session_events;
use super::*;

/// The file one device leaves in its own folder to ask `peer` to write its chunks again.
fn resend_file(peer: &str) -> String {
    format!("moth-resend-{peer}")
}

/// Leaves an ask in this device's folder for `peer` to seal its chunks again; the peer answers on its next pass.
pub(crate) fn ask_resend(conn: &Connection, root: &Path, peer: &DeviceId, now: i64) -> Result<()> {
    let own = session_events::device_id(conn)?;
    let dir = ensure_stream_dir(root, &own)?;
    write_chunk_file(&dir, &resend_file(peer.as_str()), now.to_string().as_bytes())?;
    log::info!("asked a device to send again peer={}", moth_core::diag_log::short_id(peer.as_str()));
    Ok(())
}

/// Answers the other devices' asks to send again: each new ask restarts this device's sweep over its own
/// chunks in the folder, which seals a damaged one again from the local log.
pub(super) fn answer_resend_asks(conn: &Connection, root: &Path, own: &DeviceId) {
    let Some(entries) = shared_devices_dir(root).and_then(|d| std::fs::read_dir(d).ok()) else { return };
    let name = resend_file(own.as_str());
    for entry in entries.flatten() {
        let asker = entry.file_name().to_string_lossy().to_string();
        if asker == own.as_str() || !real_dir(&entry.path()) {
            continue;
        }
        let Some(asked) = read_file(&entry.path().join(&name)).ok().and_then(|b| String::from_utf8(b).ok()).and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
        let answered_key = format!("resend_answered:{asker}");
        if !moth_core::sync_failure::resend_due(asked, install_number(conn, &answered_key)) {
            continue;
        }
        let restart = conn.execute(&format!("DELETE FROM install WHERE key GLOB '{RECHECK_KEY}@{OUT_KEY}:*' OR key GLOB '{RECHECK_AT_KEY}@{OUT_KEY}:*'"), []);
        if let Err(e) = restart {
            log::warn!("ask to send again not answered reason={}", moth_core::diag_log::value(&e.to_string()));
            continue;
        }
        set_install_number(conn, &answered_key, asked);
        log::info!("answering an ask to send again asker={}", moth_core::diag_log::short_id(&asker));
    }
}

/// Takes back this device's asks to send again from devices whose files came through this pass.
pub(super) fn withdraw_answered_asks(root: &Path, own: &DeviceId, report: &Report, read: &[DeviceId]) {
    let Some(dir) = shared_devices_dir(root).map(|d| d.join(own.as_str())) else { return };
    for device in read {
        let device = moth_core::events::sessions::owner_of(device.as_str());
        if report.trouble.iter().any(|t| t.device == device) {
            continue;
        }
        let path = dir.join(resend_file(device));
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }
}
