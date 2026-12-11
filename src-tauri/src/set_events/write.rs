use anyhow::Result;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::identity::hidden_aliases;
use super::tables::{has_profile, MAX_SHARED_MINUTES, SCALAR_COLUMNS, SCALAR_NULLABLE, SCALAR_NUMBERS, WRITES, WRITES_UNPROFILED};

fn sql_of(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
        Value::String(t) => Sql::Text(t.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn values_of(value: &Value, count: usize) -> Vec<Sql> {
    match (count, value) {
        (0, _) => Vec::new(),
        (1, v) => vec![sql_of(v)],
        (_, Value::Array(items)) => items.iter().map(sql_of).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn parts_of(key: &str, prefix: &str) -> Vec<String> {
    let rest = &key[prefix.len()..];
    if rest.is_empty() {
        Vec::new()
    } else {
        rest.split(moth_core::events::sets::KEY_SEPARATOR).map(str::to_string).collect()
    }
}

pub(super) fn write_row(conn: &Connection, table: &str, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    match table {
        "local_games" if parts.first().is_some_and(|appid| appid.starts_with("emu:")) => Ok(false),
        "local_games" if parts.first().is_some_and(|appid| hidden_aliases(conn).is_ok_and(|m| m.contains(appid))) => Ok(true),
        "shelves" => {
            conn.execute("INSERT OR IGNORE INTO shelves (uuid, name) VALUES (?1, ?2)", rusqlite::params![uuid, parts.first()])?;
            Ok(true)
        }
        "shelf_games" => {
            let [name, appid] = parts else { return Ok(false) };
            conn.execute("INSERT OR IGNORE INTO shelf_games (shelf_id, appid) SELECT id, ?3 FROM shelves WHERE uuid = ?1 AND name = ?2", rusqlite::params![uuid, name, appid])?;
            Ok(true)
        }
        "session_checks" => write_check(conn, uuid, parts, value),
        "prefs_scalar" => write_scalar(conn, uuid, parts, value),
        "profile" => write_profile(conn, uuid, parts, value),
        "shared_minutes" => write_shared_minutes(conn, parts, value),
        _ => write_listed(conn, table, uuid, parts, value),
    }
}

/// The store's lifetime minutes for a shared game: a whole number of minutes in range, kept when it is more than what the row holds and never lowered. The row is made by `shared_games`; until it is here the minutes wait.
fn write_shared_minutes(conn: &Connection, parts: &[String], value: &Value) -> Result<bool> {
    let [appid] = parts else { return Ok(false) };
    let minutes = value.as_i64().filter(|m| (0..=MAX_SHARED_MINUTES).contains(m));
    let Some(minutes) = minutes else { anyhow::bail!("shared minutes must be a whole number of minutes in range") };
    Ok(conn.execute("UPDATE shared_games SET minutes = MAX(minutes, ?2) WHERE appid = ?1", rusqlite::params![appid, minutes])? > 0)
}

/// One profile field: a name or handle that passes the same rules as a typed one, or an avatar copy that decodes as a small PNG (empty means removed). Anything else is refused and kept as unapplied.
fn write_profile(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let ([field], Some(text)) = (parts, value.as_str()) else { return Ok(false) };
    match field.as_str() {
        "name" => {
            if moth_core::profile::check_name(moth_core::i18n::Lang::default(), text).ok().as_deref() != Some(text) {
                return Ok(false);
            }
            conn.execute("UPDATE profiles SET display_name = ?2 WHERE uuid = ?1", rusqlite::params![uuid, text])?;
        }
        "handle" => {
            if moth_core::profile::check_handle(text).ok().as_deref() != Some(text) {
                return Ok(false);
            }
            crate::profile::save_handle(conn, uuid, Some(text))?;
        }
        "avatar" => {
            if !crate::avatar::synced_valid(text) {
                return Ok(false);
            }
            conn.execute("INSERT INTO profile_avatar (uuid, data) VALUES (?1, ?2) ON CONFLICT(uuid) DO UPDATE SET data = excluded.data", rusqlite::params![uuid, text])?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// One scalar preference: the column is named by the key and must be one of the eight; a value of the wrong kind is refused.
fn write_scalar(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let [column] = parts else { return Ok(false) };
    let Some(column) = SCALAR_COLUMNS.iter().find(|c| **c == column) else { return Ok(false) };
    if value.is_null() || value.is_number() != SCALAR_NUMBERS.contains(column) || !(value.is_number() || value.is_string()) {
        return Ok(false);
    }
    let d = crate::prefs::Prefs::default();
    conn.execute(
        "INSERT OR IGNORE INTO prefs (uuid, hours_per_week, goal, sort_order, plan_slots, onboarding_done, week_start) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![uuid, d.hours_per_week, d.goal, d.sort_order, d.plan_slots, d.onboarding_done, d.week_start],
    )?;
    conn.execute(&format!("UPDATE prefs SET {column} = ?1 WHERE uuid = ?2"), rusqlite::params![sql_of(value), uuid])?;
    Ok(true)
}

/// An answer is written once its session is here; until then it stays in the log only.
pub(super) fn write_check(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let Some(key) = parts.first() else { return Ok(false) };
    let answer = values_of(value, 1).remove(0);
    if crate::session_events::parse_id(key).is_err() {
        conn.execute("INSERT INTO session_checks (uuid, start, answer) VALUES (?1, ?2, ?3) ON CONFLICT(uuid, start) DO UPDATE SET answer = excluded.answer", rusqlite::params![uuid, key, answer])?;
        return Ok(true);
    }
    let start: Option<String> = conn.query_row("SELECT start FROM sessions WHERE event_id = ?1", [key], |r| r.get(0)).optional()?;
    let Some(start) = start else { return Ok(false) };
    if conn.execute("UPDATE session_checks SET answer = ?3 WHERE uuid = ?1 AND event_id = ?2", rusqlite::params![uuid, key, answer])? > 0 {
        return Ok(true);
    }
    let holder: Option<Option<String>> = conn.query_row("SELECT event_id FROM session_checks WHERE uuid = ?1 AND start = ?2", rusqlite::params![uuid, start], |r| r.get(0)).optional()?;
    let slot = match holder {
        Some(Some(other)) if other != *key => format!("{start}#{key}"),
        _ => start,
    };
    conn.execute(
        "INSERT INTO session_checks (uuid, start, answer, event_id) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(uuid, start) DO UPDATE SET answer = excluded.answer, event_id = excluded.event_id",
        rusqlite::params![uuid, slot, answer, key],
    )?;
    Ok(true)
}

pub(super) fn imported_hours_readable(value: &Value) -> bool {
    matches!(value, Value::Array(items) if items.len() == 3
        && items[0].as_f64().is_some_and(moth_core::data_io::hours_ok)
        && items[1].is_string()
        && items[2].is_string())
}

fn write_listed(conn: &Connection, table: &str, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let profile = has_profile(table);
    let Some(spec) = WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table) else { return Ok(false) };
    if parts.len() != spec.keys.len() {
        return Ok(false);
    }
    let mut columns: Vec<&str> = Vec::new();
    let mut args: Vec<Sql> = Vec::new();
    if profile {
        columns.push("uuid");
        args.push(Sql::Text(uuid.to_string()));
    }
    columns.extend(spec.keys);
    args.extend(parts.iter().map(|k| Sql::Text(k.clone())));
    let key_count = columns.len();
    columns.extend(spec.values);
    if let Some(stamp) = spec.stamp {
        columns.push(stamp);
    }
    args.extend(values_of(value, spec.values.len()));
    anyhow::ensure!(table != "imported_hours" || imported_hours_readable(value), "imported hours must be a number of hours in range, a source and a date");
    if spec.stamp.is_some() {
        args.push(Sql::Text(chrono::Utc::now().to_rfc3339()));
    }
    if args.len() != columns.len() {
        return Ok(false);
    }
    let marks: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
    let update: Vec<String> = columns[key_count..].iter().filter(|c| Some(**c) != spec.stamp).map(|c| format!("{c} = excluded.{c}")).collect();
    let sql = if update.is_empty() {
        format!("INSERT OR IGNORE INTO {table} ({}) VALUES ({})", columns.join(", "), marks.join(", "))
    } else {
        format!("INSERT INTO {table} ({}) VALUES ({}) ON CONFLICT({}) DO UPDATE SET {}", columns.join(", "), marks.join(", "), columns[..key_count].join(", "), update.join(", "))
    };
    conn.execute(&sql, rusqlite::params_from_iter(args))?;
    Ok(true)
}

pub(super) fn delete_row(conn: &Connection, table: &str, uuid: &str, parts: &[String]) -> Result<()> {
    match table {
        "prefs" => {}
        "prefs_scalar" => {
            if let [column] = parts {
                if SCALAR_NULLABLE.contains(&column.as_str()) {
                    conn.execute(&format!("UPDATE prefs SET {column} = NULL WHERE uuid = ?1"), [uuid])?;
                }
            }
        }
        "profile" => match parts {
            [field] if field == "name" => {
                conn.execute("UPDATE profiles SET display_name = NULL WHERE uuid = ?1", [uuid])?;
            }
            [field] if field == "handle" => crate::profile::save_handle(conn, uuid, None)?,
            [field] if field == "avatar" => crate::avatar::forget(conn, uuid)?,
            _ => {}
        },
        "shelves" => {
            conn.execute("DELETE FROM shelf_games WHERE shelf_id IN (SELECT id FROM shelves WHERE uuid = ?1 AND name = ?2)", rusqlite::params![uuid, parts.first()])?;
            conn.execute("DELETE FROM shelves WHERE uuid = ?1 AND name = ?2", rusqlite::params![uuid, parts.first()])?;
        }
        "shelf_games" => {
            if let [name, appid] = parts {
                conn.execute("DELETE FROM shelf_games WHERE appid = ?3 AND shelf_id IN (SELECT id FROM shelves WHERE uuid = ?1 AND name = ?2)", rusqlite::params![uuid, name, appid])?;
            }
        }
        "shared_minutes" => {}
        "session_checks" => {
            conn.execute("DELETE FROM session_checks WHERE uuid = ?1 AND coalesce(event_id, start) = ?2", rusqlite::params![uuid, parts.first()])?;
        }
        _ => {
            let Some(spec) = WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table) else { return Ok(()) };
            if parts.len() != spec.keys.len() {
                return Ok(());
            }
            let mut conditions: Vec<String> = Vec::new();
            let mut args: Vec<Sql> = Vec::new();
            if has_profile(table) {
                conditions.push("uuid = ?1".to_string());
                args.push(Sql::Text(uuid.to_string()));
            }
            for (column, part) in spec.keys.iter().zip(parts) {
                args.push(Sql::Text(part.clone()));
                conditions.push(format!("{column} = ?{}", args.len()));
            }
            conn.execute(&format!("DELETE FROM {table} WHERE {}", conditions.join(" AND ")), rusqlite::params_from_iter(args))?;
        }
    }
    Ok(())
}
