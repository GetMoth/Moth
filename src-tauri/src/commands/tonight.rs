use crate::ipc::IpcResult;

use tauri::State;

use moth_core::toasts;

use crate::undo::UndoStore;
use crate::{repo, views};

use super::*;

/// The "Welcome back" question for the game that just stopped recording; none when the session was too short or is gone.
#[tauri::command(async)]
pub fn get_coming_back(state: State<AppState>, appid: String) -> IpcResult<Option<moth_core::coming_back::ComingBackView>> {
    let conn = state.open_read()?;
    Ok(crate::coming_back::build(&conn, &state.data_dir, &appid, chrono::Utc::now(), chrono::Local).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn get_tonight_view(state: State<AppState>) -> IpcResult<moth_core::tonight_view::TonightView> {
    let conn = state.open_read()?;
    Ok(crate::tonight::build_view(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn get_coming_up(state: State<AppState>) -> IpcResult<moth_core::tonight_view::ComingUpView> {
    let conn = state.open_read()?;
    Ok(crate::tonight::coming_up(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn preview_plan(state: State<AppState>, hours: f64, lanes: u32) -> IpcResult<moth_core::tonight_view::PlanView> {
    let conn = state.open_read()?;
    Ok(crate::tonight::preview_plan(&conn, &state.data_dir, hours, lanes).map_err(|e| e.to_string())?)
}

pub(super) type Change = Result<crate::tonight::TonightChange, String>;

#[tauri::command]
pub async fn tonight_queue_move(app: tauri::AppHandle, appid: String, to_index: usize) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_queue_move", move |app| tonight_queue_move_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, to_index)).await
}

pub fn tonight_queue_move_now(state: State<AppState>, undo: State<UndoStore>, appid: String, to_index: usize) -> Change {
    let data_dir = state.data_dir.clone();
    crate::tonight::change_if(&state, &undo, |conn, prefs| move_in_queue(conn, &data_dir, prefs, &appid, to_index))
}

/// `None` when the game is not in the queue as shown: nothing moves, so nothing is saved or announced.
fn move_in_queue(conn: &rusqlite::Connection, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, appid: &str, to_index: usize) -> Result<Option<String>, String> {
    ensure_game_known(conn, appid)?;
    let steam_id = repo::linked_steam_id(conn).map_err(|e| e.to_string())?;
    let sessions = repo::load_sessions(conn).map_err(|e| e.to_string())?;
    let cards = views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, prefs).map_err(|e| e.to_string())?;
    let shown = crate::tonight::shown_queue_ids(&cards);
    let queue_len = prefs.selected.iter().filter(|a| shown.contains(*a)).count();
    let Some(from) = prefs.selected.iter().filter(|a| shown.contains(*a)).position(|a| a == appid) else { return Ok(None) };
    prefs.selected = moth_core::tonight_view::reorder_queue(&prefs.selected, |a| shown.contains(a), appid, to_index);
    Ok(Some(toasts::queue_moved(crate::repo::language(conn), &crate::tonight::name_of(conn, appid), from, to_index, queue_len)))
}

#[tauri::command]
pub async fn tonight_queue_add(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_queue_add", move |app| tonight_queue_add_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn tonight_queue_add_now(state: State<AppState>, undo: State<UndoStore>, appid: String) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        ensure_game_known(conn, &appid)?;
        crate::tonight::queue_add(prefs, &appid);
        Ok(crate::tonight::queue_add_toast(conn, &appid))
    })
}

#[tauri::command]
pub async fn tonight_queue_remove(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_queue_remove", move |app| tonight_queue_remove_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn tonight_queue_remove_now(state: State<AppState>, undo: State<UndoStore>, appid: String) -> Change {
    crate::tonight::change_if(&state, &undo, |conn, prefs| Ok(remove_from_queue(prefs, &appid).then(|| toasts::queue_removed(crate::repo::language(conn), &crate::tonight::name_of(conn, &appid)))))
}

/// `false` when the game was not in the queue: nothing changes, so nothing is saved or announced.
fn remove_from_queue(prefs: &mut moth_core::prefs::Prefs, appid: &str) -> bool {
    let before = prefs.selected.len();
    prefs.selected.retain(|a| a != appid);
    prefs.selected.len() != before
}

#[tauri::command]
pub async fn tonight_set_games_at_once(app: tauri::AppHandle, count: i64) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_games_at_once", move |app| tonight_set_games_at_once_now(tauri::Manager::state(app), tauri::Manager::state(app), count)).await
}

pub fn tonight_set_games_at_once_now(state: State<AppState>, undo: State<UndoStore>, count: i64) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        prefs.plan_slots = count.clamp(1, crate::prefs::MAX_PLAN_LANES);
        Ok(toasts::games_at_once(crate::repo::language(conn), prefs.plan_slots))
    })
}

/// `lane` is 0-based; `None` goes back to Auto.
#[tauri::command]
pub async fn tonight_set_pin(app: tauri::AppHandle, appid: String, lane: Option<i64>) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_pin", move |app| tonight_set_pin_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, lane)).await
}

pub fn tonight_set_pin_now(state: State<AppState>, undo: State<UndoStore>, appid: String, lane: Option<i64>) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        if lane.is_some() {
            ensure_game_known(conn, &appid)?;
        }
        let name = crate::tonight::name_of(conn, &appid);
        match lane {
            Some(l) if (0..crate::prefs::MAX_PLAN_LANES).contains(&l) => {
                prefs.plan_pins.insert(appid, l);
            }
            Some(l) => return Err(format!("lane {l} is outside 0..{}", crate::prefs::MAX_PLAN_LANES)),
            None => {
                prefs.plan_pins.remove(&appid);
            }
        }
        Ok(toasts::pin_set(crate::repo::language(conn), &name, lane))
    })
}

/// A date as `YYYY-MM-DD`, zero-padded: chrono also reads `2026-1-5`, and the stored text is compared
/// as text elsewhere.
pub(crate) fn iso_day(text: &str) -> Result<(chrono::NaiveDate, String), String> {
    let date = chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|_| format!("not a date: {text}"))?;
    Ok((date, date.format("%Y-%m-%d").to_string()))
}

/// `due` is an ISO date; `None` clears the finish-by date.
#[tauri::command]
pub async fn tonight_set_due(app: tauri::AppHandle, appid: String, due: Option<String>) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_due", move |app| tonight_set_due_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, due)).await
}

pub fn tonight_set_due_now(state: State<AppState>, undo: State<UndoStore>, appid: String, due: Option<String>) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        ensure_game_known(conn, &appid)?;
        let name = crate::tonight::name_of(conn, &appid);
        let set = due.is_some();
        prefs.plan_due_release.remove(&appid);
        clear_moved_note(conn, &appid)?;
        match due {
            Some(d) => {
                prefs.plan_due.insert(appid, iso_day(&d)?.1);
            }
            None => {
                prefs.plan_due.remove(&appid);
            }
        }
        Ok(toasts::due_set(crate::repo::language(conn), &name, set))
    })
}

#[tauri::command]
pub async fn tonight_set_goal(app: tauri::AppHandle, hours: f64) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_goal", move |app| tonight_set_goal_now(tauri::Manager::state(app), tauri::Manager::state(app), hours)).await
}

pub fn tonight_set_goal_now(state: State<AppState>, undo: State<UndoStore>, hours: f64) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        prefs.hours_per_week = crate::tonight::clamp_goal(hours);
        Ok(toasts::goal_set(crate::repo::language(conn), &moth_core::format::fh(prefs.hours_per_week)))
    })
}

/// A reminder for a planned night (`day` is an ISO date); `appid: None` clears it.
#[tauri::command]
pub async fn tonight_set_reminder(app: tauri::AppHandle, day: String, appid: Option<String>) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_reminder", move |app| tonight_set_reminder_now(tauri::Manager::state(app), tauri::Manager::state(app), day, appid)).await
}

pub fn tonight_set_reminder_now(state: State<AppState>, undo: State<UndoStore>, day: String, appid: Option<String>) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        let (date, day) = iso_day(&day)?;
        if let Some(a) = &appid {
            ensure_game_known(conn, a)?;
        }
        let toast = match &appid {
            Some(a) => toasts::reminder_set(crate::repo::language(conn), &crate::tonight::name_of(conn, a), date, true),
            None => toasts::reminder_set(crate::repo::language(conn), "", date, false),
        };
        match appid {
            Some(a) => {
                prefs.plan_reminders.insert(day, a);
            }
            None => {
                prefs.plan_reminders.remove(&day);
            }
        }
        Ok(toast)
    })
}

/// Release-day alert from Release radar.
#[tauri::command]
pub async fn tonight_set_alert(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_alert", move |app| tonight_set_alert_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub fn tonight_set_alert_now(state: State<AppState>, undo: State<UndoStore>, appid: String, on: bool) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        ensure_game_known(conn, &appid)?;
        crate::tonight::set_flag(&mut prefs.wishlist_alerts, &appid, on);
        Ok(toasts::release_alert_set(crate::repo::language(conn), &crate::tonight::name_of(conn, &appid), on))
    })
}

/// Undo without rebuilding any view: the caller refetches the one it shows.
#[tauri::command]
pub async fn undo_change(app: tauri::AppHandle, token: String) -> IpcResult<()> {
    crate::writer::run(&app, "undo_change", move |app| undo_change_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), token)).await
}

pub fn undo_change_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, token: String) -> Result<(), String> {
    let mut conn = state.open()?;
    let entry = undo.take(&token).ok_or("Nothing to undo: that change is too old or was already undone.")?;
    let covers = entry.changes_covers();
    let live = entry.changes_live();
    let lookup_back_on = entry.restores_lookup();
    if let Err(failed) = crate::undo::apply_retryable(&mut conn, entry) {
        let (e, left) = *failed;
        undo.put_back(&token, left);
        return Err(e.to_string());
    }
    crate::desktop::reconcile(&conn);
    if live {
        if let Ok(now) = crate::live::read_state(&conn) {
            crate::live::notify_changed(Some(&app), &now);
        }
    }
    if covers {
        tauri::Emitter::emit(&app, crate::events::COVERS_CHANGED, ()).ok();
    }
    if lookup_back_on {
        crate::covers::spawn_fill(app);
    }
    Ok(())
}

fn clear_moved_note(conn: &rusqlite::Connection, appid: &str) -> Result<(), String> {
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    crate::finish_release::clear_moved(conn, &user, appid).map_err(|e| e.to_string())
}

/// The unseen "Release date moved" rows for the Needs-you bell; seen when the card shows them.
#[tauri::command(async)]
pub fn get_release_moved(state: State<AppState>) -> IpcResult<Vec<moth_core::finish_release::ReleaseMovedRow>> {
    let conn = state.open_read()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    let moved = crate::finish_release::moved_notices(&conn, &user).map_err(|e| e.to_string())?;
    if moved.is_empty() {
        return Ok(Vec::new());
    }
    let world = crate::library::World::load(&conn, &state.data_dir).map_err(|e| e.to_string())?;
    let name_of = |id: &str| world.cards.iter().find(|c| c.appid == id).map(|c| c.name.clone());
    Ok(moth_core::finish_release::moved_rows(repo::language(&conn), &moved, &name_of, chrono::Local::now().date_naive()))
}

/// The card showed the "release date moved" note once: forget it so it stays gone.
#[tauri::command]
pub async fn release_moved_seen(app: tauri::AppHandle, appid: String) -> IpcResult<()> {
    crate::writer::run(&app, "release_moved_seen", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        clear_moved_note(&conn, &appid)
    })
    .await
}

/// Finish by follows a wishlist game's release date; `release_appid` of `None` keeps today's date as a plain one.
#[tauri::command]
pub async fn tonight_set_due_release(app: tauri::AppHandle, appid: String, release_appid: Option<String>) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_due_release", move |app| tonight_set_due_release_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, release_appid)).await
}

pub fn tonight_set_due_release_now(state: State<AppState>, undo: State<UndoStore>, appid: String, release_appid: Option<String>) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        ensure_game_known(conn, &appid)?;
        let name = crate::tonight::name_of(conn, &appid);
        clear_moved_note(conn, &appid)?;
        let Some(release) = release_appid else {
            moth_core::finish_release::set_release(crate::repo::language(conn), prefs, std::slice::from_ref(&appid), None, &|_| false)?;
            return Ok(toasts::due_set(crate::repo::language(conn), &name, prefs.plan_due.contains_key(&appid)));
        };
        link_release(crate::repo::language(conn), &state.data_dir, prefs, &appid, &release)?;
        Ok(toasts::due_set(crate::repo::language(conn), &name, true))
    })
}

/// Points `appid`'s goal date at the release of a wishlist game or a DLC Steam lists.
fn link_release(lang: moth_core::i18n::Lang, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, appid: &str, release: &str) -> Result<(), String> {
    let today = chrono::Local::now().date_naive();
    let raw = |file: &str| crate::json_io::read_json(&data_dir.join(file)).ok().and_then(|d| d.get(release)?.get("date")?.as_str().map(str::to_string));
    let text = raw("release_dates.json").or_else(|| raw("dlc_releases.json"));
    let day = moth_core::finish_release::pickable_day(text.as_deref(), today).ok_or_else(|| moth_core::i18n::tr(lang, "That game has no release date ahead yet."))?;
    moth_core::finish_release::set_release(lang, prefs, std::slice::from_ref(&appid.to_string()), Some((release, day)), &|id| crate::finish_release::is_dlc(data_dir, id))
}

/// A goal to beat `appid` before `release_appid` is out: a wishlist game's release, or a DLC of the game itself.
#[tauri::command]
pub async fn tonight_set_goal_before(app: tauri::AppHandle, appid: String, release_appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_goal_before", move |app| tonight_set_goal_before_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, release_appid)).await
}

pub fn tonight_set_goal_before_now(state: State<AppState>, undo: State<UndoStore>, appid: String, release_appid: String) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        ensure_game_known(conn, &appid)?;
        let name = crate::tonight::name_of(conn, &appid);
        clear_moved_note(conn, &appid)?;
        link_release(crate::repo::language(conn), &state.data_dir, prefs, &appid, &release_appid)?;
        moth_core::library_ops::set_goal(prefs, std::slice::from_ref(&appid), moth_core::goal::Mode::FinishRun, moth_core::goal::Length::Main, chrono::Local::now().date_naive())?;
        Ok(toasts::due_set(crate::repo::language(conn), &name, true))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tonight_queue_remove` is left out on purpose: removing an id that is gone must still work.
    #[test]
    fn every_tonight_command_that_adds_or_sets_something_for_an_appid_checks_the_game_exists() {
        let source = include_str!("tonight.rs");
        for name in ["move_in_queue", "tonight_queue_add_now", "tonight_set_pin_now", "tonight_set_due_now", "tonight_set_due_release_now", "tonight_set_goal_before_now", "tonight_set_reminder_now", "tonight_set_alert_now"] {
            let body = &source[source.find(&format!("fn {name}(")).unwrap()..];
            let head: String = body.lines().take(10).collect::<Vec<_>>().join("\n");
            assert!(head.contains("ensure_game_known"), "{name}");
        }
    }

    #[test]
    fn a_goal_can_wait_for_a_dlc_release_listed_by_steam_and_not_for_an_unknown_one() {
        let dir = std::env::temp_dir().join(format!("moth-goal-dlc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let next_year = chrono::Local::now().date_naive() + chrono::Duration::days(400);
        let text = next_year.format("%b %-d, %Y").to_string();
        std::fs::write(dir.join("dlc_releases.json"), format!(r#"{{"d1": {{"parent": "1", "name": "Expansion", "date": "{text}"}}}}"#)).unwrap();
        let mut prefs = moth_core::prefs::Prefs::default();
        link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, "1", "d1").unwrap();
        assert_eq!(prefs.plan_due["1"], next_year.to_string());
        assert_eq!(prefs.plan_due_release["1"], "d1");
        assert!(link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, "1", "d2").is_err());
        assert_eq!(crate::finish_release::dlc_releases(&dir).len(), 1);
    }

    #[test]
    fn moving_a_game_that_is_not_in_the_shown_queue_changes_nothing_and_says_nothing() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-move-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let mut prefs = moth_core::prefs::Prefs::default();
        let before = prefs.selected.clone();
        assert_eq!(move_in_queue(&conn, &dir, &mut prefs, "2", 0).unwrap(), None);
        assert_eq!(prefs.selected, before);
        assert!(move_in_queue(&conn, &dir, &mut prefs, "nope", 0).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn removing_a_game_that_is_not_in_the_queue_changes_nothing() {
        let mut prefs = moth_core::prefs::Prefs { selected: vec!["1".into(), "2".into()], ..Default::default() };
        assert!(!remove_from_queue(&mut prefs, "9"));
        assert_eq!(prefs.selected, vec!["1", "2"]);
        assert!(remove_from_queue(&mut prefs, "1"));
        assert_eq!(prefs.selected, vec!["2"]);
    }
}
