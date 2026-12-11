use moth_core::events::DeviceId;
use rusqlite::Connection;

use super::*;

pub(super) fn unreadable_key(device: &DeviceId, first: u64, last: u64) -> String {
    format!("chunk_unreadable:{}:{first}:{last}", device.as_str())
}

pub(super) fn unreadable_last_key(device: &DeviceId, first: u64, last: u64) -> String {
    format!("chunk_unreadable_last:{}:{first}:{last}", device.as_str())
}

pub(super) fn unreadable_reported_key(device: &DeviceId) -> String {
    format!("chunk_unreadable_reported:{}", device.as_str())
}

/// How a SyncFileUnreadable problem's detail begins: the full device id.
pub(super) fn unreadable_detail_start(device: &DeviceId) -> String {
    format!("device {}:", device.as_str())
}

/// Remembers that a chunk could not be read. Once the same chunk has been failing without a break for an
/// hour it is counted in the report and, at most once a day per device, recorded as a sync problem.
/// Failures further apart than a few passes are separate runs (`unreadable::run_started`). Answers whether it is persistent.
pub(super) fn note_unreadable(conn: &Connection, device: &DeviceId, first: u64, last: u64, why: &str, now: i64) -> bool {
    let (key, last_key) = (unreadable_key(device, first, last), unreadable_last_key(device, first, last));
    let since = moth_core::events::unreadable::run_started(install_number(conn, &key), install_number(conn, &last_key), now);
    set_install_number(conn, &key, since);
    set_install_number(conn, &last_key, now);
    if !moth_core::events::unreadable::persistent(since, now) {
        return false;
    }
    let reported = unreadable_reported_key(device);
    if moth_core::events::lan::refusal_due(install_number(conn, &reported), now) {
        set_install_number(conn, &reported, now);
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::SyncFileUnreadable, Some(&format!("{} events {first} to {last}: {why}", unreadable_detail_start(device))));
    }
    true
}

/// Forgets the failure of one chunk and, when it was the device's last, closes the problem it raised.
pub(super) fn clear_unreadable(conn: &Connection, device: &DeviceId, first: u64, last: u64, now: i64) {
    if install_number(conn, &unreadable_key(device, first, last)).is_none() {
        return;
    }
    let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [unreadable_key(device, first, last), unreadable_last_key(device, first, last)]);
    close_if_none_left(conn, device, now);
}

/// Forgets the failures of this device's chunks that are held already (`up_to`), or all of them.
pub(super) fn clear_held_unreadable(conn: &Connection, device: &DeviceId, up_to: Option<u64>, now: i64) {
    let prefix = format!("chunk_unreadable:{}:", device.as_str());
    let keys: Vec<String> = conn
        .prepare("SELECT key FROM install WHERE substr(key, 1, ?2) = ?1")
        .and_then(|mut stmt| stmt.query_map(rusqlite::params![prefix, prefix.len() as i64], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let mut cleared = false;
    for key in keys {
        let last: Option<u64> = key.rsplit(':').next().and_then(|t| t.parse().ok());
        if up_to.is_none_or(|held| last.is_none_or(|l| l <= held)) {
            let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [&key, &key.replacen("chunk_unreadable:", "chunk_unreadable_last:", 1)]);
            cleared = true;
        }
    }
    if cleared {
        close_if_none_left(conn, device, now);
    }
}

/// When this device has no failing chunk left, forgets its report stamp. A failure row whose last sighting is
/// older than `CONTINUOUS_GAP_SECS` is stale and is dropped first. The problem is one record for every device
/// (the catalog groups by title), so it is closed only when no device has a failure left; otherwise, when this
/// device had reported, the other devices' stamps go too, so a still-failing one records itself again next pass.
fn close_if_none_left(conn: &Connection, device: &DeviceId, now: i64) {
    drop_stale_unreadable(conn, now);
    let prefix = format!("chunk_unreadable:{}:", device.as_str());
    let left_here: i64 = conn.query_row("SELECT count(*) FROM install WHERE substr(key, 1, ?2) = ?1", rusqlite::params![prefix, prefix.len() as i64], |r| r.get(0)).unwrap_or(1);
    if left_here > 0 {
        return;
    }
    let had_stamp = install_number(conn, &unreadable_reported_key(device)).is_some();
    let _ = conn.execute("DELETE FROM install WHERE key = ?1", [unreadable_reported_key(device)]);
    let left: i64 = conn.query_row("SELECT count(*) FROM install WHERE key GLOB 'chunk_unreadable:*'", [], |r| r.get(0)).unwrap_or(1);
    if left == 0 {
        crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::SyncFileUnreadable, None);
    }
    if left == 0 || had_stamp {
        let _ = conn.execute("DELETE FROM install WHERE key GLOB 'chunk_unreadable_reported:*'", []);
    }
}

/// Forgets failure rows no pass has touched for longer than a failing run stays continuous.
fn drop_stale_unreadable(conn: &Connection, now: i64) {
    let keys: Vec<String> = conn.prepare("SELECT key FROM install WHERE key GLOB 'chunk_unreadable:*'").and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    for key in keys {
        let last_key = key.replacen("chunk_unreadable:", "chunk_unreadable_last:", 1);
        let fresh = install_number(conn, &last_key).is_some_and(|seen| seen <= now && now - seen <= moth_core::events::unreadable::CONTINUOUS_GAP_SECS);
        if !fresh {
            let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [&key, &last_key]);
        }
    }
}
