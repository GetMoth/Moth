//! Runs the installed-game scan and keeps it polite: one scan at a time, automatic scans debounced,
//! nothing written while Moth is deleting its data, a timer, and the Settings commands (scan now,
//! game folders). See src-tauri/README.md "Installed games".

use crate::ipc::IpcResult;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moth_core::installed::copy::{self, InstalledView, ScanIn, ViewIn};
use moth_core::installed::matcher::match_installs;
use moth_core::installed::{ScanOutcome, ScanSummary, Source};
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::installed_scan::{self, Env};
use crate::installed_store as store;
use crate::wiping::Wiping;

pub const TIMER_INTERVAL: Duration = Duration::from_secs(10 * 60);
pub const STARTUP_DELAY: Duration = Duration::from_secs(4);
/// Automatic scans (after a sync, on the timer) closer together than this are skipped.
pub const AUTO_GAP: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Startup,
    AfterSync,
    Timer,
    /// The person pressed Scan now or changed the folders.
    Manual,
}

#[derive(Default)]
struct GateState {
    running: bool,
    last_started: Option<Instant>,
    last_finished: Option<Instant>,
}

/// A location the person picked for a game being added, held here so the page never sees a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub path: std::path::PathBuf,
    pub program: bool,
}

/// Tauri state: at most one scan at a time, and the pending hand-added game location.
#[derive(Clone, Default)]
pub struct InstalledScanner {
    gate: Arc<Mutex<GateState>>,
    pick: Arc<Mutex<Option<Pick>>>,
}

pub struct ScanGuard {
    gate: Arc<Mutex<GateState>>,
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        let mut g = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        g.running = false;
        g.last_finished = Some(Instant::now());
    }
}

impl InstalledScanner {
    /// The slot for a scan at `now`, or `None` when one is running or an automatic one is too soon.
    pub fn begin(&self, trigger: Trigger, now: Instant) -> Option<ScanGuard> {
        let mut g = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let too_soon = trigger != Trigger::Manual && g.last_started.is_some_and(|t| now.saturating_duration_since(t) < AUTO_GAP);
        if g.running || too_soon {
            return None;
        }
        g.running = true;
        g.last_started = Some(now);
        Some(ScanGuard { gate: self.gate.clone() })
    }

    pub fn minutes_since_scan(&self, now: Instant) -> Option<u64> {
        let g = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        g.last_finished.map(|t| now.saturating_duration_since(t).as_secs() / 60)
    }

    pub fn set_pick(&self, pick: Option<Pick>) {
        *self.pick.lock().unwrap_or_else(|e| e.into_inner()) = pick;
    }

    pub fn take_pick(&self) -> Option<Pick> {
        self.pick.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

fn now_text() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// One scan against `conn`: read the launchers, tie installs to games, record the result.
pub fn run_scan(conn: &mut Connection, env: &Env, wiping: &Wiping) -> Result<(ScanSummary, store::Applied), String> {
    let lang = crate::repo::language(conn);
    let stopped = || (copy::refused_summary(lang, ScanOutcome::Stopped), store::Applied::default());
    if wiping.active() {
        return Ok(stopped());
    }
    let started = Instant::now();
    let scan = installed_scan::scan(env);
    let known = store::known_games(conn).map_err(|e| e.to_string())?;
    let first = match_installs(&known, &scan.found, &std::collections::HashMap::new());
    let settled = crate::choice::folder::settled(conn, &first.ambiguous).map_err(|e| e.to_string())?;
    let matching = match_installs(&known, &scan.found, &settled);
    crate::choice::folder::ask(conn, &matching.ambiguous).map_err(|e| e.to_string())?;
    if wiping.active() {
        return Ok(stopped());
    }
    let previous = store::load_installed(conn).map_err(|e| e.to_string())?;
    let hidden = hidden_appids(conn).map_err(|e| log::warn!("installed scan: could not read game kinds: {e}")).ok();
    let removable = scan.removable();
    let now = now_text();
    let mut applied = store::apply_scan_removing(conn, &matching.matched, &now, &removable).map_err(|e| e.to_string())?;
    store::feed_watcher_removing(conn, &matching.matched, &previous, hidden.as_ref(), &removable, &now).map_err(|e| e.to_string())?;
    match crate::emulators::sync_discovered_folders(conn, &env.paths) {
        Ok(added) if added > 0 => {
            applied.changed += added;
            match crate::emulators::scan(conn) {
                Ok(_) => crate::emulators::record_played_before(conn),
                Err(e) => log::warn!("emulated scan after folder discovery failed: {e}"),
            }
        }
        Ok(_) => {}
        Err(e) => log::warn!("emulator folder discovery failed: {e}"),
    }
    let mut by_source: Vec<(Source, u32)> = Vec::new();
    for install in &matching.matched {
        by_source.push((install.source, 1));
    }
    let names: Vec<String> = matching.unmatched.iter().map(|f| f.name.clone()).collect();
    let took_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let summary = copy::scan_summary(lang, &ScanIn { found: u32::try_from(scan.found.len()).unwrap_or(u32::MAX), matched_by_source: &by_source, unmatched: &names, took_ms });
    Ok((summary, applied))
}

fn build_env(conn: &Connection, state: &AppState) -> Result<Env, String> {
    let folders = store::list_folders(conn).map_err(|e| e.to_string())?;
    let prefix = crate::bridge::read_epic_wine_prefix(&state.repo_root).ok().flatten();
    let mut env = Env::from_process(prefix, folders);
    env.launchers = crate::launcher_places::load(conn).map_err(|e| e.to_string())?;
    Ok(env)
}

/// Opens the database (through `open`) only when no wipe is under way, then scans.
fn scan_unless_wiping(lang: moth_core::i18n::Lang, wiping: &Wiping, open: impl FnOnce() -> Result<(Connection, Env), String>) -> Result<(ScanSummary, store::Applied), String> {
    if wiping.active() {
        return Ok((copy::refused_summary(lang, ScanOutcome::Stopped), store::Applied::default()));
    }
    let (mut conn, env) = open()?;
    run_scan(&mut conn, &env, wiping)
}

/// Runs a scan if the gate allows, emits `installed-changed` when the list changed.
pub fn execute(app: &AppHandle, trigger: Trigger) -> ScanSummary {
    let (Some(state), Some(scanner), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<InstalledScanner>(), app.try_state::<Wiping>()) else {
        return copy::refused_summary(crate::steam_login_window::app_lang(app), ScanOutcome::Stopped);
    };
    let lang = crate::steam_login_window::app_lang(app);
    let Some(_guard) = scanner.begin(trigger, Instant::now()) else { return copy::refused_summary(lang, ScanOutcome::AlreadyRunning) };
    let result = scan_unless_wiping(lang, &wiping, || {
        let conn = state.open()?;
        let env = build_env(&conn, &state)?;
        Ok((conn, env))
    });
    let (summary, announce) = scan_outcome(lang, result, trigger);
    if announce {
        let _ = app.emit(crate::events::INSTALLED_CHANGED, ());
    }
    summary
}

/// The summary to answer with and whether `installed-changed` goes out: a changed list always, a manual scan even when nothing changed.
pub(crate) fn scan_outcome(lang: moth_core::i18n::Lang, result: Result<(ScanSummary, store::Applied), String>, trigger: Trigger) -> (ScanSummary, bool) {
    match result {
        Ok((summary, applied)) => (summary, applied.any() || trigger == Trigger::Manual),
        Err(e) => {
            log::warn!("installed scan failed: {e}");
            (ScanSummary { line: moth_core::i18n::tr(lang, "Moth couldn't look for installed games just now."), ..copy::refused_summary(lang, ScanOutcome::Stopped) }, false)
        }
    }
}

/// Starts a scan in the background; the result arrives as `installed-changed`.
pub fn request(app: &AppHandle, trigger: Trigger) {
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_job("installed_scan", move |_| {
        execute(&app, trigger);
    });
}

/// A scan shortly after launch, then one every ten minutes while Moth runs.
pub fn start_schedule(app: &AppHandle) {
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    let mut first = true;
    tasks.spawn_loop("installed_schedule", STARTUP_DELAY, TIMER_INTERVAL, move |_| {
        let trigger = if std::mem::take(&mut first) { Trigger::Startup } else { Trigger::Timer };
        execute(&app, trigger);
    });
}

/// Appids Moth keeps out of the Library (soundtracks, DLC, tools): never fed to the watcher, since a
/// DLC shares its game's folder.
fn hidden_appids(conn: &Connection) -> anyhow::Result<std::collections::HashSet<String>> {
    let user = crate::repo::current_user(conn)?;
    let prefs = crate::repo::load_prefs(conn, &user)?;
    let names = store::known_games(conn)?.into_iter().map(|g| (g.appid, g.name)).collect();
    Ok(crate::game_kinds::states(conn, &prefs, &names)?.into_iter().filter(|(_, k)| k.effective.hidden).map(|(a, _)| a).collect())
}

/// The installs that belong to games: soundtracks, DLC and tools Moth keeps out of the Library are
/// not counted, so "N found" agrees with the Library's Installed filter.
fn game_installs(conn: &Connection) -> anyhow::Result<Vec<(String, store::InstalledRow)>> {
    let user = crate::repo::current_user(conn)?;
    let prefs = crate::repo::load_prefs(conn, &user)?;
    let names = store::known_games(conn)?.into_iter().map(|g| (g.appid, g.name)).collect();
    let kinds = crate::game_kinds::states(conn, &prefs, &names)?;
    let mut rows: Vec<_> = store::load_installed(conn)?.into_iter().filter(|(appid, _)| !kinds.get(appid).is_some_and(|k| k.effective.hidden)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

fn counts_by_source(rows: &[(String, store::InstalledRow)]) -> Vec<(Source, u32)> {
    Source::ALL.iter().filter_map(|&s| Some((s, u32::try_from(rows.iter().filter(|(_, r)| r.source == s.id()).count()).ok()?)).filter(|(_, n)| *n > 0)).collect()
}

fn view(conn: &Connection, scanner: &InstalledScanner) -> Result<InstalledView, String> {
    let rows = game_installs(conn).map_err(|e| e.to_string())?;
    let by_source = counts_by_source(&rows);
    let folders = store::list_folders(conn).map_err(|e| e.to_string())?;
    Ok(copy::installed_view(crate::repo::language(conn), &ViewIn { installed: u32::try_from(rows.len()).unwrap_or(u32::MAX), by_source: &by_source, minutes_since_scan: scanner.minutes_since_scan(Instant::now()), folders: &folders }))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FolderChange {
    pub view: InstalledView,
    /// What the toast says; none when the dialog was closed.
    pub toast: Option<String>,
}

/// Looks for installed games now (Settings -> Tracking -> Scan now).
#[tauri::command]
pub async fn scan_installed(app: AppHandle) -> IpcResult<ScanSummary> {
    Ok(tauri::async_runtime::spawn_blocking(move || execute(&app, Trigger::Manual)).await.map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn get_game_folders(state: State<AppState>, scanner: State<InstalledScanner>) -> IpcResult<InstalledView> {
    Ok(view(&state.open()?, &scanner)?)
}

fn home() -> Option<String> {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok().filter(|h| !h.is_empty())
}

fn add_checked(conn: &Connection, chosen: &std::path::Path) -> Result<(String, bool), String> {
    let existing = store::list_folders(conn).map_err(|e| e.to_string())?;
    if existing.len() >= moth_core::installed::folders::MAX_FOLDERS {
        return Err(moth_core::installed::folders::Problem::TooMany.message_in(crate::repo::language(conn)));
    }
    let path = installed_scan::check_folder(chosen, home().as_deref()).map_err(|p| p.message_in(crate::repo::language(conn)))?;
    let added = store::add_folder(conn, &path, &now_text()).map_err(|e| e.to_string())?;
    Ok((path, added))
}

/// Opens the native folder dialog (the page never supplies a path) and adds the folder.
#[tauri::command]
pub async fn add_game_folder(app: AppHandle) -> IpcResult<FolderChange> {
    app.state::<Wiping>().check()?;
    let state = app.state::<AppState>();
    let scanner = app.state::<InstalledScanner>();
    let conn = state.open()?;
    let Some(picked) = crate::platform::pick_folder(&app) else { return Ok(FolderChange { view: view(&conn, &scanner)?, toast: None }) };
    let chosen = picked.into_path().map_err(|e| e.to_string())?;
    app.state::<Wiping>().check()?;
    let (path, added) = add_checked(&conn, &chosen)?;
    let label = moth_core::installed::folders::label(&path);
    if added {
        request(&app, Trigger::Manual);
    }
    let lang = crate::repo::language(&conn);
    let toast = if added { copy::folder_added(lang, &label) } else { copy::folder_known(lang, &label) };
    Ok(FolderChange { view: view(&conn, &scanner)?, toast: Some(toast) })
}

#[tauri::command]
pub async fn remove_game_folder(app: tauri::AppHandle, path: String) -> IpcResult<FolderChange> {
    crate::writer::run(&app, "remove_game_folder", move |app| remove_game_folder_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), path)).await
}

pub fn remove_game_folder_now(app: AppHandle, state: State<AppState>, scanner: State<InstalledScanner>, wiping: State<Wiping>, path: String) -> Result<FolderChange, String> {
    wiping.check()?;
    let conn = state.open()?;
    let removed = store::remove_folder(&conn, &path).map_err(|e| e.to_string())?;
    if removed {
        request(&app, Trigger::Manual);
    }
    let toast = removed.then(|| copy::folder_removed(crate::repo::language(&conn), &moth_core::installed::folders::label(&path)));
    Ok(FolderChange { view: view(&conn, &scanner)?, toast })
}


#[cfg(test)]
mod tests;
