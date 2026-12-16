//! "Time's up" (Phase 12g, opt-in): the Tonight choice is kept in `tonight_budget.json`; the watcher
//! checks it after each poll while a game records. Rules in `moth_core::times_up`.

use crate::ipc::IpcResult;
use std::path::Path;
use std::sync::Mutex;

use moth_core::live::LiveState;
use moth_core::times_up::{self, Budget};
use rusqlite::Connection;
use tauri_plugin_notification::NotificationExt;

pub const FILE: &str = "tonight_budget.json";

fn read(data_dir: &Path) -> Option<Budget> {
    std::fs::read_to_string(data_dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// The command (a new budget) and the watcher (marking the note sent) both read-change-write the file.
static BUDGET_LOCK: Mutex<()> = Mutex::new(());

fn locked() -> std::sync::MutexGuard<'static, ()> {
    BUDGET_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Written whole under a temporary name and renamed over the file, so a reader never sees half of it.
fn write(data_dir: &Path, b: &Budget) {
    let Ok(text) = serde_json::to_string(b) else { return };
    let tmp = data_dir.join(format!("{FILE}.tmp"));
    if std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, data_dir.join(FILE))).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn set_budget(data_dir: &Path, hours: f64, label: String) {
    let _guard = locked();
    if !hours.is_finite() || !(0.0..=12.0).contains(&hours) {
        let _ = std::fs::remove_file(data_dir.join(FILE));
        return;
    }
    write(data_dir, &Budget { hours, label, set_at: chrono::Utc::now().to_rfc3339(), day: times_up::evening_day(chrono::Local::now().naive_local()), notified: false });
}

/// Tonight's "Suggestions", picked by the person; 0 hours (All evening) is kept so Tonight reopens on
/// it, and never nudges.
#[tauri::command]
pub async fn set_tonight_budget(app: tauri::AppHandle, hours: f64, label: String) -> IpcResult<()> {
    crate::writer::run(&app, "set_tonight_budget", move |app| set_tonight_budget_now(tauri::Manager::state(app), hours, label)).await
}

pub fn set_tonight_budget_now(state: tauri::State<crate::commands::AppState>, hours: f64, label: String) -> Result<(), String> {
    set_budget(&state.data_dir, hours, label);
    Ok(())
}

/// The chip picked this evening, so Tonight opens on it again.
pub fn chosen_label(data_dir: &Path, now_local: chrono::NaiveDateTime) -> Option<String> {
    let _guard = locked();
    read(data_dir).filter(|b| b.day == times_up::evening_day(now_local)).map(|b| b.label)
}

/// Seconds played since `since`: the saved sessions that started then (summed by the database, not
/// loaded) plus the running one.
fn played_since(conn: &Connection, live: &LiveState, since: chrono::DateTime<chrono::Utc>, now: chrono::DateTime<chrono::Utc>) -> f64 {
    let saved_minutes: f64 = conn
        .query_row("SELECT COALESCE(SUM(minutes), 0) FROM sessions WHERE julianday(start) >= julianday(?1)", [since.to_rfc3339()], |r| r.get(0))
        .unwrap_or(0.0);
    let running = live.live.as_ref().map_or(0.0, |l| l.played_secs(now).min(((now - since).num_milliseconds() as f64 / 1000.0).max(0.0)));
    saved_minutes * 60.0 + running
}

/// The game's name from the library (Steam, GOG, Epic or one added by hand); "your game" when unknown.
fn game_label(conn: &Connection, appid: &str) -> String {
    crate::repo::game_name(conn, appid).ok().filter(|n| n != appid).unwrap_or_else(|| moth_core::i18n::tr(crate::repo::language(conn), "your game"))
}

/// The note to send now, if tonight's time is used and the person asked for it; marks it sent first, so
/// it is returned once.
fn due_note(conn: &Connection, data_dir: &Path, live: &LiveState, now: chrono::DateTime<chrono::Utc>, now_local: chrono::NaiveDateTime) -> Option<(String, String)> {
    let current = live.live.as_ref()?;
    let _guard = locked();
    let mut b = read(data_dir)?;
    let today = times_up::evening_day(now_local);
    if b.notified || b.day != today {
        return None;
    }
    let uuid = crate::repo::current_user(conn).ok()?;
    if !crate::repo::load_settings_toggles(conn, &uuid).ok().and_then(|t| t.get(times_up::TOGGLE_KEY).copied()).unwrap_or(false) {
        return None;
    }
    let since = chrono::DateTime::parse_from_rfc3339(&b.set_at).ok()?.with_timezone(&chrono::Utc);
    let played = played_since(conn, live, since, now);
    if !times_up::due(&b, &today, played) {
        return None;
    }
    let (title, body) = times_up::note(crate::repo::language(conn), &b, played, &game_label(conn, &current.appid));
    b.notified = true;
    write(data_dir, &b);
    let _ = crate::repo::push_notification(conn, &uuid, &format!("times_up:{today}"), &title, &body, &now.to_rfc3339());
    Some((title, body))
}

/// After a watcher poll: sends the one note when tonight's time is used, if the person asked for it.
pub fn check(conn: &Connection, data_dir: &Path, app: Option<&tauri::AppHandle>, live: &LiveState) {
    let Some(app) = app else { return };
    let Some((title, body)) = due_note(conn, data_dir, live, chrono::Utc::now(), chrono::Local::now().naive_local()) else { return };
    if let Err(e) = app.notification().builder().title(&title).body(&body).show() {
        eprintln!("time's up notification failed (non-fatal): {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::live::{Live, LiveSource};
    use std::path::PathBuf;

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("moth-times-up-tmp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(FILE).join("blocker")).unwrap();
        write(&dir, &Budget { hours: 1.0, label: "x".into(), set_at: chrono::Utc::now().to_rfc3339(), day: "d".into(), notified: false });
        assert!(!dir.join(format!("{FILE}.tmp")).exists());
        std::fs::remove_dir_all(dir).ok();
    }

    fn setup(label: &str) -> (Connection, PathBuf, chrono::DateTime<chrono::Utc>) {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-times-up-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, times_up::TOGGLE_KEY, true).unwrap();
        let now = chrono::Utc::now();
        let set_at = now - chrono::Duration::minutes(50);
        write(&dir, &Budget { hours: 1.0, label: "1 hour".into(), set_at: set_at.to_rfc3339(), day: times_up::evening_day(now.with_timezone(&chrono::Local).naive_local()), notified: false });
        (conn, dir, now)
    }

    fn local(now: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime {
        now.with_timezone(&chrono::Local).naive_local()
    }

    fn live_on(appid: &str, now: chrono::DateTime<chrono::Utc>) -> LiveState {
        let live = Live { appid: appid.into(), session_id: "s".into(), start: now - chrono::Duration::minutes(20), source: LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false };
        LiveState { live: Some(live), ..Default::default() }
    }

    #[test]
    fn a_steam_game_is_named_and_the_note_goes_once() {
        let (conn, dir, now) = setup("steam");
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', '1145360', 'Hades', 0)", []).unwrap();
        let start = (now - chrono::Duration::minutes(45)).to_rfc3339();
        crate::repo::append_tracked_session(&conn, &crate::repo::TrackedSession { appid: "1145360", start: &start, end: &now.to_rfc3339(), minutes: 40.0, flagged: false, note: None, device: None, recovered: false }).unwrap();
        let live = live_on("1145360", now);
        let (title, body) = due_note(&conn, &dir, &live, now, local(now)).expect("40m saved + 20m running is the hour");
        assert_eq!(title, "Time's up for today");
        assert!(body.contains("Hades"), "{body}");
        assert!(due_note(&conn, &dir, &live, now, local(now)).is_none(), "sent once");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_budget_set_while_the_note_is_marked_sent_is_never_lost_or_torn() {
        let (conn, dir, now) = setup("race");
        let live = live_on("x", now);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (dir, stop) = (dir.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut torn = 0;
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    if read(&dir).is_none() {
                        torn += 1;
                    }
                }
                torn
            })
        };
        for i in 0..300 {
            set_budget(&dir, 1.0 + f64::from(i % 3), "x".into());
            let _ = due_note(&conn, &dir, &live, now, local(now));
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(reader.join().unwrap(), 0, "a reader never sees a half-written file");
        set_budget(&dir, 2.0, "2 hours".into());
        let b = read(&dir).unwrap();
        assert!(!b.notified && b.hours == 2.0, "the newest budget stands");
        assert!(!dir.join(format!("{FILE}.tmp")).exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn all_evening_is_remembered_for_the_evening_and_never_nudges() {
        let (conn, dir, now) = setup("all-evening");
        let live = live_on("1145360", now);
        set_budget(&dir, 0.0, "3+ hours".into());
        assert_eq!(chosen_label(&dir, local(now)).as_deref(), Some("3+ hours"));
        assert!(due_note(&conn, &dir, &live, now + chrono::Duration::hours(6), local(now)).is_none());
        set_budget(&dir, f64::NAN, "x".into());
        assert!(chosen_label(&dir, local(now)).is_none(), "a nonsense length clears it");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_unknown_game_reads_your_game_and_sessions_before_the_budget_do_not_count() {
        let (conn, dir, now) = setup("unknown");
        let old = (now - chrono::Duration::hours(5)).to_rfc3339();
        crate::repo::append_tracked_session(&conn, &crate::repo::TrackedSession { appid: "x", start: &old, end: &old, minutes: 300.0, flagged: false, note: None, device: None, recovered: false }).unwrap();
        assert!(due_note(&conn, &dir, &live_on("x", now), now, local(now)).is_none(), "5 hours earlier is not tonight's time");
        assert_eq!(game_label(&conn, "x"), "your game");
        crate::repo::insert_local_game(&conn, "local:y", "Y Game").unwrap();
        assert_eq!(game_label(&conn, "local:y"), "Y Game");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_budget_set_in_the_evening_still_fires_after_midnight_but_not_the_next_evening() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-times-up-midnight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, times_up::TOGGLE_KEY, true).unwrap();
        let at = |d: &str| chrono::NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").unwrap();
        let now = chrono::Utc::now();
        let budget = Budget { hours: 1.0, label: "1 hour".into(), set_at: (now - chrono::Duration::minutes(90)).to_rfc3339(), day: times_up::evening_day(at("2026-10-15 23:10")), notified: false };
        let live = live_on("x", now);
        let start = (now - chrono::Duration::minutes(80)).to_rfc3339();
        crate::repo::append_tracked_session(&conn, &crate::repo::TrackedSession { appid: "x", start: &start, end: &now.to_rfc3339(), minutes: 45.0, flagged: false, note: None, device: None, recovered: false }).unwrap();
        write(&dir, &budget);
        assert!(due_note(&conn, &dir, &live, now, at("2026-10-16 00:40")).is_some(), "00:40 is still the evening of the 15th");
        write(&dir, &budget);
        assert!(due_note(&conn, &dir, &live, now, at("2026-10-16 18:00")).is_none(), "the next evening is a new day");
        std::fs::remove_dir_all(dir).ok();
    }
}
