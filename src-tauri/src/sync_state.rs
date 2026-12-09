//! When each store last synced and why its last sync failed, for the Stores health chips.
//! The error text is the short, key-free reason from `moth_core::sync::short_reason`.

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{params, Connection};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreSync {
    /// RFC 3339 UTC.
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
}

/// Also clears the store's unreadable-answer mark (`store_unreadable`).
pub fn record_success(conn: &Connection, data_dir: &std::path::Path, store: &str, at: &str) -> Result<()> {
    crate::store_unreadable::clear(data_dir, store)?;
    conn.execute(
        "INSERT INTO store_sync (store, last_sync_at, last_error) VALUES (?1, ?2, NULL)
         ON CONFLICT(store) DO UPDATE SET last_sync_at = excluded.last_sync_at, last_error = NULL",
        params![store, at],
    )?;
    Ok(())
}

/// Keeps the last good sync time; only the error changes.
pub fn record_error(conn: &Connection, store: &str, error: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO store_sync (store, last_sync_at, last_error) VALUES (?1, NULL, ?2)
         ON CONFLICT(store) DO UPDATE SET last_error = excluded.last_error",
        params![store, error],
    )?;
    Ok(())
}

/// A newly added key has read nothing yet, whatever was read without it.
pub fn forget_success(conn: &Connection, store: &str) -> Result<()> {
    conn.execute("UPDATE store_sync SET last_sync_at = NULL WHERE store = ?1", params![store])?;
    Ok(())
}

pub fn load(conn: &Connection) -> Result<HashMap<String, StoreSync>> {
    let mut stmt = conn.prepare("SELECT store, last_sync_at, last_error FROM store_sync")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, StoreSync { last_sync_at: r.get(1)?, last_error: r.get(2)? })))?;
    let mut states: HashMap<String, StoreSync> = rows.collect::<rusqlite::Result<_>>()?;
    if let Some(steam) = states.get_mut("steam") {
        steam.last_error = steam.last_error.take().filter(|e| !crate::steam_qr::leftover_failure(e));
    }
    Ok(states)
}

/// Seconds between a stored time and `now`; none when it cannot be read.
pub fn seconds_since(at: &str, now: chrono::DateTime<chrono::Utc>) -> Option<i64> {
    let then = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some((now - then.with_timezone(&chrono::Utc)).num_seconds().max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE store_sync (store TEXT PRIMARY KEY, last_sync_at TEXT, last_error TEXT);").unwrap();
        conn
    }

    #[test]
    fn an_error_keeps_the_last_good_time_and_a_success_clears_it() {
        let conn = db();
        record_success(&conn, &std::env::temp_dir().join("moth-sync-state-none"), "gog", "2026-10-14T10:00:00Z").unwrap();
        record_error(&conn, "gog", "sign-in expired").unwrap();
        let s = &load(&conn).unwrap()["gog"];
        assert_eq!((s.last_sync_at.as_deref(), s.last_error.as_deref()), (Some("2026-10-14T10:00:00Z"), Some("sign-in expired")));
        record_success(&conn, &std::env::temp_dir().join("moth-sync-state-none"), "gog", "2026-10-14T11:00:00Z").unwrap();
        assert_eq!(load(&conn).unwrap()["gog"].last_error, None);
    }

    #[test]
    fn a_first_failure_has_no_sync_time() {
        let conn = db();
        record_error(&conn, "epic", "offline").unwrap();
        assert_eq!(load(&conn).unwrap()["epic"].last_sync_at, None);
    }

    #[test]
    fn a_steam_failure_left_by_the_switched_off_qr_sign_in_reads_as_none() {
        let conn = db();
        record_error(&conn, "steam", crate::steam_qr::EXPIRED).unwrap();
        record_error(&conn, "epic", crate::steam_qr::EXPIRED).unwrap();
        let states = load(&conn).unwrap();
        assert_eq!(states["steam"].last_error, None, "no \"Steam sign-in expired\" for a sign-in that is gone");
        assert!(states["epic"].last_error.is_some(), "only Steam's");
        record_error(&conn, "steam", "offline").unwrap();
        assert_eq!(load(&conn).unwrap()["steam"].last_error.as_deref(), Some("offline"));
    }

    #[test]
    fn seconds_since_reads_rfc3339() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-14T10:04:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(seconds_since("2026-10-14T10:00:00Z", now), Some(240));
        assert_eq!(seconds_since("garbage", now), None);
    }
}
