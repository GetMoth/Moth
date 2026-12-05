//! Things Moth does by itself while it runs (Phase 12g): a daily copy of the database, kept for a week,
//! and a store sync when the last one is old. One background thread, a check every half hour; both
//! stand aside while Delete all runs. See src-tauri/README.md "Routines".

use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::Manager;

use crate::commands::AppState;

pub const BACKUP_DIR: &str = "backups";
pub const KEEP_BACKUPS: usize = 7;
pub const AUTO_SYNC_KEY: &str = "auto_sync";
/// A store sync runs by itself when the newest one is older than this.
pub const SYNC_EVERY_HOURS: i64 = 6;
const FIRST_CHECK: Duration = Duration::from_secs(90);
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);

pub fn backup_name(day: &str) -> String {
    format!("moth-{day}.sqlite3")
}

/// Backups to remove so only the newest `keep` remain; names sort by date.
pub fn to_prune(mut names: Vec<String>, keep: usize) -> Vec<String> {
    names.retain(|n| n.starts_with("moth-") && n.ends_with(".sqlite3"));
    names.sort();
    let excess = names.len().saturating_sub(keep);
    names.into_iter().take(excess).collect()
}

/// Copies the database once a day into `backups/` (a consistent copy through `VACUUM INTO`) and keeps
/// the last week. Answers with the file written, if one was.
pub fn daily_backup(conn: &rusqlite::Connection, data_dir: &Path, day: &str) -> anyhow::Result<Option<PathBuf>> {
    let dir = data_dir.join(BACKUP_DIR);
    let target = dir.join(backup_name(day));
    if target.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{}.part", backup_name(day)));
    let _ = std::fs::remove_file(&tmp);
    conn.execute("VACUUM INTO ?1", rusqlite::params![tmp.to_string_lossy()])?;
    std::fs::rename(&tmp, &target)?;
    let names: Vec<String> = std::fs::read_dir(&dir)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    for old in to_prune(names, KEEP_BACKUPS) {
        let _ = std::fs::remove_file(dir.join(old));
    }
    Ok(Some(target))
}

/// Whether a sync is due: never synced, or the newest sync is older than `every_hours`.
pub fn sync_due(last_syncs: &[Option<String>], now: chrono::DateTime<chrono::Utc>, every_hours: i64) -> bool {
    let newest = last_syncs.iter().flatten().filter_map(|at| crate::sync_state::seconds_since(at, now)).min();
    newest.is_none_or(|secs| secs >= every_hours * 3600)
}

pub(crate) fn auto_sync_on(conn: &rusqlite::Connection) -> bool {
    crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(AUTO_SYNC_KEY).copied()).unwrap_or(false)
}

/// Whether an automatic store sync should start now: a store is connected, the switch is on and the newest sync is old.
pub(crate) fn auto_sync_wanted(conn: &rusqlite::Connection, any_store: bool, now: chrono::DateTime<chrono::Utc>) -> bool {
    if !any_store || !auto_sync_on(conn) {
        return false;
    }
    let last: Vec<Option<String>> = crate::sync_state::load(conn).map(|m| m.into_values().map(|s| s.last_sync_at).collect()).unwrap_or_default();
    sync_due(&last, now, SYNC_EVERY_HOURS)
}

fn maybe_sync(app: &tauri::AppHandle, state: &AppState) {
    let Ok(conn) = state.open() else { return };
    let c = crate::settings::connections(&state.repo_root, &state.data_dir);
    if !auto_sync_wanted(&conn, c.steam || c.gog || c.epic || c.itch || c.xbox, chrono::Utc::now()) {
        return;
    }
    drop(conn);
    log::info!("automatic store sync starts");
    match tauri::async_runtime::block_on(crate::sync::start_background(app.clone())) {
        Ok(()) => {
            if let Ok(conn) = state.open() {
                if let Ok(live) = crate::live::read_state(&conn) {
                    // The shell refetches what it shows on this event.
                    crate::live::notify_changed(Some(app), &live);
                }
            }
        }
        Err(e) => log::warn!("automatic store sync failed reason={}", moth_core::diag_log::value(&e.to_string())),
    }
}

/// A failed HowLongToBeat read is tried again on its own schedule (15 minutes, 1 hour, 4 hours, then 12), without a store sync.
fn maybe_lengths(app: &tauri::AppHandle, state: &AppState, wiping: &crate::wiping::Wiping) {
    let Some(control) = app.try_state::<crate::sync_control::SyncControl>() else { return };
    if crate::hltb_status::load(&state.data_dir).is_none() {
        return;
    }
    let Some(_run) = control.begin("lengths") else { return };
    let Ok(conn) = state.open() else { return };
    let gate = control.gate(wiping);
    if let Err(e) = crate::sync::retry_lengths(&state.repo_root, &state.data_dir, &conn, &gate, chrono::Utc::now()) {
        log::warn!("lengths retry failed reason={}", moth_core::diag_log::value(&e));
    }
}

/// What the price pass does before it opens the library.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PricesStep {
    /// No key saved: nothing to do and nothing to say.
    Skip,
    /// The keychain could not say whether a key is saved; the reason goes to the log, the note says the keychain is locked.
    Locked(String),
    Run,
}

pub(crate) fn prices_step(data_dir: &Path) -> PricesStep {
    match crate::itad_key::saved(data_dir) {
        Ok(true) => PricesStep::Run,
        Ok(false) => PricesStep::Skip,
        Err(e) => PricesStep::Locked(e),
    }
}

/// A device with no store connected (a phone) never starts a store sync, so its wishlist prices are checked here. A game
/// checked in the last day is left alone, so every half hour costs nothing until something is due.
fn maybe_prices(app: &tauri::AppHandle, state: &AppState, wiping: &crate::wiping::Wiping) {
    use moth_core::deals_note::Outcome;
    let note = |outcome: Outcome, reason: &str| {
        log::warn!("itad prices not run reason={}", moth_core::diag_log::value(reason));
        crate::itad_commands::note_check(&state.data_dir, outcome);
    };
    let Some(control) = app.try_state::<crate::sync_control::SyncControl>() else { return note(Outcome::CouldNotStart, "no sync control on this device") };
    match prices_step(&state.data_dir) {
        PricesStep::Run => {}
        PricesStep::Skip => return,
        PricesStep::Locked(e) => return note(Outcome::KeyLocked, &e),
    }
    let mut conn = match crate::db::open(&state.data_dir.join("moth.sqlite3")) {
        Ok(c) => c,
        Err(e) => return note(Outcome::CouldNotOpenLibrary, &e.to_string()),
    };
    let gate = control.gate(wiping);
    crate::itad_commands::refresh_in(&mut conn, &state.data_dir, &gate);
}

/// One step of the pass: a panic in it is logged and the later steps still run.
fn guarded<T>(name: &str, step: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(step)).map_err(|_| log::warn!("routine step panicked step={name}")).ok()
}

pub fn start(app: &tauri::AppHandle) {
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_loop("routines", FIRST_CHECK, CHECK_EVERY, move |work| {
        let (Some(state), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<crate::wiping::Wiping>()) else { return };
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        if let Ok(conn) = state.open() {
            if let Err(e) = daily_backup(&conn, &state.data_dir, &day) {
                log::warn!("daily backup failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                crate::problems::record_classified(moth_core::problem_report::ProblemKind::Sync, &format!("daily backup failed: {e}"), moth_core::error_catalog::Source::Other);
            }
        }
        if work.cancelled() {
            return;
        }
        guarded("sync", || maybe_sync(&app, &state));
        if work.cancelled() {
            return;
        }
        guarded("prices", || maybe_prices(&app, &state, &wiping));
        if work.cancelled() {
            return;
        }
        guarded("lengths", || maybe_lengths(&app, &state, &wiping));
        if work.cancelled() {
            return;
        }
        if guarded("connectors", || crate::unofficial_connectors::maybe_sync_all(&state, &wiping)).unwrap_or(false) {
            crate::phone_glance::nudge(&app);
        }
        if work.cancelled() {
            return;
        }
        guarded("updates", || crate::updates::maybe_check(&state, &wiping));
        if work.cancelled() {
            return;
        }
        crate::licence_upkeep::routine(&state, &wiping);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_week_of_backups_is_kept() {
        let names: Vec<String> = (1..=10).map(|d| backup_name(&format!("2026-10-{d:02}"))).chain(["notes.txt".to_string(), "moth-2026-10-11.sqlite3.part".to_string()]).collect();
        assert_eq!(to_prune(names, 7), ["moth-2026-10-01.sqlite3", "moth-2026-10-02.sqlite3", "moth-2026-10-03.sqlite3"]);
    }

    #[test]
    fn a_daily_backup_is_a_real_database_written_once_a_day() {
        let dir = std::env::temp_dir().join(format!("moth-routines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let first = daily_backup(&conn, &dir, "2026-10-15").unwrap().expect("first of the day");
        assert!(daily_backup(&conn, &dir, "2026-10-15").unwrap().is_none(), "once a day");
        let copy = rusqlite::Connection::open(&first).unwrap();
        let tables: i64 = copy.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'sessions'", [], |r| r.get(0)).unwrap();
        assert_eq!(tables, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sync_is_due_when_the_newest_is_old_or_there_is_none() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-15T20:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert!(sync_due(&[None, None], now, 6));
        assert!(!sync_due(&[Some("2026-10-15T17:00:00Z".into()), Some("2026-10-10T17:00:00Z".into())], now, 6), "the newest counts");
        assert!(sync_due(&[Some("2026-10-15T13:00:00Z".into())], now, 6));
    }

    fn at(s: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)
    }

    #[test]
    fn an_automatic_sync_needs_a_store_the_switch_and_an_old_sync() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let now = at("2026-10-15T20:00:00Z");
        assert!(!auto_sync_wanted(&conn, false, now), "no store connected");
        assert!(auto_sync_wanted(&conn, true, now), "connected, switch on by default, never synced");
        crate::sync_state::record_success(&conn, Path::new("."), "steam", "2026-10-15T19:00:00Z").unwrap();
        assert!(!auto_sync_wanted(&conn, true, now), "a fresh sync");
        crate::sync_state::record_success(&conn, Path::new("."), "steam", "2026-10-15T10:00:00Z").unwrap();
        assert!(auto_sync_wanted(&conn, true, now), "a stale sync");
        let user = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &user, AUTO_SYNC_KEY, false).unwrap();
        assert!(!auto_sync_wanted(&conn, true, now), "switched off");
    }

    #[test]
    fn a_garbled_sync_time_counts_as_never_synced() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        crate::sync_state::record_success(&conn, Path::new("."), "gog", "not a time").unwrap();
        assert!(auto_sync_wanted(&conn, true, at("2026-10-15T20:00:00Z")));
    }

    #[test]
    fn the_price_pass_runs_only_with_a_saved_key() {
        let dir = std::env::temp_dir().join(format!("moth-routines-prices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(prices_step(&dir), PricesStep::Skip);
        crate::itad_key::save_checked(&dir, "goodkey", &crate::wiping::Wiping::default(), |_| Ok(())).unwrap();
        assert_eq!(prices_step(&dir), PricesStep::Run);
        crate::itad_key::clear(&dir).unwrap();
        assert_eq!(prices_step(&dir), PricesStep::Skip);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
