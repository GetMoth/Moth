use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use tauri::Emitter;

use moth_core::live::{Ended, LiveSource, LiveState};

use crate::repo;
use crate::watch::LONG_SESSION_HOURS;

/// The watcher thread and the commands both change the live session; this
/// keeps each load-change-save whole. See src-tauri/README.md "Recording".
static LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    static LOCK_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Held(#[allow(dead_code)] Option<std::sync::MutexGuard<'static, ()>>);

impl Held {
    fn take() -> Held {
        if LOCK_HELD.with(|h| h.get()) {
            Held(None)
        } else {
            Held(Some(LOCK.lock().unwrap_or_else(|e| e.into_inner())))
        }
    }
}

struct Reset(bool);

impl Drop for Reset {
    fn drop(&mut self) {
        LOCK_HELD.with(|h| h.set(self.0));
    }
}

pub fn locked<T>(f: impl FnOnce() -> T) -> T {
    let _guard = Held::take();
    let _reset = Reset(LOCK_HELD.with(|h| h.replace(true)));
    f()
}

/// Saving a pending session happens on the watcher thread (`save_pending`) and on the Stop command
/// (`persist_ended`); one at a time, so whichever saves a row first leaves the live device it carried
/// in `SAVED_DEVICES` for the other to report.
static SAVE_LOCK: Mutex<()> = Mutex::new(());
static SAVED_DEVICES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
thread_local! {
    static SAVE_FAILURES: std::cell::RefCell<HashMap<String, (u32, u32)>> = std::cell::RefCell::new(HashMap::new());
}

const SAVED_DEVICES_KEPT: usize = 16;
const MAX_BACKOFF_POLLS: u32 = 60;


pub fn with_state<T>(conn: &Connection, change: impl FnOnce(&mut LiveState) -> T) -> Result<(T, LiveState)> {
    let _guard = Held::take();
    let uuid = repo::current_user(conn)?;
    let mut state = repo::load_live_state(conn, &uuid)?;
    let out = change(&mut state);
    repo::save_live_state(conn, &uuid, &state)?;
    Ok((out, state))
}

pub fn read_state(conn: &Connection) -> Result<LiveState> {
    repo::load_live_state(conn, &repo::current_user(conn)?)
}

/// Like `with_state`, for changes that end sessions: each kept session is put in the `ended_pending`
/// slot in the same transaction that clears it from the live state, so a session that left the live
/// state is always either saved or waiting to be (src-tauri/README.md "Recording").
pub fn with_state_ending<T>(conn: &Connection, change: impl FnOnce(&mut LiveState) -> (T, Vec<Ended>)) -> Result<(T, LiveState)> {
    let _guard = Held::take();
    crate::db::write(conn, |conn| {
        let uuid = repo::current_user(conn)?;
        let mut state = repo::load_live_state(conn, &uuid)?;
        let (out, ended) = change(&mut state);
        repo::save_live_state(conn, &uuid, &state)?;
        crate::choice_exit::withdraw_lifted(conn, &state)?;
        ended.iter().filter(|e| e.kept).try_for_each(|e| stash_ended(conn, e))?;
        Ok((out, state))
    })
}

fn stash_ended(conn: &Connection, ended: &Ended) -> Result<()> {
    conn.execute("INSERT OR IGNORE INTO ended_pending (session_id, ended) VALUES (?1, ?2)", rusqlite::params![ended.session_id, serde_json::to_string(ended)?])?;
    Ok(())
}

/// Saves a finished session (when long enough) on its device and answers the device when it was a
/// cloud service's, for the end-of-session note. The session row is the durable record and goes first,
/// in one transaction with leaving the `ended_pending` slot, so a failed attempt is retried by
/// `save_pending` and a repeated one never saves twice (it saves only what is still pending).
pub fn persist_ended(conn: &Connection, ended: &Ended) -> Result<Option<String>> {
    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let device = if ended.kept { save_once(conn, ended)? } else { crate::cloud_play::take_live_device(conn, &ended.session_id).unwrap_or(None) };
    let device = device.or_else(|| take_saved_device(&ended.session_id));
    Ok(device)
}

fn remember_saved_device(session_id: &str, device: String) {
    let mut kept = SAVED_DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= SAVED_DEVICES_KEPT {
        kept.remove(0);
    }
    kept.push((session_id.to_string(), device));
}

fn take_saved_device(session_id: &str) -> Option<String> {
    let mut kept = SAVED_DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let at = kept.iter().position(|(id, _)| id == session_id)?;
    Some(kept.remove(at).1)
}

/// A session that never went through `with_state_ending` is put in the slot first, unless it is already saved.
fn save_once(conn: &Connection, ended: &Ended) -> Result<Option<String>> {
    let waiting: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM ended_pending WHERE session_id = ?1)", [&ended.session_id], |r| r.get(0))?;
    if !waiting {
        if already_saved(conn, ended)? {
            return Ok(None);
        }
        stash_ended(conn, ended)?;
    }
    save_session(conn, ended)
}

/// A repeat of a session already saved: the same game with the same start and end. Another device's session
/// that starts at the same moment is a different session and does not count.
fn already_saved(conn: &Connection, ended: &Ended) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE appid = ?1 AND start = ?2 AND end = ?3)",
        rusqlite::params![ended.appid, ended.start.to_rfc3339(), ended.end.to_rfc3339()],
        |r| r.get(0),
    )?)
}

fn save_session(conn: &Connection, ended: &Ended) -> Result<Option<String>> {
    crate::db::write(conn, |conn| insert_pending(conn, ended))
}

fn insert_pending(conn: &Connection, ended: &Ended) -> Result<Option<String>> {
    if conn.execute("DELETE FROM ended_pending WHERE session_id = ?1", [&ended.session_id])? == 0 {
        return Ok(None);
    }
    let device = crate::cloud_play::take_live_device(conn, &ended.session_id)?;
    let minutes = crate::numeric::round(ended.played_secs / 60.0, 1);
    let flagged = minutes / 60.0 > LONG_SESSION_HOURS;
    let note = flagged.then(|| format!("over {LONG_SESSION_HOURS}h, logged at true length"));
    let (start, end) = (ended.start.to_rfc3339(), ended.end.to_rfc3339());
    let row = repo::append_tracked_session(conn, &repo::TrackedSession { appid: &ended.appid, start: &start, end: &end, minutes, flagged, note: note.as_deref(), device: device.as_deref() })?;
    if ended.source == LiveSource::Timer {
        repo::mark_timer_session(conn, row)?;
    }
    crate::placement::reduce_placed_or_warn(conn);
    Ok(device)
}

/// Saves every ended session still waiting in `ended_pending` (a save that failed, or a crash between
/// ending the session and saving it). Returns how many were saved. Each row is saved on its own: one
/// that fails is retried on later polls with a growing gap and never stops the others or the poll.
pub fn save_pending(conn: &Connection) -> Result<usize> {
    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let rows: Vec<String> = conn.prepare("SELECT ended FROM ended_pending ORDER BY rowid")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut saved = 0;
    for text in rows {
        let Ok(ended) = serde_json::from_str::<Ended>(&text) else { continue };
        if backing_off(&ended.session_id) {
            continue;
        }
        match save_session(conn, &ended) {
            Ok(device) => {
                saved += 1;
                forget_failures(&ended.session_id);
                if let Some(device) = device {
                    remember_saved_device(&ended.session_id, device);
                }
            }
            Err(_) => note_save_failure(&ended),
        }
    }
    Ok(saved)
}

fn backing_off(session_id: &str) -> bool {
    SAVE_FAILURES.with_borrow_mut(|m| match m.get_mut(session_id) {
        Some((_, wait)) if *wait > 0 => {
            *wait -= 1;
            true
        }
        _ => false,
    })
}

fn forget_failures(session_id: &str) {
    SAVE_FAILURES.with_borrow_mut(|m| {
        m.remove(session_id);
    });
}

fn note_save_failure(ended: &Ended) {
    SAVE_FAILURES.with_borrow_mut(|m| {
        let entry = m.entry(ended.session_id.clone()).or_insert((0, 0));
        entry.0 = (entry.0 + 1).min(16);
        entry.1 = (1u32 << entry.0.min(6)).min(MAX_BACKOFF_POLLS);
    });
}

/// Puts every session set aside in `ended_failed` back in the pending slot; startup does this once.
pub fn requeue_failed(conn: &Connection) -> Result<usize> {
    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::db::write(conn, |conn| {
        let n = conn.execute("INSERT OR IGNORE INTO ended_pending (session_id, ended) SELECT session_id, ended FROM ended_failed", [])?;
        conn.execute("DELETE FROM ended_failed", [])?;
        Ok(n)
    })
}

/// Whenever a watcher starts, the stored session can't know when play actually stopped; the last
/// heartbeat is the best honest bound. It ends there only when what it stands for is gone
/// (`LiveState::end_if_gone_after_restart`); `running` holds the games found running, detection switch or not, and the Moth-started ones.
pub fn recover_after_crash(conn: &Connection, data_dir: &Path, running: &[String], now: DateTime<Utc>, last_heartbeat: Option<DateTime<Utc>>) -> Result<()> {
    recover_after_crash_with(conn, data_dir, || running.to_vec(), now, last_heartbeat)
}

/// `recover_after_crash` with the running games read under the live lock, so a Play whose commit lands
/// while the watcher starts is seen. With no heartbeat the last poll bounds the session instead.
pub fn recover_after_crash_with(conn: &Connection, _data_dir: &Path, running: impl FnOnce() -> Vec<String>, now: DateTime<Utc>, last_heartbeat: Option<DateTime<Utc>>) -> Result<()> {
    requeue_failed(conn)?;
    save_pending(conn)?;
    let (ended, _) = with_state_ending(conn, |s| {
        let running = running();
        let beat = last_heartbeat.into_iter().chain(s.last_tick).max().map(|b| b.min(now));
        let ended = beat.and_then(|beat| s.end_if_gone_after_restart(now, beat, &running));
        (ended.clone(), ended.into_iter().collect())
    })?;
    if let Some(e) = ended {
        persist_ended(conn, &e)?;
        if let Err(err) = crate::lost_play::record(conn, &e, now) {
            log::warn!("live: noting the lost session failed reason={}", moth_core::diag_log::value(&format!("{err:#}")));
        }
    }
    crate::lost_play::settle_or_warn(conn, now);
    Ok(())
}

/// The watcher stopping: process-followed sessions end and are saved, a timer keeps running.
pub fn end_for_watcher_exit(conn: &Connection, _data_dir: &Path, now: DateTime<Utc>) -> Result<LiveState> {
    let (ended, state) = with_state_ending(conn, |s| {
        let ended = s.stop_watching(now);
        (ended.clone(), ended.into_iter().collect())
    })?;
    if let Some(e) = ended {
        persist_ended(conn, &e)?;
    }
    Ok(state)
}

pub fn notify_changed(app: Option<&tauri::AppHandle>, state: &LiveState) {
    if let Some(app) = app {
        let _ = app.emit(crate::events::LIVE_CHANGED, state);
        crate::platform::tray_refresh(app, state);
        if told_line_changed(state) {
            crate::lan_sync::nudge(app);
        }
    }
}

static TOLD: Mutex<Option<String>> = Mutex::new(None);

/// Whether the game this device would tell paired devices about differs from the one it last told, so only a start, stop or pause runs the quick pass and an ordinary refresh does not.
fn told_line_changed(state: &LiveState) -> bool {
    let line = state.live.as_ref().filter(|l| l.paused_at.is_none()).map(|l| format!("{}@{}", l.appid, l.start.to_rfc3339()));
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if *told == line {
        return false;
    }
    *told = line;
    true
}

#[derive(Debug, Clone)]
pub enum Action {
    Pause,
    Resume,
    Stop,
    /// "Remove session": ends the recording and keeps nothing.
    Discard,
    Swap(String),
    StartTimer(String),
    StartCloudTimer(String),
    /// Moth started the game's program itself (Phase 14).
    StartLaunched(String),
    /// Play on a game another program starts (a store URL): lift the block a Stop and save left, so detection records it again.
    Unblock(String),
    /// The answer to "which of these running games are you playing".
    StartChosen(String),
    PauseDetection { minutes: i64 },
    ResumeDetection,
}

/// One user action on the live session, from a command or the tray.
pub fn apply(conn: &Connection, data_dir: &Path, app: Option<&tauri::AppHandle>, action: Action) -> Result<LiveState> {
    Ok(apply_noting(conn, data_dir, app, action)?.state)
}

/// What `apply` did: the state now, the session it ended (if any), and the state it started from.
pub struct Applied {
    pub state: LiveState,
    pub ended: Option<Ended>,
    pub prior: LiveState,
    /// The cloud device the ended session was taken from, whether or not a row was saved.
    pub device: Option<String>,
}

pub fn apply_noting(conn: &Connection, _data_dir: &Path, app: Option<&tauri::AppHandle>, action: Action) -> Result<Applied> {
    let now = Utc::now();
    if let Err(e) = save_pending(conn) {
        log::warn!("live: saving earlier ended sessions failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
    let discarding = matches!(action, Action::Discard);
    let ((ended, prior), state) = with_state_ending(conn, |s| {
        let prior = s.clone();
        let ended = match action {
            Action::Pause => {
                s.pause(now);
                None
            }
            Action::Resume => {
                s.resume(now);
                None
            }
            Action::Stop => s.stop_by_user(now),
            Action::Discard => s.discard_by_user(now),
            Action::Swap(appid) => {
                s.swap(&appid);
                None
            }
            Action::StartTimer(appid) => s.start_timer(&appid, now, uuid::Uuid::new_v4().to_string()),
            Action::StartCloudTimer(appid) => s.start_cloud_timer(&appid, now, uuid::Uuid::new_v4().to_string()),
            Action::StartLaunched(appid) => s.start_launched(&appid, now, uuid::Uuid::new_v4().to_string()),
            Action::StartChosen(appid) => {
                s.start_chosen(&appid, now, uuid::Uuid::new_v4().to_string());
                None
            }
            Action::Unblock(appid) => {
                s.unblock(&appid);
                None
            }
            Action::PauseDetection { minutes } => {
                s.detection_paused_until = Some(now + chrono::Duration::minutes(minutes));
                None
            }
            Action::ResumeDetection => {
                s.detection_paused_until = None;
                None
            }
        };
        ((ended.clone(), prior), ended.into_iter().collect())
    })?;
    let saved = ended.as_ref().map(|e| persist_ended(conn, e)).transpose();
    notify_changed(app, &state);
    let device = saved?.flatten();
    if let (Some(e), Some(device), Some(app), false) = (&ended, device.clone(), app, discarding) {
        let name = repo::game_name(conn, &e.appid).unwrap_or_else(|_| e.appid.clone());
        let note = moth_core::cloud::end_note(&name, &device, e.played_secs / 60.0);
        let _ = tauri::Emitter::emit(app, crate::events::CLOUD_SESSION_ENDED, crate::cloud_play::CloudEnded { appid: e.appid.clone(), note });
    }
    Ok(Applied { state, ended, prior, device })
}

/// "Stop and save" with the undo that picks the session back up: the saved row goes and the recording comes back, paused at the
/// moment it was stopped (the gap since then is not counted as play). Nothing to undo when nothing was recording.
pub fn stop_undoable(conn: &Connection, data_dir: &Path, app: Option<&tauri::AppHandle>) -> Result<(LiveState, Option<crate::undo::UndoEntry>)> {
    ending_undoable(conn, data_dir, app, Action::Stop)
}

/// "Remove session": the recording is dropped with nothing saved, and the same undo picks it back up.
pub fn discard_undoable(conn: &Connection, data_dir: &Path, app: Option<&tauri::AppHandle>) -> Result<(LiveState, Option<crate::undo::UndoEntry>)> {
    ending_undoable(conn, data_dir, app, Action::Discard)
}

fn ending_undoable(conn: &Connection, data_dir: &Path, app: Option<&tauri::AppHandle>, action: Action) -> Result<(LiveState, Option<crate::undo::UndoEntry>)> {
    let discarding = matches!(action, Action::Discard);
    let done = apply_noting(conn, data_dir, app, action)?;
    let entry = match done.ended.as_ref().zip(done.prior.live.clone()) {
        Some((e, live)) => {
            let saved_row = if e.kept { repo::session_id_of(conn, &e.appid, &e.start.to_rfc3339(), &e.end.to_rfc3339())? } else { None };
            let removed_row = if discarding && e.source.follows_process() { crate::placement::note_removed(conn, e).map_err(|err| log::warn!("remove session: the removed span was not remembered: {err:#}")).ok() } else { None };
            Some(crate::undo::UndoEntry::LiveStop { prior: Box::new(live), stopped_at: e.end, saved_row, device: done.device.clone(), removed_row })
        }
        None => None,
    };
    Ok((done.state, entry))
}

/// Undo of `stop_undoable`. Refuses when something else is recording now: that session must not be overwritten.
pub fn restore_stopped(conn: &mut Connection, prior: &moth_core::live::Live, stopped_at: DateTime<Utc>, saved_row: Option<i64>, device: Option<&str>, removed_row: Option<i64>) -> Result<()> {
    let _guard = Held::take();
    crate::db::write(conn, |conn| {
        let uuid = repo::current_user(conn)?;
        let mut state = repo::load_live_state(conn, &uuid)?;
        if state.live.is_some() {
            anyhow::bail!("Something else is recording now, so that session can't be picked back up.");
        }
        if let Some(id) = removed_row {
            crate::placement::forget_removed(conn, id)?;
        }
        let mut device = device.map(str::to_string);
        if let Some(id) = saved_row {
            let row_device: Option<String> = conn.query_row("SELECT device FROM sessions WHERE rowid = ?1", [id], |r| r.get(0)).optional()?.flatten();
            repo::remove_sessions_by_id(conn, &[id])?;
            device = device.or(row_device);
        }
        if let Some(device) = device {
            crate::cloud_play::set_live_device(conn, &prior.session_id, &device)?;
        }
        let mut live = prior.clone();
        live.paused_at.get_or_insert(stopped_at);
        state.unblock(live.followed());
        state.live = Some(live);
        repo::save_live_state(conn, &uuid, &state)?;
        crate::choice_exit::withdraw_lifted(conn, &state)?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::live::{Observation, MIN_SAVED_SECS};

    fn conn() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-live-test-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_790_000_000 + secs, 0).unwrap()
    }

    fn start_detected(c: &Connection, appid: &str) {
        let running = vec![appid.to_string()];
        let obs = Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() };
        with_state(c, |s| s.tick(at(0), &obs, "s1".into())).unwrap();
    }

    #[test]
    fn a_swapped_session_survives_a_save_and_load() {
        let c = conn();
        start_detected(&c, "a");
        let (_, state) = with_state(&c, |s| s.swap("b")).unwrap();
        assert_eq!(state.live.as_ref().unwrap().followed(), "a");
        let loaded = read_state(&c).unwrap();
        assert_eq!(loaded, state);
        let l = loaded.live.as_ref().unwrap();
        assert_eq!((l.appid.as_str(), l.followed()), ("b", "a"));
    }

    #[test]
    fn finished_sessions_are_saved_to_the_credited_game_unless_too_short() {
        let c = conn();
        let dir = scratch_dir("persist");
        start_detected(&c, "a");
        let (long, _) = with_state_ending(&c, |s| {
            s.swap("b");
            let e = s.stop(at(3600));
            (e.clone(), e.into_iter().collect())
        })
        .unwrap();
        persist_ended(&c, &long.unwrap()).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].appid.as_str(), saved[0].minutes), (1, "b", Some(60.0)));

        start_detected(&c, "a");
        let (short, _) = with_state_ending(&c, |s| {
            let e = s.stop(at(MIN_SAVED_SECS as i64 - 1));
            (e.clone(), e.into_iter().collect())
        })
        .unwrap();
        let short = short.unwrap();
        assert!(!short.kept);
        persist_ended(&c, &short).unwrap();
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn crash_recovery_follows_the_original_process_of_a_swapped_session() {
        let c = conn();
        let dir = scratch_dir("recover");
        start_detected(&c, "a");
        with_state(&c, |s| s.swap("b")).unwrap();

        recover_after_crash(&c, &dir, &["a".to_string()], at(610), Some(at(600))).unwrap();
        assert!(read_state(&c).unwrap().live.is_some(), "the original game is still running");

        recover_after_crash(&c, &dir, &[], at(7210), Some(at(7200))).unwrap();
        assert!(read_state(&c).unwrap().live.is_none());
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].appid.as_str()), (1, "b"));
        std::fs::remove_dir_all(dir).ok();
    }

    fn stop_now(c: &Connection, secs: i64) -> Ended {
        with_state_ending(c, |s| {
            let e = s.stop(at(secs));
            (e.clone(), e.into_iter().collect())
        })
        .unwrap()
        .0
        .unwrap()
    }

    fn pending(c: &Connection) -> i64 {
        c.query_row("SELECT COUNT(*) FROM ended_pending", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_session_is_saved_even_when_the_event_log_cannot_be_written() {
        let c = conn();
        let dir = scratch_dir("no-events");
        std::fs::write(dir.join("events"), "a file where the folder should be").unwrap();
        start_detected(&c, "a");
        let ended = stop_now(&c, 3 * 3600);
        persist_ended(&c, &ended).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].minutes), (1, Some(180.0)), "3 hours are not lost to a log write");
        assert_eq!(pending(&c), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_ended_session_waits_in_the_pending_slot_until_saved_and_is_never_saved_twice() {
        let c = conn();
        let dir = scratch_dir("pending");
        start_detected(&c, "a");
        let ended = stop_now(&c, 3600);
        assert!(read_state(&c).unwrap().live.is_none());
        assert_eq!((pending(&c), repo::load_sessions(&c).unwrap().len()), (1, 0), "cleared from the live state and kept pending in one step");

        c.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(persist_ended(&c, &ended).is_err());
        assert_eq!((pending(&c), repo::load_sessions(&c).unwrap().len()), (1, 0), "the failed save keeps the session");

        c.execute_batch("DROP TRIGGER fail_insert").unwrap();
        assert_eq!(save_pending(&c).unwrap(), 1);
        assert_eq!(save_pending(&c).unwrap(), 0);
        persist_ended(&c, &ended).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].minutes, pending(&c)), (1, Some(60.0), 0), "a repeat saves nothing more");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_watcher_stop_ends_a_followed_game_but_leaves_a_timer_running() {
        let c = conn();
        let dir = scratch_dir("exit");
        start_detected(&c, "a");
        let state = end_for_watcher_exit(&c, &dir, at(3600)).unwrap();
        assert!(state.live.is_none());
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);

        running_for(&c, "t", 3600);
        let state = end_for_watcher_exit(&c, &dir, Utc::now()).unwrap();
        assert_eq!(state.live.as_ref().map(|l| l.appid.as_str()), Some("t"), "a by-hand timer survives the watcher stopping");
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_session_starting_at_the_same_moment_as_another_game_is_kept_as_it_is() {
        let c = conn();
        let dir = scratch_dir("nudge");
        start_detected(&c, "a");
        let ended = stop_now(&c, 3600);
        c.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('x', ?1, ?2, 1.0)", rusqlite::params![ended.start.to_rfc3339(), ended.end.to_rfc3339()]).unwrap();
        persist_ended(&c, &ended).unwrap();
        assert_eq!((pending(&c), repo::load_sessions(&c).unwrap().len()), (0, 2));
        std::fs::remove_dir_all(dir).ok();
    }

    fn poll_until_saved(c: &Connection, polls: usize) -> usize {
        (0..polls).map(|_| save_pending(c).unwrap()).sum()
    }

    #[test]
    fn a_failing_row_never_blocks_the_others_and_is_kept_until_it_can_be_saved() {
        let c = conn();
        start_detected(&c, "bad");
        stop_now(&c, 3600);
        let running = vec!["good".to_string()];
        let obs = Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() };
        with_state(&c, |s| s.tick(at(4000), &obs, "s2".into())).unwrap();
        stop_now(&c, 7200);
        c.execute_batch("CREATE TRIGGER fail_bad BEFORE INSERT ON sessions WHEN NEW.appid = 'bad' BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert_eq!(save_pending(&c).unwrap(), 1, "the good row is saved although the bad one fails");
        assert_eq!(poll_until_saved(&c, 300), 0);
        assert_eq!(pending(&c), 1, "a transient error never discards a finished session");
        let failed: i64 = c.query_row("SELECT COUNT(*) FROM ended_failed", [], |r| r.get(0)).unwrap();
        assert_eq!(failed, 0);

        c.execute_batch("DROP TRIGGER fail_bad").unwrap();
        assert_eq!(poll_until_saved(&c, 300), 1, "retried with backoff until the error clears");
        assert_eq!((pending(&c), repo::load_sessions(&c).unwrap().len()), (0, 2));
    }

    #[test]
    fn saving_the_same_session_twice_does_not_duplicate_it() {
        let c = conn();
        let dir = scratch_dir("nudge-twice");
        start_detected(&c, "a");
        let ended = stop_now(&c, 3600);
        c.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('x', ?1, ?2, 1.0)", rusqlite::params![ended.start.to_rfc3339(), ended.end.to_rfc3339()]).unwrap();
        persist_ended(&c, &ended).unwrap();
        persist_ended(&c, &ended).unwrap();
        persist_ended(&c, &ended).unwrap();
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 2);
        std::fs::remove_dir_all(dir).ok();
    }


    #[test]
    fn a_session_from_moths_timer_is_marked_and_a_detected_one_is_not() {
        let c = conn();
        let dir = scratch_dir("timer-mark");
        start_detected(&c, "a");
        let (detected, _) = with_state_ending(&c, |s| {
            let e = s.stop(at(3600));
            (e.clone(), e.into_iter().collect())
        })
        .unwrap();
        persist_ended(&c, &detected.unwrap()).unwrap();
        with_state(&c, |s| s.start_timer("b", at(10_000), "t2".into())).unwrap();
        let (timed, _) = with_state_ending(&c, |s| {
            let e = s.stop(at(13_600));
            (e.clone(), e.into_iter().collect())
        })
        .unwrap();
        persist_ended(&c, &timed.unwrap()).unwrap();
        let starts = repo::timer_starts(&c).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!(saved.len(), 2);
        let marked: Vec<&str> = saved.iter().filter(|r| starts.contains(&r.start)).map(|r| r.appid.as_str()).collect();
        assert_eq!(marked, ["b"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_cloud_device_survives_the_watcher_saving_the_row_before_stop_does() {
        let c = conn();
        let dir = scratch_dir("device-race");
        start_detected(&c, "a");
        let ended = stop_now(&c, 3600);
        c.execute_batch("CREATE TABLE IF NOT EXISTS live_devices (session_id TEXT PRIMARY KEY, device TEXT NOT NULL)").ok();
        c.execute("INSERT OR REPLACE INTO live_devices (session_id, device) VALUES (?1, 'xbox')", [&ended.session_id]).unwrap();
        assert_eq!(save_pending(&c).unwrap(), 1);
        assert_eq!(persist_ended(&c, &ended).unwrap().as_deref(), Some("xbox"));
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn startup_recovery_saves_a_session_left_pending_by_a_crash() {
        let c = conn();
        let dir = scratch_dir("pending-crash");
        start_detected(&c, "a");
        stop_now(&c, 1800);
        recover_after_crash(&c, &dir, &[], at(2010), Some(at(2000))).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].minutes), (1, Some(30.0)));
        std::fs::remove_dir_all(dir).ok();
    }

    fn running_for(c: &Connection, appid: &str, secs: i64) {
        let live = moth_core::live::Live { appid: appid.into(), session_id: "t1".into(), start: Utc::now() - chrono::Duration::seconds(secs), source: LiveSource::Timer, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false };
        with_state(c, |s| s.live = Some(live)).unwrap();
    }

    #[test]
    fn undoing_stop_and_save_removes_the_saved_session_and_picks_the_recording_up_paused() {
        let mut c = conn();
        let dir = scratch_dir("undo-stop");
        running_for(&c, "a", 3600);
        let (state, entry) = stop_undoable(&c, &dir, None).unwrap();
        assert!(state.live.is_none());
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("a stop that saved should be undoable") };

        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        assert!(repo::load_sessions(&c).unwrap().is_empty());
        let back = read_state(&c).unwrap().live.unwrap();
        assert_eq!(back.appid, "a");
        assert_eq!(back.paused_at, Some(stopped_at));
        assert_eq!(back.session_id, "t1");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn removing_a_session_saves_nothing_and_undo_picks_it_back_up_paused() {
        let mut c = conn();
        let dir = scratch_dir("discard");
        running_for(&c, "a", 3600);
        with_state(&c, |s| s.live.as_mut().unwrap().source = LiveSource::Detected).unwrap();
        let (state, entry) = discard_undoable(&c, &dir, None).unwrap();
        assert!(state.live.is_none());
        assert!(repo::load_sessions(&c).unwrap().is_empty(), "no session row");
        assert_eq!(save_pending(&c).unwrap(), 0, "nothing waits to be saved");
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, removed_row }) = entry else { panic!("a removed session should be undoable") };
        assert_eq!(saved_row, None);
        let marks = |c: &Connection| c.query_row("SELECT COUNT(*) FROM removed_play", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((marks(&c), removed_row.is_some()), (1, true), "the removal is remembered so the store hours are not asked about");
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), removed_row).unwrap();
        assert_eq!(marks(&c), 0, "undo takes the answer back");
        let back = read_state(&c).unwrap().live.unwrap();
        assert_eq!((back.appid.as_str(), back.paused_at), ("a", Some(stopped_at)));
        assert!(repo::load_sessions(&c).unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn removing_a_timer_session_leaves_no_mark_because_nothing_shows_the_store_counted_it() {
        let c = conn();
        let dir = scratch_dir("discard-timer");
        running_for(&c, "a", 3600);
        let (_, entry) = discard_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { removed_row, .. }) = entry else { panic!("undoable") };
        assert_eq!(removed_row, None);
        assert_eq!(c.query_row("SELECT COUNT(*) FROM removed_play", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn undoing_a_stop_leaves_another_game_that_started_at_the_same_moment() {
        let mut c = conn();
        let dir = scratch_dir("undo-same-start");
        running_for(&c, "a", 3600);
        let start = read_state(&c).unwrap().live.unwrap().start.to_rfc3339();
        let end = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        repo::append_tracked_session(&c, &repo::TrackedSession { appid: "b", start: &start, end: &end, minutes: 60.0, flagged: false, note: None, device: None }).unwrap();
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("undoable") };
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        let left = repo::load_sessions(&c).unwrap();
        assert_eq!(left.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), ["b"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn undoing_a_stop_that_was_too_short_to_save_restores_the_recording_and_deletes_nothing() {
        let mut c = conn();
        let dir = scratch_dir("undo-short");
        repo::append_tracked_session(&c, &repo::TrackedSession { appid: "z", start: "2026-01-01T00:00:00+00:00", end: "2026-01-01T01:00:00+00:00", minutes: 60.0, flagged: false, note: None, device: None }).unwrap();
        running_for(&c, "a", 5);
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("the stop should be undoable") };
        assert!(saved_row.is_none());
        restore_stopped(&mut c, &prior, stopped_at, None, device.as_deref(), None).unwrap();
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1);
        assert!(read_state(&c).unwrap().live.is_some());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn undoing_a_stop_never_overwrites_a_session_recording_now() {
        let mut c = conn();
        let dir = scratch_dir("undo-busy");
        running_for(&c, "a", 3600);
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!() };
        running_for(&c, "b", 100);
        let err = restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap_err();
        assert!(err.to_string().contains("recording now"));
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1, "the saved session stays");
        assert_eq!(read_state(&c).unwrap().live.unwrap().appid, "b");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_stopped_game_that_is_still_open_is_not_picked_up_again_and_undo_still_works() {
        let mut c = conn();
        let dir = scratch_dir("stop-sticks");
        start_detected(&c, "a");
        let running = vec!["a".to_string()];
        let obs = Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() };
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        for n in 1..=3 {
            let (out, state) = with_state(&c, |s| s.tick(at(100 + n * 10), &obs, format!("n{n}"))).unwrap();
            assert!(out.started.is_none() && state.live.is_none(), "poll {n}");
        }
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("undoable") };
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        let state = read_state(&c).unwrap();
        assert!(state.live.is_some() && state.exit_blocked.is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn undoing_a_stop_gives_a_cloud_session_its_device_back() {
        let mut c = conn();
        let dir = scratch_dir("undo-device");
        running_for(&c, "a", 3600);
        crate::cloud_play::set_live_device(&c, "t1", "xbox").unwrap();
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("undoable") };
        assert!(crate::cloud_play::take_live_device(&c, "t1").unwrap().is_none(), "saving took the device");
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        assert_eq!(crate::cloud_play::take_live_device(&c, "t1").unwrap().as_deref(), Some("xbox"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn undoing_a_stop_too_short_to_save_still_gives_a_cloud_session_its_device_back() {
        let mut c = conn();
        let dir = scratch_dir("undo-short-device");
        running_for(&c, "a", 5);
        crate::cloud_play::set_live_device(&c, "t1", "xbox").unwrap();
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("undoable") };
        assert!(saved_row.is_none());
        assert_eq!(device.as_deref(), Some("xbox"));
        assert!(crate::cloud_play::take_live_device(&c, "t1").unwrap().is_none(), "ending took the device");
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        assert_eq!(crate::cloud_play::take_live_device(&c, "t1").unwrap().as_deref(), Some("xbox"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn recovery_ends_at_the_later_of_the_heartbeat_and_the_last_tick() {
        let c = conn();
        let dir = scratch_dir("later-beat");
        let running = vec!["a".to_string()];
        let obs = Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() };
        with_state(&c, |s| {
            s.tick(at(0), &obs, "s1".into());
            s.tick(at(3600), &obs, "s1".into());
        })
        .unwrap();
        recover_after_crash(&c, &dir, &[], at(3700), Some(at(0))).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].minutes), (1, Some(60.0)), "the stale heartbeat does not cut the session short");
        std::fs::remove_dir_all(dir).ok();
    }

    fn recovered(live: impl FnOnce(&mut moth_core::live::LiveState), running: &[&str], beat_ago: i64) -> bool {
        let c = conn();
        let dir = scratch_dir("recover-kinds");
        with_state(&c, live).unwrap();
        let running: Vec<String> = running.iter().map(|s| s.to_string()).collect();
        recover_after_crash(&c, &dir, &running, at(beat_ago), Some(at(0))).unwrap();
        std::fs::remove_dir_all(dir).ok();
        read_state(&c).unwrap().live.is_some()
    }

    #[test]
    fn a_watcher_restart_keeps_every_session_whose_process_is_not_gone() {
        let timer = |s: &mut moth_core::live::LiveState| drop(s.start_timer("nintendo:zelda", at(-3600), "t".into()));
        assert!(recovered(timer, &[], 30), "a console timer is not in any process list");
        assert!(recovered(timer, &[], 30));
        assert!(!recovered(|s| drop(s.start_cloud_timer("c", at(-3600), "t".into())), &[], 7200), "a cloud timer from before the PC was off");
        assert!(recovered(|s| drop(s.start_cloud_timer("c", at(-3600), "t".into())), &[], 30));
        let launched = |s: &mut moth_core::live::LiveState| drop(s.start_launched("gog:1", at(-3600), "l".into()));
        assert!(recovered(launched, &["gog:1"], 30), "a launched game found by the launcher stays");
        assert!(!recovered(launched, &[], 30), "a launched game whose processes are gone ends");
        let detected = |s: &mut moth_core::live::LiveState| {
            let running = vec!["a".to_string()];
            s.tick(at(-3600), &Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() }, "d".into());
        };
        assert!(recovered(detected, &["a"], 30));
        assert!(!recovered(detected, &[], 30), "gone, whatever the detection switch says");
        assert!(!recovered(detected, &["a"], 7200), "still running after a stale heartbeat: the time Moth was off is not counted, the next poll starts it afresh");
    }

    #[test]
    fn stopping_with_nothing_recording_has_nothing_to_undo() {
        let c = conn();
        let dir = scratch_dir("undo-none");
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        assert!(entry.is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_undo_that_cannot_save_the_recording_leaves_the_saved_session_where_it_was() {
        let mut c = conn();
        let dir = scratch_dir("undo-atomic");
        running_for(&c, "a", 3600);
        let (_, entry) = stop_undoable(&c, &dir, None).unwrap();
        let Some(crate::undo::UndoEntry::LiveStop { prior, stopped_at, saved_row, device, .. }) = entry else { panic!("undoable") };
        c.execute_batch("CREATE TRIGGER fail_live BEFORE UPDATE ON live_state BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).is_err());
        assert_eq!(repo::load_sessions(&c).unwrap().len(), 1, "the saved session is not lost");
        c.execute_batch("DROP TRIGGER fail_live").unwrap();
        restore_stopped(&mut c, &prior, stopped_at, saved_row, device.as_deref(), None).unwrap();
        assert!(repo::load_sessions(&c).unwrap().is_empty() && read_state(&c).unwrap().live.is_some());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_restart_with_no_heartbeat_ends_a_gone_session_at_the_last_poll_not_now() {
        let c = conn();
        let dir = scratch_dir("no-beat");
        let running = vec!["a".to_string()];
        let obs = Observation { running: &running, idle_limit_secs: 2700.0, detect_games: true, ..Default::default() };
        with_state(&c, |s| {
            s.tick(at(0), &obs, "s1".into());
            s.tick(at(3600), &obs, "s1".into());
        })
        .unwrap();
        recover_after_crash(&c, &dir, &[], at(10 * 3600), None).unwrap();
        let saved = repo::load_sessions(&c).unwrap();
        assert_eq!((saved.len(), saved[0].minutes), (1, Some(60.0)), "the ten hours the PC was off are not play");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn recovery_reads_the_running_games_under_the_lock_so_a_fresh_launch_is_kept() {
        let c = conn();
        let dir = scratch_dir("recover-fresh");
        with_state(&c, |s| drop(s.start_launched("gog:1", at(0), "l".into()))).unwrap();
        recover_after_crash_with(&c, &dir, || vec!["gog:1".to_string()], at(30), Some(at(0))).unwrap();
        assert!(read_state(&c).unwrap().live.is_some());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn locked_lets_the_state_functions_inside_it_reuse_the_lock_and_releases_it_after() {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let out = locked(|| {
            crate::db::write(&c, |tx| {
                with_state(tx, |s| s.exit_blocked.push(("a".into(), 0)))?;
                with_state_ending(tx, |s| ((), { s.exit_blocked.clear(); vec![] }))?;
                anyhow::Ok(7)
            })
            .unwrap()
        });
        assert_eq!(out, 7);
        assert!(LOCK.try_lock().is_ok());
        assert!(!LOCK_HELD.with(|h| h.get()));
    }
}
