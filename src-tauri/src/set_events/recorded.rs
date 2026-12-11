use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::events::sets::{is_unrecorded_seed, pref_key, PREF_PREFIX};
use moth_core::events::skew::{self, Decoded, Unapplied};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value};

use crate::session_events::{has_events_under, present_prefix};

use super::identity::hidden_aliases;
use super::tables::{has_profile, synced_table, value_columns, Synced, LISTS, SCALAR_COLUMNS, SETTINGS, WRITE_KEYED};

/// Before the scalar preferences had a row each, all eight were one array under `pref:prefs:`. Devices that have not updated still write it; it is read, never written.
pub(super) fn legacy_prefs_key() -> String {
    pref_key("prefs", &[])
}

pub(super) fn scalar_key(column: &str) -> String {
    pref_key("prefs_scalar", &[column.to_string()])
}

fn scalar_default(column: &str) -> Value {
    let p = crate::prefs::Prefs::default();
    match column {
        "hours_per_week" => Value::from(p.hours_per_week),
        "goal" => Value::from(p.goal),
        "sort_order" => Value::from(p.sort_order),
        "plan_slots" => Value::from(p.plan_slots),
        "onboarding_done" => Value::from(i64::from(p.onboarding_done)),
        "week_start" => Value::from(p.week_start),
        _ => Value::Null,
    }
}

pub(super) fn stamp_of(conn: &Connection, key: &str) -> Result<Option<(i64, i64)>> {
    Ok(conn.query_row("SELECT wall_ms, counter FROM set_latest WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Folds the old one-array row into the per-column keys, by `legacy_holding`.
fn fold_legacy_prefs(conn: &Connection, recorded: &mut BTreeMap<String, Value>) -> Result<()> {
    let Some(legacy) = recorded.remove(&legacy_prefs_key()) else { return Ok(()) };
    for (column, value) in legacy_holding(conn, &legacy)? {
        let key = scalar_key(column);
        if value.is_null() {
            recorded.remove(&key);
        } else {
            recorded.insert(key, value);
        }
    }
    Ok(())
}

/// The columns the old one-array row holds, with its element for each: a column takes the row's value when the log has
/// no value of its own for it, or the row is newer (a device that has not updated wrote it). The projection
/// (`fold_legacy_prefs`) and the Undo rule (`pref_holder`, `pref_chosen_since`) both decide by this.
fn legacy_holding(conn: &Connection, legacy: &Value) -> Result<Vec<(&'static str, Value)>> {
    let Ok((Value::Array(values), _)) = known_form("prefs", legacy) else { return Ok(Vec::new()) };
    let legacy_stamp = stamp_of(conn, &legacy_prefs_key())?;
    let mut out = Vec::new();
    for (column, value) in SCALAR_COLUMNS.iter().zip(values) {
        let own = stamp_of(conn, &scalar_key(column))?;
        if own.is_none() || legacy_stamp > own {
            out.push((*column, value));
        }
    }
    Ok(out)
}

/// Whether the old one-array row holds a prefs column now (`legacy_holding`).
pub(super) fn legacy_holds(conn: &Connection, column: &str) -> Result<bool> {
    let Some(legacy) = present_prefix(conn, &legacy_prefs_key(), norm)?.remove(&legacy_prefs_key()) else { return Ok(false) };
    Ok(legacy_holding(conn, &legacy)?.iter().any(|(c, _)| *c == column))
}

pub(super) fn json_of(v: Sql) -> Value {
    match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => Value::from(i),
        Sql::Real(f) => Value::from(f),
        Sql::Text(t) => Value::String(t),
        Sql::Blob(b) => Value::String(format!("{} bytes", b.len())),
    }
}

fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// Sets are kept without the profile id, so devices whose profile ids differ still agree on a row's
/// key; older sets that carry one are read as if they did not.
fn norm(key: &str) -> String {
    let Some(rest) = key.strip_prefix(PREF_PREFIX) else {
        return key.to_string();
    };
    let Some((table, parts)) = rest.split_once(':') else {
        return key.to_string();
    };
    let Some(t) = LISTS.iter().chain(SETTINGS.iter()).find(|t| t.table == table).filter(|t| has_profile(t.table)) else {
        return key.to_string();
    };
    let count = parts.split(moth_core::events::sets::KEY_SEPARATOR).count();
    if count != t.keys || (t.keys == 1 && parts.is_empty()) {
        return key.to_string();
    }
    format!("{PREF_PREFIX}{table}:{}", parts.split_once(moth_core::events::sets::KEY_SEPARATOR).map_or("", |(_, tail)| tail))
}

pub(super) fn recorded_prefs(conn: &Connection) -> Result<BTreeMap<String, Value>> {
    let mut recorded = present_prefix(conn, PREF_PREFIX, norm)?;
    recorded.retain(|key, _| !moth_core::device_settings::is_device_only_key(key));
    fold_legacy_prefs(conn, &mut recorded)?;
    Ok(recorded)
}

fn table_of(key: &str) -> Option<&str> {
    key.strip_prefix(PREF_PREFIX)?.split_once(':').map(|(table, _)| table)
}

/// A recorded value in the form `rows_of` reads the table in, and the fields of columns this version
/// does not have; `Err` says why this version cannot store the value.
pub(super) fn known_form(table: &str, value: &Value) -> Result<(Value, Map<String, Value>), String> {
    let columns = value_columns(table);
    match skew::decode(&columns, value) {
        Decoded::Unapplied(why) => Err(why),
        Decoded::Row { values, extras } => {
            let known = match columns.len() {
                0 => Value::from(1),
                1 => values.into_iter().next().unwrap_or(Value::Null),
                _ => Value::Array(values),
            };
            Ok((known, extras))
        }
    }
}

pub(super) fn load_unapplied(conn: &Connection) -> Result<Vec<Unapplied>> {
    let mut stmt = conn.prepare("SELECT key, value, local FROM set_unapplied")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (key, value, local) = row?;
        let (Ok(value), local) = (serde_json::from_str(&value), local.and_then(|t| serde_json::from_str(&t).ok())) else { continue };
        out.push(Unapplied { key, value, local });
    }
    Ok(out)
}

fn extras_of(conn: &Connection, key: &str) -> Result<Map<String, Value>> {
    let text: Option<String> = conn.query_row("SELECT extras FROM set_extras WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
}

pub(super) fn store_extras(conn: &Connection, key: &str, extras: &Map<String, Value>) -> Result<()> {
    if extras.is_empty() {
        conn.execute("DELETE FROM set_extras WHERE key = ?1", [key])?;
    } else {
        conn.execute("INSERT OR REPLACE INTO set_extras (key, extras) VALUES (?1, ?2)", rusqlite::params![key, Value::Object(extras.clone()).to_string()])?;
    }
    Ok(())
}

/// The value to record for a row read from the table: keyed, with the fields a newer version sent,
/// when there are any (or when this version always writes keyed).
pub(super) fn outgoing(conn: &Connection, key: &str, value: Value) -> Result<Value> {
    let Some(table) = table_of(key) else { return Ok(value) };
    let columns = value_columns(table);
    let extras = extras_of(conn, key)?;
    if columns.len() == 1 && !extras.is_empty() {
        let mut object = extras;
        object.insert(columns[0].to_string(), value);
        return Ok(Value::Object(object));
    }
    if columns.len() < 2 || !(WRITE_KEYED || !extras.is_empty()) {
        return Ok(value);
    }
    let Value::Array(values) = &value else { return Ok(value) };
    Ok(skew::encode(&columns, values, &extras, true))
}

/// The recorded rows this device can hold, as the tables read: an answer for a session that has not
/// arrived here yet stays in the log, unapplied and unrecorded as removed, and is written when the
/// session is imported. A value this version refused is read as what the table holds, so nothing is
/// recorded about it; a value from a newer version is read as its known columns.
pub(super) fn local_recorded(conn: &Connection) -> Result<BTreeMap<String, Value>> {
    let mut recorded = recorded_prefs(conn)?;
    let held = load_unapplied(conn)?;
    if !held.is_empty() {
        let mut current = BTreeMap::new();
        for t in LISTS.iter().chain(SETTINGS.iter()).filter(|t| held.iter().any(|h| table_of(&h.key) == Some(t.table))) {
            current.extend(rows_of(conn, t)?);
        }
        skew::hold_back(&mut recorded, &held, &current);
    }
    for (key, value) in recorded.iter_mut() {
        if let Some((known, _)) = table_of(key).and_then(|table| known_form(table, value).ok()) {
            *value = known;
        }
    }
    let prefix = format!("{PREF_PREFIX}session_checks:");
    let current = rows_of(conn, LISTS.iter().find(|t| t.table == "session_checks").expect("session_checks is a synced list"))?;
    recorded.retain(|key, _| !key.starts_with(&prefix) || current.contains_key(key) || session_known(conn, &key[prefix.len()..]));
    let prefix = format!("{PREF_PREFIX}shared_minutes:");
    let current = rows_of(conn, synced_table("shared_minutes").expect("shared_minutes is a synced list"))?;
    recorded.retain(|key, _| !key.starts_with(&prefix) || current.contains_key(key) || shared_game_known(conn, &key[prefix.len()..]));
    Ok(recorded)
}

fn shared_game_known(conn: &Connection, appid: &str) -> bool {
    conn.query_row("SELECT count(*) > 0 FROM shared_games WHERE appid = ?1", [appid], |r| r.get(0)).unwrap_or(true)
}

pub(super) fn session_known(conn: &Connection, answer_key: &str) -> bool {
    let found: rusqlite::Result<bool> = if crate::session_events::parse_id(answer_key).is_ok() {
        conn.query_row("SELECT count(*) > 0 FROM sessions WHERE event_id = ?1", [answer_key], |r| r.get(0))
    } else {
        conn.query_row("SELECT count(*) > 0 FROM sessions WHERE start = ?1", [answer_key], |r| r.get(0))
    };
    found.unwrap_or(true)
}

pub(super) fn rows_of(conn: &Connection, t: &Synced) -> Result<BTreeMap<String, Value>> {
    let mut stmt = conn.prepare(t.query)?;
    let width = stmt.column_count();
    let rows = stmt.query_map([], |r| (0..width).map(|i| r.get::<_, Sql>(i).map(json_of)).collect::<rusqlite::Result<Vec<Value>>>())?;
    let aliases = if t.table == "local_games" { hidden_aliases(conn)? } else { Default::default() };
    let mut out = BTreeMap::new();
    for row in rows {
        let row = row?;
        let skip = usize::from(has_profile(t.table));
        let key: Vec<String> = row[skip..t.keys].iter().map(text_of).collect();
        if key.first().is_some_and(|appid| aliases.contains(appid)) {
            continue;
        }
        if key.iter().any(|part| part.contains(moth_core::events::sets::KEY_SEPARATOR)) {
            log::warn!("sync: leaving out a {} row whose key holds a control character", t.table);
            continue;
        }
        let value = if row.len() - t.keys == 1 { row[t.keys].clone() } else { Value::Array(row[t.keys..].to_vec()) };
        let value = serde_json::from_str(&value.to_string()).unwrap_or(value);
        out.insert(pref_key(t.table, &key), value);
    }
    Ok(out)
}

/// The rows of a synced table that may differ from the log as local edits. An empty picture row the log holds nothing
/// for is no picture, the same as no row: it is never recorded, so a projection of nothing cannot come back as a chosen
/// removal.
pub(super) fn local_rows(conn: &Connection, t: &Synced, recorded: &BTreeMap<String, Value>) -> Result<BTreeMap<String, Value>> {
    let mut rows = rows_of(conn, t)?;
    if t.table == "profile" {
        let key = pref_key("profile", &["avatar".to_string()]);
        if !recorded.contains_key(&key) && rows.get(&key).is_some_and(|v| v.as_str() == Some("")) {
            rows.remove(&key);
        }
    }
    Ok(rows)
}

/// A scalar preference still at its default that neither its own key nor the old one-array row has ever carried a value for: nobody chose it, so it is recorded at wall time 0.
pub(super) fn is_scalar_seed(conn: &Connection, table: &str, key: &str, value: &Value) -> Result<bool> {
    if table != "prefs_scalar" {
        return Ok(false);
    }
    let Some(column) = key.strip_prefix(&format!("{PREF_PREFIX}prefs_scalar:")) else { return Ok(false) };
    let known = has_events_under(conn, key)? || has_events_under(conn, &legacy_prefs_key())?;
    Ok(is_unrecorded_seed(known, value, &scalar_default(column)))
}
