use anyhow::Result;
use moth_core::events::sets::{pref_key, PREF_PREFIX};
use rusqlite::Connection;
use serde_json::{Map, Value};

use super::identity::{apply_identities, has_sessions, held_aliases, name_main_games, unnamed_main_games};
use super::recorded::{known_form, load_unapplied, recorded_prefs, rows_of, store_extras};
use super::tables::{LISTS, SETTINGS};
use super::write::{delete_row, imported_hours_readable, parts_of, write_row};

/// Brings the tables in line with the log, for rows other devices changed. Call it after the local
/// differences have been recorded (`sync_lists`, `sync_settings`) and the remote events imported, so
/// that every difference left is theirs. Returns how many rows it wrote or removed.
pub fn apply_remote(conn: &Connection, uuid: &str) -> Result<usize> {
    crate::live::locked(|| crate::db::write(conn, |conn| apply_remote_in(conn, uuid)))
}

pub(super) fn apply_remote_in(conn: &Connection, uuid: &str) -> Result<usize> {
    let (mut n, folds) = apply_identities(conn)?;
    let recorded = recorded_prefs(conn)?;
    let mut newly = 0;
    let mut licence_arrived = false;
    for t in LISTS.iter().chain(SETTINGS.iter()) {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let current = rows_of(conn, t)?;
        let hidden: Vec<String> = if t.table == "local_games" { held_aliases(conn)? } else { Vec::new() };
        let to_name = if t.table == "local_games" && !hidden.is_empty() { unnamed_main_games(conn)? } else { Vec::new() };
        for (key, value) in recorded.iter().filter(|(k, _)| k.starts_with(&prefix)) {
            match apply_row(conn, t.table, uuid, key, &prefix, value, current.get(key)) {
                Outcome::Applied(wrote) => {
                    n += usize::from(wrote);
                    if wrote {
                        licence_arrived |= is_licence_row(t.table, key);
                        if let Err(e) = crate::choice::synced::note(conn, t.table, &parts_of(key, &prefix), current.get(key), value) {
                            log::warn!("sync: could not write down the change to {key}: {e:#}");
                        }
                    }
                    conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [key])?;
                }
                Outcome::Waiting => {}
                Outcome::Unapplied(why) => newly += usize::from(note_unapplied(conn, key, value, current.get(key), &why)?),
            }
        }
        let hidden_keys: Vec<String> = hidden.iter().map(|appid| pref_key(t.table, std::slice::from_ref(appid))).collect();
        let unrecorded = current.keys().filter(|k| !recorded.contains_key(*k));
        for key in unrecorded.chain(hidden_keys.iter()).filter(|k| k.starts_with(&prefix)) {
            if t.table == "local_games" && !hidden_keys.contains(key) && has_sessions(conn, parts_of(key, &prefix).first()) {
                continue;
            }
            match delete_row(conn, t.table, uuid, &parts_of(key, &prefix)) {
                Ok(()) => {
                    n += 1;
                    store_extras(conn, key, &Map::new())?;
                }
                Err(e) => log::warn!("sync: skipping {key}: {e:#}"),
            }
        }
        name_main_games(conn, &to_name)?;
    }
    for held in load_unapplied(conn)? {
        if recorded.get(&held.key) != Some(&held.value) {
            conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [&held.key])?;
        }
    }
    for (appid, canonical) in &folds {
        crate::merge::fold_local(conn, appid, canonical)?;
    }
    if let Err(e) = crate::avatar::materialize(conn) {
        log::warn!("sync: could not put the synced profile picture in place: {e:#}");
    }
    if licence_arrived {
        crate::db::after_commit(conn, crate::licences::upkeep::licences_arrived);
    }
    if newly > 0 {
        crate::problems::record(moth_core::problem_report::ProblemKind::Sync, moth_core::i18n::i18n_key("Some of what another device sent could not be applied here, because it comes from a newer Moth. It is kept and applies after Moth is updated."), None);
    }
    Ok(n)
}

/// A theme key's row (`licence:<id>` in `settings_values`), as a log key.
fn is_licence_row(table: &str, key: &str) -> bool {
    table == "settings_values" && parts_of(key, &format!("{PREF_PREFIX}{table}:")).last().is_some_and(|name| name.starts_with(moth_core::device_settings::LICENCE_KEY_PREFIX))
}

fn is_star_nudge_row(table: &str, key: &str) -> bool {
    table == "settings_values" && parts_of(key, &format!("{PREF_PREFIX}{table}:")).last().is_some_and(|name| *name == moth_core::star_nudge::STATE_KEY)
}

/// What became of one recorded row when the tables were brought in line with the log.
pub(super) enum Outcome {
    Applied(bool),
    Waiting,
    Unapplied(String),
}

pub(super) fn apply_row(conn: &Connection, table: &str, uuid: &str, key: &str, prefix: &str, value: &Value, current: Option<&Value>) -> Outcome {
    let (known, extras) = match known_form(table, value) {
        Ok(read) => read,
        Err(why) => return Outcome::Unapplied(why),
    };
    if let Err(e) = store_extras(conn, key, &extras) {
        return Outcome::Unapplied(format!("{e:#}"));
    }
    if current == Some(&known) || (table == "shared_minutes" && current.is_some() && current.and_then(Value::as_i64) >= known.as_i64()) {
        return Outcome::Applied(false);
    }
    if is_licence_row(table, key) && current.and_then(Value::as_str).zip(known.as_str()).is_some_and(|(here, sent)| crate::licences::keeps_current(here, sent)) {
        return Outcome::Applied(false);
    }
    if is_star_nudge_row(table, key) {
        let Some(sent) = known.as_str().filter(|s| moth_core::star_nudge::state_allowed(s)) else {
            return Outcome::Unapplied("unrecognized star_nudge state".to_string());
        };
        if current.and_then(Value::as_str).is_some_and(|here| moth_core::star_nudge::keeps_current(here, sent)) {
            return Outcome::Applied(false);
        }
    }
    if table == "imported_hours" && !imported_hours_readable(&known) {
        log::warn!("sync: dropping {key}: not a number of hours, a source and a date");
        if let Err(e) = conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [key]) {
            log::warn!("sync: could not clear the held copy of {key}: {e}");
        }
        return Outcome::Applied(false);
    }
    match write_row(conn, table, uuid, &parts_of(key, prefix), &known) {
        Ok(true) => Outcome::Applied(true),
        Ok(false) if table == "session_checks" || table == "shared_minutes" => Outcome::Waiting,
        Ok(false) => Outcome::Unapplied("the key has a shape this version does not know".to_string()),
        Err(e) => Outcome::Unapplied(format!("{e:#}")),
    }
}

/// Keeps a refused row: the value, and what the table held for it, so nothing is recorded back about
/// it. Answers whether it is new. A row refused again with the same value keeps its first entry.
pub(super) fn note_unapplied(conn: &Connection, key: &str, value: &Value, current: Option<&Value>, why: &str) -> Result<bool> {
    log::warn!("sync: not applying {key}: {why}");
    if load_unapplied(conn)?.iter().any(|h| h.key == key && &h.value == value) {
        return Ok(false);
    }
    conn.execute(
        "INSERT OR REPLACE INTO set_unapplied (key, value, local, reason) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![key, value.to_string(), current.map(Value::to_string), why],
    )?;
    Ok(true)
}

/// Tries again the rows an earlier version refused; run at the start of every pass, so a Moth that was
/// updated since applies them without waiting for new events.
pub fn retry_unapplied(conn: &Connection) -> Result<usize> {
    if load_unapplied(conn)?.is_empty() {
        return Ok(0);
    }
    crate::live::locked(|| crate::db::write(conn, |tx| apply_remote_in(tx, &crate::repo::current_user(tx)?)))
}
