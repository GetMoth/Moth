//! Programs the watcher sees running under a games folder that match no game: the table the
//! watcher feeds, the Needs-you commands that answer it, and the one-time import of the old
//! `pending_matches.json`. The maths and the wording are `moth_core::unmatched`; see
//! src-tauri/README.md "Unmatched programs".

use crate::ipc::IpcResult;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

use moth_core::unmatched::{self, Candidate, Run, Sighting, Unmatched, UnmatchedGame, UnmatchedPicker, UnmatchedView, NAME_CAP};

use crate::commands::AppState;
use crate::repo;
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

const LEGACY_FILE: &str = "pending_matches.json";
const SESSION_SOURCE: &str = "unmatched";
const MIN_SESSION_SECONDS: f64 = crate::watch::MIN_SESSION_SECONDS;
const GONE: &str = moth_core::i18n::i18n_key("That program was already added or ignored.");
const COLUMNS: &str = "key, name, example_cmdline, first_seen, last_seen, minutes_seen, run_start, run_end, run_minutes";

fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339()
}

fn parse(s: &str) -> Option<DateTime<Utc>> {
    crate::dateutil::try_parse_dt(s).map(|t| t.with_timezone(&Utc))
}

fn sighting_from_row(r: &rusqlite::Row) -> rusqlite::Result<Option<Sighting>> {
    let (first, last, start, end): (String, String, String, String) = (r.get(3)?, r.get(4)?, r.get(6)?, r.get(7)?);
    let (Some(first_seen), Some(last_seen), Some(run_start), Some(run_end)) = (parse(&first), parse(&last), parse(&start), parse(&end)) else { return Ok(None) };
    let run_minutes: f64 = r.get(8)?;
    Ok(Some(Sighting {
        key: r.get(0)?,
        name: r.get(1)?,
        example_cmdline: r.get(2)?,
        first_seen,
        last_seen,
        minutes_seen: r.get(5)?,
        run_start,
        run_end,
        run_minutes,
        runs: Vec::new(),
    }))
}

fn has_runs_table(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'pending_match_runs')", [], |r| r.get(0))?)
}

fn load_runs(conn: &Connection, key: &str, fallback: &Sighting) -> Result<Vec<Run>> {
    let mut runs = if has_runs_table(conn)? {
        let mut stmt = conn.prepare("SELECT start, end, minutes FROM pending_match_runs WHERE key = ?1 ORDER BY start")?;
        let rows = stmt
            .query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().filter_map(|(s, e, minutes)| Some(Run { start: parse(&s)?, end: parse(&e)?, minutes })).collect()
    } else {
        Vec::new()
    };
    if runs.is_empty() && fallback.run_minutes > 0.0 {
        runs.push(Run { start: fallback.run_start, end: fallback.run_end, minutes: fallback.run_minutes });
    }
    Ok(runs)
}

fn get(conn: &Connection, key: &str) -> Result<Option<Sighting>> {
    let Some(mut sighting) = conn.query_row(&format!("SELECT {COLUMNS} FROM pending_matches WHERE key = ?1"), [key], sighting_from_row).optional()?.flatten() else {
        return Ok(None);
    };
    sighting.runs = load_runs(conn, key, &sighting)?;
    Ok(Some(sighting))
}

pub fn load_all(conn: &Connection) -> Result<Vec<Sighting>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM pending_matches ORDER BY key"))?;
    let rows = stmt.query_map([], sighting_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for mut sighting in rows.into_iter().flatten() {
        sighting.runs = load_runs(conn, &sighting.key, &sighting)?;
        out.push(sighting);
    }
    Ok(out)
}

fn save_with_prev(conn: &Connection, prev: Option<&Sighting>, s: &Sighting) -> Result<()> {
    conn.execute(
        &format!("INSERT OR REPLACE INTO pending_matches ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
        params![s.key, s.name, s.example_cmdline, stamp(s.first_seen), stamp(s.last_seen), s.minutes_seen, stamp(s.run_start), stamp(s.run_end), s.run_minutes],
    )?;
    if has_runs_table(conn)? {
        let incremental = prev.is_some_and(|p| {
            !p.runs.is_empty()
                && p.run_start == s.run_start
                && p.runs.len() == s.runs.len()
                && p.runs.iter().map(|r| r.start).eq(s.runs.iter().map(|r| r.start))
        });
        if incremental {
            if let Some(active) = s.runs.iter().rfind(|r| r.start == s.run_start) {
                conn.prepare_cached("INSERT OR REPLACE INTO pending_match_runs (key, start, end, minutes) VALUES (?1, ?2, ?3, ?4)")?
                    .execute(params![s.key, stamp(active.start), stamp(active.end), active.minutes])?;
            }
        } else {
            conn.execute("DELETE FROM pending_match_runs WHERE key = ?1", [&s.key])?;
            let mut stmt = conn.prepare_cached("INSERT OR REPLACE INTO pending_match_runs (key, start, end, minutes) VALUES (?1, ?2, ?3, ?4)")?;
            for r in &s.runs {
                stmt.execute(params![s.key, stamp(r.start), stamp(r.end), r.minutes])?;
            }
        }
    }
    Ok(())
}

fn save(conn: &Connection, s: &Sighting) -> Result<()> {
    save_with_prev(conn, None, s)
}

fn forget(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM pending_match_runs WHERE key = ?1", [key])?;
    conn.execute("DELETE FROM pending_matches WHERE key = ?1", [key])?;
    Ok(())
}

/// A program that is ignored, or whose folder a game now owns, is never asked about again (the latter closes the gap
/// between a poll that read the folders just before an answer and the write that follows it).
fn suppressed(conn: &Connection, key: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM ignored_processes WHERE key = ?1) + (SELECT count(*) FROM game_dirs WHERE lower(directory) = lower(?1))",
        [key],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// One watcher poll's unmatched programs, all in one transaction that takes the write lock first, so a poll and an
/// answer on another connection never overwrite each other.
pub fn record_sightings(conn: &Connection, keys: &HashMap<String, String>, poll_minutes: f64, now: DateTime<Utc>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    crate::db::write(conn, |tx| {
        for (key, cmdline) in keys {
            if suppressed(tx, key)? {
                continue;
            }
            let prev = get(tx, key)?;
            let next = unmatched::advance(prev.as_ref(), key, cmdline, now, poll_minutes);
            save_with_prev(tx, prev.as_ref(), &next)?;
        }
        Ok(())
    })
}

pub fn build_view(conn: &Connection) -> Result<UnmatchedView> {
    let found: Vec<Unmatched> = load_all(conn)?
        .into_iter()
        .map(|s| {
            let mut saved_minutes = 0.0;
            let mut runs = 0usize;
            for r in &s.runs {
                if r.minutes * 60.0 + 1e-4 >= MIN_SESSION_SECONDS && r.end > r.start {
                    saved_minutes += r.minutes;
                    runs += 1;
                }
            }
            Unmatched { id: s.key, name: s.name, minutes_seen: s.minutes_seen, saved_minutes, runs }
        })
        .collect();
    Ok(unmatched::view(repo::language(conn), &found))
}

/// Games whose name contains every typed word, names starting with the first word ahead of the rest.
pub fn candidates(conn: &Connection, query: &str) -> Result<Vec<Candidate>> {
    if query.trim().is_empty() {
        return Ok(vec![]);
    }
    let folders: HashSet<String> = repo::load_game_dirs(conn)?.into_keys().collect();
    let mut stmt = conn.prepare("SELECT appid, MIN(name) FROM (SELECT appid, name FROM local_games UNION ALL SELECT appid, name FROM owned_games) GROUP BY appid")?;
    let all = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let first = query.split_whitespace().next().unwrap_or("").to_lowercase();
    let mut hits: Vec<(bool, String, String)> =
        all.into_iter().filter(|(_, name)| moth_core::search::matches(query, &[name])).map(|(appid, name)| (!name.to_lowercase().starts_with(&first), name, appid)).collect();
    hits.sort();
    Ok(hits.into_iter().take(unmatched::HIT_LIMIT).map(|(_, name, appid)| Candidate { has_folder: folders.contains(&appid), appid, name }).collect())
}

/// What undoing an answer puts back.
#[derive(Clone)]
pub enum Reverse {
    Added { pending: Sighting, appid: String, previous_dir: Option<String>, session_ids: Vec<i64>, created_game: bool },
    Ignored { pending: Sighting },
}

pub struct Done {
    pub reverse: Reverse,
    pub toast: String,
}

fn valid_appid(appid: &str) -> Result<String> {
    let a = appid.trim();
    ensure!(!a.is_empty() && a.len() <= 80 && a.chars().all(|c| c.is_ascii_alphanumeric() || ":-_.".contains(c)), "That isn't a game Moth recognises.");
    Ok(a.to_string())
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.trim();
    ensure!(!n.is_empty(), "Type the game's name first.");
    ensure!(n.chars().count() <= NAME_CAP, "A game's name can be at most {NAME_CAP} characters.");
    ensure!(!n.chars().any(char::is_control), "That name has characters Moth can't keep.");
    Ok(n.to_string())
}

fn name_taken(conn: &Connection, name: &str) -> Result<bool> {
    let n: i64 = conn.query_row("SELECT count(*) FROM (SELECT name FROM local_games UNION ALL SELECT name FROM owned_games) WHERE lower(name) = lower(?1)", [name], |r| r.get(0))?;
    Ok(n > 0)
}

fn local_game_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM local_games", [], |r| r.get(0))?)
}

/// The game the answer names, and whether this answer created it.
fn target(conn: &Connection, game: &UnmatchedGame) -> Result<(String, bool)> {
    match game {
        UnmatchedGame::ExistingGame { appid } => {
            let appid = valid_appid(appid)?;
            ensure!(repo::game_known(conn, &appid)?, "Moth doesn't know that game.");
            Ok((appid, false))
        }
        UnmatchedGame::NewGame { name } => {
            let name = clean_name(name)?;
            ensure!(!name_taken(conn, &name)?, "{name} is already in your Library. Pick it from the list instead.");
            crate::commands::refuse_merged_alias(conn, &name).map_err(|e| anyhow!(e))?;
            let before = local_game_count(conn)?;
            let appid = crate::commands::resolve_or_create_appid(conn, &name, None).map_err(|e| anyhow!(e))?;
            Ok((appid, local_game_count(conn)? > before))
        }
    }
}

fn save_runs(conn: &Connection, p: &Sighting, appid: &str, now: DateTime<Utc>) -> Result<(Vec<i64>, f64)> {
    let fallback = [Run { start: p.run_start, end: p.run_end, minutes: p.run_minutes }];
    let runs: &[Run] = if p.runs.is_empty() { &fallback } else { &p.runs };
    let mut ids = Vec::new();
    let mut saved_minutes = 0.0;
    for r in runs {
        let end = r.end.min(now);
        if r.minutes * 60.0 + 1e-4 < MIN_SESSION_SECONDS || end <= r.start {
            continue;
        }
        let (start, end) = (stamp(r.start), stamp(end));
        let minutes = crate::numeric::round(r.minutes, 1);
        let new = repo::NewSession { appid, start: &start, end: &end, minutes, source: Some(SESSION_SOURCE), edited: false, kind: repo::KIND_AUTO, device: None };
        let id = repo::append_session_row(conn, &new, None)?;
        ids.push(id);
        saved_minutes += r.minutes;
    }
    Ok((ids, saved_minutes))
}

fn game_dir_of(conn: &Connection, appid: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT directory FROM game_dirs WHERE appid = ?1", [appid], |r| r.get(0)).optional()?)
}

fn add_in(tx: &Connection, id: &str, game: &UnmatchedGame, now: DateTime<Utc>) -> Result<Done> {
    let pending = get(tx, id)?.ok_or_else(|| anyhow!(moth_core::i18n::tr(repo::language(tx), GONE)))?;
    let (appid, created_game) = target(tx, game)?;
    let previous_dir = game_dir_of(tx, &appid)?;
    repo::set_game_dir(tx, &appid, &pending.key)?;
    let (session_ids, saved_minutes) = save_runs(tx, &pending, &appid, now)?;
    forget(tx, id)?;
    let saved = (!session_ids.is_empty()).then_some(saved_minutes);
    let toast = unmatched::added_toast(repo::language(tx), &repo::game_name(tx, &appid)?, saved);
    Ok(Done { reverse: Reverse::Added { pending, appid, previous_dir, session_ids, created_game }, toast })
}

/// Add: Moth learns that this folder is that game and keeps the runs it saw, as one step.
pub fn add(conn: &Connection, id: &str, game: &UnmatchedGame, now: DateTime<Utc>) -> Result<Done> {
    let done = crate::db::write(conn, |tx| add_in(tx, id, game, now))?;
    crate::placement::reduce_placed_or_warn(conn);
    Ok(done)
}

/// Ignore: the program is remembered and never asked about again.
pub fn ignore(conn: &Connection, id: &str) -> Result<Done> {
    crate::db::write(conn, |tx| {
        let pending = get(tx, id)?.ok_or_else(|| anyhow!(moth_core::i18n::tr(repo::language(tx), GONE)))?;
        crate::set_events::put(tx, "", "ignored_processes", &[id], Some(serde_json::Value::from(1)))?;
        forget(tx, id)?;
        Ok(Done { toast: unmatched::ignored_toast(repo::language(tx), &pending.name), reverse: Reverse::Ignored { pending } })
    })
}

/// Undo: the mapping, the sessions and a game the answer created go, and the program is waiting again. A folder or
/// game someone changed since is left alone.
pub fn revert(conn: &Connection, reverse: Reverse) -> Result<()> {
    crate::db::write(conn, |tx| {
    match reverse {
        Reverse::Ignored { pending } => {
            crate::set_events::put(tx, "", "ignored_processes", &[&pending.key], None)?;
            save(tx, &pending)?;
        }
        Reverse::Added { pending, appid, previous_dir, session_ids, created_game } => {
            for id in session_ids {
                repo::delete_session_by_id(tx, id)?;
            }
            restore_game_dir(tx, &pending.key, &appid, previous_dir.as_deref())?;
            if created_game && repo::sessions_of_games(tx, std::slice::from_ref(&appid))?.is_empty() {
                repo::remove_local_games(tx, std::slice::from_ref(&appid))?;
            }
            save(tx, &pending)?;
        }
    }
    Ok(())
    })
}

/// Puts a game's folder back to what it was before the answer, but only while it is still the one the answer set.
fn restore_game_dir(conn: &Connection, key: &str, appid: &str, previous_dir: Option<&str>) -> Result<()> {
    if game_dir_of(conn, appid)?.as_deref() != Some(key) {
        return Ok(());
    }
    match previous_dir {
        Some(dir) => repo::set_game_dir(conn, appid, dir)?,
        None => {
            conn.execute("DELETE FROM game_dirs WHERE appid = ?1", [appid])?;
        }
    }
    Ok(())
}

fn unique_sibling(path: &Path, suffix: &str) -> PathBuf {
    free_sibling(path, suffix, u32::MAX, &|p| p.exists())
}

/// `name.suffix`, else `name.suffix-2`, `-3` ... up to `last`; when every one of those is taken, a name with the process id.
fn free_sibling(path: &Path, suffix: &str, last: u32, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let first = path.with_file_name(format!("{name}.{suffix}"));
    if !exists(&first) {
        return first;
    }
    (2..=last).map(|n| path.with_file_name(format!("{name}.{suffix}-{n}"))).find(|p| !exists(p)).unwrap_or_else(|| path.with_file_name(format!("{name}.{suffix}-{}", std::process::id())))
}

fn legacy_sightings(doc: &Value, fallback: DateTime<Utc>) -> Vec<Sighting> {
    let Some(entries) = doc.as_array() else { return vec![] };
    entries.iter().filter_map(|e| legacy_sighting(e, fallback)).collect()
}

fn legacy_sighting(e: &Value, fallback: DateTime<Utc>) -> Option<Sighting> {
    let key = e.get("key")?.as_str()?.trim();
    if key.is_empty() {
        return None;
    }
    let time = |field: &str| e.get(field).and_then(Value::as_str).and_then(parse).unwrap_or(fallback);
    let (first_seen, last_seen) = (time("first_seen"), time("last_seen"));
    let minutes = e.get("minutes").and_then(Value::as_f64).filter(|m| m.is_finite() && *m >= 0.0).unwrap_or(0.0);
    Some(Sighting {
        key: key.to_string(),
        name: unmatched::display_name(key),
        example_cmdline: e.get("example_cmdline").and_then(Value::as_str).unwrap_or("").to_string(),
        first_seen,
        last_seen,
        minutes_seen: minutes,
        run_start: first_seen,
        run_end: last_seen,
        run_minutes: minutes,
        runs: if minutes > 0.0 { vec![Run { start: first_seen, end: last_seen, minutes }] } else { Vec::new() },
    })
}

fn set_aside(path: &Path, suffix: &str) {
    match std::fs::rename(path, unique_sibling(path, suffix)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("could not rename {}: {e}", path.display()),
    }
}

/// Moves an old `pending_matches.json` into the table once, then renames it `.imported`. Entries already in the table
/// (the watcher is already writing there) win; a file that cannot be read is renamed `.unreadable` and skipped.
pub fn import_legacy(conn: &Connection, data_dir: &Path) -> Result<usize> {
    let path = data_dir.join(LEGACY_FILE);
    if !path.is_file() {
        return Ok(0);
    }
    let doc = match std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|t| Ok(serde_json::from_str::<Value>(&t)?)) {
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("skipping {}: {e}", path.display());
            set_aside(&path, "unreadable");
            return Ok(0);
        }
    };
    let found = legacy_sightings(&doc, Utc::now());
    let added = crate::db::write(conn, |tx| {
        let mut added = 0;
        for s in found.iter().filter(|s| matches!(get(tx, &s.key), Ok(None))) {
            save(tx, s)?;
            added += 1;
        }
        Ok::<_, anyhow::Error>(added)
    })?;
    set_aside(&path, "imported");
    Ok(added)
}

/// Opening the database brings the old file in; a failure is logged and leaves the file for the next open.
pub fn import_legacy_on_open(conn: &Connection, db_path: &Path) {
    let Some(dir) = db_path.parent().filter(|d| !d.as_os_str().is_empty()) else { return };
    if let Err(e) = import_legacy(conn, dir) {
        eprintln!("importing {LEGACY_FILE} failed (it stays where it is): {e}");
    }
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct UnmatchedChange {
    pub view: UnmatchedView,
    /// What the toast says.
    pub toast: String,
    pub undo: String,
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn respond(conn: &Connection, undo: &UndoStore, done: Done) -> Result<UnmatchedChange, String> {
    let view = build_view(conn).map_err(err)?;
    Ok(UnmatchedChange { view, toast: done.toast, undo: undo.push(UndoEntry::Unmatched(Box::new(done.reverse))) })
}

#[tauri::command(async)]
pub fn get_unmatched(state: State<AppState>) -> IpcResult<UnmatchedView> {
    Ok(build_view(&state.open()?).map_err(err)?)
}

#[tauri::command(async)]
pub fn get_unmatched_candidates(state: State<AppState>, id: String, query: String) -> IpcResult<UnmatchedPicker> {
    let conn = state.open()?;
    let name = get(&conn, &id).map_err(err)?.map_or_else(|| unmatched::display_name(&id), |s| s.name);
    Ok(unmatched::picker(repo::language(&conn), &name, &query, &candidates(&conn, &query).map_err(err)?))
}

#[tauri::command]
pub async fn resolve_unmatched(app: tauri::AppHandle, id: String, game: UnmatchedGame) -> IpcResult<UnmatchedChange> {
    crate::writer::run(&app, "resolve_unmatched", move |app| resolve_unmatched_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), id, game)).await
}

pub fn resolve_unmatched_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, id: String, game: UnmatchedGame) -> Result<UnmatchedChange, String> {
    wiping.check()?;
    let conn = state.open()?;
    respond(&conn, &undo, add(&conn, &id, &game, Utc::now()).map_err(err)?)
}

#[tauri::command]
pub async fn ignore_unmatched(app: tauri::AppHandle, id: String) -> IpcResult<UnmatchedChange> {
    crate::writer::run(&app, "ignore_unmatched", move |app| ignore_unmatched_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), id)).await
}

pub fn ignore_unmatched_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, id: String) -> Result<UnmatchedChange, String> {
    wiping.check()?;
    let conn = state.open()?;
    respond(&conn, &undo, ignore(&conn, &id).map_err(err)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    const POLL: f64 = 10.0 / 60.0;
    const KEY: &str = "/games/Heroic/Cool Game";

    fn db() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_free_sibling_name_is_found_even_when_every_numbered_one_is_taken() {
        let path = Path::new("/data/pending_matches.json");
        let taken_first = free_sibling(path, "bak", 5, &|p| p == Path::new("/data/pending_matches.json.bak"));
        assert_eq!(taken_first, Path::new("/data/pending_matches.json.bak-2"));
        let all_taken = free_sibling(path, "bak", 5, &|_| true);
        assert_eq!(all_taken, PathBuf::from(format!("/data/pending_matches.json.bak-{}", std::process::id())));
        assert_eq!(free_sibling(path, "bak", 5, &|_| false), Path::new("/data/pending_matches.json.bak"));
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn keys(k: &[&str]) -> HashMap<String, String> {
        k.iter().map(|k| (k.to_string(), format!("{k}/run.exe"))).collect()
    }

    /// `polls` ten-second sightings starting at `start`.
    fn watch(conn: &Connection, key: &str, start: &str, polls: i64) {
        for i in 0..polls {
            record_sightings(conn, &keys(&[key]), POLL, at(start) + chrono::Duration::seconds(10 * i)).unwrap();
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-pending-{label}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn new_game(name: &str) -> UnmatchedGame {
        UnmatchedGame::NewGame { name: name.into() }
    }

    #[test]
    fn sightings_accumulate_without_rounding_drift() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 30);
        let all = load_all(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert!((all[0].minutes_seen - 5.0).abs() < 1e-9, "{}", all[0].minutes_seen);
        assert_eq!((all[0].name.as_str(), all[0].example_cmdline.as_str()), ("Cool Game", "/games/Heroic/Cool Game/run.exe"));
        assert_eq!((all[0].run_start, all[0].run_end), (at("2026-10-14T20:00:00Z"), at("2026-10-14T20:05:00Z")));
    }

    #[test]
    fn nothing_seen_changes_nothing() {
        let conn = db();
        record_sightings(&conn, &HashMap::new(), POLL, Utc::now()).unwrap();
        assert!(load_all(&conn).unwrap().is_empty());
    }

    #[test]
    fn the_view_waits_for_five_minutes() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 6);
        assert!(build_view(&conn).unwrap().items.is_empty());
        watch(&conn, KEY, "2026-10-14T20:01:00Z", 24);
        assert_eq!(build_view(&conn).unwrap().items[0].title, "Moth saw Cool Game running for 5m. Which game is it?");
    }

    #[test]
    fn ignoring_is_remembered_and_undo_brings_the_question_back() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 60);
        let done = ignore(&conn, KEY).unwrap();
        assert_eq!(done.toast, "Ignoring Cool Game.");
        assert!(load_all(&conn).unwrap().is_empty());
        watch(&conn, KEY, "2026-10-15T20:00:00Z", 60);
        assert!(load_all(&conn).unwrap().is_empty(), "an ignored program must never come back");
        revert(&conn, done.reverse).unwrap();
        assert_eq!(load_all(&conn).unwrap()[0].minutes_seen.round(), 10.0);
        let ignored: i64 = conn.query_row("SELECT count(*) FROM ignored_processes", [], |r| r.get(0)).unwrap();
        assert_eq!(ignored, 0);
    }

    #[test]
    fn adding_a_new_game_learns_the_folder_and_saves_the_run_with_its_real_times() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 360);
        let done = add(&conn, KEY, &new_game("Cool Game"), at("2026-10-14T22:00:00Z")).unwrap();
        assert_eq!(done.toast, "Added Cool Game and saved 1h of play.");
        let dirs = repo::load_game_dirs(&conn).unwrap();
        assert_eq!(dirs.get("local:cool-game").map(String::as_str), Some(KEY));
        let rows = repo::load_sessions(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        let s = &rows[0];
        assert_eq!((s.appid.as_str(), s.kind.as_str(), s.source.as_deref(), s.minutes), ("local:cool-game", repo::KIND_AUTO, Some("unmatched"), Some(60.0)));
        assert_eq!((crate::dateutil::parse_dt(&s.start).with_timezone(&Utc), crate::dateutil::parse_dt(s.end.as_deref().unwrap()).with_timezone(&Utc)), (at("2026-10-14T20:00:00Z"), at("2026-10-14T21:00:00Z")));
        assert!(load_all(&conn).unwrap().is_empty());
        watch(&conn, KEY, "2026-10-14T22:00:00Z", 6);
        assert!(load_all(&conn).unwrap().is_empty(), "a late poll must not bring a learned folder back");
    }

    #[test]
    fn undoing_an_add_is_exact() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 360);
        let before = load_all(&conn).unwrap();
        let games_before = repo::load_local_games(&conn).unwrap();
        let done = add(&conn, KEY, &new_game("Cool Game"), at("2026-10-14T22:00:00Z")).unwrap();
        revert(&conn, done.reverse).unwrap();
        assert_eq!(load_all(&conn).unwrap(), before);
        assert_eq!(repo::load_local_games(&conn).unwrap(), games_before);
        assert!(repo::load_game_dirs(&conn).unwrap().is_empty());
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
    }

    #[test]
    fn adding_to_an_existing_game_replaces_its_folder_and_undo_puts_the_old_one_back() {
        let conn = db();
        repo::insert_local_game(&conn, "local:hades", "Hades").unwrap();
        repo::set_game_dir(&conn, "local:hades", "/old/Hades").unwrap();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 60);
        let found = candidates(&conn, "had").unwrap();
        assert_eq!((found.len(), found[0].has_folder), (1, true));
        let done = add(&conn, KEY, &UnmatchedGame::ExistingGame { appid: "local:hades".into() }, at("2026-10-14T21:00:00Z")).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap()["local:hades"], KEY);
        revert(&conn, done.reverse).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap()["local:hades"], "/old/Hades");
        assert!(repo::game_known(&conn, "local:hades").unwrap(), "a game the answer did not create stays");
    }

    #[test]
    fn a_run_under_a_minute_adds_the_game_but_no_session() {
        let conn = db();
        watch(&conn, KEY, "2026-10-15T20:00:00Z", 3);
        let done = add(&conn, KEY, &new_game("Cool Game"), at("2026-10-15T21:00:00Z")).unwrap();
        assert_eq!(done.toast, "Added Cool Game. Moth will record it from now on.");
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
    }

    #[test]
    fn bad_answers_change_nothing() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 60);
        repo::insert_local_game(&conn, "local:taken", "Taken").unwrap();
        let now = at("2026-10-14T21:00:00Z");
        for game in [new_game("   "), new_game(&"x".repeat(NAME_CAP + 1)), new_game("taken"), new_game("bad\u{7}name"), UnmatchedGame::ExistingGame { appid: "no such/id".into() }, UnmatchedGame::ExistingGame { appid: "999".into() }] {
            assert!(add(&conn, KEY, &game, now).is_err(), "{game:?}");
        }
        assert!(add(&conn, "/not/pending", &new_game("Fine"), now).is_err());
        assert!(ignore(&conn, "/not/pending").is_err());
        assert_eq!((load_all(&conn).unwrap().len(), repo::load_local_games(&conn).unwrap().len(), repo::load_game_dirs(&conn).unwrap().len()), (1, 1, 0));
    }

    #[test]
    fn candidates_are_a_bounded_name_search() {
        let conn = db();
        for i in 0..12 {
            repo::insert_local_game(&conn, &format!("local:g{i}"), &format!("Hades {i}")).unwrap();
        }
        repo::insert_local_game(&conn, "local:o", "Oh Hades").unwrap();
        let found = candidates(&conn, "HADES").unwrap();
        assert_eq!(found.len(), unmatched::HIT_LIMIT);
        assert!(found.iter().all(|c| c.name.starts_with("Hades")), "names starting with the word come first");
        assert!(candidates(&conn, "  ").unwrap().is_empty());
        assert!(candidates(&conn, "zzz").unwrap().is_empty());
    }

    #[test]
    fn the_old_file_is_imported_once_without_losing_what_the_watcher_wrote() {
        let dir = temp_dir("import");
        let conn = db();
        watch(&conn, "/games/Now", "2026-10-14T20:00:00Z", 6);
        let doc = serde_json::json!([
            {"key": "/games/Old One", "first_seen": "2026-09-01T10:00:00+00:00", "last_seen": "2026-09-01T11:00:00+00:00", "minutes": 42.5, "example_cmdline": "old.exe"},
            {"key": "/games/Now", "first_seen": "2026-09-01T10:00:00+00:00", "last_seen": "2026-09-01T11:00:00+00:00", "minutes": 99.0, "example_cmdline": "stale.exe"},
            {"first_seen": "no key"},
            {"key": "  "},
            "junk",
            {"key": "/games/No Times", "minutes": "many"}
        ]);
        std::fs::write(dir.join(LEGACY_FILE), doc.to_string()).unwrap();
        assert_eq!(import_legacy(&conn, &dir).unwrap(), 2);
        let all: HashMap<String, Sighting> = load_all(&conn).unwrap().into_iter().map(|s| (s.key.clone(), s)).collect();
        assert_eq!(all.len(), 3);
        assert_eq!((all["/games/Old One"].minutes_seen, all["/games/Old One"].name.as_str()), (42.5, "Old One"));
        assert!((all["/games/Now"].minutes_seen - 1.0).abs() < 1e-9, "the watcher's own entry wins");
        assert_eq!(all["/games/No Times"].minutes_seen, 0.0);
        assert!(!dir.join(LEGACY_FILE).exists() && dir.join("pending_matches.json.imported").is_file());
        assert_eq!(import_legacy(&conn, &dir).unwrap(), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn empty_and_malformed_files_do_not_crash_and_are_set_aside() {
        for (label, text, suffix) in [("empty", "[]", "imported"), ("blank", "", "unreadable"), ("broken", "[{\"key\": ", "unreadable"), ("object", "{\"a\": 1}", "imported"), ("null", "null", "imported")] {
            let dir = temp_dir(label);
            let conn = db();
            std::fs::write(dir.join(LEGACY_FILE), text).unwrap();
            assert_eq!(import_legacy(&conn, &dir).unwrap(), 0, "{label}");
            assert!(load_all(&conn).unwrap().is_empty());
            assert!(!dir.join(LEGACY_FILE).exists(), "{label}");
            assert!(dir.join(format!("{LEGACY_FILE}.{suffix}")).is_file(), "{label}");
            std::fs::remove_dir_all(dir).ok();
        }
    }

    #[test]
    fn a_second_old_file_keeps_the_first_import_file() {
        let dir = temp_dir("twice");
        let conn = db();
        for _ in 0..2 {
            std::fs::write(dir.join(LEGACY_FILE), "[]").unwrap();
            import_legacy(&conn, &dir).unwrap();
        }
        assert!(dir.join("pending_matches.json.imported").is_file() && dir.join("pending_matches.json.imported-2").is_file());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn opening_the_database_imports_the_file_next_to_it() {
        let dir = temp_dir("open");
        std::fs::write(dir.join(LEGACY_FILE), r#"[{"key": "/games/On Open", "minutes": 7.0}]"#).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        assert_eq!(load_all(&conn).unwrap()[0].key, "/games/On Open");
        assert!(dir.join("pending_matches.json.imported").is_file());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn two_connections_updating_and_answering_at_once_lose_nothing() {
        let dir = temp_dir("race");
        let path = dir.join("moth.sqlite3");
        drop(crate::db::open(&path).unwrap());
        let polls = 150;
        let barrier = Arc::new(Barrier::new(3));
        let spawn_watcher = |key: &'static str, start: &'static str| {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                let conn = crate::db::open(&path).unwrap();
                barrier.wait();
                watch(&conn, key, start, polls);
            })
        };
        let (a, b) = (spawn_watcher("/games/Shared", "2026-10-14T20:00:00Z"), spawn_watcher("/games/Shared", "2026-10-14T20:00:00Z"));
        let answerer = {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                let conn = crate::db::open(&path).unwrap();
                watch(&conn, "/games/Answered", "2026-10-14T20:00:00Z", 60);
                barrier.wait();
                add(&conn, "/games/Answered", &new_game("Answered"), at("2026-10-14T21:00:00Z")).unwrap();
            })
        };
        a.join().unwrap();
        b.join().unwrap();
        answerer.join().unwrap();
        let conn = crate::db::open(&path).unwrap();
        let all = load_all(&conn).unwrap();
        assert_eq!(all.len(), 1, "the answered program is gone: {all:?}");
        assert!((all[0].minutes_seen - 2.0 * polls as f64 * POLL).abs() < 1e-6, "{}", all[0].minutes_seen);
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ignoring_wins_over_a_watcher_poll_in_flight() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 60);
        ignore(&conn, KEY).unwrap();
        watch(&conn, KEY, "2026-10-15T21:00:10Z", 1);
        assert!(load_all(&conn).unwrap().is_empty());
    }

    #[test]
    fn multiple_runs_are_all_saved_when_named_and_all_removed_on_undo() {
        let conn = db();
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 180);
        watch(&conn, KEY, "2026-10-15T19:00:00Z", 120);
        watch(&conn, KEY, "2026-10-16T18:00:00Z", 3);
        let before = load_all(&conn).unwrap();
        let done = add(&conn, KEY, &new_game("Cool Game"), at("2026-10-16T20:00:00Z")).unwrap();
        assert_eq!(done.toast, "Added Cool Game and saved 50m of play.");
        let mut rows = repo::load_sessions(&conn).unwrap();
        rows.sort_by(|a, b| a.start.cmp(&b.start));
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].minutes, rows[1].minutes), (Some(30.0), Some(20.0)));
        revert(&conn, done.reverse).unwrap();
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert_eq!(load_all(&conn).unwrap(), before);
    }

    #[test]
    fn backward_clock_jump_updates_the_active_run_not_the_future_run() {
        let conn = db();
        // Run 1 recorded while clock was ahead in 2026-10-16 (30m).
        watch(&conn, KEY, "2026-10-16T20:00:00Z", 180);
        // Clock jumps back to 2026-10-14; a new run starts and continues across DB reloads.
        watch(&conn, KEY, "2026-10-14T20:00:00Z", 60);
        let s = get(&conn, KEY).unwrap().unwrap();
        assert_eq!(s.runs.len(), 2);
        // DB reloads runs in ORDER BY start: 2026-10-14 first (10m), 2026-10-16 second (30m).
        assert_eq!(s.runs[0].start, at("2026-10-14T20:00:00Z"));
        assert!((s.runs[0].minutes - 10.0).abs() < 1e-6, "{:?}", s.runs);
        assert_eq!(s.runs[1].start, at("2026-10-16T20:00:00Z"));
        assert!((s.runs[1].minutes - 30.0).abs() < 1e-6, "{:?}", s.runs);
        assert_eq!(s.run_start, at("2026-10-14T20:00:00Z"));
    }
}
