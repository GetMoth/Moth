use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::Connection;

use super::{is_device_setting, BackupDoc};
use super::build::{dismissed_fills, ignored_programs, kept_sessions, stored_settings};
use super::restore::has_separator;
use crate::imported_hours::{self, ImportedRow};
use crate::repo;
use moth_core::i18n::{tr_plural, tr_with};

/// Adds the backup's pre-Moth hours for games Moth has and no hours yet. Returns the appids written and the conflicts.
pub(super) fn restore_hours(conn: &Connection, uuid: &str, doc: &BackupDoc, known: &HashSet<String>, now: &str) -> Result<(Vec<String>, Vec<String>)> {
    let (mut out, mut conflicts, mut waiting) = (vec![], vec![], 0);
    let lang = repo::language(conn);
    let have = imported_hours::load_by_appid(conn, uuid)?;
    for row in &doc.imported_hours {
        if !known.contains(&row.appid) {
            waiting += 1;
            continue;
        }
        if !moth_core::data_io::hours_ok(row.hours) {
            conflicts.push(tr_with(lang, "Imported hours for {} were out of range and skipped.", &[&row.appid]));
            continue;
        }
        match have.get(&row.appid) {
            None => {
                imported_hours::upsert(conn, uuid, &ImportedRow { source: "backup".into(), imported_at: now.to_string(), ..row.clone() })?;
                out.push(row.appid.clone());
            }
            Some(h) if (h - row.hours).abs() > 0.005 => conflicts.push(tr_with(lang, "Imported hours for {}: kept {}, the backup had {}.", &[&row.appid, &h.to_string(), &row.hours.to_string()])),
            Some(_) => {}
        }
    }
    if waiting > 0 {
        conflicts.push(tr_plural(lang, waiting, "Hours from before Moth for 1 game were not restored because that game is not in your Library yet. Restore the same file again after the store has been refreshed.", "Hours from before Moth for {} games were not restored because those games are not in your Library yet. Restore the same file again after the store has been refreshed."));
    }
    Ok((out, conflicts))
}

pub(super) fn leads_back_to(links: &HashMap<String, String>, from: &str, target: &str) -> bool {
    let mut at = from;
    for _ in 0..=links.len() {
        if at == target {
            return true;
        }
        match links.get(at) {
            Some(next) if next != at => at = next,
            _ => return false,
        }
    }
    true
}

pub(super) fn identity_root(links: &HashMap<String, String>, from: &str) -> String {
    let mut at = from;
    for _ in 0..=links.len() {
        match links.get(at) {
            Some(next) if next != at => at = next,
            _ => break,
        }
    }
    at.to_string()
}

/// Adds the backup's "Same game as" links for games this library has and that have no link yet. A link points at the
/// root its target has here, and one that would close a loop is skipped.
pub(super) fn restore_identities(conn: &Connection, doc: &BackupDoc, known: &HashSet<String>) -> Result<crate::library_identity::IdentityBefore> {
    let mut links = repo::load_identities(conn)?;
    let mut added = vec![];
    for row in &doc.game_identity {
        let ok = known.contains(&row.appid) && known.contains(&row.canonical_id) && !has_separator(&row.appid) && !has_separator(&row.canonical_id);
        if !ok || links.contains_key(&row.appid) || (row.appid != row.canonical_id && leads_back_to(&links, &row.canonical_id, &row.appid)) {
            continue;
        }
        let root = identity_root(&links, &row.canonical_id);
        crate::set_events::put_identity(conn, &row.appid, Some(&root))?;
        links.insert(row.appid.clone(), root);
        added.push((row.appid.clone(), None, None));
    }
    Ok(added)
}

/// Adds the backup's ignored programs that this computer does not ignore yet. Returns the keys written.
pub(super) fn restore_ignored(conn: &Connection, doc: &BackupDoc) -> Result<Vec<String>> {
    let have: HashSet<String> = ignored_programs(conn)?.into_iter().collect();
    let mut added = vec![];
    for key in doc.ignored_processes.iter().filter(|k| !k.trim().is_empty() && !has_separator(k) && !moth_core::data_io::too_long(k, moth_core::data_io::MAX_APPID_CHARS)) {
        if have.contains(key) || added.contains(key) {
            continue;
        }
        crate::set_events::put(conn, "", "ignored_processes", &[key.as_str()], Some(serde_json::Value::from(1)))?;
        added.push(key.clone());
    }
    Ok(added)
}

/// Adds the backup's remembered choices this computer has no answer for yet; answers about another device are left out. Returns the (kind, scope) pairs written.
pub(super) fn restore_choices(conn: &Connection, doc: &BackupDoc) -> Result<Vec<(String, String)>> {
    let have: HashSet<(String, String)> = crate::choice::rules::list(conn)?.into_iter().map(|r| (r.kind.key().to_string(), r.scope)).collect();
    let mut added = vec![];
    for c in &doc.choice_rules {
        let Some(kind) = moth_core::choices::ChoiceKind::from_key(&c.kind) else { continue };
        let fits = !c.scope.is_empty() && !c.choice.is_empty() && !c.scope.starts_with("device:") && !has_separator(&c.scope) && !moth_core::data_io::too_long(&c.scope, moth_core::data_io::MAX_APPID_CHARS) && !moth_core::data_io::too_long(&c.choice, moth_core::data_io::MAX_APPID_CHARS);
        let pair = (c.kind.clone(), c.scope.clone());
        if !fits || kind.this_device_only() || have.contains(&pair) || added.contains(&pair) {
            continue;
        }
        crate::choice::rules::remember(conn, kind, &c.scope, &c.choice)?;
        added.push(pair);
    }
    Ok(added)
}

/// Adds the backup's dismissed "fill in hours" questions for games this computer has, and the kept long sessions whose start it has a session for. Returns what was written.
pub(super) fn restore_dismissals(conn: &Connection, uuid: &str, doc: &BackupDoc, known: &HashSet<String>) -> Result<(Vec<String>, Vec<String>)> {
    let have_fills: HashSet<String> = dismissed_fills(conn)?.into_iter().collect();
    let mut fills: Vec<String> = vec![];
    for appid in doc.dismissed_fills.iter().filter(|a| known.contains(*a) && !has_separator(a)) {
        if have_fills.contains(appid) || fills.contains(appid) {
            continue;
        }
        crate::set_events::put(conn, "", "fill_hours_dismissed", &[appid.as_str()], Some(serde_json::Value::from(1)))?;
        fills.push(appid.clone());
    }
    let have_checks: HashSet<String> = kept_sessions(conn, uuid)?.into_iter().collect();
    let starts: HashSet<String> = conn.prepare("SELECT start FROM sessions")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let (mut checks, mut done): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for start in doc.kept_sessions.iter().filter(|s| starts.contains(*s)) {
        if have_checks.contains(start) || done.contains(start) {
            continue;
        }
        let key = crate::session_events::event_id_of_start(conn, start)?.unwrap_or_else(|| start.clone());
        crate::set_events::put(conn, uuid, "session_checks", &[key.as_str()], Some(serde_json::Value::from("keep")))?;
        done.push(start.clone());
        checks.push(key);
    }
    Ok((fills, checks))
}

/// Undo for the dismissals a restore added.
pub fn remove_dismissals(conn: &Connection, uuid: &str, fills: &[String], checks: &[String]) -> Result<()> {
    crate::db::write(conn, |tx| {
        for appid in fills {
            crate::set_events::put(tx, "", "fill_hours_dismissed", &[appid.as_str()], None)?;
        }
        for start in checks {
            crate::set_events::put(tx, uuid, "session_checks", &[start.as_str()], None)?;
        }
        Ok(())
    })
}

/// Undo for the remembered choices a restore added.
pub fn remove_choices(conn: &Connection, pairs: &[(String, String)]) -> Result<()> {
    crate::db::write(conn, |tx| {
        for (kind, scope) in pairs {
            if let Some(kind) = moth_core::choices::ChoiceKind::from_key(kind) {
                crate::choice::rules::forget(tx, kind, scope)?;
            }
        }
        Ok(())
    })
}

/// Undo for the ignored programs a restore added.
pub fn remove_ignored(conn: &Connection, keys: &[String]) -> Result<()> {
    crate::db::write(conn, |tx| {
        for key in keys {
            crate::set_events::put(tx, "", "ignored_processes", &[key.as_str()], None)?;
        }
        Ok(())
    })
}

pub(super) fn accepted_setting(key: &str, value: &str) -> bool {
    repo::setting_value_allowed(key, value)
}

pub type ValueUndo = (String, Option<String>);

pub(super) fn restore_settings(conn: &Connection, uuid: &str, doc: &BackupDoc, conflicts: &mut Vec<String>) -> Result<(Vec<String>, Vec<ValueUndo>)> {
    let have = stored_settings(conn, uuid)?;
    let (mut toggles, mut values) = (vec![], vec![]);
    let lang = repo::language(conn);
    for (key, on) in doc.settings.toggles.iter().filter(|(k, _)| repo::is_settings_toggle(k) && !is_device_setting(k)) {
        match have.toggles.get(key) {
            None => {
                repo::set_settings_toggle(conn, uuid, key, *on)?;
                toggles.push(key.clone());
            }
            Some(h) if h != on => conflicts.push(tr_with(lang, "Setting {}: kept {}, the backup had {}.", &[key, &h.to_string(), &on.to_string()])),
            Some(_) => {}
        }
    }
    for (key, value) in doc.settings.values.iter().filter(|(k, _)| !is_device_setting(k)) {
        match have.values.get(key) {
            None if !accepted_setting(key, value) => conflicts.push(tr_with(lang, "Setting {} was not restored: this version does not accept it.", &[&key.chars().take(60).collect::<String>()])),
            None => {
                repo::set_settings_value(conn, uuid, key, value)?;
                values.push((key.clone(), None));
            }
            Some(h) if key == moth_core::star_nudge::STATE_KEY => {
                if !accepted_setting(key, value) {
                    conflicts.push(tr_with(lang, "Setting {} was not restored: this version does not accept it.", &[&key.chars().take(60).collect::<String>()]));
                } else if h != value && !moth_core::star_nudge::keeps_current(h, value) {
                    repo::set_settings_value(conn, uuid, key, value)?;
                    values.push((key.clone(), Some(h.clone())));
                }
            }
            Some(h) if h != value => conflicts.push(tr_with(lang, "Setting {}: kept {}, the backup had {}.", &[key, h, value])),
            _ => {}
        }
    }
    Ok((toggles, values))
}

/// Undo for the settings a restore filled in or merged forward.
pub fn remove_settings(conn: &Connection, uuid: &str, toggles: &[String], values: &[(String, Option<String>)]) -> Result<()> {
    let edits = toggles
        .iter()
        .map(|k| ("settings_toggles", vec![k.clone()], None))
        .chain(values.iter().map(|(k, prev)| ("settings_values", vec![k.clone()], prev.clone().map(serde_json::Value::String))))
        .collect();
    crate::set_events::put_many(conn, uuid, edits)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::test_support::*;
    use crate::backup::{restore, BackupIdentity, FORMAT};

    #[test]
    fn a_restored_link_never_closes_a_loop_or_overrides_an_existing_one() {
        let b = db();
        for id in ["local:a", "local:b", "local:c"] {
            repo::insert_local_game(&b, id, id).unwrap();
        }
        crate::set_events::put_identity(&b, "local:b", Some("local:a")).unwrap();
        let link = |appid: &str, canonical_id: &str| BackupIdentity { appid: appid.into(), canonical_id: canonical_id.into() };
        let doc = BackupDoc { format: FORMAT.into(), game_identity: vec![link("local:a", "local:b"), link("local:b", "local:c"), link("local:c", "local:zzz"), link("local:c", "local:a")], ..Default::default() };
        restore(&b, &doc, "now").unwrap();
        let got = repo::load_identities(&b).unwrap();
        assert_eq!((got.get("local:a"), got.get("local:b"), got.get("local:c")), (None, Some(&"local:a".to_string()), Some(&"local:a".to_string())));
    }

    #[test]
    fn a_restored_link_points_at_the_root_its_target_has_here() {
        let b = db();
        for id in ["local:a", "local:b", "local:c"] {
            repo::insert_local_game(&b, id, id).unwrap();
        }
        crate::set_events::put_identity(&b, "local:b", Some("local:a")).unwrap();
        let doc = BackupDoc { format: FORMAT.into(), game_identity: vec![BackupIdentity { appid: "local:c".into(), canonical_id: "local:b".into() }], ..Default::default() };
        restore(&b, &doc, "now").unwrap();
        assert_eq!(repo::load_identities(&b).unwrap().get("local:c").map(String::as_str), Some("local:a"));
    }

    #[test]
    fn star_nudge_snooze_restores_and_merges_without_conflict() {
        let b = db();
        let uuid = repo::current_user(&b).unwrap();
        let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
        doc.settings.values.insert(moth_core::star_nudge::STATE_KEY.into(), "snoozed:2026-06-15".into());
        let (first, _) = restore(&b, &doc, "now").unwrap();
        assert!(first.conflicts.is_empty(), "{:?}", first.conflicts);
        assert_eq!(repo::load_settings_values(&b, &uuid).unwrap()[moth_core::star_nudge::STATE_KEY], "snoozed:2026-06-15");

        let mut earlier = BackupDoc { format: FORMAT.into(), ..Default::default() };
        earlier.settings.values.insert(moth_core::star_nudge::STATE_KEY.into(), "snoozed:2026-06-01".into());
        let (second, _) = restore(&b, &earlier, "now").unwrap();
        assert!(second.conflicts.is_empty(), "{:?}", second.conflicts);
        assert_eq!(repo::load_settings_values(&b, &uuid).unwrap()[moth_core::star_nudge::STATE_KEY], "snoozed:2026-06-15");

        let mut starred = BackupDoc { format: FORMAT.into(), ..Default::default() };
        starred.settings.values.insert(moth_core::star_nudge::STATE_KEY.into(), moth_core::star_nudge::STARRED.into());
        let (third, _) = restore(&b, &starred, "now").unwrap();
        assert!(third.conflicts.is_empty(), "{:?}", third.conflicts);
        assert_eq!(repo::load_settings_values(&b, &uuid).unwrap()[moth_core::star_nudge::STATE_KEY], moth_core::star_nudge::STARRED);
    }
}
