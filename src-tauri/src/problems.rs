//! Problem reports, the app side (Phase 12e-2): Rust panics, a run marker that tells a crash from a
//! clean exit, problems the frontend and the watcher report, all under `logs/` next to
//! `watcher.log`. Nothing is sent: a report opens a pre-filled GitHub issue the person submits, or is
//! saved as a file. The rules live in `moth_core::problem_report`; see src-tauri/README.md "Problem reports".

use crate::ipc::IpcResult;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use moth_core::error_catalog::{self, CatalogKind, Source};
use moth_core::report_preview::{self, CrashOffer};
use moth_core::problem_report::{self as pr, CrashNote, HealthSnapshot, ProblemKind, ProblemRecord, RunMarker, ScrubContext};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tauri::State;

use crate::commands::AppState;

pub const PROBLEMS_FILE: &str = "problems.json";
pub const RUN_FILE: &str = "run.json";
/// The Privacy switch that lets Moth offer a report after a crash (on by default).
pub const OFFER_KEY: &str = "offer_crash_reports";

static LOGS: OnceLock<PathBuf> = OnceLock::new();
/// One writer at a time for the files below; a panic hook can run on any thread.
static WRITE: Mutex<()> = Mutex::new(());
static ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The crash found at start, until the person answers the offer.
static PENDING: Mutex<Option<CrashNote>> = Mutex::new(None);
/// The same crash, kept for the automatic reporter, which looks at it once after start.
static AUTO_CRASH: Mutex<Option<CrashNote>> = Mutex::new(None);
/// What the watcher found about focus and idle detection (its own thread owns both).
static DETECTION: Mutex<Option<(String, String)>> = Mutex::new(None);

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let value = serde_json::to_value(value).map_err(std::io::Error::other)?;
    crate::json_io::write_json(path, &value).map_err(std::io::Error::other)
}

pub(crate) fn logs() -> Option<&'static Path> {
    LOGS.get().map(PathBuf::as_path)
}

/// Points problem recording at `logs_dir` in background jobs where `start` did not run.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn attach_logs(logs_dir: PathBuf) {
    let _ = LOGS.set(logs_dir);
}

/// Adds one problem to `logs/problems.json`. Never fails the caller.
pub fn record_in(logs_dir: &Path, kind: ProblemKind, message: &str, detail: Option<&str>) {
    let _one = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    add_locked(logs_dir, kind, None, message, detail);
}

/// The body of `record_in`; the caller holds `WRITE`.
fn add_locked(logs_dir: &Path, kind: ProblemKind, catalog: Option<CatalogKind>, message: &str, detail: Option<&str>) {
    let path = logs_dir.join(PROBLEMS_FILE);
    let mut list: Vec<ProblemRecord> = read(&path);
    let home = home_dir();
    let ctx = ScrubContext { home: home.clone(), ..Default::default() };
    let message = pr::scrub(message, &ctx);
    let detail = detail.map(|d| pr::scrub(d, &ctx));
    match catalog {
        Some(c) => pr::add_catalog(&mut list, kind, c, detail.as_deref(), version(), &now()),
        None => pr::add(&mut list, kind, &message, detail.as_deref(), version(), &now()),
    };
    let _ = write(&path, &list);
}

/// Records a problem the error catalog knows, then lets the automatic reporter look at it.
pub fn record_catalog_in(logs_dir: &Path, kind: ProblemKind, catalog: CatalogKind, detail: Option<&str>) {
    let _one = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    add_locked(logs_dir, kind, Some(catalog), "", detail);
}

/// `record_catalog_in` for the app's own logs folder, once `start` has run.
pub fn record_catalog(kind: ProblemKind, catalog: CatalogKind, detail: Option<&str>) {
    if let Some(dir) = logs() {
        record_catalog_in(dir, kind, catalog, detail);
    }
    crate::reports::auto::notify(kind, Some(catalog), detail.unwrap_or_default());
}

/// A problem's cause went away. The Help list shows the row as fixed for a moment, then drops it.
/// `detail_starts` limits it to one store's problem. Never fails the caller.
pub fn mark_fixed(catalog: CatalogKind, detail_starts: Option<&str>) {
    let Some(dir) = logs() else { return };
    mark_fixed_in(dir, catalog, detail_starts);
}

pub(crate) fn mark_fixed_in(logs_dir: &Path, catalog: CatalogKind, detail_starts: Option<&str>) {
    let _one = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    let path = logs_dir.join(PROBLEMS_FILE);
    let mut list: Vec<ProblemRecord> = read(&path);
    if pr::mark_fixed(&mut list, catalog, detail_starts, &now()) {
        let _ = write(&path, &list);
    }
}

/// Reconciles an already-open catalog notice without creating or reopening one when none is open,
/// and without touching `problems.json` when the open notice already names one of `keep_details`.
pub(crate) fn reconcile_open_catalog_in(logs_dir: &Path, catalog: CatalogKind, keep_details: &[String]) {
    let _one = WRITE.lock().unwrap_or_else(|p| p.into_inner());
    let path = logs_dir.join(PROBLEMS_FILE);
    let mut list: Vec<ProblemRecord> = read(&path);
    let Some(open) = list.iter_mut().find(|r| r.catalog == Some(catalog) && r.fixed_at.is_none()) else {
        return;
    };
    if keep_details.is_empty() {
        open.fixed_at = Some(now());
        let _ = write(&path, &list);
        return;
    }
    let home = home_dir();
    let ctx = ScrubContext { home, ..Default::default() };
    let scrubbed: Vec<String> = keep_details.iter().map(|d| pr::scrub(d, &ctx)).collect();
    if open.detail.as_deref().is_some_and(|cur| scrubbed.iter().any(|k| k == cur)) {
        return;
    }
    open.detail = scrubbed.into_iter().next().filter(|d| !d.is_empty());
    let _ = write(&path, &list);
}

/// Records a failure text only when it matches a catalog kind; anything else is left to the log.
pub fn record_known(kind: ProblemKind, message: &str, source: Source) {
    if let Some(c) = error_catalog::classify(message, source) {
        record_catalog(kind, c, Some(message));
    }
}

/// Records a failure text: as its catalog kind when the text matches one for this source, else as
/// the plain message.
pub fn record_classified(kind: ProblemKind, message: &str, source: Source) {
    match error_catalog::classify(message, source) {
        Some(c) => record_catalog(kind, c, Some(message)),
        None => record(kind, message, None),
    }
}

/// Where a panic is written when `WRITE` is already taken (a panic inside a section that holds it).
const PANIC_FALLBACK: &str = "panic-pending.jsonl";

/// A panic from the hook. It must never wait for `WRITE`: the panicking thread may be the one holding it.
/// When the lock is free the panic is recorded as usual; otherwise one line is appended to a side file
/// that the next start (or `record_in`'s caller) folds into `problems.json`.
fn record_panic_in(logs_dir: &Path, message: &str, detail: &str) {
    use std::io::Write;
    match WRITE.try_lock() {
        Ok(_one) => return add_locked(logs_dir, ProblemKind::Panic, None, message, Some(detail)),
        Err(std::sync::TryLockError::Poisoned(p)) => {
            let _one = p.into_inner();
            return add_locked(logs_dir, ProblemKind::Panic, None, message, Some(detail));
        }
        Err(std::sync::TryLockError::WouldBlock) => {}
    }
    let line = serde_json::json!({"message": message, "detail": detail}).to_string();
    let _ = std::fs::create_dir_all(logs_dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(logs_dir.join(PANIC_FALLBACK)) {
        let _ = writeln!(f, "{line}");
    }
}

/// Folds the side file's panics into `problems.json`.
fn adopt_fallback(logs_dir: &Path) {
    let path = logs_dir.join(PANIC_FALLBACK);
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    for line in text.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            let (m, d) = (v["message"].as_str().unwrap_or("panic"), v["detail"].as_str());
            record_in(logs_dir, ProblemKind::Panic, m, d);
        }
    }
    let _ = std::fs::remove_file(path);
}

/// `record_in` for the app's own logs folder, once `start` has run.
pub fn record(kind: ProblemKind, message: &str, detail: Option<&str>) {
    if let Some(dir) = logs() {
        record_in(dir, kind, message, detail);
    }
    crate::reports::auto::notify(kind, None, message);
}

fn home_dir() -> Option<String> {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok().filter(|h| !h.is_empty())
}

fn user_name() -> Option<String> {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok().filter(|u| !u.is_empty())
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".to_string());
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = trace.lines().filter(|l| l.contains("moth")).take(12).collect();
        let detail = format!("at {location} on thread {thread}\n{}", frames.join("\n"));
        if let Some(dir) = logs() {
            record_panic_in(dir, &message, &detail);
        }
        previous(info);
    }));
}

fn boot_time() -> u64 {
    sysinfo::System::boot_time().unwrap_or(0)
}

/// Startup: remembers the logs folder, installs the panic hook, and checks whether the last run
/// closed. A crash in this same computer session becomes an offer; one before a restart is not.
pub fn start(logs_dir: PathBuf) {
    let _ = LOGS.set(logs_dir.clone());
    install_panic_hook();
    adopt_fallback(&logs_dir);
    if !crate::platform::DESKTOP_LOOPS {
        return;
    }
    let marker_path = logs_dir.join(RUN_FILE);
    let previous: Option<RunMarker> = std::fs::read_to_string(&marker_path).ok().and_then(|t| serde_json::from_str(&t).ok());
    if let Some(marker) = previous {
        let problems: Vec<ProblemRecord> = read(&logs_dir.join(PROBLEMS_FILE));
        if let Some(note) = pr::left_behind(&marker, boot_time(), &problems) {
            if note.panic.is_none() {
                record_in(&logs_dir, ProblemKind::UncleanExit, moth_core::i18n::i18n_key("The last run did not close properly."), Some(&format!("started {} on version {}, last alive {}", marker.started_at, marker.version, marker.last_alive.as_deref().unwrap_or("unknown"))));
            }
            if !cfg!(debug_assertions) {
                *AUTO_CRASH.lock().unwrap_or_else(|p| p.into_inner()) = Some(note.clone());
                *PENDING.lock().unwrap_or_else(|p| p.into_inner()) = Some(note);
            }
        }
    }
    let marker = RunMarker { started_at: now(), version: version().to_string(), boot_time: boot_time(), last_alive: Some(now()) };
    let _ = write(&marker_path, &marker);
    std::thread::Builder::new()
        .name("run-heartbeat".into())
        .spawn(move || heartbeat(marker_path, marker))
        .ok();
}

/// Rewrites the marker each minute while the run lives; a clean exit sets `ENDED` under the write lock, so the loop
/// stops writing as soon as the run is over (and writes the marker again if something else deleted it).
fn heartbeat(path: PathBuf, mut marker: RunMarker) {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        marker.last_alive = Some(now());
        let _guard = WRITE.lock().unwrap_or_else(|p| p.into_inner());
        if ENDED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _ = write(&path, &marker);
    }
}

/// A clean exit: the marker goes, so the next start knows this run closed.
pub fn end() {
    if let Some(dir) = logs() {
        let _guard = WRITE.lock().unwrap_or_else(|p| p.into_inner());
        ENDED.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_file(dir.join(RUN_FILE));
    }
}

/// What the watcher said at start about focus and idle detection, if it has started.
pub fn detection() -> Option<(String, String)> {
    DETECTION.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// The watcher says once at start what focus and idle detection can do here.
pub fn publish_detection(focus: String, idle: String) {
    *DETECTION.lock().unwrap_or_else(|p| p.into_inner()) = Some((focus, idle));
}

fn session_kind() -> String {
    if cfg!(windows) {
        return "windows".into();
    }
    if cfg!(target_os = "macos") {
        return "macos".into();
    }
    std::env::var("XDG_SESSION_TYPE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| if std::env::var_os("WAYLAND_DISPLAY").is_some() { "wayland".into() } else { "x11".into() })
}

fn watcher_line() -> String {
    watcher_line_of(&crate::watch_health::current())
}

fn watcher_line_of(h: &moth_core::watcher_health::WatcherHealth) -> String {
    let state = format!("{:?}", h.state).to_lowercase();
    let restarts = if h.restarts == 0 { String::new() } else { format!(", {} restarts", h.restarts) };
    let failures = h.status_file_failures.map(|n| format!(", status_file_failures={n}")).unwrap_or_default();
    let error = h.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default();
    format!("{state}{restarts}{failures}{error}")
}

/// The install's state right now.
pub fn snapshot(state: &AppState) -> anyhow::Result<HealthSnapshot> {
    let conn = state.open().map_err(anyhow::Error::msg)?;
    let uuid = crate::repo::current_user(&conn)?;
    let toggles = crate::repo::load_settings_toggles(&conn, &uuid)?;
    let values = crate::repo::load_settings_values(&conn, &uuid)?;
    let world = crate::library::World::shared(&conn, &state.data_dir)?;
    let c = crate::settings::connections(&state.repo_root, &state.data_dir);
    let stores: Vec<String> = [("steam", c.steam), ("gog", c.gog), ("epic", c.epic), ("itch", c.itch), ("xbox", c.xbox)].into_iter().filter(|(_, on)| *on).map(|(id, _)| id.to_string()).collect();
    let (focus, idle) = DETECTION.lock().unwrap_or_else(|p| p.into_inner()).clone().unwrap_or_else(|| ("recording hasn't started yet".into(), "recording hasn't started yet".into()));
    let about = crate::build_info::about_in();
    let display = moth_core::settings_view::display_prefs(&toggles, &values);
    Ok(HealthSnapshot {
        day: chrono::Local::now().format("%Y-%m-%d").to_string(),
        version: about.version,
        build: moth_core::build_stamp::label(&about.build),
        os: sysinfo::System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.to_string()),
        session: session_kind(),
        desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        webview: tauri::webview_version().unwrap_or_else(|_| "unknown".into()),
        detect_games: toggles.get("detect_games").copied().unwrap_or(false),
        focus,
        idle,
        watcher: watcher_line(),
        stores,
        games: world.cards.iter().filter(|c| c.ownership != "wishlist" && !c.not_game).count() as u32,
        sessions: world.sessions.iter().filter(|s| s.minutes.unwrap_or(0.0) > 0.0).count() as u32,
        screen: display.screen,
        text_scale: display.text_scale.to_string(),
        effects: values.get("effects").cloned().unwrap_or_else(|| "auto".into()),
        reduce_motion: display.reduce_motion,
        button_prompts: display.button_prompts,
    })
}

pub(crate) fn scrub_context(state: &AppState) -> ScrubContext {
    let mut ctx = ScrubContext { home: home_dir(), user: user_name(), ..Default::default() };
    if let Ok(conn) = state.open() {
        if let Ok(world) = crate::library::World::shared(&conn, &state.data_dir) {
            for card in &world.cards {
                ctx.names.push(card.name.clone());
                ctx.ids.push(card.appid.clone());
            }
        }
        let mut stmt = conn.prepare("SELECT external_id FROM linked_accounts UNION SELECT display_name FROM profiles WHERE display_name IS NOT NULL");
        if let Ok(stmt) = stmt.as_mut() {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                ctx.accounts.extend(rows.flatten());
            }
        }
    }
    ctx
}

/// Problems recorded in the last 30 days.
pub(crate) fn recent(logs_dir: &Path) -> Vec<ProblemRecord> {
    let since = (chrono::Utc::now() - chrono::Duration::days(30)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let list: Vec<ProblemRecord> = read(&logs_dir.join(PROBLEMS_FILE));
    pr::since(&list, &since).into_iter().cloned().collect()
}

pub(crate) fn take_auto_crash() -> Option<CrashNote> {
    AUTO_CRASH.lock().unwrap_or_else(|p| p.into_inner()).take()
}

pub(crate) fn pending() -> Option<CrashNote> {
    PENDING.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Problems recorded in the last 30 days, for the Settings Help line.
pub fn recent_count(logs_dir: &Path) -> u32 {
    let since = (chrono::Utc::now() - chrono::Duration::days(30)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let list: Vec<ProblemRecord> = read(&logs_dir.join(PROBLEMS_FILE));
    pr::since(&list, &since).len() as u32
}

/// The logs folder: the one `start` set, else the app root's.
pub fn logs_dir_for(repo_root: &Path) -> PathBuf {
    logs().map(Path::to_path_buf).unwrap_or_else(|| repo_root.join("logs"))
}

/// A problem the frontend saw: a window error, an unhandled rejection, a screen that failed to draw.
#[tauri::command(async)]
pub fn record_problem(message: String, detail: Option<String>) {
    record(ProblemKind::Frontend, &message, detail.as_deref());
}

/// The crash offer for this start, if the last run crashed and offers are on.
#[tauri::command(async)]
pub fn get_crash_offer(state: State<AppState>) -> Option<CrashOffer> {
    pending()?;
    let offers_on = state.open().ok().and_then(|c| crate::repo::current_user(&c).and_then(|u| crate::repo::load_settings_toggles(&c, &u)).ok()).and_then(|t| t.get(OFFER_KEY).copied()).unwrap_or(true);
    if !offers_on {
        return None;
    }
    Some(report_preview::crash_offer(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()))
}

/// The crash offer was answered; `never` turns future offers off.
#[tauri::command(async)]
pub fn answer_crash_offer(state: State<AppState>, never: bool) -> IpcResult<()> {
    *PENDING.lock().unwrap_or_else(|p| p.into_inner()) = None;
    if never {
        let conn = state.open()?;
        let uuid = crate::repo::current_user(&conn).map_err(|e| e.to_string())?;
        crate::repo::set_settings_toggle(&conn, &uuid, OFFER_KEY, false).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_feature_request(state: State<AppState>) -> IpcResult<()> {
    let health = snapshot(&state).unwrap_or_default();
    Ok(crate::outer_env::open_url(&pr::feature_url(&health))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_degraded_watcher_says_why_in_the_report_line() {
        use moth_core::watcher_health::{WatcherHealth, WatcherState};
        let degraded = WatcherHealth { state: WatcherState::Failed, error: None, retry_in_secs: None, restarts: 2, status_file_failures: Some(7) };
        assert_eq!(watcher_line_of(&degraded), "failed, 2 restarts, status_file_failures=7");
        let down = WatcherHealth { state: WatcherState::Failed, error: Some("x".into()), retry_in_secs: Some(5), restarts: 0, status_file_failures: None };
        assert_eq!(watcher_line_of(&down), "failed (x)");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-problems-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn problems_are_grouped_in_the_file_and_the_home_folder_never_reaches_it() {
        let dir = scratch("record");
        let home = home_dir().unwrap_or_else(|| "/home/someone".into());
        record_in(&dir, ProblemKind::Frontend, &format!("could not read {home}/.config/moth/x.json"), None);
        record_in(&dir, ProblemKind::Frontend, &format!("could not read {home}/.config/moth/x.json"), None);
        let list: Vec<ProblemRecord> = read(&dir.join(PROBLEMS_FILE));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].count, 2);
        assert!(!list[0].message.contains(&home) && list[0].message.contains("~/.config/moth/x.json"), "{}", list[0].message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_panic_while_the_write_lock_is_held_does_not_deadlock_and_is_kept() {
        let dir = scratch("panic");
        let (tx, rx) = std::sync::mpsc::channel();
        let d = dir.clone();
        std::thread::spawn(move || {
            let held = WRITE.lock().unwrap_or_else(|p| p.into_inner());
            record_panic_in(&d, "boom", "at x.rs:1");
            drop(held);
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the panic hook waited on its own thread's lock");
        assert!(dir.join(PANIC_FALLBACK).is_file());
        adopt_fallback(&dir);
        let list: Vec<ProblemRecord> = read(&dir.join(PROBLEMS_FILE));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].message, "boom");
        assert!(!dir.join(PANIC_FALLBACK).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fixed_problem_is_marked_in_the_file_and_a_new_one_clears_the_mark() {
        let dir = scratch("fixed");
        record_catalog_in(&dir, ProblemKind::Sync, CatalogKind::StoreLoginExpired, Some("epic sync failed: sign in again"));
        mark_fixed_in(&dir, CatalogKind::StoreLoginExpired, Some("steam"));
        assert!(read::<Vec<ProblemRecord>>(&dir.join(PROBLEMS_FILE))[0].fixed_at.is_none());
        mark_fixed_in(&dir, CatalogKind::StoreLoginExpired, Some("epic"));
        assert!(read::<Vec<ProblemRecord>>(&dir.join(PROBLEMS_FILE))[0].fixed_at.is_some());
        record_catalog_in(&dir, ProblemKind::Sync, CatalogKind::StoreLoginExpired, Some("epic sync failed: again"));
        assert!(read::<Vec<ProblemRecord>>(&dir.join(PROBLEMS_FILE))[0].fixed_at.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
