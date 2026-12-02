//! Finished Rewinds kept on this computer (`rewind_saved`): a month or a year is
//! saved the first time it builds playable and replayed from that copy.
//! See src-tauri/README.md "Saved Rewinds".

use anyhow::Result;
use moth_core::rewind_view::{RewindScope, RewindView};
use rusqlite::{params, Connection, OptionalExtension};

/// One stored copy: when it was saved and the `RewindView` JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub saved_at: String,
    pub json: String,
}

/// `month:2026-09` or `year:2026`.
pub fn scope_key(scope: RewindScope) -> String {
    match scope {
        RewindScope::Month { year, month } => format!("month:{year}-{month:02}"),
        RewindScope::Year { year } => format!("year:{year}"),
    }
}

/// The scope a `scope_key` names; `None` for a key this build does not know.
pub fn scope_of(key: &str) -> Option<RewindScope> {
    if let Some(y) = key.strip_prefix("year:") {
        return Some(RewindScope::Year { year: y.parse().ok()? });
    }
    let (y, m) = key.strip_prefix("month:")?.split_once('-')?;
    Some(RewindScope::Month { year: y.parse().ok()?, month: m.parse().ok()? })
}

pub fn load_raw(conn: &Connection, uuid: &str, key: &str) -> Result<Option<Saved>> {
    Ok(conn
        .query_row("SELECT saved_at, json FROM rewind_saved WHERE uuid = ?1 AND scope_key = ?2", params![uuid, key], |r| Ok(Saved { saved_at: r.get(0)?, json: r.get(1)? }))
        .optional()?)
}

/// The saved view; a copy that no longer reads as a `RewindView` counts as missing.
pub fn load(conn: &Connection, uuid: &str, scope: RewindScope) -> Result<Option<(String, RewindView)>> {
    Ok(load_raw(conn, uuid, &scope_key(scope))?.and_then(|s| serde_json::from_str(&s.json).ok().map(|v| (s.saved_at, v))))
}

pub fn save(conn: &Connection, uuid: &str, scope: RewindScope, view: &RewindView, at: &str) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO rewind_saved (uuid, scope_key, saved_at, json) VALUES (?1, ?2, ?3, ?4)",
        params![uuid, scope_key(scope), at, serde_json::to_string(view)?],
    )?;
    Ok(())
}

/// Puts a key back to what it held (`None`: no copy), for undo.
pub fn restore(conn: &Connection, uuid: &str, key: &str, before: Option<&Saved>) -> Result<()> {
    match before {
        Some(s) => conn.execute("INSERT OR REPLACE INTO rewind_saved (uuid, scope_key, saved_at, json) VALUES (?1, ?2, ?3, ?4)", params![uuid, key, s.saved_at, s.json])?,
        None => conn.execute("DELETE FROM rewind_saved WHERE uuid = ?1 AND scope_key = ?2", params![uuid, key])?,
    };
    Ok(())
}

/// Every saved copy as (scope key, saved_at), in key order.
pub fn all(conn: &Connection, uuid: &str) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT scope_key, saved_at FROM rewind_saved WHERE uuid = ?1 ORDER BY scope_key")?;
    let rows = stmt.query_map([uuid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The saved copies for the Full backup: (scope key, saved_at, view JSON).
pub fn all_json(conn: &Connection, uuid: &str) -> Result<Vec<(String, String, String)>> {
    let mut stmt = conn.prepare("SELECT scope_key, saved_at, json FROM rewind_saved WHERE uuid = ?1 ORDER BY scope_key")?;
    let rows = stmt.query_map([uuid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}
