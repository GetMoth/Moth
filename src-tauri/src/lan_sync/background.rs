use super::*;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use moth_core::events::chunk::SyncKey;
use rusqlite::Connection;
use tauri::Manager;

use crate::commands::AppState;

/// After the events: a phone asks the paired devices for the covers it lacks. Whatever happens here,
/// the pass above is already finished and nothing is reported.
fn cover_step(app: &tauri::AppHandle, data_dir: &std::path::Path, conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) {
    if !crate::lan_covers::ASKS_FOR_COVERS || stop() {
        return;
    }
    if crate::lan_covers::fetch_from_peers(conn, key, &data_dir.join("art"), stop) > 0 {
        use tauri::Emitter;
        app.emit(crate::events::COVERS_CHANGED, ()).ok();
    }
}

/// After the covers, at most every five minutes: swaps the optional service keys (IsThereAnyDeal, SteamGridDB, IGDB)
/// with the paired devices, each side giving the ones the other lacks, so they are typed once. Never an error.
fn key_step(app: &tauri::AppHandle, data_dir: &std::path::Path, conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) {
    use tauri::Manager;
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let Some(wiping) = app.try_state::<crate::wiping::Wiping>() else { return };
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let gained = crate::lan_keys::fetch_from_peers(conn, key, data_dir, &wiping, stop) + if stop() { 0 } else { crate::lan_dates::fetch_from_peers(conn, key, data_dir, &wiping, stop) };
    if stop() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if gained == 0 {
        return;
    }
    crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library, moth_core::data_changed::DataArea::Settings]);
    if let Some(gate) = app.try_state::<crate::sync_control::SyncControl>().map(|c| c.gate(&wiping)) {
        let data_dir = data_dir.to_path_buf();
        std::thread::spawn(move || {
            if let Ok(mut conn) = crate::db::open(&data_dir.join("moth.sqlite3")) {
                crate::itad_commands::refresh_in(&mut conn, &data_dir, &gate);
            }
        });
    }
}

/// Tells the open screens when a paired device's game appeared or ended (or its device was forgotten), so Tonight
/// shows it without waiting for a poll, and on a phone asks for a look at the "Playing … on …" lines (`playing_elsewhere`).
pub(crate) fn tell_screens_of_peer_game(app: &tauri::AppHandle, conn: &Connection) {
    if crate::peer_live::take_changed() {
        if let Ok(state) = crate::live::read_state(conn) {
            crate::live::notify_changed(Some(app), &state);
        }
        if crate::playing_elsewhere::on(conn) {
            crate::playing_elsewhere::look_soon();
        }
    }
}

static NUDGING: AtomicBool = AtomicBool::new(false);

/// This device's own game just started, stopped or paused: runs a pass over the saved peers right away, so the other device shows it within seconds instead of at the next minute's pass. One runs at a time, and a pass that finds the peer off says nothing.
pub fn nudge(app: &tauri::AppHandle) {
    if NUDGING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else {
        NUDGING.store(false, Ordering::SeqCst);
        return;
    };
    let app = app.clone();
    let spawned = tasks.spawn_job("lan_nudge", move |work| {
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                NUDGING.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done;
        let outcome = (|| -> Result<()> {
            let state = app.try_state::<AppState>().context("no app state")?;
            if crate::secrets::background_paused() {
                return Ok(());
            }
            let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
            if peers(&conn)?.is_empty() {
                return Ok(());
            }
            let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
            sync_peers_quietly(&conn, &key, &|| work.cancelled())?;
            tell_screens_of_peer_game(&app, &conn);
            Ok(())
        })();
        if let Err(e) = outcome {
            log::debug!("live nudge pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    });
    if !spawned {
        NUDGING.store(false, Ordering::SeqCst);
    }
}

static LAST_FOCUS: Mutex<Option<Instant>> = Mutex::new(None);

/// The window came to the front: a pass over the saved peers, so what changed meanwhile shows without waiting for the minute. At most every twenty seconds.
pub fn nudge_on_focus(app: &tauri::AppHandle) {
    {
        let mut last = LAST_FOCUS.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return;
        }
        *last = Some(Instant::now());
    }
    nudge(app);
}

/// Starts the listener if this device was set to accept connections, and the pass over saved peers.
pub fn start(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if state.open().ok().and_then(|c| listening(&c).ok()).unwrap_or(false) {
            let _ = apply_listening(app, true);
        }
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let stopper = app.clone();
    tasks.add_service(crate::tasks::Service {
        name: "lan_listener",
        pause: Box::new(|_| true),
        resume: Box::new(|| {}),
        shutdown: Box::new(move |_| apply_listening(&stopper, false).is_ok()),
    });
    let app = app.clone();
    tasks.spawn_loop("lan_peers", EVERY, EVERY, move |work| {
        let Some(state) = app.try_state::<AppState>() else { return };
        if crate::secrets::background_paused() {
            log::debug!("peer pass skipped: the keychain was locked a short while ago");
            return;
        }
        let outcome = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| {
            if peers(&conn)?.is_empty() {
                crate::sync_problems::prune_network(&conn, &[], true);
                reconcile_silences(&conn);
                return Ok(());
            }
            let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
            let pass = sync_peers(&conn, &key, &|| work.cancelled());
            tell_screens_of_peer_game(&app, &conn);
            pass?;
            note_long_silences(&conn);
            cover_step(&app, &state.data_dir, &conn, &key, &|| work.cancelled());
            key_step(&app, &state.data_dir, &conn, &key, &|| work.cancelled());
            Ok(())
        });
        if let Err(e) = outcome {
            log::warn!("peer pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            crate::problems::record_known(moth_core::problem_report::ProblemKind::Sync, &format!("{e:#}"), moth_core::error_catalog::Source::Other);
        }
    });
}
