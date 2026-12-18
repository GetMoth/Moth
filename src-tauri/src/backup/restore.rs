use std::collections::{HashMap, HashSet};

use anyhow::Result;
use moth_core::data_io::{plan_sessions_in, BackupSession, ImportSummary, SkippedRow};
use moth_core::stores::Store;
use rusqlite::Connection;

use super::build::all_games;
use super::steps::*;
use moth_core::prefs_merge::{merge_prefs_in, sanitise_prefs_in};
use super::{BackupDoc, BackupGame, MAX_CONFLICTS_SHOWN};
use crate::repo::{self, SessionRow};
use crate::undo::UndoEntry;

pub(super) fn known_appids(conn: &Connection) -> Result<HashSet<String>> {
    Ok(all_games(conn)?.into_iter().map(|g| g.appid).collect())
}

pub(super) fn has_separator(appid: &str) -> bool {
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
fn waiting_for_store(lang: moth_core::i18n::Lang, sessions: &[&BackupSession]) -> Vec<String> {
    let mut by_store: std::collections::BTreeMap<&'static str, (usize, HashSet<&str>)> = Default::default();
    for s in sessions.iter().filter(|s| Store::of(&s.appid) != Store::Local) {
        let entry = by_store.entry(Store::of(&s.appid).name()).or_default();
        entry.0 += 1;
        entry.1.insert(s.appid.as_str());
    }
    by_store
        .into_iter()
        .map(|(store, (n, games))| {
            let sessions = moth_core::i18n::tr_plural(lang, n as i64, "1 session", "{} sessions");
            let games = moth_core::i18n::tr_plural(lang, games.len() as i64, "1 game", "{} games");
            moth_core::i18n::tr_with(lang, "Waiting for {}: {} for {}. This shows once {} has been refreshed.", &[store, &sessions, &games, store])
        })
        .collect()
}

fn session_row(s: &BackupSession) -> SessionRow {
    SessionRow { id: 0, appid: s.appid.clone(), start: s.start.clone(), end: s.end.clone(), minutes: s.minutes, source: s.source.clone(), flagged: s.flagged, note: s.note.clone(), edited: s.edited, kind: s.kind.clone(), device: s.device.clone(), recovered: s.recovered, clock_off: None }
}

pub(crate) fn cap_skipped(mut skipped: Vec<SkippedRow>) -> Vec<SkippedRow> {
    skipped.truncate(MAX_CONFLICTS_SHOWN);
    skipped
}

fn cap(lang: moth_core::i18n::Lang, mut conflicts: Vec<String>) -> Vec<String> {
    if conflicts.len() > MAX_CONFLICTS_SHOWN {
        let more = conflicts.len() - MAX_CONFLICTS_SHOWN;
        conflicts.truncate(MAX_CONFLICTS_SHOWN);
        conflicts.push(moth_core::i18n::tr_plural(lang, more as i64, "…and 1 more.", "…and {} more."));
    }
    conflicts
}

/// Merges a backup into the database: adds what is missing, never duplicates a session of the same
/// game and start, keeps what you already have where the two differ and says so.
pub fn restore(conn: &Connection, doc: &BackupDoc, now: &str) -> Result<(ImportSummary, UndoEntry)> {
    let uuid = repo::current_user(conn)?;
    let lang = repo::language(conn);
    let here = repo::load_sessions(conn)?;
    let existing: Vec<(String, String)> = here.iter().map(|s| (s.start.clone(), s.appid.clone())).collect();
    let mut plan = plan_sessions_in(lang, &existing, &doc.sessions);
    let before = plan.add.len();
    plan.add.retain(|&i| !has_separator(&doc.sessions[i].appid));
    let skipped_ids = before - plan.add.len() + doc.games.iter().filter(|g| has_separator(&g.appid)).count();
    let known = known_appids(conn)?;
    let created = games_to_create(doc, &known);
    let (incoming_prefs, bad_prefs) = sanitise_prefs_in(lang, &doc.prefs);
    let mut conflicts: Vec<String> = Vec::new();
    conflicts.extend(crate::choice::restore::settle(conn, &here, &doc.sessions, chrono::Utc::now())?);
    let played: HashSet<&str> = plan.add.iter().map(|&i| doc.sessions[i].appid.as_str()).collect();
    let (with_sessions, without): (Vec<_>, Vec<_>) = created.iter().map(|g| (g.appid.clone(), g.name.clone())).partition(|(appid, _)| played.contains(appid.as_str()));
    repo::insert_guessed_local_games(conn, &without)?;
    repo::insert_guessed_local_games_with_sessions(conn, &with_sessions)?;
    let names: HashSet<String> = created.iter().map(|g| g.appid.clone()).collect();
    let unknown: Vec<&BackupSession> = plan.add.iter().map(|&i| &doc.sessions[i]).filter(|s| !known.contains(&s.appid) && !names.contains(&s.appid)).collect();
    let fallback: Vec<&BackupSession> = unknown.iter().copied().filter(|s| Store::of(&s.appid) == Store::Local).collect();
    repo::insert_guessed_local_games_with_sessions(conn, &fallback.iter().map(|s| (s.appid.clone(), s.appid.strip_prefix("local:").unwrap_or(&s.appid).to_string())).collect::<Vec<_>>())?;
    conflicts.extend(waiting_for_store(lang, &unknown));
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
    let merged = merge_prefs_in(lang, &before, &incoming_prefs);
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
    let separator_skips = (skipped_ids > 0).then(|| moth_core::i18n::tr_plural(lang, skipped_ids as i64, "1 game or session row with a game id holding a control character was skipped.", "{} game or session rows with a game id holding a control character were skipped."));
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
        conflicts: cap(lang, conflicts),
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
