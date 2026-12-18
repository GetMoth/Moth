use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::events::sets::{identity_changes, plan_identity_apply, pref_key, IDENTITY_MERGE_PREFIX, IDENTITY_PREFIX};
use moth_core::events::Fact;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use crate::session_events::{emit, emit_keeping_stamp, present_prefix};

use super::record::put_many_unchosen;

pub(super) fn table_identities(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, canonical_id FROM game_identity")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn identity_links(conn: &Connection) -> Result<BTreeMap<String, String>> {
    Ok(present_prefix(conn, IDENTITY_PREFIX, str::to_string)?.into_iter().filter_map(|(k, v)| Some((k.strip_prefix(IDENTITY_PREFIX)?.to_string(), v.as_str()?.to_string()))).collect())
}

pub(crate) fn identity_merge_flags(conn: &Connection) -> Result<BTreeMap<String, bool>> {
    Ok(present_prefix(conn, IDENTITY_MERGE_PREFIX, str::to_string)?.into_iter().filter_map(|(k, v)| Some((k.strip_prefix(IDENTITY_MERGE_PREFIX)?.to_string(), v.as_bool()?))).collect())
}

fn is_merged(flags: &BTreeMap<String, bool>, appid: &str) -> bool {
    flags.get(appid).copied().unwrap_or_else(|| appid.starts_with("local:"))
}

pub(super) fn unnamed_main_games(conn: &Connection) -> Result<Vec<(String, String)>> {
    let links = table_identities(conn)?;
    let mut out = Vec::new();
    for alias in hidden_aliases(conn)? {
        let Some(main) = links.get(&alias) else { continue };
        let name: Option<String> = conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [&alias], |r| Ok(r.get::<_, String>(0).ok())).optional()?.flatten();
        let named: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [main], |r| r.get(0))?;
        let logged = crate::session_events::has_events_for(conn, &pref_key("local_games", std::slice::from_ref(main)))?;
        if let (Some(name), false, false) = (name, named, logged) {
            out.push((main.clone(), name));
        }
    }
    Ok(out)
}

pub(super) fn name_main_games(conn: &Connection, names: &[(String, String)]) -> Result<()> {
    for (main, name) in names {
        let named: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [main], |r| r.get(0))?;
        if named {
            continue;
        }
        if crate::repo::synced_game(main) {
            put_many_unchosen(conn, &crate::repo::current_user(conn)?, vec![("local_games", vec![main.clone()], Some(Value::from(name.as_str())))])?;
        } else {
            crate::repo::insert_local_game(conn, main, name)?;
        }
    }
    Ok(())
}

pub(super) fn has_sessions(conn: &Connection, appid: Option<&String>) -> bool {
    appid.is_some_and(|appid| conn.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE appid = ?1)", [appid], |r| r.get::<_, bool>(0)).unwrap_or(false))
}

/// The merged aliases the link table itself holds (not the log), whose `local_games` row is still here.
pub(super) fn held_aliases(conn: &Connection) -> Result<Vec<String>> {
    let flags = identity_merge_flags(conn)?;
    let mut out = Vec::new();
    for (alias, canonical) in table_identities(conn)? {
        if alias != canonical && flags.get(&alias) == Some(&true) && conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [&alias], |r| r.get::<_, bool>(0))? {
            out.push(alias);
        }
    }
    Ok(out)
}

pub fn merged_aliases(conn: &Connection) -> Result<std::collections::BTreeSet<String>> {
    let flags = identity_merge_flags(conn)?;
    Ok(identity_links(conn)?.into_iter().filter(|(a, c)| a != c && is_merged(&flags, a)).map(|(a, _)| a).collect())
}

pub fn hidden_aliases(conn: &Connection) -> Result<std::collections::BTreeSet<String>> {
    let flags = identity_merge_flags(conn)?;
    Ok(table_identities(conn)?.into_iter().filter(|(a, c)| a != c && flags.get(a) == Some(&true)).map(|(a, _)| a).collect())
}

/// Records every difference between `game_identity` and what the log last said as a `Set`. Called after
/// each write to the table (a link made or cleared by hand, an undo, a merge), so the log carries the
/// same history. Returns how many sets were written.
pub fn sync_identities(conn: &Connection) -> Result<usize> {
    let recorded = identity_links(conn)?;
    let changes = identity_changes(&recorded, &table_identities(conn)?);
    let n = changes.len();
    let flags = identity_merge_flags(conn)?;
    for (key, value) in changes {
        let flag = value.is_null().then(|| key.strip_prefix(IDENTITY_PREFIX).filter(|appid| flags.contains_key(*appid)).map(|appid| format!("{IDENTITY_MERGE_PREFIX}{appid}"))).flatten();
        emit(conn, Fact::Set { key, value }, Some("manual"))?;
        if let Some(flag_key) = flag {
            emit(conn, Fact::Set { key: flag_key, value: Value::Null }, Some("manual"))?;
        }
    }
    Ok(n)
}

/// What the log says the links are, for checking against the table.
pub fn recorded_identities(conn: &Connection) -> Result<BTreeMap<String, String>> {
    identity_links(conn)
}

/// Sets the link of one game in the log and then in `game_identity`; `None` clears it.
pub fn put_identity(conn: &Connection, appid: &str, canonical: Option<&str>) -> Result<bool> {
    put_identity_as(conn, appid, canonical, None)
}

/// A link made by merging a duplicate away: other devices fold their local rows of the alias into the main game.
pub fn put_merged_identity(conn: &Connection, appid: &str, canonical: &str) -> Result<bool> {
    put_identity_as(conn, appid, Some(canonical), Some(true))
}

/// `merged`: `Some` writes the merge flag of the link, `None` keeps the flag it has (a new link gets `false`). A cleared link clears its flag.
pub fn put_identity_as(conn: &Connection, appid: &str, canonical: Option<&str>, merged: Option<bool>) -> Result<bool> {
    put_identity_stamped(conn, appid, canonical, merged, false)
}

/// Re-points a link at its root without making it newer: the new fact keeps the old link's stamp, so a person's later link still wins.
pub fn put_identity_flattened(conn: &Connection, appid: &str, root: &str) -> Result<bool> {
    put_identity_stamped(conn, appid, Some(root), None, true)
}

fn put_identity_stamped(conn: &Connection, appid: &str, canonical: Option<&str>, merged: Option<bool>, keep_stamp: bool) -> Result<bool> {
    crate::db::write(conn, |conn| {
        let key = format!("{IDENTITY_PREFIX}{appid}");
        let flag_key = format!("{IDENTITY_MERGE_PREFIX}{appid}");
        let held_flag = identity_merge_flags(conn)?.get(appid).copied();
        let wanted_flag = match canonical {
            None => None,
            Some(_) => merged.or(held_flag).or(Some(false)),
        };
        let mut flag_fact = (held_flag != wanted_flag).then(|| Fact::Set { key: flag_key, value: wanted_flag.map_or(Value::Null, Value::from) });
        if canonical.is_some() {
            if let Some(f) = flag_fact.take() {
                emit(conn, f, Some("manual"))?;
            }
        }
        let held = identity_links(conn)?.get(appid).cloned();
        let wrote = if held.as_deref() == canonical {
            false
        } else {
            let fact = Fact::Set { key: key.clone(), value: canonical.map_or(Value::Null, Value::from) };
            let stamp = if keep_stamp { crate::session_events::latest_rows(conn, &key)?.into_iter().find(|(k, ..)| *k == key).map(|(_, h, ..)| h) } else { None };
            match stamp {
                Some(stamp) => emit_keeping_stamp(conn, fact, Some("manual"), &stamp)?,
                None => emit(conn, fact, Some("manual"))?,
            };
            true
        };
        if let Some(f) = flag_fact.take() {
            emit(conn, f, Some("manual"))?;
        }
        match canonical {
            Some(c) => conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", rusqlite::params![appid, c])?,
            None => conn.execute("DELETE FROM game_identity WHERE appid = ?1", [appid])?,
        };
        Ok(wrote)
    })
}

/// Makes `game_identity` follow the links the log carries, so a game another device merged or split is
/// merged or split here, and the next `sync_identities` finds nothing to record. A link that would
/// close a loop is left out and logged; the next local recording then replaces it in the log.
pub(super) fn apply_identities(conn: &Connection) -> Result<(usize, Vec<(String, String)>)> {
    let held = table_identities(conn)?;
    let stamps: moth_core::events::sets::LinkStamps = crate::session_events::latest_rows(conn, IDENTITY_PREFIX)?.into_iter().filter(|(_, _, _, v)| !v.is_null()).filter_map(|(k, h, id, _)| Some((k.strip_prefix(IDENTITY_PREFIX)?.to_string(), (h, id)))).collect();
    let recorded = recorded_identities(conn)?;
    let plan = plan_identity_apply(&recorded, &held, &stamps);
    let flags = identity_merge_flags(conn)?;
    for appid in &plan.refused {
        log::warn!("sync: leaving out the older link of {appid}: a newer one closes a loop with it");
        if let Some(canonical) = recorded.get(appid).filter(|c| *c != appid && held.get(appid) == Some(*c)) {
            let text = moth_core::choice_words::Decided::LinkDropped { appid: appid.clone(), canonical: canonical.clone() }.stored();
            let undo = serde_json::json!({"identity": {"appid": appid, "canonical": canonical, "merged": is_merged(&flags, appid)}});
            if let Err(e) = crate::choice::questions::journal(conn, moth_core::choices::ChoiceKind::SyncConflict, &text, Some(&undo), chrono::Utc::now()) {
                log::warn!("sync: could not journal the dropped link of {appid}: {e}");
            }
        }
    }
    let mut folds = Vec::new();
    for (appid, canonical) in &plan.write {
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", rusqlite::params![appid, canonical])?;
        if is_merged(&flags, appid) {
            folds.push((appid.clone(), canonical.clone()));
        }
    }
    for appid in &plan.remove {
        conn.execute("DELETE FROM game_identity WHERE appid = ?1", [appid])?;
    }
    Ok((plan.write.len() + plan.remove.len(), folds))
}
