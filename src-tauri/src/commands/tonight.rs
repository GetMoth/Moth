use crate::ipc::IpcResult;

use std::collections::HashMap;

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

/// Wishlist games and DLC not out yet (any store), with the base game of a DLC, for the goal picker:
/// soonest first, undated last.
#[tauri::command(async)]
pub fn get_upcoming_releases(state: State<AppState>) -> IpcResult<Vec<moth_core::release_check::UpcomingRelease>> {
    let conn = state.open_read()?;
    Ok(crate::release_check::upcoming_releases(&conn, &state.data_dir).map_err(|e| e.to_string())?)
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
    let identities = repo::load_identities(conn).map_err(|e| e.to_string())?;
    let groups = crate::library::build_groups(&cards, &identities);
    let queued = moth_core::world::queued_games(&prefs.selected, &groups, &cards);
    let copies = crate::tonight::members_of(&groups, appid);
    let Some(stored) = queued.iter().map(|(_, a)| a).find(|a| copies.contains(a)).cloned() else { return Ok(None) };
    let twins: HashMap<&String, Vec<&String>> = queued.iter().map(|(g, first)| (first, prefs.selected.iter().filter(|a| *a != first && groups[*g].members.contains(a)).collect())).collect();
    let rest: Vec<String> = prefs.selected.iter().filter(|a| !twins.values().any(|t| t.contains(a))).cloned().collect();
    let (queue_len, from) = (queued.len(), queued.iter().position(|(_, a)| *a == stored).unwrap_or(0));
    let next = moth_core::tonight_view::reorder_queue(&rest, |a| queued.iter().any(|(_, q)| q == a), &stored, to_index);
    let spread: Vec<String> = next.iter().flat_map(|a| std::iter::once(a).chain(twins.get(a).into_iter().flatten().copied())).cloned().collect();
    prefs.selected = spread;
    Ok(Some(toasts::queue_moved(crate::repo::language(conn), &crate::tonight::name_of(conn, appid), from, to_index, queue_len)))
}

#[tauri::command]
pub async fn tonight_queue_add(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_queue_add", move |app| tonight_queue_add_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn tonight_queue_add_now(state: State<AppState>, undo: State<UndoStore>, appid: String) -> Change {
    queue_add(&state, &undo, &appid)
}

pub(super) fn queue_add(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    let data_dir = state.data_dir.clone();
    crate::tonight::change(state, undo, |conn, prefs| {
        ensure_game_known(conn, appid)?;
        let members = copies(conn, &data_dir, prefs, appid)?;
        moth_core::library_ops::up_next_add(prefs, &members);
        Ok(crate::tonight::queue_add_toast(conn, appid, &members))
    })
}

#[tauri::command]
pub async fn tonight_queue_remove(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_queue_remove", move |app| tonight_queue_remove_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn tonight_queue_remove_now(state: State<AppState>, undo: State<UndoStore>, appid: String) -> Change {
    let data_dir = state.data_dir.clone();
    crate::tonight::change_if(&state, &undo, |conn, prefs| {
        let members = copies(conn, &data_dir, prefs, &appid)?;
        Ok(remove_from_queue(prefs, &members).then(|| toasts::queue_removed(crate::repo::language(conn), &crate::tonight::name_of(conn, &appid))))
    })
}

/// `false` when the game was not in the queue: nothing changes, so nothing is saved or announced.
fn remove_from_queue(prefs: &mut moth_core::prefs::Prefs, members: &[String]) -> bool {
    let before = prefs.selected.len();
    moth_core::library_ops::up_next_remove(prefs, members);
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
        apply_pin(conn, &state.data_dir, prefs, &appid, lane)?;
        Ok(toasts::pin_set(crate::repo::language(conn), &name, lane))
    })
}

fn copies(conn: &rusqlite::Connection, data_dir: &std::path::Path, prefs: &moth_core::prefs::Prefs, appid: &str) -> Result<Vec<String>, String> {
    let groups = crate::tonight::copy_groups(conn, data_dir, prefs).map_err(|e| e.to_string())?;
    Ok(crate::tonight::members_of(&groups, appid))
}

fn apply_pin(conn: &rusqlite::Connection, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, appid: &str, lane: Option<i64>) -> Result<(), String> {
    let members = copies(conn, data_dir, prefs, appid)?;
    moth_core::library_ops::set_pin(prefs, &members, lane)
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
        apply_due(conn, &state.data_dir, prefs, &appid, due)?;
        Ok(toasts::due_set(crate::repo::language(conn), &name, set))
    })
}

fn due_copies(conn: &rusqlite::Connection, data_dir: &std::path::Path, prefs: &moth_core::prefs::Prefs, appid: &str) -> Result<Vec<String>, String> {
    let members = copies(conn, data_dir, prefs, appid)?;
    for m in &members {
        clear_moved_note(conn, m)?;
    }
    Ok(members)
}

fn apply_due(conn: &rusqlite::Connection, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, appid: &str, due: Option<String>) -> Result<(), String> {
    let members = due_copies(conn, data_dir, prefs, appid)?;
    match due {
        Some(d) => moth_core::library_ops::set_due(prefs, &members, Some(&iso_day(&d)?.1))?,
        None => {
            for m in &members {
                prefs.plan_due.remove(m);
                prefs.plan_due_release.remove(m);
            }
        }
    }
    Ok(())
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
                let (day_note, appid_note) = (day.clone(), a.clone());
                crate::db::after_commit(conn, move || crate::routines::note_plan_reminder_set(&day_note, &appid_note));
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

/// The undo tokens Notifications › Recent changes shows, kept valid while it shows them.
#[tauri::command]
pub fn keep_undo_tokens(undo: State<UndoStore>, tokens: Vec<String>) -> IpcResult<()> {
    undo.keep(tokens);
    Ok(())
}

/// Undo without rebuilding any view: the caller refetches the one it shows.
#[tauri::command]
pub async fn undo_change(app: tauri::AppHandle, token: String) -> IpcResult<()> {
    crate::writer::run(&app, "undo_change", move |app| undo_change_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), token)).await
}

pub fn undo_change_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, token: String) -> Result<(), String> {
    let mut conn = state.open()?;
    let entry = undo.take(&token).ok_or(moth_core::i18n::i18n_key("Nothing to undo: that change is too old or was already undone."))?;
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
    let moved = crate::finish_release::moved_notices(&conn, &state.data_dir, &user).map_err(|e| e.to_string())?;
    if moved.is_empty() {
        return Ok(Vec::new());
    }
    let world = crate::library::World::shared(&conn, &state.data_dir).map_err(|e| e.to_string())?;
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
        let members = due_copies(conn, &state.data_dir, prefs, &appid)?;
        let Some(release) = release_appid else {
            moth_core::finish_release::set_release(crate::repo::language(conn), prefs, &members, None, &|_| false)?;
            return Ok(toasts::due_set(crate::repo::language(conn), &name, moth_core::library_ops::due_of(prefs, &members).is_some()));
        };
        let dated = link_release(crate::repo::language(conn), &state.data_dir, prefs, &members, &release)?;
        Ok(if dated { toasts::due_set(crate::repo::language(conn), &name, true) } else { toasts::goal_waits_for_date(crate::repo::language(conn)) })
    })
}

/// Points `appid`'s goal date at the release of a wishlist game or a DLC Steam lists. A release with no
/// date yet (any store) is linked with no day, and the daily check gives it one later; one that is out is
/// refused. True when the goal has a day.
fn link_release(lang: moth_core::i18n::Lang, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, members: &[String], release: &str) -> Result<bool, String> {
    use moth_core::finish_release::Pick;
    let today = chrono::Local::now().date_naive();
    let entry = |file: &str| crate::json_io::read_json(&data_dir.join(file)).ok().and_then(|d| d.get(release).cloned());
    let found = entry("release_dates.json").or_else(|| entry("dlc_releases.json"));
    let text = found.as_ref().and_then(|e| e.get("date")?.as_str().map(str::to_string));
    let coming_soon = found.as_ref().and_then(|e| e.get("coming_soon")?.as_bool());
    let day = match moth_core::finish_release::release_pick(text.as_deref(), coming_soon, today) {
        Pick::Day(d) => Some(d),
        Pick::NoDateYet => None,
        Pick::Out => return Err(moth_core::i18n::tr(lang, "That game has no release date ahead yet.")),
    };
    moth_core::finish_release::set_release(lang, prefs, members, Some((release, day)), &|id| crate::finish_release::is_dlc(data_dir, id))?;
    Ok(day.is_some())
}

/// A goal to beat each of `appids` before `release_appid` is out: a wishlist game's release (any store, dated or not
/// yet), or a DLC. The whole list is one change: one undo step and one toast.
#[tauri::command]
pub async fn tonight_set_goal_before(app: tauri::AppHandle, appids: Vec<String>, release_appid: String) -> IpcResult<crate::tonight::TonightChange> {
    crate::writer::run(&app, "tonight_set_goal_before", move |app| tonight_set_goal_before_now(tauri::Manager::state(app), tauri::Manager::state(app), appids, release_appid)).await
}

pub fn tonight_set_goal_before_now(state: State<AppState>, undo: State<UndoStore>, appids: Vec<String>, release_appid: String) -> Change {
    crate::tonight::change(&state, &undo, |conn, prefs| {
        for appid in &appids {
            ensure_game_known(conn, appid)?;
        }
        let groups = crate::tonight::copy_groups(conn, &state.data_dir, prefs).map_err(|e| e.to_string())?;
        let mut games: Vec<Vec<String>> = Vec::new();
        for appid in goal_games(&appids, &release_appid)? {
            let members = crate::tonight::members_of(&groups, &appid);
            if !games.contains(&members) {
                for m in &members {
                    clear_moved_note(conn, m)?;
                }
                games.push(members);
            }
        }
        goals_before(crate::repo::language(conn), &state.data_dir, prefs, &games, &release_appid, chrono::Local::now().date_naive())
    })
}

/// Each game once, in the order given; at least one, and never the release itself.
fn goal_games(appids: &[String], release_appid: &str) -> Result<Vec<String>, String> {
    let mut games: Vec<String> = Vec::new();
    for a in appids {
        if a == release_appid {
            return Err("a game can't wait for its own release".to_string());
        }
        if !games.contains(a) {
            games.push(a.clone());
        }
    }
    if games.is_empty() {
        return Err("no game to set a goal for".to_string());
    }
    Ok(games)
}

/// Links every game to the release and gives each its own goal (finish my run, main length); answers the toast.
fn goals_before(lang: moth_core::i18n::Lang, data_dir: &std::path::Path, prefs: &mut moth_core::prefs::Prefs, games: &[Vec<String>], release_appid: &str, today: chrono::NaiveDate) -> Result<String, String> {
    let mut dated = true;
    for members in games {
        dated = link_release(lang, data_dir, prefs, members, release_appid)?;
        moth_core::library_ops::set_goal(prefs, members, moth_core::goal::Mode::FinishRun, moth_core::goal::Length::Main, today)?;
    }
    Ok(toasts::goals_set_before(lang, games.len(), dated))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tonight_queue_remove` is left out on purpose: removing an id that is gone must still work.
    #[test]
    fn every_tonight_command_that_adds_or_sets_something_for_an_appid_checks_the_game_exists() {
        let source = include_str!("tonight.rs");
        for name in ["move_in_queue", "queue_add", "tonight_set_pin_now", "tonight_set_due_now", "tonight_set_due_release_now", "tonight_set_goal_before_now", "tonight_set_reminder_now", "tonight_set_alert_now"] {
            let body = &source[source.find(&format!("fn {name}(")).unwrap()..];
            let head: String = body.lines().take(10).collect::<Vec<_>>().join("\n");
            assert!(head.contains("ensure_game_known"), "{name}");
        }
    }

    #[test]
    fn a_pin_or_date_edit_in_plan_reaches_every_copy_of_the_game() {
        let dir = std::env::temp_dir().join(format!("moth-live-edit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        let mut prefs = moth_core::prefs::Prefs { selected: vec!["gog:9".into()], ..Default::default() };
        let members = copies(&conn, &dir, &prefs, "gog:9").unwrap();
        assert_eq!(members.len(), 2);
        for row in ["gog:9", "1145360"] {
            for m in &members {
                prefs.plan_pins.insert(m.clone(), 1);
                prefs.plan_due.insert(m.clone(), "2027-03-01".into());
            }
            apply_pin(&conn, &dir, &mut prefs, row, Some(0)).unwrap();
            apply_due(&conn, &dir, &mut prefs, row, Some("2027-02-01".into())).unwrap();
            assert_eq!((prefs.plan_pins.len(), moth_core::library_ops::pin_of(&prefs, &members)), (1, Some(0)));
            assert_eq!((prefs.plan_due.len(), prefs.plan_due.get(&members[0]).map(String::as_str)), (1, Some("2027-02-01")));
            apply_pin(&conn, &dir, &mut prefs, row, None).unwrap();
            apply_due(&conn, &dir, &mut prefs, row, None).unwrap();
            assert!(prefs.plan_pins.is_empty() && prefs.plan_due.is_empty());
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn moving_the_live_row_moves_the_queued_copy_which_keeps_its_pin_and_date() {
        let dir = std::env::temp_dir().join(format!("moth-live-move-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:other', 'Other')", []).unwrap();
        crate::live::with_state(&conn, |s| s.start_timer("1145360", chrono::Utc::now(), "t".into())).unwrap();
        let mut prefs = moth_core::prefs::Prefs { selected: vec!["local:other".into(), "gog:9".into()], ..Default::default() };
        prefs.plan_pins.insert("gog:9".into(), 1);
        prefs.plan_due.insert("gog:9".into(), "2027-01-05".into());
        assert!(move_in_queue(&conn, &dir, &mut prefs, "1145360", 0).unwrap().is_some());
        assert_eq!(prefs.selected, ["gog:9", "local:other"]);
        crate::live::with_state(&conn, |s| *s = Default::default()).unwrap();
        assert_eq!((prefs.plan_pins.get("gog:9"), prefs.plan_due.get("gog:9").map(String::as_str)), (Some(&1), Some("2027-01-05")));
        assert!(move_in_queue(&conn, &dir, &mut prefs, "gog:9", 1).unwrap().is_some());
        assert_eq!(prefs.selected, ["local:other", "gog:9"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn moving_or_removing_a_row_takes_every_queued_copy_and_loses_no_other_game() {
        let dir = std::env::temp_dir().join(format!("moth-copy-move-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        repo::insert_local_game(&conn, "local:a", "Alpha").unwrap();
        repo::insert_local_game(&conn, "local:b", "Beta").unwrap();
        let mut prefs = moth_core::prefs::Prefs { selected: ["gog:9", "local:a", "1145360", "local:b"].map(String::from).to_vec(), ..Default::default() };
        move_in_queue(&conn, &dir, &mut prefs, "local:b", 0).unwrap().unwrap();
        assert_eq!(prefs.selected, ["local:b", "gog:9", "1145360", "local:a"]);
        move_in_queue(&conn, &dir, &mut prefs, "gog:9", 2).unwrap().unwrap();
        assert_eq!(prefs.selected, ["local:b", "local:a", "gog:9", "1145360"]);
        let members = copies(&conn, &dir, &prefs, "gog:9").unwrap();
        assert!(remove_from_queue(&mut prefs, &members));
        assert_eq!(prefs.selected, ["local:b", "local:a"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_goal_can_wait_for_a_dlc_release_listed_by_steam_and_not_for_an_unknown_one() {
        let dir = std::env::temp_dir().join(format!("moth-goal-dlc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let next_year = chrono::Local::now().date_naive() + chrono::Duration::days(400);
        let text = next_year.format("%b %-d, %Y").to_string();
        std::fs::write(dir.join("dlc_releases.json"), format!(r#"{{"d1": {{"parent": "1", "name": "Expansion", "date": "{text}"}}}}"#)).unwrap();
        let mut prefs = moth_core::prefs::Prefs::default();
        link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, &["1".to_string()], "d1").unwrap();
        assert_eq!(prefs.plan_due["1"], next_year.to_string());
        assert_eq!(prefs.plan_due_release["1"], "d1");
        assert!(link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, &["1".to_string()], "d2").is_err());
        assert_eq!(crate::finish_release::dlc_releases(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_goal_can_wait_for_a_gog_wishlist_dlc_with_no_date_yet_but_not_for_a_release_that_is_out() {
        let dir = std::env::temp_dir().join(format!("moth-goal-undated-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("release_dates.json"),
            r#"{"gog:1179418179": {"date": "Coming soon", "coming_soon": true, "steam_appid": "5006530"}, "900": {"date": "Jan 5, 2020", "coming_soon": false}}"#,
        )
        .unwrap();
        let mut prefs = moth_core::prefs::Prefs { wishlist: vec!["gog:1179418179".into(), "900".into(), "epic:new".into()], ..Default::default() };
        prefs.plan_due.insert("1".into(), "2026-12-24".into());
        assert_eq!(link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, &["1".to_string()], "gog:1179418179"), Ok(false));
        assert_eq!(prefs.plan_due_release["1"], "gog:1179418179");
        assert!(!prefs.plan_due.contains_key("1"), "no day, so nothing is late or due");
        assert_eq!(link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, &["2".to_string()], "epic:new"), Ok(false), "never checked yet: the daily check will look");
        assert_eq!(link_release(moth_core::i18n::Lang::English, &dir, &mut prefs, &["3".to_string()], "900"), Err("That game has no release date ahead yet.".to_string()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_goal_list_is_each_game_once_never_empty_and_never_the_release_itself() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(goal_games(&ids(&["2", "1", "2"]), "900"), Ok(ids(&["2", "1"])));
        assert!(goal_games(&[], "900").is_err());
        assert!(goal_games(&ids(&["1", "900"]), "900").is_err());
    }

    #[test]
    fn several_games_can_wait_for_one_release_with_one_toast() {
        let dir = std::env::temp_dir().join(format!("moth-goals-before-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ahead = chrono::Local::now().date_naive() + chrono::Duration::days(400);
        std::fs::write(dir.join("release_dates.json"), serde_json::json!({"900": {"date": ahead.format("%b %-d, %Y").to_string(), "coming_soon": true}, "gog:1179418179": {"date": "Coming soon", "coming_soon": true}}).to_string()).unwrap();
        let mut prefs = moth_core::prefs::Prefs { wishlist: vec!["900".into(), "gog:1179418179".into()], ..Default::default() };
        let today = chrono::Local::now().date_naive();
        let en = moth_core::i18n::Lang::English;
        let toast = goals_before(en, &dir, &mut prefs, &[vec!["1".to_string()], vec!["2".to_string()]], "900", today).unwrap();
        assert_eq!(toast, "Goals set for 2 games.");
        for g in ["1", "2"] {
            assert_eq!((prefs.plan_due[g].as_str(), prefs.plan_due_release[g].as_str()), (ahead.to_string().as_str(), "900"), "{g}");
            assert!(prefs.game_goals.contains_key(g), "{g} has its own goal");
        }
        assert_eq!(goals_before(en, &dir, &mut prefs, &[vec!["3".to_string()]], "900", today).unwrap(), "Goal set for 1 game.");
        let toast = goals_before(en, &dir, &mut prefs, &[vec!["4".to_string()], vec!["5".to_string()]], "gog:1179418179", today).unwrap();
        assert_eq!(toast, "Goal set. Moth looks for a release date every day.");
        assert!(["4", "5"].iter().all(|g| prefs.plan_due_release[*g] == "gog:1179418179" && !prefs.plan_due.contains_key(*g) && prefs.game_goals.contains_key(*g)));
        let before = prefs.clone();
        assert!(goals_before(en, &dir, &mut prefs, &[vec!["6".to_string()]], "nope", today).is_err());
        assert_eq!(prefs.plan_due_release.get("6"), None);
        assert_eq!(prefs.plan_due, before.plan_due);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// W3 Remastered and another game both before one release: each shows its own goal on the card, in Plan and on Tonight.
    #[test]
    fn two_games_before_the_same_release_each_show_their_own_goal_on_the_card_plan_and_tonight() {
        for dated in [true, false] {
            let dir = std::env::temp_dir().join(format!("moth-goals-shared-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
            for (appid, name) in [("292030", "The Witcher 3: Wild Hunt"), ("588650", "Dead Cells"), ("gog:1179418179", "Songs of the Past")] {
                repo::insert_local_game(&conn, appid, name).unwrap();
            }
            let ahead = chrono::Local::now().date_naive() + chrono::Duration::days(400);
            let date = if dated { ahead.format("%b %-d, %Y").to_string() } else { "Coming soon".to_string() };
            std::fs::write(dir.join("release_dates.json"), serde_json::json!({"gog:1179418179": {"date": date, "coming_soon": true}}).to_string()).unwrap();
            let user = repo::current_user(&conn).unwrap();
            let mut prefs = repo::load_prefs(&conn, &user).unwrap();
            prefs.wishlist = vec!["gog:1179418179".into()];
            prefs.selected = vec!["292030".into(), "588650".into()];
            prefs.manual_times.extend([("292030".to_string(), 50.0), ("588650".to_string(), 20.0)]);
            let games = goal_games(&["292030".to_string(), "588650".to_string()], "gog:1179418179").unwrap();
            let games: Vec<Vec<String>> = games.into_iter().map(|g| vec![g]).collect();
            goals_before(moth_core::i18n::Lang::English, &dir, &mut prefs, &games, "gog:1179418179", chrono::Local::now().date_naive()).unwrap();
            repo::save_prefs(&conn, &user, &prefs).unwrap();

            let w = crate::library::World::load(&conn, &dir).unwrap();
            for g in ["292030", "588650"] {
                let plan = crate::library::card_view(&w, g).unwrap().overview.plan.unwrap();
                let active = plan.goal.active.unwrap_or_else(|| panic!("{g} shows its goal on the card"));
                assert_eq!(active.by_label.is_some(), dated, "{g}");
                assert_eq!(plan.release.unwrap().chosen.unwrap().appid, "gog:1179418179", "{g}");
                if !dated {
                    assert_eq!(active.verdict, "No date yet");
                }
            }
            let view = crate::tonight::build_view(&conn, &dir).unwrap();
            let bars: Vec<_> = view.plan.lane_rows.iter().flat_map(|l| l.bars.iter()).filter(|b| b.appid == "292030" || b.appid == "588650").collect();
            assert_eq!(bars.len(), 2, "both are planned");
            assert!(bars.iter().all(|b| b.due_label.is_some() == dated && !(b.late && !dated)), "{bars:?}");
            let mut goals: Vec<&str> = view.goals.full.iter().map(|f| f.appid.as_str()).chain(view.goals.others.iter().map(|r| r.appid.as_str())).collect();
            goals.sort();
            assert_eq!(goals, ["292030", "588650"], "Tonight shows each goal");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn an_undated_steam_dlc_counts_as_a_release_and_a_settled_one_does_not() {
        let dir = std::env::temp_dir().join(format!("moth-goal-undated-dlc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("dlc_releases.json"),
            r#"{"d1": {"parent": "1", "name": "Soon", "date": "Coming soon", "coming_soon": true, "settled": false}, "d2": {"parent": "1", "name": "Never", "date": "", "coming_soon": false, "settled": true}}"#,
        )
        .unwrap();
        let rows = crate::finish_release::dlc_releases(&dir);
        assert_eq!(rows.iter().map(|r| (r.appid.as_str(), r.day)).collect::<Vec<_>>(), [("d1", None)]);
        std::fs::remove_dir_all(&dir).ok();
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
        assert!(!remove_from_queue(&mut prefs, &["9".into()]));
        assert_eq!(prefs.selected, vec!["1", "2"]);
        assert!(remove_from_queue(&mut prefs, &["1".into()]));
        assert_eq!(prefs.selected, vec!["2"]);
    }
}
