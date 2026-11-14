use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::Connection;
use sysinfo::System;
use uuid::Uuid;

use moth_core::process_match::{game_cpu_scores, pid_appid_map, resolve_running_matches, unrecognized_keys, with_launched_pids};

use crate::{bridge, repo};

use super::chores::{announce_day_change, check_daily_wishlist_alerts, launchers_or_note, mark_ran_once_a_day, Throttle, LAUNCHER_SCAN_EVERY};
use super::debug::{OpenSessionView, RunningMatch, UnrecognizedProc, WatchDebug, WatchSnapshot};
use super::matching::{focused_appid, matched_games, process_cpu_and_parents, refresh_processes, running_processes, trackable_processes, with_emulator_files};
use super::session::{alive_for_recovery, detect_games_enabled, track_other_accounts_enabled, detection_allowed, idle_limit_secs, launched_session_runs, merged_running, previous_heartbeat, write_heartbeat};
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
    sys: System,
    last_alert_check_date: Option<String>,
    last_ran_mark: Option<String>,
    last_day: Option<String>,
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

        let mut sys = System::new();
        let snapshot_at = std::time::Instant::now();
        refresh_processes(&mut sys);
        crate::launcher::forget_finished(&sys, snapshot_at);
        let last_heartbeat = previous_heartbeat(data_dir, debug);
        let matched: Vec<String> = matched_games(&conn, &sys)?.into_keys().collect();
        crate::live::recover_after_crash_with(&conn, data_dir, || alive_for_recovery(matched, crate::launcher::running_now(), crate::launcher::awaiting()), chrono::Utc::now(), last_heartbeat)?;
        crate::remote_play::recover(&conn, &sys, app_handle);
        Ok(Watcher { conn, data_dir, repo_root, idle, focus, focus_ok, debug, app_handle, sys, last_alert_check_date: None, last_ran_mark: None, last_day: None, last_launcher_error, last_poll: None, roots: GameRootsCache::default(), launcher_sync })
    }

    fn iteration(&mut self) -> anyhow::Result<()> {
        let today_str = chrono::Local::now().date_naive().to_string();
        mark_ran_once_a_day(&self.conn, &today_str, &mut self.last_ran_mark);
        announce_day_change(self.app_handle, &mut self.last_day, &today_str);
        self.last_alert_check_date = check_daily_wishlist_alerts(&self.conn, self.data_dir, self.app_handle, &today_str, self.last_alert_check_date.take());
        if self.last_launcher_error.is_some() || self.launcher_sync.due(std::time::Instant::now()) {
            launchers_or_note(&mut self.conn, self.repo_root, self.debug, &mut self.last_launcher_error);
        }
        let snapshot_at = std::time::Instant::now();
        refresh_processes(&mut self.sys);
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

impl Poller<'_> {
    /// One watcher poll: what's running, the live session's next step, and the
    /// status the UI and debug console read.
    fn poll(&self, sys: &System, snapshot_at: std::time::Instant) -> anyhow::Result<()> {
        let Poller { conn, data_dir, repo_root, idle, focus, focus_ok, debug, app_handle, gap_secs, roots } = *self;
        if crate::live::save_pending(conn)? > 0 {
            debug.log_line("saved a finished session that was waiting to be written");
        }
        let registered = repo::load_exe_paths(conn)?;
        let exe_paths = with_emulator_files(conn, registered.clone())?;
        let game_dirs = repo::load_game_dirs(conn)?;
        let game_roots = roots.get_or_last_good(repo_root, debug);
        let everything = running_processes(sys);
        let processes = trackable_processes(sys, track_other_accounts_enabled(conn), &game_dirs.iter().filter(|(appid, _)| appid.starts_with("local:")).map(|(_, dir)| dir.clone()).collect::<Vec<_>>());
        let detect_games = detect_games_enabled(conn);
        let mut running_matches = if detect_games { resolve_running_matches(&exe_paths, &game_dirs, &processes) } else { HashMap::new() };
        for appid in crate::launcher::newly_running(sys) {
            debug.log_line(format!("the game's own process appeared: {appid}"));
            if let Err(e) = crate::live::apply(conn, data_dir, app_handle, crate::live::Action::StartLaunched(appid)) {
                debug.log_line(format!("could not start the session: {e:#}"));
            }
        }
        drop_awaiting_matches(&mut running_matches, &crate::launcher::awaiting());
        let detected: Vec<String> = running_matches.keys().cloned().collect();
        // Games Moth started itself (Phase 14) are running while anything they started runs, whatever
        // their process is called.
        crate::launcher::forget_finished(sys, snapshot_at);
        let running = merged_running(&detected, &crate::launcher::running_now());

        let known_dirs: HashSet<String> = registered.values().filter_map(|p| Path::new(p).parent().map(|d| d.to_string_lossy().to_string())).chain(game_dirs.values().cloned()).collect();
        let before = crate::live::read_state(conn)?;
        let pending_keys = unrecognized_keys(&everything, &known_dirs, &game_roots);
        if detection_allowed(detect_games, &before, chrono::Utc::now()) {
            crate::pending_matches::record_sightings(conn, &pending_keys, POLL_SECONDS as f64 / 60.0, chrono::Utc::now())?;
        }
        let mut pid_appid = pid_appid_map(&exe_paths, &game_dirs, &processes);
        drop_awaiting_pids(&mut pid_appid, &crate::launcher::awaiting());
        if running.len() > 1 {
            pid_appid = with_launched_pids(pid_appid, crate::launcher::pid_owners(sys));
        }
        let real_focus = if focus_ok { focus.active_pid().and_then(|p| focused_appid(sys, p, &pid_appid)).filter(|a| running.contains(a)) } else { None };
        let keeps_launched = real_focus.is_none() && launched_session_runs(&before, &running);
        let (tie_break, cpu_scores) = if real_focus.is_none() && running.len() > 1 && !keeps_launched {
            let (pid_cpu, pid_parent) = process_cpu_and_parents(sys);
            let scores = game_cpu_scores(&running, &pid_cpu, &pid_parent, &pid_appid);
            (moth_core::live_busy::busiest_game(&scores), scores)
        } else {
            (None, Vec::new())
        };
        let focused = real_focus.clone().or_else(|| tie_break.clone());
        let preferred = if focused.is_none() { crate::choice_several::preferred(conn, &running) } else { None };
        let obs = moth_core::live::Observation { running: &detected, focused: focused.as_deref(), focus_from_window: real_focus.is_some(), idle_secs: idle.idle_secs(), idle_limit_secs: idle_limit_secs(conn), detect_games, launched: &[], gap_secs, preferred: preferred.as_deref() };
        let (outcome, state) = tick_now(conn, chrono::Utc::now(), &obs, crate::launcher::running_now)?;
        for e in &outcome.ended {
            debug.log_line(format!("ended: {} after {}s ({:?}{})", e.appid, e.played_secs.round(), e.reason, if e.kept { "" } else { ", too short to save" }));
            crate::live::persist_ended(conn, e)?;
            if let Err(err) = crate::choice_gap::after_end(conn, e, chrono::Utc::now()) {
                log::warn!("watch: the idle or sleep gap was not dealt with: {err:#}");
            }
        }
        if let Some(appid) = &outcome.started {
            debug.log_line(format!("started: {appid}"));
            if preferred.as_deref() == Some(appid.as_str()) {
                crate::choice_several::journal_pick(conn, appid, chrono::Utc::now());
            }
        }
        crate::choice_several::settle(conn, &outcome.undecided, chrono::Utc::now());
        crate::times_up::check(conn, data_dir, app_handle, &state);
        // Console streaming apps: time on the console, asked about at the end (Phase 15a).
        crate::remote_play::poll(conn, sys, app_handle, detection_allowed(detect_games, &state, chrono::Utc::now()));
        if state.idle_blocked != before.idle_blocked {
            log::info!("watch idle crossing blocked={:?} idle_secs={} limit_secs={}", state.idle_blocked, obs.idle_secs.map_or(-1.0, f64::round), obs.idle_limit_secs.round());
        }
        if state.live != before.live || state.idle_blocked != before.idle_blocked || state.detection_paused_until != before.detection_paused_until {
            crate::live::notify_changed(app_handle, &state);
        }

        let open: Vec<(String, String)> = state.live.iter().map(|l| (l.appid.clone(), l.start.to_rfc3339())).collect();
        write_heartbeat(data_dir, debug, &open);
        debug.set_snapshot(WatchSnapshot {
            last_poll: chrono::Utc::now().to_rfc3339(),
            focus_backend_ok: focus_ok,
            focus_backend_reason: focus.status().1,
            process_count: processes.len(),
            tracked_count: exe_paths.len() + game_dirs.len(),
            running: running_matches.iter().map(|(appid, cmdline)| RunningMatch { appid: appid.clone(), cmdline: cmdline.clone() }).collect(),
            unrecognized: pending_keys.iter().map(|(key, cmdline)| UnrecognizedProc { key: key.clone(), cmdline: cmdline.clone() }).collect(),
            open_sessions: open.into_iter().map(|(appid, started_at)| OpenSessionView { appid, started_at }).collect(),
            focused_appid: real_focus,
            tie_break,
            cpu_scores,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::test_support::{emu_db, running_for, scratch_dir};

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
}
