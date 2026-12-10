use std::path::Path;

use rusqlite::Connection;

use crate::{bridge, dateutil, repo};

use super::debug::WatchDebug;

/// Whether the live session is a game Moth started that is still running. Without a window to say
/// otherwise, an unrelated game's CPU never takes it over.
pub(super) fn launched_session_runs(state: &moth_core::live::LiveState, running: &[String]) -> bool {
    state.live.as_ref().is_some_and(|l| l.source == moth_core::live::LiveSource::Launched && running.iter().any(|a| a == l.followed()))
}

/// The games running: those found by name or folder and those Moth started, each once, in a stable order.
pub(super) fn merged_running(detected: &[String], launched: &[String]) -> Vec<String> {
    let mut all = detected.to_vec();
    for appid in launched {
        if !all.contains(appid) {
            all.push(appid.clone());
        }
    }
    all.sort();
    all
}

/// A game Moth started whose real program has not appeared yet is not found by name: `umu-run
/// .../Game.exe` carries the executable's name in its arguments, and counting it would open a session
/// before the game runs (the session begins when `launcher::newly_running` says so).
pub(super) fn drop_awaiting_matches(matches: &mut std::collections::HashMap<String, String>, awaiting: &[String]) {
    matches.retain(|appid, _| !awaiting.contains(appid));
}

pub(super) fn drop_awaiting_pids(pid_appid: &mut std::collections::HashMap<i32, String>, awaiting: &[String]) {
    pid_appid.retain(|_, appid| !awaiting.contains(appid));
}

/// The settings one poll reads, each table once. A toggle read that fails counts as off, so detection and
/// other-account tracking never start by accident; a values read that fails keeps the default idle limit.
pub(super) struct PollSettings {
    pub(super) detect_games: bool,
    pub(super) track_other_accounts: bool,
    pub(super) idle_limit_secs: f64,
}

impl PollSettings {
    pub(super) fn read(conn: &Connection) -> Self {
        let user = repo::current_user(conn);
        let toggles = user.as_ref().map_err(|e| anyhow::anyhow!("{e:#}")).and_then(|uuid| repo::load_settings_toggles(conn, uuid)).map_err(|e| log::warn!("watch: could not read the settings, treating detection and other accounts as off: {e:#}")).unwrap_or_default();
        let values = user.as_ref().map_err(|e| anyhow::anyhow!("{e:#}")).and_then(|uuid| repo::load_settings_values(conn, uuid)).map_err(|e| log::warn!("watch: could not read the idle limit, using the default: {e:#}")).unwrap_or_default();
        let minutes: f64 = values.get("idle_minutes").and_then(|m| m.parse().ok()).unwrap_or(45.0);
        PollSettings { detect_games: toggles.get("detect_games").copied().unwrap_or(false), track_other_accounts: toggles.get("track_other_accounts").copied().unwrap_or(false), idle_limit_secs: minutes * 60.0 }
    }
}

pub(crate) fn track_other_accounts_enabled(conn: &Connection) -> bool {
    let toggles = repo::current_user(conn).and_then(|uuid| repo::load_settings_toggles(conn, &uuid));
    toggles.map_err(|e| log::warn!("watch: could not read the track_other_accounts setting, treating it as off: {e:#}")).ok().and_then(|t| t.get("track_other_accounts").copied()).unwrap_or(false)
}

/// Whether anything may be detected now: "Detect games" is on and the tray's pause window is closed.
pub(super) fn detection_allowed(detect_games: bool, state: &moth_core::live::LiveState, now: chrono::DateTime<chrono::Utc>) -> bool {
    detect_games && !state.detection_paused(now)
}

pub(super) fn write_heartbeat(data_dir: &Path, debug: &WatchDebug, open: &[(String, String)]) {
    match bridge::write_watch_status(data_dir, &chrono::Utc::now().to_rfc3339(), std::process::id(), open) {
        Ok(()) => debug.heartbeat_ok(),
        Err(e) => debug.heartbeat_failed(&e),
    }
}

/// The last heartbeat of the previous run; an unreadable status file is the previous run's problem, not a reason not to record.
pub(super) fn previous_heartbeat(data_dir: &Path, debug: &WatchDebug) -> Option<chrono::DateTime<chrono::Utc>> {
    match bridge::read_watch_status(data_dir) {
        Ok(status) => status.and_then(|w| w.observed_at).and_then(|at| dateutil::try_parse_dt(&at)).map(|t| t.with_timezone(&chrono::Utc)),
        Err(e) => {
            debug.log_line(format!("ignoring an unreadable status file: {e:#}"));
            None
        }
    }
}

/// What a restarting watcher counts as still alive: games found running (whatever the detection
/// switch says: it only decides what may start), Moth-started ones, and Moth-started ones whose
/// real program has not appeared yet.
pub(super) fn alive_for_recovery(mut matched: Vec<String>, launched: Vec<String>, awaiting: Vec<String>) -> Vec<String> {
    for appid in launched.into_iter().chain(awaiting) {
        if !matched.contains(&appid) {
            matched.push(appid);
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use moth_core::process_match::{game_cpu_scores, with_launched_pids};
    use moth_core::watcher_health::WatcherState;

    use crate::watch::debug::HEARTBEAT_ALERT_AFTER;
    use crate::watch::test_support::{debug_lines, ids, launched_state, scratch_dir};

    #[test]
    fn detection_is_off_when_the_switch_is_off_or_the_pause_window_is_open() {
        let now = chrono::Utc::now();
        let mut state = moth_core::live::LiveState::default();
        assert!(detection_allowed(true, &state, now));
        assert!(!detection_allowed(false, &state, now));
        state.detection_paused_until = Some(now + chrono::Duration::hours(1));
        assert!(!detection_allowed(true, &state, now));
        assert!(detection_allowed(true, &state, now + chrono::Duration::hours(2)));
    }

    #[test]
    fn a_game_still_booting_through_umu_is_not_found_by_the_command_line_that_names_its_program() {
        let awaiting = ids(&["gog:9"]);
        let mut matches: HashMap<String, String> = [("gog:9".to_string(), "umu-run /g/Game.exe".to_string()), ("other".to_string(), "other.exe".to_string())].into();
        drop_awaiting_matches(&mut matches, &awaiting);
        assert_eq!(matches.keys().collect::<Vec<_>>(), ["other"]);
        let mut pids: HashMap<i32, String> = [(10, "gog:9".to_string()), (11, "other".to_string())].into();
        drop_awaiting_pids(&mut pids, &awaiting);
        assert_eq!(pids.keys().collect::<Vec<_>>(), [&11]);
    }

    #[test]
    fn found_and_started_games_are_merged_once_and_sorted() {
        assert_eq!(merged_running(&ids(&["b", "a"]), &ids(&["c", "a"])), ids(&["a", "b", "c"]));
    }

    #[test]
    fn recovery_counts_games_still_booting_as_alive() {
        let alive = alive_for_recovery(ids(&["a"]), ids(&["b", "a"]), ids(&["gog:9"]));
        assert_eq!(alive, ids(&["a", "b", "gog:9"]));
    }

    #[test]
    fn a_proton_game_moth_started_keeps_its_session_against_a_busier_detected_game() {
        let pid_appid = with_launched_pids([(500, "other".to_string())].into(), [(40, "gog:1".to_string())].into());
        let pid_cpu: HashMap<i32, f32> = [(40, 0.5), (41, 1.0), (42, 0.5), (500, 4.0)].into();
        let pid_parent: HashMap<i32, i32> = [(41, 40), (42, 41), (500, 1)].into();
        let scores = game_cpu_scores(&ids(&["gog:1", "other"]), &pid_cpu, &pid_parent, &pid_appid);
        assert_eq!(scores.iter().find(|(a, _)| a == "gog:1").map(|s| s.1), Some(2.0), "wine children add to the launched game");
        let state = launched_state("gog:1");
        assert!(launched_session_runs(&state, &ids(&["gog:1", "other"])));
        assert!(!launched_session_runs(&state, &ids(&["other"])));
        assert!(!launched_session_runs(&moth_core::live::LiveState::default(), &ids(&["gog:1"])));
    }

    #[test]
    fn a_failure_note_does_not_refresh_the_last_observed_heartbeat() {
        let (dir, debug) = (scratch_dir(), WatchDebug::default());
        bridge::write_watch_status(&dir, "2026-10-01T10:00:00+00:00", 1, &[]).unwrap();
        bridge::write_watch_failure(&dir, "2026-10-01T10:05:00+00:00", 1, "locked").unwrap();
        bridge::write_watch_failure(&dir, "2026-10-01T10:10:00+00:00", 1, "locked").unwrap();
        let beat = previous_heartbeat(&dir, &debug).unwrap();
        assert_eq!(beat.to_rfc3339(), "2026-10-01T10:00:00+00:00");
    }

    #[test]
    fn a_failure_note_with_no_earlier_heartbeat_means_no_heartbeat() {
        let (dir, debug) = (scratch_dir(), WatchDebug::default());
        bridge::write_watch_failure(&dir, "2026-10-01T10:05:00+00:00", 1, "locked").unwrap();
        assert_eq!(previous_heartbeat(&dir, &debug), None);
    }

    #[test]
    fn a_malformed_heartbeat_is_no_heartbeat_not_a_panic() {
        let (dir, debug) = (scratch_dir(), WatchDebug::default());
        for bad in ["", "yesterday"] {
            bridge::write_watch_status(&dir, bad, 1, &[]).unwrap();
            assert_eq!(previous_heartbeat(&dir, &debug), None);
        }
    }

    #[test]
    fn an_unreadable_status_file_does_not_stop_the_watcher_from_starting() {
        let (dir, debug) = (scratch_dir(), WatchDebug::default());
        std::fs::write(dir.join("watch_status.json"), "").unwrap();
        assert_eq!(previous_heartbeat(&dir, &debug), None);
        assert!(debug_lines(&debug)[0].starts_with("ignoring an unreadable status file"));
    }

    #[test]
    fn a_status_file_that_stays_unwritable_raises_the_notice_and_clears_when_it_works() {
        let debug = WatchDebug::default();
        let e = anyhow::anyhow!("read-only");
        for _ in 0..HEARTBEAT_ALERT_AFTER - 1 {
            debug.heartbeat_failed(&e);
        }
        debug.mark_running_or_degraded();
        assert_eq!(debug.health().state, WatcherState::Running);
        debug.heartbeat_failed(&e);
        debug.mark_running_or_degraded();
        let h = debug.health();
        assert!(h.state == WatcherState::Failed && moth_core::watcher_health::notice(moth_core::i18n::Lang::English, &h).unwrap().sub.contains("6 times in a row"));
        debug.heartbeat_ok();
        debug.mark_running_or_degraded();
        assert_eq!(debug.health().state, WatcherState::Running);
    }

    #[test]
    fn a_settings_read_that_fails_counts_as_off_and_the_default_idle_limit() {
        let conn = Connection::open_in_memory().unwrap();
        let read = PollSettings::read(&conn);
        assert!(!read.detect_games && !read.track_other_accounts);
        assert_eq!(read.idle_limit_secs, 45.0 * 60.0);
        assert!(!track_other_accounts_enabled(&conn));
    }

    #[test]
    fn a_failing_heartbeat_write_is_counted_not_fatal_and_resets_when_it_works() {
        let dir = scratch_dir();
        let blocker = dir.join("not-a-folder");
        std::fs::write(&blocker, "x").unwrap();
        let debug = WatchDebug::default();
        write_heartbeat(&blocker, &debug, &[]);
        write_heartbeat(&blocker, &debug, &[]);
        assert_eq!(debug.heartbeat_failures(), 2);
        write_heartbeat(&dir, &debug, &[]);
        assert_eq!(debug.heartbeat_failures(), 0);
        std::fs::remove_dir_all(dir).ok();
    }
}
