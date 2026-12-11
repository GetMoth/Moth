use anyhow::Result;
use moth_core::events::Fact;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::recorded::{known_form, legacy_holds, legacy_prefs_key, scalar_key, stamp_of};
use super::tables::SCALAR_COLUMNS;

/// Where a set sits in the log, ordered like the log: wall time, counter, device, sequence.
pub type PrefStamp = (i64, i64, String, i64);

/// What another device chose for a prefs column after a point in the log (`pref_chosen_since`).
#[derive(Debug, Clone, PartialEq)]
pub enum ChosenSince {
    /// The newest such choice is the value the column holds now.
    Holds,
    /// The newest such choice, which something newer has replaced since.
    Value(Value),
    /// No other device chose the column since.
    Nothing,
}

/// The key whose set holds a prefs column now: the old one-array row when it holds the column (`legacy_holds`), else the
/// column's own key.
fn column_source(conn: &Connection, column: &str) -> Result<String> {
    Ok(if legacy_holds(conn, column)? { legacy_prefs_key() } else { scalar_key(column) })
}

/// The log stamp of the set that holds a prefs column now (`column_source`), if any does.
pub fn pref_holder(conn: &Connection, column: &str) -> Result<Option<PrefStamp>> {
    let key = column_source(conn, column)?;
    Ok(conn.query_row("SELECT wall_ms, counter, device, seq FROM set_latest WHERE key = ?1", [&key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?)
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// The newest value another device chose for a prefs column (`hours_per_week`, `week_start`) in a set newer than
/// `since`: wall time above 0, not reverted, in the column's own key or in an old one-array row, whose element for the
/// column counts only when it differs from `baseline`. It holds when its key holds the column (`column_source`) and it
/// is that key's newest set. README "Undo of Finish leaves another device's hours alone".
pub fn pref_chosen_since(conn: &Connection, column: &str, since: Option<&PrefStamp>, baseline: &Value) -> Result<ChosenSince> {
    let own = crate::sync_peers::own_ids(conn)?;
    let (scalar, legacy_key) = (scalar_key(column), legacy_prefs_key());
    let holder = column_source(conn, column)?;
    let index = SCALAR_COLUMNS.iter().position(|c| *c == column);
    let (wall, counter, device, seq) = since.cloned().unwrap_or((-1, 0, String::new(), 0));
    let mut stmt = conn.prepare(
        "SELECT e.target, e.device, e.seq, e.json, e.wall_ms, e.counter FROM event_log e WHERE e.kind = 'set' AND e.target IN (?1, ?2) AND e.wall_ms > 0
         AND (e.wall_ms, e.counter, e.device, e.seq) > (?3, ?4, ?5, ?6)
         AND NOT EXISTS (SELECT 1 FROM event_log c WHERE c.target = e.device || ':' || e.seq AND c.kind IN ('reverted', 'restored'))
         ORDER BY e.wall_ms DESC, e.counter DESC, e.device DESC, e.seq DESC",
    )?;
    let rows = stmt
        .query_map(rusqlite::params![scalar, legacy_key, wall, counter, device, seq], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, (r.get::<_, i64>(4)?, r.get::<_, i64>(5)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let holder_at = stamp_of(conn, &holder)?;
    for (key, device, seq, json, at) in rows {
        if key != holder && holder_at.is_some_and(|h| at >= h) {
            continue;
        }
        if own.contains(moth_core::events::sessions::owner_of(&device)) {
            continue;
        }
        let legacy = key == legacy_key;
        let Ok(event) = serde_json::from_str::<moth_core::events::Event>(&json) else { continue };
        let moth_core::events::Payload::Fact(Fact::Set { value, .. }) = event.payload else { continue };
        let value = if legacy {
            match (known_form("prefs", &value), index) {
                (Ok((Value::Array(values), _)), Some(i)) => values.get(i).cloned(),
                _ => None,
            }
        } else {
            known_form("prefs_scalar", &value).ok().map(|(v, _)| v)
        };
        let Some(value) = value.filter(|v| !v.is_null()) else { continue };
        if legacy && same_value(&value, baseline) {
            continue;
        }
        let holds = key == holder && crate::session_events::latest_event_of(conn, &key)?.is_some_and(|id| id.device.as_str() == device && id.seq == seq as u64);
        return Ok(if holds { ChosenSince::Holds } else { ChosenSince::Value(value) });
    }
    Ok(ChosenSince::Nothing)
}

/// Whether a value somebody chose (wall time above 0) holds this key: a row another device sent, or one the person edited.
pub(crate) fn chosen_value_holds(conn: &Connection, key: &str) -> Result<bool> {
    let wall: Option<i64> = conn.query_row("SELECT wall_ms FROM set_latest WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(wall.is_some_and(|w| w > 0))
}

/// Whether the weekly hours or the week start hold a value somebody chose, here or on another device
/// (or in the old one-array row an older device wrote).
pub fn prefs_chosen(conn: &Connection) -> Result<bool> {
    for key in [scalar_key("hours_per_week"), scalar_key("week_start"), legacy_prefs_key()] {
        if chosen_value_holds(conn, &key)? {
            return Ok(true);
        }
    }
    Ok(false)
}
