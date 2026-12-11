use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::events::sets::PREF_PREFIX;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::apply::{apply_row, note_unapplied, Outcome};
use super::chosen::chosen_value_holds;
use super::identity::{has_sessions, hidden_aliases, name_main_games, recorded_identities, sync_identities, table_identities, unnamed_main_games};
use super::record::{recorded_matches, sync_lists, sync_settings};
use super::recorded::{recorded_prefs, rows_of};
use super::tables::{synced_table, LISTS, SETTINGS};
use super::write::{delete_row, parts_of};

/// Runs on every open: links that predate the log get their first sets, and the log must then
/// reproduce the table exactly.
pub fn migrate(conn: &Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        if sync_identities(tx)? > 0 && recorded_identities(tx)? != table_identities(tx)? {
            return Err(crate::needs_repair::mismatch("the game links did not match their old table after the move to events; nothing was changed"));
        }
        adopt_new_lists(tx)?;
        sync_lists(tx)?;
        sync_settings(tx)?;
        if !recorded_matches(tx, &LISTS)? || !recorded_matches(tx, &SETTINGS)? {
            return Err(crate::needs_repair::mismatch("the lists and settings did not match their old tables after the move to events; nothing was changed"));
        }
        Ok(())
    })
}

/// Lists that joined the log after others did. On the first open that knows one, whatever another device already
/// recorded for it is written into the table before the table is recorded, so a device that updates later never
/// reads rows only the other device had as rows it deleted. Rows the table has and the log lacks stay and are
/// recorded afterwards.
const ADOPTED: [&str; 7] = ["local_games", "imported_hours", "shared_games", "shared_minutes", "game_goals", "prefs_length_choice", "prefs_wishlist_added"];

pub(crate) fn adopt_new_lists(conn: &Connection) -> Result<()> {
    let mut recorded: Option<BTreeMap<String, Value>> = None;
    let mut uuid: Option<String> = None;
    for t in LISTS.iter().filter(|t| ADOPTED.contains(&t.table)) {
        if conn.query_row("SELECT 1 FROM set_adopted WHERE list = ?1", [t.table], |_| Ok(())).optional()?.is_some() {
            continue;
        }
        if recorded.is_none() {
            recorded = Some(recorded_prefs(conn)?);
        }
        let mut to_name = Vec::new();
        if t.table == "local_games" {
            to_name = unnamed_main_games(conn)?;
            for alias in hidden_aliases(conn)? {
                conn.execute("DELETE FROM local_games WHERE appid = ?1", [alias])?;
            }
        }
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let pending: Vec<(&String, &Value)> = recorded.iter().flatten().filter(|(k, v)| k.starts_with(&prefix) && !v.is_null()).collect();
        let removed: Vec<String> = crate::session_events::latest_rows(conn, &prefix)?.into_iter().filter(|(k, _, _, v)| v.is_null() && !(t.table == "local_games" && k.strip_prefix(&prefix).is_some_and(|id| id.starts_with("emu:")))).map(|(k, _, _, _)| k).collect();
        if !pending.is_empty() || !removed.is_empty() {
            let user = match &uuid {
                Some(u) => u.clone(),
                None => {
                    let u = crate::repo::current_user(conn)?;
                    uuid = Some(u.clone());
                    u
                }
            };
            for key in &removed {
                let parts = parts_of(key, &prefix);
                if !(t.table == "local_games" && has_sessions(conn, parts.first())) {
                    delete_row(conn, t.table, &user, &parts)?;
                }
            }
            let current = rows_of(conn, t)?;
            for (key, value) in pending {
                if t.table == "local_games" && current.contains_key(key) && !chosen_value_holds(conn, key)? {
                    continue;
                }
                if let Outcome::Unapplied(why) = apply_row(conn, t.table, &user, key, &prefix, value, current.get(key)) {
                    note_unapplied(conn, key, value, current.get(key), &why)?;
                }
            }
        }
        name_main_games(conn, &to_name)?;
        conn.execute("INSERT OR IGNORE INTO set_adopted (list) VALUES (?1)", [t.table])?;
    }
    Ok(())
}

/// First open that knows the synced profile (schema step 19). A picture already on this device becomes its synced copy, so it travels like a typed name does. A name, handle or picture another device already recorded is written here only where this device has none: a value held on both sides is kept and recorded now, so the later of the two devices to update decides and neither profile is wiped. `data_dir` is None for an in-memory database.
pub fn adopt_profile(conn: &Connection, data_dir: Option<&std::path::Path>) -> Result<()> {
    conn.execute_batch(crate::schema::PROFILE_AVATAR_TABLE)?;
    if conn.query_row("SELECT 1 FROM set_adopted WHERE list = 'profile'", [], |_| Ok(())).optional()?.is_some() {
        return Ok(());
    }
    let uuid = crate::repo::current_user(conn)?;
    if let Some(dir) = data_dir {
        crate::avatar::seed_from_file(conn, &uuid, dir)?;
    }
    let prefix = format!("{PREF_PREFIX}profile:");
    let t = synced_table("profile").expect("profile is a synced list");
    let current = rows_of(conn, t)?;
    for (key, value) in recorded_prefs(conn)?.iter().filter(|(k, v)| k.starts_with(&prefix) && !v.is_null()) {
        if current.contains_key(key) {
            continue;
        }
        if let Outcome::Unapplied(why) = apply_row(conn, "profile", &uuid, key, &prefix, value, None) {
            note_unapplied(conn, key, value, None, &why)?;
        }
    }
    if let Some(dir) = data_dir {
        if let Err(e) = crate::avatar::materialize_in(conn, dir) {
            log::warn!("sync: could not put the synced profile picture in place: {e:#}");
        }
    }
    conn.execute("INSERT OR IGNORE INTO set_adopted (list) VALUES ('profile')", [])?;
    Ok(())
}
