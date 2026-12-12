use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::events::sets::{changes, identity_changes, pref_key, PREF_PREFIX};
use moth_core::events::Fact;
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::session_events::{emit, emit_seed};

use super::chosen::{chosen_value_holds, prefs_chosen};
use super::identity::{identity_links, table_identities};
use super::recorded::{is_scalar_seed, legacy_prefs_key, local_recorded, local_rows, outgoing, rows_of, store_extras};
use super::tables::{has_profile, synced_table, Synced, LISTS, SETTINGS};
use super::write::{delete_row, parts_of, write_row};

fn sync(conn: &Connection, tables: &[Synced]) -> Result<usize> {
    crate::db::write(conn, |conn| sync_in(conn, tables))
}

fn sync_in(conn: &Connection, tables: &[Synced]) -> Result<usize> {
    let recorded = local_recorded(conn)?;
    let mut n = 0;
    for t in tables {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let pending = changes(&prefix, &recorded, &local_rows(conn, t, &recorded)?);
        for (key, value) in pending {
            let value = if value.is_null() { value } else { outgoing(conn, &key, value)? };
            if is_scalar_seed(conn, t.table, &key, &value)? {
                emit_seed(conn, Fact::Set { key, value }, Some("manual"))?;
            } else {
                emit(conn, Fact::Set { key, value }, Some("manual"))?;
            }
            n += 1;
        }
    }
    Ok(n)
}

/// One row edit for `put_many`: the table, the key columns after the profile id, and the new value
/// (`None` removes the row).
pub type Edit = (&'static str, Vec<String>, Option<Value>);

/// Records one row's new value in the log first, then writes it to the table as a projection of that
/// event. `None` removes the row. A value the log already holds records nothing. A row that is never
/// recorded (the device-only settings) is written to the table alone. Answers whether an event was
/// written.
pub fn put(conn: &Connection, uuid: &str, table: &'static str, parts: &[&str], value: Option<Value>) -> Result<bool> {
    let edit = (table, parts.iter().map(|p| (*p).to_string()).collect(), value);
    Ok(put_many(conn, uuid, vec![edit])? > 0)
}

/// `put` for several rows at once, in order; answers how many events it wrote.
pub fn put_many(conn: &Connection, uuid: &str, edits: Vec<Edit>) -> Result<usize> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut n = 0;
        for (table, parts, value) in edits {
            n += usize::from(put_in(conn, uuid, &recorded, table, &parts, value, false)?);
        }
        Ok(n)
    })
}

/// `put_many` for values the person did not choose (first run's defaults): each is recorded at wall time 0, so
/// any value another device holds wins over it, and a row a real value already holds is left as it is.
pub fn put_many_unchosen(conn: &Connection, uuid: &str, edits: Vec<Edit>) -> Result<usize> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut n = 0;
        for (table, parts, value) in edits {
            n += usize::from(put_in(conn, uuid, &recorded, table, &parts, value, true)?);
        }
        Ok(n)
    })
}

fn put_in(conn: &Connection, uuid: &str, recorded: &BTreeMap<String, Value>, table: &str, key_parts: &[String], value: Option<Value>, unchosen: bool) -> Result<bool> {
    let t = synced_table(table).ok_or_else(|| anyhow::anyhow!("{table} is not a synced table"))?;
    anyhow::ensure!(key_parts.len() + usize::from(has_profile(table)) == t.keys, "{table} is keyed by {} columns", t.keys);
    anyhow::ensure!(!key_parts.iter().any(|part| part.contains(moth_core::events::sets::KEY_SEPARATOR)), "a {table} key cannot hold a control character");
    let key = pref_key(table, key_parts);
    let prefix = format!("{PREF_PREFIX}{table}:");
    if unchosen && !moth_core::device_settings::is_device_only_key(&key) && (chosen_value_holds(conn, &key)? || (table == "prefs_scalar" && chosen_value_holds(conn, &legacy_prefs_key())?)) {
        return Ok(false);
    }
    let wrote = if moth_core::device_settings::is_device_only_key(&key) {
        false
    } else {
        let held = recorded.get(&key).filter(|v| !v.is_null());
        let unchanged = match (&value, held) {
            (None, None) => true,
            (Some(v), Some(h)) => v == h,
            _ => false,
        };
        if unchanged {
            false
        } else {
            let out = match &value {
                Some(v) => outgoing(conn, &key, v.clone())?,
                None => Value::Null,
            };
            if unchosen {
                emit_seed(conn, Fact::Set { key: key.clone(), value: out }, Some("manual"))?;
            } else {
                emit(conn, Fact::Set { key: key.clone(), value: out }, Some("manual"))?;
            }
            true
        }
    };
    match value {
        Some(v) => {
            write_row(conn, table, uuid, &parts_of(&key, &prefix), &v)?;
        }
        None => {
            delete_row(conn, table, uuid, &parts_of(&key, &prefix))?;
            store_extras(conn, &key, &Map::new())?;
        }
    }
    Ok(wrote)
}

/// What undoing a change to the preferences did: rows put back, and rows left alone because they
/// changed again since.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Undone {
    pub flipped: usize,
    pub blocked: usize,
}

/// Undoes a change that took the preferences from `before` to `after`: each row the change touched
/// that still holds what the change left gets the event that set it reverted in the log, and the table
/// follows the log; a row that was changed again since is left alone. A row whose old value the log does
/// not yield afterwards is set back to it.
pub fn revert_prefs(conn: &Connection, uuid: &str, before: &crate::prefs::Prefs, after: &crate::prefs::Prefs) -> Result<Undone> {
    revert_pref_rows(conn, uuid, crate::prefs_rows::changes(before, after))
}

/// `revert_prefs` for rows already worked out, such as the ones one imported game changed.
pub fn revert_pref_rows(conn: &Connection, uuid: &str, changes: Vec<crate::prefs_rows::Change>) -> Result<Undone> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut undone = Undone::default();
        let mut restore: Vec<Edit> = Vec::new();
        for c in changes {
            let key = pref_key(c.table, &c.parts);
            let current = recorded.get(&key).filter(|v| !v.is_null());
            if current != c.after.as_ref() {
                undone.blocked += 1;
                continue;
            }
            undone.flipped += 1;
            if let Some(target) = crate::session_events::latest_event_of(conn, &key)? {
                emit(conn, Fact::Reverted { target }, Some("manual"))?;
            }
            restore.push((c.table, c.parts, c.before));
        }
        if undone.flipped == 0 && undone.blocked > 0 {
            return Ok(undone);
        }
        let mut removals: Vec<Edit> = Vec::new();
        let mut writes: Vec<Edit> = Vec::new();
        for (table, parts, wanted) in restore {
            if wanted.is_none() {
                removals.push((table, parts, None));
            } else {
                writes.push((table, parts, wanted));
            }
        }
        removals.reverse();
        put_many(conn, uuid, removals)?;
        let (seeds, real): (Vec<Edit>, Vec<Edit>) = if prefs_chosen(conn)? { (Vec::new(), writes) } else { writes.into_iter().partition(|(table, parts, value)| is_default_seed(table, parts, value.as_ref())) };
        put_many_unchosen(conn, uuid, seeds)?;
        put_many(conn, uuid, real)?;
        Ok(undone)
    })
}

/// A weekly-hours or week-start row put back to a fresh profile's value while nobody chose one: it goes in as a seed, so an Undo cannot make that default beat another device's real value.
fn is_default_seed(table: &str, parts: &[String], value: Option<&Value>) -> bool {
    let fresh = crate::prefs::Prefs::default();
    table == "prefs_scalar"
        && match (parts.first().map(String::as_str), value) {
            (Some("hours_per_week"), Some(v)) => v.as_f64() == Some(fresh.hours_per_week),
            (Some("week_start"), Some(v)) => v.as_str() == Some(fresh.week_start.as_str()),
            _ => false,
        }
}

/// The rows of a synced table as the log sees them: the key columns after the profile id, and the value.
pub fn rows(conn: &Connection, table: &str) -> Result<Vec<(Vec<String>, Value)>> {
    let t = synced_table(table).ok_or_else(|| anyhow::anyhow!("{table} is not a synced table"))?;
    let prefix = format!("{PREF_PREFIX}{table}:");
    Ok(rows_of(conn, t)?.into_iter().map(|(key, value)| (parts_of(&key, &prefix), value)).collect())
}

/// Queue, pins, due dates, reminders and shelves, after `repo::save_prefs`.
pub fn sync_lists(conn: &Connection) -> Result<usize> {
    sync(conn, &LISTS)
}

/// Toggles and values on the Settings page.
pub fn sync_settings(conn: &Connection) -> Result<usize> {
    sync(conn, &SETTINGS)
}

/// What the log says a synced table holds, for checking against the table.
pub(super) fn recorded_matches(conn: &Connection, tables: &[Synced]) -> Result<bool> {
    let recorded = local_recorded(conn)?;
    for t in tables {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        if !changes(&prefix, &recorded, &local_rows(conn, t, &recorded)?).is_empty() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What differs between the synced tables and the log, read without writing anything: the keys that would
/// need a set, per area (`lists`, `settings`, `identities`). For "Test this device" and the developer export.
pub fn drift(conn: &Connection) -> Result<Vec<(&'static str, Vec<String>)>> {
    let recorded = local_recorded(conn)?;
    let mut out = vec![];
    for (area, tables) in [("lists", &LISTS[..]), ("settings", &SETTINGS[..])] {
        let mut keys = vec![];
        for t in tables {
            let prefix = format!("{PREF_PREFIX}{}:", t.table);
            let rows = local_rows(conn, t, &recorded)?;
            let pending = changes(&prefix, &recorded, &rows);
            for (key, value) in pending {
                if is_scalar_seed(conn, t.table, &key, &value)? {
                    continue;
                }
                keys.push(format!("{key} {}", if value.is_null() { "removed in the table" } else { "differs from the log" }));
            }
        }
        out.push((area, keys));
    }
    let identities = identity_changes(&identity_links(conn)?, &table_identities(conn)?);
    out.push(("identities", identities.into_iter().map(|(key, _)| format!("{key} differs from the log")).collect()));
    Ok(out)
}

#[cfg(test)]
pub fn recorded_matches_lists(conn: &Connection) -> Result<bool> {
    if crate::db::write(conn, sync_lists)? > super::tables::SCALAR_COLUMNS.len() {
        return Ok(false);
    }
    recorded_matches(conn, &LISTS)
}

/// `put` for a row that may have been changed by another device since this one wrote it (an Undo): when the latest
/// event on the row is not this device's, nothing is written. Answers whether the row was written.
pub fn put_unless_changed_elsewhere(conn: &Connection, uuid: &str, table: &'static str, parts: &[&str], value: Option<Value>) -> Result<bool> {
    let parts_owned: Vec<String> = parts.iter().map(|p| (*p).to_string()).collect();
    let key = pref_key(table, &parts_owned);
    if let Some(latest) = crate::session_events::latest_event_of(conn, &key)? {
        if latest.device != crate::session_events::device_id(conn)? {
            return Ok(false);
        }
    }
    put(conn, uuid, table, parts, value)?;
    Ok(true)
}
