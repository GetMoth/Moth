use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::Connection;
use uuid::Uuid;

use moth_core::process_match::{game_cpu_scores, known_dirs, pid_appid_map, resolve_running_matches, unrecognized_keys, with_launched_pids, ProcessList};

use crate::{bridge, repo};

use super::chores::{announce_day_change, check_daily_wishlist_alerts, launchers_or_note, mark_ran_once_a_day, Throttle, LAUNCHER_SCAN_EVERY};
use super::debug::{OpenSessionView, RunningMatch, UnrecognizedProc, WatchDebug, WatchSnapshot};
use super::matching::{focused_appid, matched_games, process_cpu_and_parents, process_lists, refresh_processes, with_emulator_files, Procs};
use super::session::{alive_for_recovery, detection_allowed, launched_session_runs, merged_running, previous_heartbeat, write_heartbeat, PollSettings};
use super::session::{drop_awaiting_matches, drop_awaiting_pids};
use super::handle::sleep_checking_stop;
use super::POLL_SECONDS;

/// Polls in a row that may fail before the watcher gives up and lets the supervisor restart it
/// with a fresh database connection.
pub(super) const MAX_POLL_FAILURES: u32 = 3;

/// What one watcher run carries from poll to poll.
pub(super) struct Watcher<'a> {
    conn: Connection,
    data_dir: &'a Path,
    repo_root: &'a Path,
    idle: crate::idle::IdleMonitor,
    focus: Box<dyn crate::focus::FocusBackend>,
    focus_ok: bool,
    debug: &'a WatchDebug,
    app_handle: Option<&'a tauri::AppHandle>,
    sys: Procs,
    last_alert_check_date: Option<String>,
    last_ran_mark: Option<String>,
    last_day: Option<String>,
    last_wishlist_stamp: Option<String>,
    last_launcher_error: Option<String>,
    /// When the previous poll ran, so a long gap (sleep) ends the session at the last poll.
    last_poll: Option<chrono::DateTime<chrono::Utc>>,
    roots: GameRootsCache,
    launcher_sync: Throttle,
}

/// `game_roots` from config.json, read again only when the file's modified time changes.
#[derive(Default)]
pub(super) struct GameRootsCache(Mutex<Option<(Option<std::time::SystemTime>, Vec<String>)>>, Mutex<Option<String>>);

impl GameRootsCache {
    /// The roots for this poll, never an error: an unreadable config.json (half-written, a bad edit)
    /// keeps the last good roots (none before there was one) and is noted once per distinct message.
    fn get_or_last_good(&self, repo_root: &Path, debug: &WatchDebug) -> Vec<String> {
        match self.get(repo_root) {
            Ok(roots) => {
                *self.1.lock().unwrap_or_else(|e| e.into_inner()) = None;
                roots
            }
            Err(e) => {
                let text = format!("{e:#}");
                let mut noted = self.1.lock().unwrap_or_else(|e| e.into_inner());
                if noted.as_deref() != Some(text.as_str()) {
                    debug.log_line(format!("could not read config.json, using the last good game folders: {text}"));
                    *noted = Some(text);
                }
                self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, roots)| roots.clone()).unwrap_or_default()
            }
        }
    }

    fn get(&self, repo_root: &Path) -> anyhow::Result<Vec<String>> {
        let modified = std::fs::metadata(crate::paths::config_path(repo_root)).and_then(|m| m.modified()).ok();
        let mut cached = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((seen, roots)) = cached.as_ref() {
            if modified.is_some() && *seen == modified {
                return Ok(roots.clone());
            }
        }
        let roots = bridge::read_game_roots(repo_root)?;
        *cached = Some((modified, roots.clone()));
        Ok(roots)
    }
}

pub(super) fn run(db_path: &Path, data_dir: &Path, repo_root: &Path, stop: &AtomicBool, debug: &WatchDebug, app_handle: Option<&tauri::AppHandle>) -> anyhow::Result<()> {
    let mut w = Watcher::start(db_path, data_dir, repo_root, debug, app_handle)?;
    let mut failures = 0u32;
    while !stop.load(Ordering::SeqCst) {
        match w.iteration() {
            Ok(()) => {
                failures = 0;
                debug.mark_running_or_degraded();
            }
            Err(e) => {
                failures += 1;
                debug.log_line(format!("poll failed ({failures}/{MAX_POLL_FAILURES}): {e:#}"));
                if failures >= MAX_POLL_FAILURES {
                    return Err(e.context("polling kept failing"));
                }
            }
        }
        sleep_checking_stop(stop, Duration::from_secs(POLL_SECONDS));
    }
    w.finish()
}

impl<'a> Watcher<'a> {
    fn start(db_path: &Path, data_dir: &'a Path, repo_root: &'a Path, debug: &'a WatchDebug, app_handle: Option<&'a tauri::AppHandle>) -> anyhow::Result<Self> {
        let mut conn = crate::db::open(db_path)?;
        let mut last_launcher_error = None;
        launchers_or_note(&mut conn, repo_root, debug, &mut last_launcher_error);
        let idle = crate::idle::IdleMonitor::start();
        let mut launcher_sync = Throttle::new(LAUNCHER_SCAN_EVERY);
        launcher_sync.due(std::time::Instant::now());
        let focus = crate::focus::backend();
        let (focus_ok, focus_reason) = focus.status();
        crate::problems::publish_detection(format!("{} ({focus_reason})", if focus_ok { "on" } else { "off" }), idle.describe());
        debug.log_line(format!("polling every {POLL_SECONDS}s; focus tracking {} ({focus_reason}); idle {}", if focus_ok { "on" } else { "off" }, idle.describe()));

        let mut sys = Procs::default();
        let snapshot_at = std::time::Instant::now();
        refresh_processes(&mut sys);
        crate::launcher::forget_finished(&sys, snapshot_at);
        let last_heartbeat = previous_heartbeat(data_dir, debug);
        let matched: Vec<String> = matched_games(&conn, &sys)?.into_keys().collect();
        crate::live::recover_after_crash_with(&conn, data_dir, || alive_for_recovery(matched, crate::launcher::running_now(), crate::launcher::awaiting()), chrono::Utc::now(), last_heartbeat)?;
        crate::remote_play::recover(&conn, &sys, app_handle);
        Ok(Watcher { conn, data_dir, repo_root, idle, focus, focus_ok, debug, app_handle, sys, last_alert_check_date: None, last_ran_mark: None, last_day: None, last_wishlist_stamp: None, last_launcher_error, last_poll: None, roots: GameRootsCache::default(), launcher_sync })
    }

    fn iteration(&mut self) -> anyhow::Result<()> {
        let today_str = chrono::Local::now().date_naive().to_string();
        mark_ran_once_a_day(&self.conn, &today_str, &mut self.last_ran_mark);
        super::chores::stamp_wishlist_days_once_a_day(&self.conn, &today_str, &mut self.last_wishlist_stamp);
        announce_day_change(self.app_handle, &mut self.last_day, &today_str);
        self.last_alert_check_date = check_daily_wishlist_alerts(&self.conn, self.data_dir, self.app_handle, &today_str, self.last_alert_check_date.take());
        if self.launcher_sync.due(std::time::Instant::now()) {
            launchers_or_note(&mut self.conn, self.repo_root, self.debug, &mut self.last_launcher_error);
        }
        let snapshot_at = std::time::Instant::now();
        if !refresh_processes(&mut self.sys) {
            return Ok(());
        }
        let now = chrono::Utc::now();
        let gap_secs = self.last_poll.map(|p| (now - p).num_milliseconds() as f64 / 1000.0);
        Poller { conn: &self.conn, data_dir: self.data_dir, repo_root: self.repo_root, idle: &self.idle, focus: self.focus.as_ref(), focus_ok: self.focus_ok, debug: self.debug, app_handle: self.app_handle, gap_secs, roots: &self.roots }.poll(&self.sys, snapshot_at)?;
        self.last_poll = Some(now);
        Ok(())
    }

    fn finish(self) -> anyhow::Result<()> {
        let Watcher { conn, data_dir, debug, app_handle, .. } = self;
        debug.log_line("stopping; ending the live session");
        let state = crate::live::end_for_watcher_exit(&conn, data_dir, chrono::Utc::now())?;
        crate::live::notify_changed(app_handle, &state);
        let open: Vec<(String, String)> = state.live.iter().map(|l| (l.appid.clone(), l.start.to_rfc3339())).collect();
        bridge::write_watch_status(data_dir, &chrono::Utc::now().to_rfc3339(), std::process::id(), &open)?;
        Ok(())
    }
}

pub(super) struct Poller<'a> {
    conn: &'a Connection,
    data_dir: &'a Path,
    repo_root: &'a Path,
    idle: &'a crate::idle::IdleMonitor,
    focus: &'a dyn crate::focus::FocusBackend,
    focus_ok: bool,
    debug: &'a WatchDebug,
    app_handle: Option<&'a tauri::AppHandle>,
    gap_secs: Option<f64>,
    roots: &'a GameRootsCache,
}

/// One tick under the live lock. The games Moth started are read again inside it: a Play whose start
/// landed after the poll's first look but whose session is already recorded must not be ended as
/// "gone". `obs.running` holds the games found by name; the started ones are added here.
fn tick_now(conn: &Connection, now: chrono::DateTime<chrono::Utc>, obs: &moth_core::live::Observation, launched_now: impl FnOnce() -> Vec<String>) -> anyhow::Result<(moth_core::live::TickOutcome, moth_core::live::LiveState)> {
    crate::live::with_state_ending(conn, |s| {
        let launched = launched_now();
        let running = merged_running(obs.running, &launched);
        let obs = moth_core::live::Observation { running: &running, launched: &launched, ..obs.clone() };
        let outcome = s.tick(now, &obs, Uuid::new_v4().to_string());
        let ended = outcome.ended.clone();
        (outcome, ended)
    })
}

struct Library {
    registered: HashMap<String, String>,
    exe_paths: HashMap<String, String>,
    game_dirs: HashMap<String, String>,
    game_roots: Vec<String>,
}

struct Seen {
    everything: ProcessList,
    processes: ProcessList,
    detect_games: bool,
    running_matches: HashMap<String, String>,
    detected: Vec<String>,
    running: Vec<String>,
}

struct Credit {
    real_focus: Option<String>,
    tie_break: Option<String>,
    cpu_scores: Vec<(String, f32)>,
    focused: Option<String>,
    preferred: Option<String>,
}

struct Ticked {
    outcome: moth_core::live::TickOutcome,
    state: moth_core::live::LiveState,
    idle_secs: Option<f64>,
    idle_limit_secs: f64,
}

impl Poller<'_> {
    /// One watcher poll: what's running, the live session's next step, and the
    /// status the UI and debug console read.
    fn poll(&self, sys: &Procs, snapshot_at: std::time::Instant) -> anyhow::Result<()> {
        self.save_waiting_sessions()?;
        let settings = PollSettings::read(self.conn);
        let library = self.read_library()?;
        let seen = self.look(sys, snapshot_at, &library, &settings);
        let before = crate::live::read_state(self.conn)?;
        let pending_keys = self.note_unrecognized(&library, &seen, &before)?;
        let credit = self.credit(sys, &library, &seen, &before);
        let ticked = self.tick(&seen, &credit, &settings)?;
        self.after_tick(sys, &seen, &credit, &ticked, &before)?;
        self.publish(&library, seen, pending_keys, credit, &ticked.state);
        Ok(())
    }

    fn save_waiting_sessions(&self) -> anyhow::Result<()> {
        if crate::live::save_pending(self.conn)? > 0 {
            self.debug.log_line("saved a finished session that was waiting to be written");
        }
        Ok(())
    }

    fn read_library(&self) -> anyhow::Result<Library> {
        let registered = repo::load_exe_paths(self.conn)?;
        let exe_paths = with_emulator_files(self.conn, registered.clone())?;
        let game_dirs = repo::load_game_dirs(self.conn)?;
        let game_roots = self.roots.get_or_last_good(self.repo_root, self.debug);
        Ok(Library { registered, exe_paths, game_dirs, game_roots })
    }

    fn look(&self, sys: &Procs, snapshot_at: std::time::Instant, library: &Library, settings: &PollSettings) -> Seen {
        let trusted: Vec<String> = library.game_dirs.iter().filter(|(appid, _)| appid.starts_with("local:")).map(|(_, dir)| dir.clone()).collect();
        let (everything, processes) = process_lists(sys, settings.track_other_accounts, &trusted);
        let detect_games = settings.detect_games;
        let mut running_matches = if detect_games { resolve_running_matches(&library.exe_paths, &library.game_dirs, &processes) } else { HashMap::new() };
        self.start_newly_running(sys);
        drop_awaiting_matches(&mut running_matches, &crate::launcher::awaiting());
        let detected: Vec<String> = running_matches.keys().cloned().collect();
        // Games Moth started itself (Phase 14) are running while anything they started runs, whatever
        // their process is called.
        crate::launcher::forget_finished(sys, snapshot_at);
        let running = merged_running(&detected, &crate::launcher::running_now());
        Seen { everything, processes, detect_games, running_matches, detected, running }
    }

    fn start_newly_running(&self, sys: &Procs) {
        for appid in crate::launcher::newly_running(sys) {
            self.debug.log_line(format!("the game's own process appeared: {appid}"));
            if let Err(e) = crate::live::apply(self.conn, self.data_dir, self.app_handle, crate::live::Action::StartLaunched(appid)) {
                self.debug.log_line(format!("could not start the session: {e:#}"));
            }
        }
    }

    fn note_unrecognized(&self, library: &Library, seen: &Seen, before: &moth_core::live::LiveState) -> anyhow::Result<HashMap<String, String>> {
        let known_dirs = known_dirs(&library.registered, &library.game_dirs);
        let pending_keys = unrecognized_keys(&seen.everything, &known_dirs, &library.game_roots);
        if detection_allowed(seen.detect_games, before, chrono::Utc::now()) {
            crate::pending_matches::record_sightings(self.conn, &pending_keys, POLL_SECONDS as f64 / 60.0, chrono::Utc::now())?;
        }
        Ok(pending_keys)
    }

    fn credit(&self, sys: &Procs, library: &Library, seen: &Seen, before: &moth_core::live::LiveState) -> Credit {
        let running = &seen.running;
        let mut pid_appid = pid_appid_map(&library.exe_paths, &library.game_dirs, &seen.processes);
        drop_awaiting_pids(&mut pid_appid, &crate::launcher::awaiting());
        if running.len() > 1 {
            pid_appid = with_launched_pids(pid_appid, crate::launcher::pid_owners(sys));
        }
        let real_focus = if self.focus_ok && running.len() > 1 { self.focus.active_pid().and_then(|p| focused_appid(sys, p, &pid_appid)).filter(|a| running.contains(a)) } else { None };
        let keeps_launched = real_focus.is_none() && launched_session_runs(before, running);
        let (tie_break, cpu_scores) = if real_focus.is_none() && running.len() > 1 && !keeps_launched {
            let (pid_cpu, pid_parent) = process_cpu_and_parents(sys);
            let scores = game_cpu_scores(running, &pid_cpu, &pid_parent, &pid_appid);
            (moth_core::live_busy::busiest_game(&scores), scores)
        } else {
            (None, Vec::new())
        };
        let focused = real_focus.clone().or_else(|| tie_break.clone());
        let preferred = if focused.is_none() { crate::choice_several::preferred(self.conn, running) } else { None };
        Credit { real_focus, tie_break, cpu_scores, focused, preferred }
    }

    fn tick(&self, seen: &Seen, credit: &Credit, settings: &PollSettings) -> anyhow::Result<Ticked> {
        let obs = moth_core::live::Observation { running: &seen.detected, focused: credit.focused.as_deref(), focus_from_window: credit.real_focus.is_some(), idle_secs: self.idle.idle_secs(), idle_limit_secs: settings.idle_limit_secs, detect_games: seen.detect_games, launched: &[], gap_secs: self.gap_secs, preferred: credit.preferred.as_deref() };
        let (outcome, state) = tick_now(self.conn, chrono::Utc::now(), &obs, crate::launcher::running_now)?;
        Ok(Ticked { outcome, state, idle_secs: obs.idle_secs, idle_limit_secs: obs.idle_limit_secs })
    }

    fn after_tick(&self, sys: &Procs, seen: &Seen, credit: &Credit, ticked: &Ticked, before: &moth_core::live::LiveState) -> anyhow::Result<()> {
        let Poller { conn, data_dir, debug, app_handle, .. } = *self;
        let Ticked { outcome, state, .. } = ticked;
        for e in &outcome.ended {
            debug.log_line(format!("ended: {} after {}s ({:?}{})", e.appid, e.played_secs.round(), e.reason, if e.kept { "" } else { ", too short to save" }));
            crate::live::persist_ended(conn, e)?;
            if let Err(err) = crate::choice_gap::after_end(conn, e, chrono::Utc::now()) {
                log::warn!("watch: the idle or sleep gap was not dealt with: {err:#}");
            }
            crate::save_backups::after_session(conn, data_dir, e);
        }
        if let Some(appid) = &outcome.started {
            debug.log_line(format!("started: {appid}"));
            if credit.preferred.as_deref() == Some(appid.as_str()) {
                crate::choice_several::journal_pick(conn, appid, chrono::Utc::now());
            }
        }
        crate::choice_several::settle(conn, &outcome.undecided, chrono::Utc::now());
        crate::times_up::check(conn, data_dir, app_handle, state);
        // Console streaming apps: time on the console, asked about at the end (Phase 15a).
        crate::remote_play::poll(conn, sys, app_handle, detection_allowed(seen.detect_games, state, chrono::Utc::now()));
        if state.idle_blocked != before.idle_blocked {
            log::info!("watch idle crossing blocked={:?} idle_secs={} limit_secs={}", state.idle_blocked, ticked.idle_secs.map_or(-1.0, f64::round), ticked.idle_limit_secs.round());
        }
        if state.live != before.live || state.idle_blocked != before.idle_blocked || state.detection_paused_until != before.detection_paused_until {
            crate::live::notify_changed(app_handle, state);
        }
        Ok(())
    }

    fn publish(&self, library: &Library, seen: Seen, pending_keys: HashMap<String, String>, credit: Credit, state: &moth_core::live::LiveState) {
        let open: Vec<(String, String)> = state.live.iter().map(|l| (l.appid.clone(), l.start.to_rfc3339())).collect();
        write_heartbeat(self.data_dir, self.debug, &open);
        self.debug.set_snapshot(WatchSnapshot {
            last_poll: chrono::Utc::now().to_rfc3339(),
            focus_backend_ok: self.focus_ok,
            focus_backend_reason: self.focus.status().1,
            process_count: seen.processes.len(),
            tracked_count: library.exe_paths.len() + library.game_dirs.len(),
            running: seen.running_matches.iter().map(|(appid, cmdline)| RunningMatch { appid: appid.clone(), cmdline: cmdline.clone() }).collect(),
            unrecognized: pending_keys.iter().map(|(key, cmdline)| UnrecognizedProc { key: key.clone(), cmdline: cmdline.clone() }).collect(),
            open_sessions: open.into_iter().map(|(appid, started_at)| OpenSessionView { appid, started_at }).collect(),
            focused_appid: credit.real_focus,
            tie_break: credit.tie_break,
            cpu_scores: credit.cpu_scores,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::test_support::{emu_db, running_for, scratch_dir};

    struct CountingFocus(std::sync::atomic::AtomicUsize);

    impl crate::focus::FocusBackend for CountingFocus {
        fn status(&self) -> (bool, String) {
            (true, "counting".into())
        }
        fn active_pid(&self) -> Option<i32> {
            self.0.fetch_add(1, Ordering::SeqCst);
            None
        }
    }

    fn seen_running(running: &[&str]) -> Seen {
        let running: Vec<String> = running.iter().map(|a| a.to_string()).collect();
        Seen { everything: ProcessList::from_pairs([]), processes: ProcessList::from_pairs([]), detect_games: true, running_matches: HashMap::new(), detected: running.clone(), running }
    }

    #[test]
    fn the_window_is_only_asked_about_when_several_games_run() {
        let conn = emu_db();
        let dir = scratch_dir();
        let (idle, debug, roots) = (crate::idle::IdleMonitor::fixed(None), WatchDebug::default(), GameRootsCache::default());
        let focus = CountingFocus(Default::default());
        let poller = Poller { conn: &conn, data_dir: &dir, repo_root: &dir, idle: &idle, focus: &focus, focus_ok: true, debug: &debug, app_handle: None, gap_secs: None, roots: &roots };
        let library = Library { registered: HashMap::new(), exe_paths: HashMap::new(), game_dirs: HashMap::new(), game_roots: Vec::new() };
        let sys = Procs::default();
        let before = moth_core::live::LiveState::default();
        poller.credit(&sys, &library, &seen_running(&[]), &before);
        poller.credit(&sys, &library, &seen_running(&["local:chrono"]), &before);
        assert_eq!(focus.0.load(Ordering::SeqCst), 0, "idle or one game: nothing to break a tie between");
        poller.credit(&sys, &library, &seen_running(&["local:chrono", "local:mario"]), &before);
        assert_eq!(focus.0.load(Ordering::SeqCst), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn one_poll_reads_its_settings_from_the_stored_switches() {
        let conn = emu_db();
        let user = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &user, "detect_games", true).unwrap();
        crate::repo::set_settings_toggle(&conn, &user, "track_other_accounts", true).unwrap();
        crate::repo::set_settings_value(&conn, &user, "idle_minutes", "15").unwrap();
        let read = PollSettings::read(&conn);
        assert!(read.detect_games && read.track_other_accounts);
        assert_eq!(read.idle_limit_secs, 15.0 * 60.0);
        crate::repo::set_settings_toggle(&conn, &user, "detect_games", false).unwrap();
        assert!(!PollSettings::read(&conn).detect_games);
    }

    #[test]
    fn a_failing_launcher_scan_waits_for_its_interval_like_a_working_one() {
        let body = crate::test_support::body_of(include_str!("poll.rs"), "fn iteration(&mut self)");
        assert!(body.contains("if self.launcher_sync.due("), "the scan is throttled");
        assert!(!body.contains("last_launcher_error.is_some()"), "an error does not make it run every poll");
    }

    #[test]
    fn game_roots_are_read_again_only_when_the_file_changes() {
        let dir = scratch_dir();
        let config = crate::paths::config_path(&dir);
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let write = |text: &str, mtime: u64| {
            std::fs::write(&config, text).unwrap();
            std::fs::File::options().write(true).open(&config).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(mtime)).unwrap();
        };
        let cache = GameRootsCache::default();
        write(r#"{"game_roots": ["/a"]}"#, 1000);
        assert_eq!(cache.get(&dir).unwrap(), ["/a"]);
        write(r#"{"game_roots": ["/b"]}"#, 1000);
        assert_eq!(cache.get(&dir).unwrap(), ["/a"], "same modified time: not read again");
        write(r#"{"game_roots": ["/b"]}"#, 2000);
        assert_eq!(cache.get(&dir).unwrap(), ["/b"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_recovered_emulator_session_is_kept_by_the_first_poll_that_sees_the_emulator() {
        let conn = emu_db();
        let running = running_for(&conn, &["retroarch -L snes9x.so /roms/snes/Chrono Trigger (USA).sfc"]);
        assert_eq!(running, ["local:chrono"]);
        let dir = scratch_dir();
        crate::live::with_state(&conn, |s| s.start_launched("local:chrono", chrono::Utc::now() - chrono::Duration::minutes(10), "s".into())).unwrap();
        crate::live::recover_after_crash(&conn, &dir, &running, chrono::Utc::now(), Some(chrono::Utc::now())).unwrap();
        assert!(crate::live::read_state(&conn).unwrap().live.is_some(), "recovery keeps it");
        let obs = moth_core::live::Observation { running: &running, focused: None, focus_from_window: false, idle_secs: None, idle_limit_secs: 600.0, detect_games: true, launched: &[], gap_secs: Some(2.0), preferred: None };
        let (outcome, state) = tick_now(&conn, chrono::Utc::now(), &obs, Vec::new).unwrap();
        assert!(outcome.ended.is_empty() && state.live.is_some(), "the first poll does not end it");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_game_started_after_the_polls_first_look_is_not_ended_as_gone() {
        let conn = emu_db();
        crate::live::with_state(&conn, |s| drop(s.start_launched("gog:1", chrono::Utc::now() - chrono::Duration::seconds(1), "l".into()))).unwrap();
        let obs = moth_core::live::Observation { running: &[], focused: None, focus_from_window: false, idle_secs: None, idle_limit_secs: 600.0, detect_games: true, launched: &[], gap_secs: Some(10.0), preferred: None };
        let (outcome, state) = tick_now(&conn, chrono::Utc::now(), &obs, || vec!["gog:1".to_string()]).unwrap();
        assert!(outcome.ended.is_empty() && state.live.is_some(), "seen on the second look under the lock");

        let (outcome, _) = tick_now(&conn, chrono::Utc::now(), &obs, Vec::new).unwrap();
        assert_eq!(outcome.ended.len(), 1, "really gone: ended");
    }

    #[test]
    fn a_game_moth_started_is_recorded_after_a_restart_with_detection_off() {
        let conn = emu_db();
        let obs = moth_core::live::Observation { running: &[], focused: None, focus_from_window: false, idle_secs: None, idle_limit_secs: 600.0, detect_games: false, launched: &[], gap_secs: Some(10.0), preferred: None };
        let (outcome, state) = tick_now(&conn, chrono::Utc::now(), &obs, || vec!["gog:1".to_string()]).unwrap();
        assert_eq!(outcome.started.as_deref(), Some("gog:1"));
        assert_eq!(state.live.unwrap().source, moth_core::live::LiveSource::Launched);
    }

    #[test]
    fn an_unreadable_config_keeps_the_last_good_game_folders_and_does_not_fail_the_poll() {
        let dir = scratch_dir();
        let config = crate::paths::config_path(&dir);
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let (cache, debug) = (GameRootsCache::default(), WatchDebug::default());
        assert!(cache.get_or_last_good(&dir, &debug).is_empty(), "nothing good yet: no folders, no failure");
        std::fs::write(&config, r#"{"game_roots": ["/a"]}"#).unwrap();
        assert_eq!(cache.get_or_last_good(&dir, &debug), ["/a"]);
        std::fs::write(&config, "{ half written").unwrap();
        std::fs::File::options().write(true).open(&config).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(5)).unwrap();
        assert_eq!(cache.get_or_last_good(&dir, &debug), ["/a"]);
        assert_eq!(cache.get_or_last_good(&dir, &debug), ["/a"]);
        let notes = debug.lines().into_iter().filter(|(_, l)| l.contains("last good game folders")).count();
        assert_eq!(notes, 1, "noted once for the broken file, not once per poll");
        std::fs::remove_dir_all(dir).ok();
    }

    struct FakeFocus {
        ok: bool,
        pid: Option<i32>,
    }

    impl crate::focus::FocusBackend for FakeFocus {
        fn status(&self) -> (bool, String) {
            (self.ok, if self.ok { "fake focus".into() } else { "fake focus off".into() })
        }
        fn active_pid(&self) -> Option<i32> {
            assert!(self.ok, "a backend that is off is never asked");
            self.pid
        }
    }

    struct Rig {
        conn: Connection,
        data: std::path::PathBuf,
        repo: std::path::PathBuf,
        debug: WatchDebug,
        roots: GameRootsCache,
    }

    impl Rig {
        fn new(detect_games: bool) -> Rig {
            let conn = emu_db();
            let uuid = repo::current_user(&conn).unwrap();
            repo::set_settings_toggle(&conn, &uuid, "detect_games", detect_games).unwrap();
            Rig { conn, data: scratch_dir(), repo: scratch_dir(), debug: WatchDebug::default(), roots: GameRootsCache::default() }
        }

        fn add_this_program(&self, appid: &str) {
            repo::insert_local_game(&self.conn, appid, appid).unwrap();
            self.conn.execute("INSERT INTO exe_paths (appid, path) VALUES (?1, ?2)", [appid, &this_program()]).unwrap();
        }

        fn poll(&self, focus: &FakeFocus, idle_secs: Option<f64>) -> anyhow::Result<()> {
            let idle = crate::idle::IdleMonitor::fixed(idle_secs);
            let mut sys = Procs::default();
            let snapshot_at = std::time::Instant::now();
            refresh_processes(&mut sys);
            Poller { conn: &self.conn, data_dir: &self.data, repo_root: &self.repo, idle: &idle, focus, focus_ok: focus.ok, debug: &self.debug, app_handle: None, gap_secs: Some(POLL_SECONDS as f64), roots: &self.roots }.poll(&sys, snapshot_at)
        }

        fn lines(&self) -> Vec<String> {
            crate::watch::test_support::debug_lines(&self.debug)
        }

        fn sessions(&self) -> Vec<(String, f64)> {
            self.conn.prepare("SELECT appid, minutes FROM sessions ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
        }

        fn heartbeat(&self) -> Option<crate::bridge::WatchStatus> {
            crate::bridge::read_watch_status(&self.data).unwrap()
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.data).ok();
            std::fs::remove_dir_all(&self.repo).ok();
        }
    }

    fn this_program() -> String {
        std::env::current_exe().unwrap().to_string_lossy().into_owned()
    }

    fn with_no_started_games<T>(mut scenario: impl FnMut() -> T) -> T {
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            if crate::launcher::started_appids().is_empty() {
                let out = scenario();
                if crate::launcher::started_appids().is_empty() {
                    return out;
                }
            }
            assert!(std::time::Instant::now() < deadline, "another test kept a started game for two minutes");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_poll_with_no_game_running_records_nothing_and_publishes_its_snapshot() {
        let (lines, snap, state, beat) = with_no_started_games(|| {
            let rig = Rig::new(true);
            rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap();
            (rig.lines(), rig.debug.snapshot(), crate::live::read_state(&rig.conn).unwrap(), rig.heartbeat().unwrap())
        });
        assert!(lines.is_empty(), "{lines:?}");
        assert!(state.live.is_none());
        assert!(snap.focus_backend_ok && snap.focus_backend_reason == "fake focus");
        assert!(snap.process_count > 0);
        assert_eq!(snap.tracked_count, 2, "the two emulator files");
        assert!(snap.running.is_empty() && snap.unrecognized.is_empty() && snap.open_sessions.is_empty());
        assert!(snap.focused_appid.is_none() && snap.tie_break.is_none() && snap.cpu_scores.is_empty());
        assert!(!snap.last_poll.is_empty());
        assert!(beat.open_sessions.is_empty() && beat.observed_at.is_some());
        assert_eq!(beat.pid, std::process::id() as i64);
    }

    #[test]
    fn a_running_game_in_focus_starts_a_session_and_shows_in_the_snapshot_and_heartbeat() {
        let (lines, snap, state, beat) = with_no_started_games(|| {
            let rig = Rig::new(true);
            rig.add_this_program("local:self");
            rig.poll(&FakeFocus { ok: true, pid: Some(std::process::id() as i32) }, Some(0.0)).unwrap();
            (rig.lines(), rig.debug.snapshot(), crate::live::read_state(&rig.conn).unwrap(), rig.heartbeat().unwrap())
        });
        assert_eq!(lines, ["started: local:self"]);
        let live = state.live.unwrap();
        assert_eq!((live.appid.as_str(), live.source), ("local:self", moth_core::live::LiveSource::Detected));
        assert_eq!(snap.running.len(), 1);
        assert_eq!(snap.running[0].appid, "local:self");
        let exe_name = std::path::Path::new(&this_program()).file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(snap.running[0].cmdline.to_lowercase().contains(&exe_name), "{}", snap.running[0].cmdline);
        assert_eq!(snap.focused_appid, None, "one game: the window is not asked about");
        assert!(snap.tie_break.is_none() && snap.cpu_scores.is_empty());
        assert_eq!(snap.tracked_count, 3);
        assert_eq!(snap.open_sessions.len(), 1);
        assert_eq!(snap.open_sessions[0].appid, "local:self");
        assert_eq!(snap.open_sessions[0].started_at, live.start.to_rfc3339());
        assert_eq!(beat.open_sessions, [("local:self".to_string(), live.start.to_rfc3339())]);
    }

    #[test]
    fn with_detect_games_off_a_running_game_is_neither_matched_nor_recorded() {
        let (lines, snap, state) = with_no_started_games(|| {
            let rig = Rig::new(false);
            rig.add_this_program("local:self");
            rig.poll(&FakeFocus { ok: true, pid: Some(std::process::id() as i32) }, None).unwrap();
            (rig.lines(), rig.debug.snapshot(), crate::live::read_state(&rig.conn).unwrap())
        });
        assert!(lines.is_empty(), "{lines:?}");
        assert!(state.live.is_none());
        assert!(snap.running.is_empty() && snap.focused_appid.is_none() && snap.open_sessions.is_empty());
    }

    #[test]
    fn with_the_focus_backend_off_the_only_running_game_is_recorded_without_asking_for_focus() {
        let (lines, snap, state) = with_no_started_games(|| {
            let rig = Rig::new(true);
            rig.add_this_program("local:self");
            rig.poll(&FakeFocus { ok: false, pid: None }, None).unwrap();
            (rig.lines(), rig.debug.snapshot(), crate::live::read_state(&rig.conn).unwrap())
        });
        assert_eq!(lines, ["started: local:self"]);
        assert_eq!(state.live.unwrap().appid, "local:self");
        assert!(!snap.focus_backend_ok && snap.focus_backend_reason == "fake focus off");
        assert!(snap.focused_appid.is_none() && snap.tie_break.is_none() && snap.cpu_scores.is_empty());
    }

    #[test]
    fn two_running_games_and_no_focus_are_told_apart_by_cpu() {
        let (snap, state) = with_no_started_games(|| {
            let rig = Rig::new(true);
            rig.add_this_program("local:a");
            rig.add_this_program("local:b");
            rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap();
            (rig.debug.snapshot(), crate::live::read_state(&rig.conn).unwrap())
        });
        let scored: Vec<&str> = snap.cpu_scores.iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(scored, ["local:a", "local:b"]);
        assert_eq!(snap.tie_break, moth_core::live_busy::busiest_game(&snap.cpu_scores));
        assert!(snap.focused_appid.is_none());
        assert_eq!(state.live.map(|l| l.appid), snap.tie_break, "the busier game, or none while it can't tell");
    }

    #[test]
    fn a_detected_game_that_is_gone_is_ended_and_saved() {
        let (lines, sessions, state, beat) = with_no_started_games(|| {
            let rig = Rig::new(true);
            crate::live::with_state(&rig.conn, |s| s.start_chosen("local:chrono", chrono::Utc::now() - chrono::Duration::minutes(10), "gone".into())).unwrap();
            rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap();
            (rig.lines(), rig.sessions(), crate::live::read_state(&rig.conn).unwrap(), rig.heartbeat().unwrap())
        });
        assert_eq!(lines, ["ended: local:chrono after 600s (GameExited)"]);
        assert_eq!(sessions, [("local:chrono".to_string(), 10.0)]);
        assert!(state.live.is_none() && beat.open_sessions.is_empty());
    }

    #[test]
    fn a_session_waiting_to_be_saved_is_saved_first() {
        let (lines, sessions, waiting) = with_no_started_games(|| {
            let rig = Rig::new(true);
            crate::live::with_state(&rig.conn, |s| s.start_timer("local:mario", chrono::Utc::now() - chrono::Duration::minutes(5), "waiting".into())).unwrap();
            crate::live::with_state_ending(&rig.conn, |s| ((), s.act(crate::live::Action::Stop, chrono::Utc::now(), || "x".into()).into_iter().collect())).unwrap();
            assert!(rig.sessions().is_empty(), "only stashed");
            rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap();
            let waiting: i64 = rig.conn.query_row("SELECT COUNT(*) FROM ended_pending", [], |r| r.get(0)).unwrap();
            (rig.lines(), rig.sessions(), waiting)
        });
        assert_eq!(lines, ["saved a finished session that was waiting to be written"]);
        assert_eq!(sessions, [("local:mario".to_string(), 5.0)]);
        assert_eq!(waiting, 0);
    }

    #[test]
    fn an_idle_game_is_ended_and_blocked_until_there_is_input() {
        let (lines, sessions, state) = with_no_started_games(|| {
            let rig = Rig::new(true);
            rig.add_this_program("local:self");
            crate::live::with_state(&rig.conn, |s| s.start_chosen("local:self", chrono::Utc::now() - chrono::Duration::hours(5), "idle".into())).unwrap();
            rig.poll(&FakeFocus { ok: true, pid: Some(std::process::id() as i32) }, Some(4.0 * 3600.0)).unwrap();
            (rig.lines(), rig.sessions(), crate::live::read_state(&rig.conn).unwrap())
        });
        assert_eq!(lines, ["ended: local:self after 3600s (Idle)"], "ended at the last input");
        assert_eq!(sessions, [("local:self".to_string(), 60.0)]);
        assert!(state.live.is_none());
        assert_eq!(state.idle_blocked.as_deref(), Some("local:self"));
    }

    #[test]
    fn a_program_in_a_game_folder_is_listed_as_unrecognized_and_counted_only_with_detection_on() {
        let run = |detect: bool| {
            with_no_started_games(|| {
                let rig = Rig::new(detect);
                let config = crate::paths::config_path(&rig.repo);
                std::fs::create_dir_all(config.parent().unwrap()).unwrap();
                let root = std::path::Path::new(&this_program()).parent().unwrap().parent().unwrap().to_string_lossy().into_owned();
                std::fs::write(&config, serde_json::json!({ "game_roots": [root] }).to_string()).unwrap();
                rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap();
                let rows: Vec<String> = rig.conn.prepare("SELECT example_cmdline FROM pending_matches").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
                (rig.debug.snapshot(), rows)
            })
        };
        let me = this_program();
        let (snap, rows) = run(true);
        assert!(snap.unrecognized.iter().any(|u| u.cmdline.contains(&me)), "{:?}", snap.unrecognized);
        assert!(rows.iter().any(|c| c.contains(&me)), "{rows:?}");
        let (snap, rows) = run(false);
        assert!(snap.unrecognized.iter().any(|u| u.cmdline.contains(&me)), "listed for the debug console all the same");
        assert!(rows.is_empty(), "not counted with detection off");
    }

    #[test]
    fn a_poll_that_cannot_read_the_library_fails_before_it_records_or_writes_anything() {
        let rig = Rig::new(true);
        rig.conn.execute_batch("DROP TABLE exe_paths").unwrap();
        let err = rig.poll(&FakeFocus { ok: true, pid: None }, None).unwrap_err();
        assert!(format!("{err:#}").contains("exe_paths"), "{err:#}");
        assert!(rig.heartbeat().is_none() && rig.lines().is_empty());
        assert!(rig.debug.snapshot().last_poll.is_empty());
    }
}
