//! The Full backup: building it from the database and merging one back in.
//! Never reads `config.json` or the store login files, so no key or token can reach a backup.
//! See src-tauri/README.md "Import, export and delete".

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{bail, Result};
use moth_core::stores::Store;
use moth_core::data_io::{plan_sessions, BackupSession, ImportSummary, SkippedRow};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::imported_hours::{self, ImportedRow};
use moth_core::prefs::Prefs;
pub use moth_core::prefs_merge::{merge_prefs, sanitise_prefs, PrefsMerge};
use crate::repo::{self, SessionRow};
use crate::undo::UndoEntry;

pub const FORMAT: &str = "moth-backup";
pub const VERSION: u32 = 1;
/// Settings that describe this device (`moth_core::device_settings`: 25 switches and 6 multi-choice values) belong to the
/// device, not the person: never exported, never restored. An old backup that still holds them restores without them.
fn is_device_setting(key: &str) -> bool {
    moth_core::device_settings::DEVICE_TOGGLES.contains(&key) || moth_core::device_settings::DEVICE_VALUES.contains(&key)
}
const MAX_CONFLICTS_SHOWN: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupProfile {
    pub display_name: Option<String>,
    pub tracking_since: Option<String>,
    /// A SteamID64 is public, so it is kept; the Web API key is not, and never is.
    pub steam_id: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupGame {
    pub appid: String,
    pub name: String,
}

/// One "Same game as" link: `appid` counts as the game `canonical_id` (itself, after "Not the same game").
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupIdentity {
    pub appid: String,
    pub canonical_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
    pub toggles: BTreeMap<String, bool>,
    pub values: BTreeMap<String, String>,
}

/// A store-hours answer, kept for the record; a restore does not replay them.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupDecision {
    pub store_account: String,
    pub appid: String,
    pub from_at: String,
    pub to_at: String,
    pub store: String,
    pub minutes: f64,
    pub status: String,
    pub placement: Option<String>,
    pub decided_at: String,
}

/// A finished Rewind kept on this computer, for the record; a restore does not replay them (they rebuild from the sessions).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSavedRewind {
    /// `month:2026-09` or `year:2026`
    pub scope_key: String,
    pub saved_at: String,
    pub view: serde_json::Value,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupDoc {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub note: String,
    pub profile: BackupProfile,
    pub games: Vec<BackupGame>,
    pub sessions: Vec<BackupSession>,
    pub imported_hours: Vec<ImportedRow>,
    pub prefs: Prefs,
    pub settings: BackupSettings,
    pub decisions: Vec<BackupDecision>,
    pub saved_rewinds: Vec<BackupSavedRewind>,
    pub game_identity: Vec<BackupIdentity>,
    pub ignored_processes: Vec<String>,
    pub choice_rules: Vec<BackupChoice>,
    pub dismissed_fills: Vec<String>,
    pub kept_sessions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupChoice {
    pub kind: String,
    pub scope: String,
    pub choice: String,
}

const NOTE: &str = "Moth full backup. Holds your play history, library choices, settings and shelves. It never holds store logins or the Steam Web API key.";

pub(crate) fn all_games(conn: &Connection) -> Result<Vec<BackupGame>> {
    let mut stmt = conn.prepare("SELECT appid, name FROM local_games UNION SELECT appid, name FROM owned_games UNION SELECT appid, name FROM shared_games ORDER BY appid")?;
    let games = stmt.query_map([], |r| Ok(BackupGame { appid: r.get(0)?, name: r.get(1)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    Ok(games.into_iter().filter(|g| seen.insert(g.appid.clone())).collect())
}

fn stored_settings(conn: &Connection, uuid: &str) -> Result<BackupSettings> {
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

fn dismissed_fills(conn: &Connection) -> Result<Vec<String>> {
    Ok(conn.prepare("SELECT appid FROM fill_hours_dismissed ORDER BY appid")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The start of every session the person chose to keep when Moth asked about its length.
fn kept_sessions(conn: &Connection, uuid: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT coalesce(s.start, t.start) FROM session_checks t LEFT JOIN sessions s ON s.event_id = t.event_id WHERE t.uuid = ?1 AND t.answer = 'keep' ORDER BY 1")?;
    let rows = stmt.query_map([uuid], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn ignored_programs(conn: &Connection) -> Result<Vec<String>> {
    Ok(conn.prepare("SELECT key FROM ignored_processes ORDER BY key")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn saved_rewinds(conn: &Connection, uuid: &str) -> Result<Vec<BackupSavedRewind>> {
    crate::rewind_saved::all_json(conn, uuid)?
        .into_iter()
        .map(|(scope_key, saved_at, json)| Ok(BackupSavedRewind { scope_key, saved_at, view: serde_json::from_str(&json)? }))
        .collect()
}

fn backup_session(s: SessionRow) -> BackupSession {
    BackupSession { id: s.id, appid: s.appid, start: s.start, end: s.end, minutes: s.minutes, source: s.source, flagged: s.flagged, note: s.note, edited: s.edited, kind: s.kind, device: s.device }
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
        choice_rules: crate::choice_rules::list(conn)?.into_iter().map(|r| BackupChoice { kind: r.kind.key().to_string(), scope: r.scope, choice: r.choice }).collect(),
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

fn known_appids(conn: &Connection) -> Result<HashSet<String>> {
    Ok(all_games(conn)?.into_iter().map(|g| g.appid).collect())
}

fn has_separator(appid: &str) -> bool {
    appid.contains(moth_core::events::sets::KEY_SEPARATOR)
}

/// Games a restore creates: only hand-added (`local:`) ones. A store's game is never made up from
/// a backup; it comes from that store's own sync.
fn games_to_create(doc: &BackupDoc, known: &HashSet<String>) -> Vec<BackupGame> {
    doc.games
        .iter()
        .filter(|g| !known.contains(&g.appid) && !g.name.trim().is_empty() && Store::of(&g.appid) == Store::Local && !has_separator(&g.appid) && !moth_core::data_io::too_long(&g.appid, moth_core::data_io::MAX_APPID_CHARS))
        .map(|g| BackupGame { appid: g.appid.clone(), name: g.name.clone() })
        .collect()
}

/// One line per store whose games the backup played but this library does not have yet.
fn waiting_for_store(sessions: &[&BackupSession]) -> Vec<String> {
    let mut by_store: std::collections::BTreeMap<&'static str, (usize, HashSet<&str>)> = Default::default();
    for s in sessions.iter().filter(|s| Store::of(&s.appid) != Store::Local) {
        let entry = by_store.entry(Store::of(&s.appid).name()).or_default();
        entry.0 += 1;
        entry.1.insert(s.appid.as_str());
    }
    by_store.into_iter().map(|(store, (n, games))| format!("{n} session{} for {} game{} are waiting for {store}: they show once {store} has synced those games.", if n == 1 { "" } else { "s" }, games.len(), if games.len() == 1 { "" } else { "s" })).collect()
}

fn session_row(s: &BackupSession) -> SessionRow {
    SessionRow { id: 0, appid: s.appid.clone(), start: s.start.clone(), end: s.end.clone(), minutes: s.minutes, source: s.source.clone(), flagged: s.flagged, note: s.note.clone(), edited: s.edited, kind: s.kind.clone(), device: s.device.clone() }
}

/// Adds the backup's pre-Moth hours for games Moth has and no hours yet. Returns the appids written and the conflicts.
fn restore_hours(conn: &Connection, uuid: &str, doc: &BackupDoc, known: &HashSet<String>, now: &str) -> Result<(Vec<String>, Vec<String>)> {
    let (mut out, mut conflicts, mut waiting) = (vec![], vec![], 0);
    let have = imported_hours::load_by_appid(conn, uuid)?;
    for row in &doc.imported_hours {
        if !known.contains(&row.appid) {
            waiting += 1;
            continue;
        }
        if !moth_core::data_io::hours_ok(row.hours) {
            conflicts.push(format!("Imported hours for {} were out of range and skipped.", row.appid));
            continue;
        }
        match have.get(&row.appid) {
            None => {
                imported_hours::upsert(conn, uuid, &ImportedRow { source: "backup".into(), imported_at: now.to_string(), ..row.clone() })?;
                out.push(row.appid.clone());
            }
            Some(h) if (h - row.hours).abs() > 0.005 => conflicts.push(format!("Imported hours for {}: kept {h}, the backup had {}.", row.appid, row.hours)),
            Some(_) => {}
        }
    }
    if waiting > 0 {
        let noun = if waiting == 1 { "game" } else { "games" };
        conflicts.push(format!("Hours from before Moth for {waiting} {noun} were not restored because those games are not in your library yet. Restore the same file again after the store has synced."));
    }
    Ok((out, conflicts))
}

fn leads_back_to(links: &HashMap<String, String>, from: &str, target: &str) -> bool {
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

fn identity_root(links: &HashMap<String, String>, from: &str) -> String {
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
fn restore_identities(conn: &Connection, doc: &BackupDoc, known: &HashSet<String>) -> Result<crate::library_identity::IdentityBefore> {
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
fn restore_ignored(conn: &Connection, doc: &BackupDoc) -> Result<Vec<String>> {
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
fn restore_choices(conn: &Connection, doc: &BackupDoc) -> Result<Vec<(String, String)>> {
    let have: HashSet<(String, String)> = crate::choice_rules::list(conn)?.into_iter().map(|r| (r.kind.key().to_string(), r.scope)).collect();
    let mut added = vec![];
    for c in &doc.choice_rules {
        let Some(kind) = moth_core::choices::ChoiceKind::from_key(&c.kind) else { continue };
        let fits = !c.scope.is_empty() && !c.choice.is_empty() && !c.scope.starts_with("device:") && !has_separator(&c.scope) && !moth_core::data_io::too_long(&c.scope, moth_core::data_io::MAX_APPID_CHARS) && !moth_core::data_io::too_long(&c.choice, moth_core::data_io::MAX_APPID_CHARS);
        let pair = (c.kind.clone(), c.scope.clone());
        if !fits || kind.this_device_only() || have.contains(&pair) || added.contains(&pair) {
            continue;
        }
        crate::choice_rules::remember(conn, kind, &c.scope, &c.choice)?;
        added.push(pair);
    }
    Ok(added)
}

/// Adds the backup's dismissed "fill in hours" questions for games this computer has, and the kept long sessions whose start it has a session for. Returns what was written.
fn restore_dismissals(conn: &Connection, uuid: &str, doc: &BackupDoc, known: &HashSet<String>) -> Result<(Vec<String>, Vec<String>)> {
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
                crate::choice_rules::forget(tx, kind, scope)?;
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

fn accepted_setting(key: &str, value: &str) -> bool {
    repo::SETTINGS_VALUES.iter().any(|(k, allowed, _)| *k == key && allowed.contains(&value))
}

fn restore_settings(conn: &Connection, uuid: &str, doc: &BackupDoc, conflicts: &mut Vec<String>) -> Result<(Vec<String>, Vec<String>)> {
    let have = stored_settings(conn, uuid)?;
    let (mut toggles, mut values) = (vec![], vec![]);
    for (key, on) in doc.settings.toggles.iter().filter(|(k, _)| repo::is_settings_toggle(k) && !is_device_setting(k)) {
        match have.toggles.get(key) {
            None => {
                repo::set_settings_toggle(conn, uuid, key, *on)?;
                toggles.push(key.clone());
            }
            Some(h) if h != on => conflicts.push(format!("Setting {key}: kept {h}, the backup had {on}.")),
            Some(_) => {}
        }
    }
    for (key, value) in doc.settings.values.iter().filter(|(k, _)| !is_device_setting(k)) {
        match have.values.get(key) {
            None if !accepted_setting(key, value) => conflicts.push(format!("Setting {} was not restored: this version does not accept it.", key.chars().take(60).collect::<String>())),
            None => {
                repo::set_settings_value(conn, uuid, key, value)?;
                values.push(key.clone());
            }
            Some(h) if h != value => conflicts.push(format!("Setting {key}: kept {h}, the backup had {value}.")),
            _ => {}
        }
    }
    Ok((toggles, values))
}

/// Undo for the settings a restore filled in.
pub fn remove_settings(conn: &Connection, uuid: &str, toggles: &[String], values: &[String]) -> Result<()> {
    let edits = toggles.iter().map(|k| ("settings_toggles", vec![k.clone()], None)).chain(values.iter().map(|k| ("settings_values", vec![k.clone()], None))).collect();
    crate::set_events::put_many(conn, uuid, edits)?;
    Ok(())
}

pub(crate) fn cap_skipped(mut skipped: Vec<SkippedRow>) -> Vec<SkippedRow> {
    skipped.truncate(MAX_CONFLICTS_SHOWN);
    skipped
}

fn cap(mut conflicts: Vec<String>) -> Vec<String> {
    if conflicts.len() > MAX_CONFLICTS_SHOWN {
        let more = conflicts.len() - MAX_CONFLICTS_SHOWN;
        conflicts.truncate(MAX_CONFLICTS_SHOWN);
        conflicts.push(format!("...and {more} more."));
    }
    conflicts
}

/// Merges a backup into the database: adds what is missing, never duplicates a session of the same
/// game and start, keeps what you already have where the two differ and says so.
pub fn restore(conn: &Connection, doc: &BackupDoc, now: &str) -> Result<(ImportSummary, UndoEntry)> {
    let uuid = repo::current_user(conn)?;
    let here = repo::load_sessions(conn)?;
    let existing: Vec<(String, String)> = here.iter().map(|s| (s.start.clone(), s.appid.clone())).collect();
    let mut plan = plan_sessions(&existing, &doc.sessions);
    let before = plan.add.len();
    plan.add.retain(|&i| !has_separator(&doc.sessions[i].appid));
    let skipped_ids = before - plan.add.len() + doc.games.iter().filter(|g| has_separator(&g.appid)).count();
    let known = known_appids(conn)?;
    let created = games_to_create(doc, &known);
    let (incoming_prefs, bad_prefs) = sanitise_prefs(&doc.prefs);
    let mut conflicts: Vec<String> = Vec::new();
    conflicts.extend(crate::choice_restore::settle(conn, &here, &doc.sessions, chrono::Utc::now())?);
    let played: HashSet<&str> = plan.add.iter().map(|&i| doc.sessions[i].appid.as_str()).collect();
    let (with_sessions, without): (Vec<_>, Vec<_>) = created.iter().map(|g| (g.appid.clone(), g.name.clone())).partition(|(appid, _)| played.contains(appid.as_str()));
    repo::insert_guessed_local_games(conn, &without)?;
    repo::insert_guessed_local_games_with_sessions(conn, &with_sessions)?;
    let names: HashSet<String> = created.iter().map(|g| g.appid.clone()).collect();
    let unknown: Vec<&BackupSession> = plan.add.iter().map(|&i| &doc.sessions[i]).filter(|s| !known.contains(&s.appid) && !names.contains(&s.appid)).collect();
    let fallback: Vec<&BackupSession> = unknown.iter().copied().filter(|s| Store::of(&s.appid) == Store::Local).collect();
    repo::insert_guessed_local_games_with_sessions(conn, &fallback.iter().map(|s| (s.appid.clone(), s.appid.strip_prefix("local:").unwrap_or(&s.appid).to_string())).collect::<Vec<_>>())?;
    conflicts.extend(waiting_for_store(&unknown));
    let named_now = known_appids(conn)?;
    let mut local_games: Vec<String> = names.into_iter().chain(fallback.iter().map(|s| s.appid.clone())).filter(|id| named_now.contains(id)).collect();
    local_games.sort();
    local_games.dedup();

    let rows: Vec<SessionRow> = plan.add.iter().map(|&i| session_row(&doc.sessions[i])).collect();
    let session_ids = repo::insert_sessions(conn, &rows)?;

    let known_now = known_appids(conn)?;
    let (hours_written, hours_conflicts) = restore_hours(conn, &uuid, doc, &known_now, now)?;
    conflicts.extend(hours_conflicts);

    let before = repo::load_prefs(conn, &uuid)?;
    let merged = merge_prefs(&before, &incoming_prefs);
    conflicts.extend(merged.conflicts);
    if merged.added > 0 {
        repo::save_prefs(conn, &uuid, &merged.prefs)?;
    }
    let (toggles, values) = restore_settings(conn, &uuid, doc, &mut conflicts)?;
    let identity_before = restore_identities(conn, doc, &known_now)?;
    let identity_after = crate::library_identity::snapshot(conn, identity_before.iter().map(|(appid, ..)| appid))?;
    let ignored = restore_ignored(conn, doc)?;
    let choices = restore_choices(conn, doc)?;
    let (fills, checks) = restore_dismissals(conn, &uuid, doc, &known_now)?;
    repo::adopt_backup_profile(conn, &uuid, doc.profile.tracking_since.as_deref(), doc.profile.display_name.as_deref())?;

    let hours_by_game: HashMap<&str, f64> = doc.imported_hours.iter().map(|r| (r.appid.as_str(), r.hours)).collect();
    let separator_skips = (skipped_ids > 0).then(|| format!("{skipped_ids} game or session row(s) with a game id holding a control character were skipped."));
    let skipped: Vec<SkippedRow> = plan.invalid.iter().chain(&bad_prefs).chain(separator_skips.iter()).enumerate().map(|(i, reason)| SkippedRow { line: i as u32 + 1, name: String::new(), reason: reason.clone() }).collect();
    let summary = ImportSummary {
        kind: Some(moth_core::data_io::ImportKind::MothJson),
        rows_read: doc.sessions.len() as u32,
        added_games: local_games.len() as u32,
        sessions_added: rows.len() as u32,
        sessions_duplicate: plan.duplicates,
        settings_restored: (toggles.len() + values.len()) as u32,
        library_items_restored: (merged.added + hours_written.len() + identity_before.len() + ignored.len() + choices.len() + fills.len() + checks.len()) as u32,
        hours_imported: hours_written.iter().filter_map(|a| hours_by_game.get(a.as_str())).sum(),
        conflicts: cap(conflicts),
        skipped: cap_skipped(skipped),
        ..Default::default()
    };
    let undo = UndoEntry::Many(vec![
        UndoEntry::Import { session_ids, local_games },
        UndoEntry::ImportedHours { uuid: uuid.clone(), written: hours_written, before: vec![] },
        UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(merged.prefs) },
        UndoEntry::Dismissals { uuid: uuid.clone(), fills, checks },
        UndoEntry::SettingsAdded { uuid, toggles, values },
        UndoEntry::GameIdentity { before: identity_before, after: identity_after },
        UndoEntry::IgnoredProcesses { keys: ignored },
        UndoEntry::ChoiceRules { added: choices },
    ]);
    Ok((summary, undo))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn db() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn add_session(conn: &Connection, appid: &str, start: &str) {
        repo::append_session(conn, &repo::NewSession { appid, start, end: start, minutes: 60.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
    }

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
    fn a_backup_round_trips_and_a_second_restore_adds_nothing() {
        let a = db();
        repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
        add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
        add_session(&a, "local:celeste", "2026-08-02T20:00:00+02:00");
        let uuid = repo::current_user(&a).unwrap();
        imported_hours::upsert(&a, &uuid, &ImportedRow { appid: "local:celeste".into(), hours: 7.5, source: "csv".into(), imported_at: "2026-10-01".into() }).unwrap();
        let mut prefs = repo::load_prefs(&a, &uuid).unwrap();
        prefs.completed.insert("local:celeste".into(), "2026-08-03".into());
        repo::save_prefs(&a, &uuid, &prefs).unwrap();
        repo::set_settings_toggle(&a, &uuid, "share_hours", true).unwrap();
        let text = to_json(&build(&a, "2026-10-14T10:00:00+02:00").unwrap()).unwrap();

        let b = db();
        let doc = parse(&text).unwrap();
        let (summary, _) = restore(&b, &doc, "2026-10-14").unwrap();
        assert_eq!((summary.sessions_added, summary.added_games, summary.settings_restored, summary.hours_imported), (2, 1, 1, 7.5));
        assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
        let ub = repo::current_user(&b).unwrap();
        assert_eq!(repo::load_prefs(&b, &ub).unwrap().completed["local:celeste"], "2026-08-03");
        assert_eq!(imported_hours::load_by_appid(&b, &ub).unwrap()["local:celeste"], 7.5);

        let (again, _) = restore(&b, &doc, "2026-10-14").unwrap();
        assert_eq!((again.sessions_added, again.sessions_duplicate, again.added_games, again.settings_restored), (0, 2, 0, 0));
        assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
    }

    #[test]
    fn undo_removes_exactly_what_the_restore_added() {
        let a = db();
        repo::insert_local_game(&a, "local:x", "X").unwrap();
        add_session(&a, "local:x", "2026-08-01T20:00:00+02:00");
        let ua = repo::current_user(&a).unwrap();
        repo::set_settings_toggle(&a, &ua, "share_dropped", true).unwrap();
        let mut p = repo::load_prefs(&a, &ua).unwrap();
        p.hidden.push("local:x".into());
        repo::save_prefs(&a, &ua, &p).unwrap();
        let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();

        let mut b = db();
        add_session(&b, "local:keep", "2026-07-01T20:00:00+02:00");
        let (_, undo) = restore(&b, &doc, "now").unwrap();
        assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
        crate::undo::apply(&mut b, undo).unwrap();
        let left = repo::load_sessions(&b).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].appid, "local:keep");
        let ub = repo::current_user(&b).unwrap();
        assert!(repo::load_prefs(&b, &ub).unwrap().hidden.is_empty());
        let held: i64 = b.query_row("SELECT count(*) FROM settings_toggles WHERE uuid = ?1 AND key = 'share_dropped'", [&ub], |r| r.get(0)).unwrap();
        assert_eq!(held, 0);
        assert!(crate::set_events::recorded_matches_lists(&b).unwrap());
        assert!(!known_appids(&b).unwrap().contains("local:x"));
    }

    #[test]
    fn a_name_guessed_from_the_id_on_restore_is_only_a_seed_so_a_real_name_from_another_device_wins() {
        let a = db();
        add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
        let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
        let b = db();
        restore(&b, &doc, "2026-10-14").unwrap();
        let name = |c: &Connection| c.query_row("SELECT name FROM local_games WHERE appid = 'local:celeste'", [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(name(&b), "celeste");
        crate::set_events::sync_lists(&b).unwrap();
        assert!(!crate::set_events::chosen_value_holds(&b, "pref:local_games:local:celeste").unwrap());
    }

    #[test]
    fn restoring_again_after_the_name_was_removed_brings_the_game_back() {
        let a = db();
        add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
        let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
        let b = db();
        restore(&b, &doc, "2026-10-14").unwrap();
        let ub = repo::current_user(&b).unwrap();
        crate::set_events::put(&b, &ub, "local_games", &["local:celeste"], None).unwrap();
        b.execute("DELETE FROM sessions", []).unwrap();
        assert!(!known_appids(&b).unwrap().contains("local:celeste"));
        restore(&b, &doc, "2026-10-15").unwrap();
        assert!(known_appids(&b).unwrap().contains("local:celeste"));
        crate::set_events::sync_lists(&b).unwrap();
        assert!(crate::set_events::recorded_matches_lists(&b).unwrap());
    }

    #[test]
    fn restoring_again_after_undo_brings_back_a_game_the_backup_names() {
        let a = db();
        repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
        add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
        let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
        let b = db();
        restore(&b, &doc, "2026-10-14").unwrap();
        let ub = repo::current_user(&b).unwrap();
        crate::set_events::put(&b, &ub, "local_games", &["local:celeste"], None).unwrap();
        b.execute("DELETE FROM sessions", []).unwrap();
        restore(&b, &doc, "2026-10-15").unwrap();
        assert!(known_appids(&b).unwrap().contains("local:celeste"));
    }

    #[test]
    fn a_named_game_whose_name_was_removed_and_has_no_sessions_is_not_counted_as_added() {
        let a = db();
        repo::insert_local_game(&a, "local:hades", "Hades").unwrap();
        let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
        let b = db();
        restore(&b, &doc, "2026-10-14").unwrap();
        crate::set_events::put(&b, &repo::current_user(&b).unwrap(), "local_games", &["local:hades"], None).unwrap();
        let (summary, _) = restore(&b, &doc, "2026-10-15").unwrap();
        assert_eq!(summary.added_games, 0);
        assert!(!known_appids(&b).unwrap().contains("local:hades"));
    }

    #[test]
    fn a_game_id_holding_the_key_separator_is_skipped_with_a_line() {
        let a = db();
        add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
        let mut doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
        doc.games.push(BackupGame { appid: "local:bad\u{1f}id".into(), name: "Bad".into() });
        let mut s = doc.sessions[0].clone();
        s.appid = "local:worse\u{1f}id".into();
        doc.sessions.push(s);
        let b = db();
        let (summary, _) = restore(&b, &doc, "2026-10-14").unwrap();
        assert_eq!(summary.sessions_added, 1);
        assert!(known_appids(&b).unwrap().iter().all(|id| !id.contains('\u{1f}')));
        assert!(summary.skipped.iter().any(|r| r.reason.contains("control character")), "{:?}", summary.skipped);
    }

    #[test]
    fn remembered_choices_travel_in_a_backup_except_those_about_another_computer_and_undo_removes_them() {
        use moth_core::choices::{game_scope, ChoiceKind};
        let a = db();
        crate::choice_rules::remember(&a, ChoiceKind::PsnAccount, &game_scope("7"), "keep_both").unwrap();
        crate::choice_rules::remember(&a, ChoiceKind::SeveralRunning, &game_scope("7"), "this").unwrap();
        let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
        assert_eq!(doc.choice_rules.len(), 2);
        let b = db();
        let (_, undo) = restore(&b, &doc, "now").unwrap();
        let held = crate::choice_rules::list(&b).unwrap();
        assert_eq!((held.len(), held[0].kind, held[0].choice.as_str()), (1, ChoiceKind::PsnAccount, "keep_both"));
        let UndoEntry::Many(entries) = undo else { panic!("a restore undoes as one group") };
        let added = entries.iter().find_map(|e| if let UndoEntry::ChoiceRules { added } = e { Some(added.clone()) } else { None }).unwrap();
        remove_choices(&b, &added).unwrap();
        assert!(crate::choice_rules::list(&b).unwrap().is_empty());
        assert!(crate::set_events::drift(&b).unwrap().iter().all(|(_, keys)| keys.is_empty()));
    }

    #[test]
    fn undoing_a_restores_settings_removes_them_through_the_log() {
        let a = db();
        let ua = repo::current_user(&a).unwrap();
        repo::set_settings_toggle(&a, &ua, "share_dropped", true).unwrap();
        let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();

        let b = db();
        let ub = repo::current_user(&b).unwrap();
        let (_, undo) = restore(&b, &doc, "now").unwrap();
        let key = moth_core::events::sets::pref_key("settings_toggles", &["share_dropped".to_string()]);
        let logged = |b: &Connection| crate::session_events::present_prefix(b, &key, |s| s.to_string()).unwrap().contains_key(&key);
        assert!(logged(&b));
        let UndoEntry::Many(entries) = undo else { panic!("a restore undoes as one group") };
        let (toggles, values) = entries.iter().find_map(|e| if let UndoEntry::SettingsAdded { toggles, values, .. } = e { Some((toggles.clone(), values.clone())) } else { None }).unwrap();
        remove_settings(&b, &ub, &toggles, &values).unwrap();
        let held: i64 = b.query_row("SELECT count(*) FROM settings_toggles WHERE uuid = ?1 AND key = 'share_dropped'", [&ub], |r| r.get(0)).unwrap();
        assert_eq!(held, 0);
        assert!(!logged(&b));
        assert!(crate::set_events::drift(&b).unwrap().iter().all(|(_, keys)| keys.is_empty()));
    }

    #[test]
    fn same_game_links_and_ignored_programs_round_trip_and_undo_and_old_files_lack_them() {
        let a = db();
        repo::insert_local_game(&a, "local:a", "A").unwrap();
        repo::insert_local_game(&a, "local:b", "B").unwrap();
        crate::set_events::put_identity(&a, "local:a", Some("local:b")).unwrap();
        crate::set_events::put(&a, "", "ignored_processes", &["launcher.exe"], Some(serde_json::Value::from(1))).unwrap();
        let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
        assert_eq!((doc.game_identity.len(), doc.ignored_processes.clone()), (1, vec!["launcher.exe".to_string()]));

        let b = db();
        repo::insert_local_game(&b, "local:a", "A").unwrap();
        repo::insert_local_game(&b, "local:b", "B").unwrap();
        let (summary, undo) = restore(&b, &doc, "now").unwrap();
        assert_eq!(summary.library_items_restored, 2);
        assert_eq!(repo::load_identities(&b).unwrap().get("local:a").map(String::as_str), Some("local:b"));
        assert_eq!(ignored_programs(&b).unwrap(), ["launcher.exe"]);
        let (again, _) = restore(&b, &doc, "now").unwrap();
        assert_eq!(again.library_items_restored, 0);

        let mut conn = b;
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(repo::load_identities(&conn).unwrap().is_empty() && ignored_programs(&conn).unwrap().is_empty());

        let old = parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":1}}")).unwrap();
        assert!(old.game_identity.is_empty() && old.ignored_processes.is_empty());
    }

    #[test]
    fn dismissed_fill_questions_and_kept_long_sessions_round_trip_and_undo() {
        let a = db();
        repo::insert_local_game(&a, "local:a", "A").unwrap();
        add_session(&a, "local:a", "2026-10-01T20:00:00+02:00");
        let ua = repo::current_user(&a).unwrap();
        crate::set_events::put(&a, "", "fill_hours_dismissed", &["local:a"], Some(serde_json::Value::from(1))).unwrap();
        crate::set_events::put(&a, &ua, "session_checks", &["2026-10-01T20:00:00+02:00"], Some(serde_json::Value::from("keep"))).unwrap();
        let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
        assert_eq!((doc.dismissed_fills.clone(), doc.kept_sessions.clone()), (vec!["local:a".to_string()], vec!["2026-10-01T20:00:00+02:00".to_string()]));

        let b = db();
        let ub = repo::current_user(&b).unwrap();
        let (summary, undo) = restore(&b, &doc, "now").unwrap();
        assert_eq!(dismissed_fills(&b).unwrap(), ["local:a"]);
        assert_eq!(kept_sessions(&b, &ub).unwrap(), ["2026-10-01T20:00:00+02:00"]);
        assert_eq!(summary.library_items_restored, 2);
        assert_eq!(restore(&b, &doc, "now").unwrap().0.library_items_restored, 0, "a second restore adds nothing");
        let mut conn = b;
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(dismissed_fills(&conn).unwrap().is_empty() && kept_sessions(&conn, &ub).unwrap().is_empty());
        let old = parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":1}}")).unwrap();
        assert!(old.dismissed_fills.is_empty() && old.kept_sessions.is_empty());
    }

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
    fn non_backups_and_newer_backups_are_refused_in_plain_words() {
        assert!(parse("{\"hello\":1}").unwrap_err().to_string().contains("not a Moth backup"));
        assert!(parse("nope").unwrap_err().to_string().contains("not a Moth backup"));
        assert!(parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":99}}")).unwrap_err().to_string().contains("newer Moth"));
    }

    #[test]
    fn the_notification_permission_answer_is_neither_exported_nor_restored() {
        let a = db();
        let ua = repo::current_user(&a).unwrap();
        a.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, 'notif_permission', 'granted')", [&ua]).unwrap();
        let doc = build(&a, "t").unwrap();
        assert!(!to_json(&doc).unwrap().contains("notif_permission"));
        let mut tampered = BackupDoc { format: FORMAT.into(), ..Default::default() };
        tampered.settings.values.insert("notif_permission".into(), "granted".into());
        let b = db();
        let (summary, _) = restore(&b, &tampered, "t").unwrap();
        let ub = repo::current_user(&b).unwrap();
        assert_eq!(summary.settings_restored, 0);
        let n: i64 = b.query_row("SELECT count(*) FROM settings_values WHERE uuid = ?1 AND key = 'notif_permission'", [&ub], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn no_per_device_setting_is_exported_or_restored_and_the_others_are() {
        use moth_core::device_settings::{DEVICE_TOGGLES, DEVICE_VALUES};
        let a = db();
        let ua = repo::current_user(&a).unwrap();
        for key in DEVICE_TOGGLES {
            a.execute("INSERT OR REPLACE INTO settings_toggles (uuid, key, enabled) VALUES (?1, ?2, 1)", params![ua, key]).unwrap();
        }
        for key in DEVICE_VALUES {
            a.execute("INSERT OR REPLACE INTO settings_values (uuid, key, value) VALUES (?1, ?2, 'x')", params![ua, key]).unwrap();
        }
        a.execute("INSERT OR REPLACE INTO settings_toggles (uuid, key, enabled) VALUES (?1, 'share_hours', 1)", [&ua]).unwrap();
        let doc = build(&a, "t").unwrap();
        for key in DEVICE_TOGGLES.iter().chain(DEVICE_VALUES.iter()) {
            assert!(!doc.settings.toggles.contains_key(*key) && !doc.settings.values.contains_key(*key), "{key} exported");
        }
        assert_eq!(doc.settings.toggles.get("share_hours"), Some(&true));

        let mut old = BackupDoc { format: FORMAT.into(), ..Default::default() };
        for key in DEVICE_TOGGLES {
            old.settings.toggles.insert(key.to_string(), true);
        }
        for key in DEVICE_VALUES {
            old.settings.values.insert(key.to_string(), "x".into());
        }
        old.settings.toggles.insert("share_hours".into(), true);
        let b = db();
        restore(&b, &old, "t").unwrap();
        let ub = repo::current_user(&b).unwrap();
        let held: Vec<String> = b.prepare("SELECT key FROM settings_toggles WHERE uuid = ?1").unwrap().query_map([&ub], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(held.iter().all(|k| !DEVICE_TOGGLES.contains(&k.as_str())), "{held:?}");
        assert!(held.contains(&"share_hours".to_string()), "a synced setting still restores");
        let values: i64 = b.query_row("SELECT count(*) FROM settings_values WHERE uuid = ?1 AND key IN ('idle_minutes','screen','theme','text_scale','effects','button_prompts','notif_permission')", [&ub], |r| r.get(0)).unwrap();
        assert_eq!(values, 0);
    }

    fn views_build(conn: &Connection) {
        let user = repo::current_user(conn).unwrap();
        let prefs = repo::load_prefs(conn, &user).unwrap();
        let tmp = std::env::temp_dir().join(format!("moth-backup-views-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let sessions = repo::load_sessions(conn).unwrap();
        crate::views::compute_games(conn, &tmp, None, &sessions, &prefs).unwrap();
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn a_malformed_backup_restores_without_crashing_and_the_views_still_build() {
        let text = r#"{"format":"moth-backup","sessions":[{"appid":"local:x","start":"2026-08-01 20:00"},{"appid":"local:x","start":"2026-08-02T20:00:00+02:00","end":"nope"},{"appid":"local:x","start":"2026-08-03T20:00:00+02:00","minutes":30}],"games":[{"appid":"local:x","name":"X"}],"prefs":{"hours_per_week":1e9,"set_aside":{"local:x":"soon"},"completed":{"local:x":"2026-13-45"},"dropped":{"local:x":""},"plan_due":{"local:x":"tomorrow"},"manual_times":{"local:x":-5}}}"#;
        let b = db();
        let (summary, _) = restore(&b, &parse(text).unwrap(), "2026-10-14").unwrap();
        assert_eq!(summary.sessions_added, 1);
        assert_eq!(summary.skipped.len(), 2 + 5, "{:?}", summary.skipped);
        let ub = repo::current_user(&b).unwrap();
        let prefs = repo::load_prefs(&b, &ub).unwrap();
        assert!(prefs.set_aside.is_empty() && prefs.completed.is_empty() && prefs.plan_due.is_empty() && prefs.manual_times.is_empty());
        views_build(&b);
    }

    #[test]
    fn a_bad_stored_row_cannot_crash_the_views() {
        let b = db();
        repo::insert_local_game(&b, "local:x", "X").unwrap();
        b.execute("INSERT INTO sessions (appid, start, end, minutes, kind) VALUES ('local:x', '2026-08-01 20:00', 'x', 30, 'auto')", []).unwrap();
        b.execute("INSERT INTO sessions (appid, start, end, minutes, kind) VALUES ('local:x', '2026-08-02T20:00:00+02:00', 'x', 30, 'auto')", []).unwrap();
        let ub = repo::current_user(&b).unwrap();
        b.execute("INSERT INTO prefs_set_aside (uuid, appid, set_at) VALUES (?1, 'local:x', 'soon')", [&ub]).unwrap();
        let sessions = repo::load_sessions(&b).unwrap();
        assert_eq!(sessions.len(), 1);
        assert!(sessions[0].end.is_none());
        views_build(&b);
    }

    #[test]
    fn restored_unusable_hours_are_dropped() {
        let mut doc = BackupDoc { format: FORMAT.into(), games: vec![BackupGame { appid: "local:y".into(), name: "Y".into() }], ..Default::default() };
        doc.imported_hours.push(ImportedRow { appid: "local:y".into(), hours: 1e12, ..Default::default() });
        doc.sessions.push(BackupSession { appid: "local:y".into(), start: "2026-08-03T20:00:00+02:00".into(), ..Default::default() });
        let b = db();
        let (summary, _) = restore(&b, &doc, "t").unwrap();
        assert_eq!(summary.hours_imported, 0.0);
        assert_eq!(summary.conflicts.len(), 1);
    }

    #[test]
    fn a_restore_that_fails_part_way_leaves_the_database_as_it_was() {
        let text = r#"{"format":"moth-backup","sessions":[{"appid":"local:z","start":"2026-08-03T20:00:00+02:00","minutes":30}],"games":[{"appid":"local:z","name":"Z"}],"prefs":{"hidden":["local:z"]}}"#;
        let mut b = db();
        b.execute_batch("CREATE TRIGGER boom BEFORE INSERT ON prefs_hidden BEGIN SELECT RAISE(ABORT, 'injected'); END;").unwrap();
        let err = crate::data_io::import_text(&mut b, moth_core::data_io::ImportKind::MothJson, text, "2026-10-14").err().unwrap();
        assert!(err.contains("injected"), "{err}");
        assert!(repo::load_sessions(&b).unwrap().is_empty());
        assert!(repo::load_local_games(&b).unwrap().is_empty());
        let ub = repo::current_user(&b).unwrap();
        assert!(repo::load_prefs(&b, &ub).unwrap().hidden.is_empty());
        b.execute_batch("DROP TRIGGER boom").unwrap();
        crate::data_io::import_text(&mut b, moth_core::data_io::ImportKind::MothJson, text, "2026-10-14").unwrap();
        assert_eq!(repo::load_sessions(&b).unwrap().len(), 1);
    }

    #[test]
    fn store_sessions_without_their_game_are_restored_as_sessions_only_with_a_note() {
        let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
        doc.games.push(BackupGame { appid: "570".into(), name: "Dota 2".into() });
        doc.games.push(BackupGame { appid: "local:y".into(), name: "Y".into() });
        for (appid, start) in [("570", "2026-08-03T20:00:00+02:00"), ("570", "2026-08-04T20:00:00+02:00"), ("gog:7", "2026-08-05T20:00:00+02:00"), ("local:y", "2026-08-06T20:00:00+02:00")] {
            doc.sessions.push(BackupSession { appid: appid.into(), start: start.into(), minutes: Some(30.0), ..Default::default() });
        }
        let b = db();
        let (summary, _) = restore(&b, &doc, "t").unwrap();
        assert_eq!(summary.sessions_added, 4);
        let games = all_games(&b).unwrap();
        assert_eq!(games.iter().map(|g| g.appid.as_str()).collect::<Vec<_>>(), ["local:y"], "no store game is made up");
        assert!(b.query_row("SELECT count(*) FROM owned_games", [], |r| r.get::<_, i64>(0)).unwrap() == 0);
        assert!(summary.conflicts.iter().any(|c| c.contains("2 sessions for 1 game are waiting for Steam")), "{:?}", summary.conflicts);
        assert!(summary.conflicts.iter().any(|c| c.contains("waiting for GOG")), "{:?}", summary.conflicts);
    }

    #[test]
    fn hours_for_a_store_game_the_library_lacks_are_reported_not_dropped_silently() {
        let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
        doc.imported_hours.push(ImportedRow { appid: "gog:7".into(), hours: 40.0, ..Default::default() });
        let b = db();
        let (summary, _) = restore(&b, &doc, "t").unwrap();
        assert_eq!(summary.hours_imported, 0.0);
        assert!(summary.conflicts.iter().any(|c| c.contains("1 game were not restored")), "{:?}", summary.conflicts);
    }

    #[test]
    fn a_restore_brings_back_the_earlier_tracking_date_and_fills_a_missing_name() {
        let b = db();
        let uuid = repo::current_user(&b).unwrap();
        b.execute("UPDATE profiles SET tracking_since = '2026-10-29', display_name = NULL WHERE uuid = ?1", [&uuid]).unwrap();
        let doc = BackupDoc { format: FORMAT.into(), profile: BackupProfile { display_name: Some("the maintainer".into()), tracking_since: Some("2026-08-14".into()), steam_id: None }, ..Default::default() };
        restore(&b, &doc, "t").unwrap();
        let p = repo::load_profile(&b).unwrap();
        assert_eq!((p.tracking_since.as_str(), p.display_name.as_deref()), ("2026-08-14", Some("the maintainer")));
        let later = BackupDoc { format: FORMAT.into(), profile: BackupProfile { display_name: Some("Other".into()), tracking_since: Some("2026-12-01".into()), steam_id: None }, ..Default::default() };
        restore(&b, &later, "t").unwrap();
        let p = repo::load_profile(&b).unwrap();
        assert_eq!((p.tracking_since.as_str(), p.display_name.as_deref()), ("2026-08-14", Some("the maintainer")));
    }

    #[test]
    fn a_value_setting_in_an_old_backup_is_ignored_without_a_complaint() {
        let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
        doc.settings.values.insert("screen".into(), "hologram".into());
        doc.settings.values.insert("effects".into(), "lite".into());
        let b = db();
        let (summary, _) = restore(&b, &doc, "t").unwrap();
        assert_eq!(summary.settings_restored, 0);
        assert!(summary.conflicts.is_empty(), "{:?}", summary.conflicts);
    }

    #[test]
    fn the_backup_names_no_secret_fields() {
        let text = to_json(&build(&db(), "t").unwrap()).unwrap();
        for word in ["api_key", "refresh_token", "access_token", "steam_api_key"] {
            assert!(!text.contains(word), "{word}");
        }
    }
}
