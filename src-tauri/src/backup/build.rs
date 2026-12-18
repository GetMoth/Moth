use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Result};
use moth_core::data_io::BackupSession;
use rusqlite::Connection;

use super::{is_device_setting, BackupChoice, BackupDecision, BackupDoc, BackupGame, BackupIdentity, BackupProfile, BackupSavedRewind, BackupSettings, FORMAT, VERSION};
use crate::imported_hours;
use crate::repo::{self, SessionRow};

const NOTE: &str = "Moth full backup. Holds your play history, library choices, settings and shelves. It never holds store logins or the Steam Web API key.";

pub(crate) fn all_games(conn: &Connection) -> Result<Vec<BackupGame>> {
    let mut stmt = conn.prepare("SELECT appid, name FROM local_games UNION SELECT appid, name FROM owned_games UNION SELECT appid, name FROM shared_games ORDER BY appid")?;
    let games = stmt.query_map([], |r| Ok(BackupGame { appid: r.get(0)?, name: r.get(1)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    Ok(games.into_iter().filter(|g| seen.insert(g.appid.clone())).collect())
}

pub(super) fn stored_settings(conn: &Connection, uuid: &str) -> Result<BackupSettings> {
    let toggles: BTreeMap<String, bool> = repo::read_pairs(conn, "SELECT key, enabled FROM settings_toggles WHERE uuid = ?1", uuid, "settings_toggles")?.into_iter().filter(|(k, _)| !is_device_setting(k)).collect();
    let values: BTreeMap<String, String> = repo::read_pairs(conn, "SELECT key, value FROM settings_values WHERE uuid = ?1", uuid, "settings_values")?.into_iter().filter(|(k, _)| !is_device_setting(k)).collect();
    Ok(BackupSettings { toggles, values })
}

fn decisions(conn: &Connection) -> Result<Vec<BackupDecision>> {
    let mut stmt = conn.prepare("SELECT store_account, appid, from_at, to_at, store, minutes, status, placement, decided_at FROM store_deltas ORDER BY decided_at")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(BackupDecision { store_account: r.get(0)?, appid: r.get(1)?, from_at: r.get(2)?, to_at: r.get(3)?, store: r.get(4)?, minutes: r.get(5)?, status: r.get(6)?, placement: r.get(7)?, decided_at: r.get(8)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn identities(conn: &Connection) -> Result<Vec<BackupIdentity>> {
    let mut rows: Vec<BackupIdentity> = repo::load_identities(conn)?.into_iter().map(|(appid, canonical_id)| BackupIdentity { appid, canonical_id }).collect();
    rows.sort_by(|a, b| a.appid.cmp(&b.appid));
    Ok(rows)
}

pub(super) fn dismissed_fills(conn: &Connection) -> Result<Vec<String>> {
    Ok(conn.prepare("SELECT appid FROM fill_hours_dismissed ORDER BY appid")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The start of every session the person chose to keep when Moth asked about its length.
pub(super) fn kept_sessions(conn: &Connection, uuid: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT coalesce(s.start, t.start) FROM session_checks t LEFT JOIN sessions s ON s.event_id = t.event_id WHERE t.uuid = ?1 AND t.answer = 'keep' ORDER BY 1")?;
    let rows = stmt.query_map([uuid], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(super) fn ignored_programs(conn: &Connection) -> Result<Vec<String>> {
    Ok(conn.prepare("SELECT key FROM ignored_processes ORDER BY key")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn saved_rewinds(conn: &Connection, uuid: &str) -> Result<Vec<BackupSavedRewind>> {
    crate::rewind_saved::all_json(conn, uuid)?
        .into_iter()
        .map(|(scope_key, saved_at, json)| Ok(BackupSavedRewind { scope_key, saved_at, view: serde_json::from_str(&json)? }))
        .collect()
}

fn backup_session(s: SessionRow) -> BackupSession {
    BackupSession { id: s.id, appid: s.appid, start: s.start, end: s.end, minutes: s.minutes, source: s.source, flagged: s.flagged, note: s.note, edited: s.edited, kind: s.kind, device: s.device, recovered: s.recovered }
}

pub fn build(conn: &Connection, exported_at: &str) -> Result<BackupDoc> {
    let profile = repo::load_profile(conn)?;
    let uuid = profile.uuid.clone();
    Ok(BackupDoc {
        format: FORMAT.to_string(),
        version: VERSION,
        exported_at: exported_at.to_string(),
        note: NOTE.to_string(),
        profile: BackupProfile { display_name: profile.display_name, tracking_since: Some(profile.tracking_since), steam_id: repo::linked_steam_id(conn)? },
        games: all_games(conn)?,
        sessions: repo::load_sessions(conn)?.into_iter().map(backup_session).collect(),
        imported_hours: imported_hours::load_all(conn, &uuid)?,
        prefs: repo::load_prefs(conn, &uuid)?,
        settings: stored_settings(conn, &uuid)?,
        decisions: decisions(conn)?,
        saved_rewinds: saved_rewinds(conn, &uuid)?,
        game_identity: identities(conn)?,
        ignored_processes: ignored_programs(conn)?,
        choice_rules: crate::choice::rules::list(conn)?.into_iter().map(|r| BackupChoice { kind: r.kind.key().to_string(), scope: r.scope, choice: r.choice }).collect(),
        dismissed_fills: dismissed_fills(conn)?,
        kept_sessions: kept_sessions(conn, &uuid)?,
    })
}

/// Compact JSON with object keys in a stable order.
pub fn to_json(doc: &BackupDoc) -> Result<String> {
    Ok(serde_json::to_string(&serde_json::to_value(doc)?)?)
}

pub fn parse(text: &str) -> Result<BackupDoc> {
    let doc: BackupDoc = serde_json::from_str(text).map_err(|e| anyhow::anyhow!("This is not a Moth backup ({e})."))?;
    if doc.format != FORMAT {
        bail!("This JSON file is not a Moth backup.");
    }
    if doc.version > VERSION {
        bail!("This backup was made by a newer Moth (format {}). Update Moth to restore it.", doc.version);
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::restore;
    use crate::backup::test_support::*;
    use moth_core::prefs::Prefs;

    #[test]
    fn a_backup_from_before_the_flag_still_reads_and_one_with_it_round_trips() {
        let old: Prefs = serde_json::from_str(r#"{"completed":{"local:x":"2026-01-01"}}"#).unwrap();
        assert!(old.finished_before_moth.is_empty());
        let a = db();
        repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
        let uuid = repo::current_user(&a).unwrap();
        let mut prefs = repo::load_prefs(&a, &uuid).unwrap();
        prefs.completed.insert("local:celeste".into(), "2019-08-03".into());
        prefs.finished_before_moth.push("local:celeste".into());
        repo::save_prefs(&a, &uuid, &prefs).unwrap();
        let text = to_json(&build(&a, "2026-10-14T10:00:00+02:00").unwrap()).unwrap();
        let b = db();
        restore(&b, &parse(&text).unwrap(), "2026-10-14").unwrap();
        let ub = repo::current_user(&b).unwrap();
        assert_eq!(repo::load_prefs(&b, &ub).unwrap().finished_before_moth, ["local:celeste"]);
    }

    #[test]
    fn wishlist_sources_round_trip_and_an_old_backup_without_them_reads() {
        let old: Prefs = serde_json::from_str(r#"{"wishlist":["gog:5"]}"#).unwrap();
        assert!(old.wishlist_origin.is_empty() && old.dismissed_wishlist_import.is_empty());
        let a = db();
        let ua = repo::current_user(&a).unwrap();
        let mut prefs = repo::load_prefs(&a, &ua).unwrap();
        prefs.wishlist = vec!["gog:5".into(), "30".into()];
        prefs.wishlist_origin.insert("gog:5".into(), "gog".into());
        prefs.dismissed_wishlist_import = vec!["20".into()];
        repo::save_prefs(&a, &ua, &prefs).unwrap();
        let text = to_json(&build(&a, "2026-10-15T10:00:00+02:00").unwrap()).unwrap();
        let b = db();
        restore(&b, &parse(&text).unwrap(), "2026-10-15").unwrap();
        let ub = repo::current_user(&b).unwrap();
        let got = repo::load_prefs(&b, &ub).unwrap();
        assert_eq!((got.wishlist_origin.get("gog:5").map(String::as_str), got.dismissed_wishlist_import), (Some("gog"), vec!["20".to_string()]));
        assert!(!got.wishlist_origin.contains_key("30"));
    }

    #[test]
    fn non_backups_and_newer_backups_are_refused_in_plain_words() {
        assert!(parse("{\"hello\":1}").unwrap_err().to_string().contains("not a Moth backup"));
        assert!(parse("nope").unwrap_err().to_string().contains("not a Moth backup"));
        assert!(parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":99}}")).unwrap_err().to_string().contains("newer Moth"));
    }

    #[test]
    fn the_backup_names_no_secret_fields() {
        let text = to_json(&build(&db(), "t").unwrap()).unwrap();
        for word in ["api_key", "refresh_token", "access_token", "steam_api_key"] {
            assert!(!text.contains(word), "{word}");
        }
    }
}
