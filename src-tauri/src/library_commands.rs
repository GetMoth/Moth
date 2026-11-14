//! Commands for the Library, the game card and their dialogs. Every change
//! answers with the fresh Library (and the card it came from) plus an undo
//! token, the way `TonightChange` does for Tonight.

use crate::ipc::IpcResult;
use chrono::{Duration, NaiveDateTime};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::State;

use moth_core::devices::store_default_device;
use moth_core::game_card::{status_allowed, GameCardView, HideReason};
use moth_core::game_kind::Choice;
use moth_core::library_dialogs::{AddGameView, LogSessionView, SwapView};
use moth_core::library_shelves::LibraryShelves;
use moth_core::library_view::LibraryView;
use moth_core::status::Status;
use moth_core::toasts;

use crate::commands::AppState;
use crate::library::{self, World};
use crate::library_ops::{self, HoursFix};
use crate::prefs::Prefs;
use crate::repo;
use crate::undo::{UndoEntry, UndoStore};

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LibraryChange {
    pub library: LibraryView,
    /// The card the change came from, when it came from one.
    pub card: Option<GameCardView>,
    /// What the toast says.
    pub toast: String,
    pub undo: String,
}

pub(crate) type Change = Result<LibraryChange, String>;

pub(crate) fn err(e: impl ToString) -> String {
    e.to_string()
}

pub(crate) fn load(state: &AppState) -> Result<(Connection, World), String> {
    let conn = state.open()?;
    let world = World::load(&conn, &state.data_dir).map_err(err)?;
    Ok((conn, world))
}

pub(crate) fn load_read(state: &AppState) -> Result<(Connection, World), String> {
    let conn = state.open_read()?;
    let world = World::load(&conn, &state.data_dir).map_err(err)?;
    Ok((conn, world))
}

pub(crate) fn respond(state: &AppState, conn: &mut Connection, undo: &UndoStore, entry: UndoEntry, card: Option<&str>, toast: String) -> Change {
    let (built, token) = crate::undo::push_then_build(conn, undo, entry, |c| {
        let w = World::load(c, &state.data_dir).map_err(err)?;
        Ok((library::library_view(&w), card.and_then(|a| library::card_view(&w, a))))
    })?;
    Ok(LibraryChange { library: built.0, card: built.1, toast, undo: token })
}

pub(crate) fn name_of(w: &World, appid: &str) -> String {
    w.card(appid).map_or_else(|| appid.to_string(), |c| c.name.clone())
}

fn save_prefs_change(conn: &Connection, before: Prefs, after: Prefs) -> Result<UndoEntry, String> {
    let user = repo::current_user(conn).map_err(err)?;
    repo::save_prefs(conn, &user, &after).map_err(err)?;
    Ok(UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(after) })
}

/// Loads, applies `mutate` to a copy of the prefs, saves, and answers with the toast `mutate` returns.
pub(crate) fn change(state: &AppState, undo: &UndoStore, card: Option<&str>, mutate: impl FnOnce(&World, &mut Prefs) -> Result<String, String>) -> Change {
    let mut conn = state.open()?;
    let (entry, toast) = crate::db::write_msg(&conn, |c| {
        let world = World::load(c, &state.data_dir).map_err(err)?;
        let before = world.prefs.clone();
        let mut after = before.clone();
        let toast = mutate(&world, &mut after)?;
        Ok((save_prefs_change(c, before, after)?, toast))
    })?;
    respond(state, &mut conn, undo, entry, card, toast)
}

#[tauri::command(async)]
pub fn get_library_view(state: State<AppState>) -> IpcResult<LibraryView> {
    let (_, w) = load_read(&state)?;
    Ok(library::library_view(&w))
}

#[tauri::command(async)]
pub fn get_library_shelves(state: State<AppState>) -> IpcResult<LibraryShelves> {
    let (_, w) = load_read(&state)?;
    Ok(library::library_shelves(&w))
}

#[tauri::command(async)]
pub fn get_game_card(state: State<AppState>, appid: String) -> IpcResult<GameCardView> {
    let (_, w) = load_read(&state)?;
    Ok(library::card_view(&w, &appid).ok_or_else(|| format!("no game {appid}"))?)
}

#[tauri::command(async)]
pub fn get_swap_view(state: State<AppState>) -> IpcResult<SwapView> {
    let (_, w) = load_read(&state)?;
    Ok(library::swap_view(&w))
}

#[tauri::command(async)]
pub fn get_log_session_view(state: State<AppState>) -> IpcResult<LogSessionView> {
    let (_, w) = load_read(&state)?;
    Ok(library::log_session_view(&w))
}

#[tauri::command(async)]
pub fn get_add_game_view(state: State<AppState>, query: String) -> IpcResult<AddGameView> {
    let (_, w) = load_read(&state)?;
    Ok(library::add_game_view(&w, &query))
}

#[tauri::command]
pub async fn library_set_status(app: tauri::AppHandle, appid: String, status: String, before_moth: Option<bool>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_status", move |app| library_set_status_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, status, before_moth)).await
}

fn known(w: &World, appid: &str) -> Result<(), String> {
    w.card(appid).map(|_| ()).ok_or_else(|| format!("no game {appid}"))
}

pub fn library_set_status_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, status: String, before_moth: Option<bool>) -> Change {
    wiping.check()?;
    let status = Status::from_key(&status).filter(|s| *s != Status::Wishlist).ok_or("not a status you can pick")?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        if w.card(&appid).is_none() {
            return Err(format!("no game {appid}"));
        }
        let members = w.members(&appid);
        let played: f64 = members.iter().filter_map(|m| w.card(m)).map(|c| c.played_hours).sum();
        if !status_allowed(status, played) {
            return Err(format!("{} doesn't fit a game with {} play", status.label(), if played > 0.0 { "this much" } else { "no" }));
        }
        if before_moth == Some(true) && status != Status::Finished {
            return Err("only a finished game can be finished before Moth".into());
        }
        library_ops::set_status(prefs, &members, status, &w.today().to_string());
        if before_moth == Some(true) {
            library_ops::set_finished_before_moth(prefs, &members, true);
            return Ok(toasts::finished_before_moth_set(w.lang(), &name_of(w, &appid), true));
        }
        Ok(toasts::status_set(w.lang(), &name_of(w, &appid), status.label()))
    })
}

/// Moves an already finished game between "finished now" and "finished before Moth".
#[tauri::command]
pub async fn library_set_finished_before_moth(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_finished_before_moth", move |app| library_set_finished_before_moth_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub fn library_set_finished_before_moth_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        if w.card(&appid).is_none() {
            return Err(format!("no game {appid}"));
        }
        let members = w.members(&appid);
        if !members.iter().any(|m| prefs.completed.contains_key(m)) {
            return Err("this game isn't finished".into());
        }
        library_ops::set_finished_before_moth(prefs, &members, on);
        Ok(toasts::finished_before_moth_set(w.lang(), &name_of(w, &appid), on))
    })
}

#[tauri::command]
pub async fn library_set_up_next(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_up_next", move |app| library_set_up_next_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub(crate) fn set_up_next_change(state: &AppState, undo: &UndoStore, appid: &str, on: bool) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        let members = w.members(appid);
        if !on {
            library_ops::up_next_remove(prefs, &members);
            return Ok(toasts::up_next_set(w.lang(), &name_of(w, appid), false));
        }
        library_ops::up_next_add(prefs, &members);
        Ok(crate::library::up_next_toast(w, appid, &name_of(w, appid)))
    })
}

pub fn library_set_up_next_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    set_up_next_change(&state, &undo, &appid, on)
}

#[tauri::command]
pub async fn library_move_to_front(app: tauri::AppHandle, appid: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_move_to_front", move |app| library_move_to_front_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub(crate) fn move_to_front_change(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::move_to_front(prefs, &w.members(appid));
        Ok(toasts::first_in_up_next(w.lang(), &name_of(w, appid)))
    })
}

pub fn library_move_to_front_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String) -> Change {
    wiping.check()?;
    move_to_front_change(&state, &undo, &appid)
}

#[tauri::command]
pub async fn library_set_release_alert(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_release_alert", move |app| library_set_release_alert_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub(crate) fn release_alert_change(state: &AppState, undo: &UndoStore, appid: &str, on: bool) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_release_alert(prefs, &w.members(appid), on);
        Ok(toasts::release_alert_set(w.lang(), &name_of(w, appid), on))
    })
}

pub fn library_set_release_alert_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    release_alert_change(&state, &undo, &appid, on)
}

/// `lane` is 0-based; `None` goes back to Auto.
#[tauri::command]
pub async fn library_set_pin(app: tauri::AppHandle, appid: String, lane: Option<i64>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_pin", move |app| library_set_pin_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, lane)).await
}

pub(crate) fn pin_change(state: &AppState, undo: &UndoStore, appid: &str, lane: Option<i64>) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_pin(prefs, &w.members(appid), lane)?;
        Ok(toasts::pin_set(w.lang(), &name_of(w, appid), lane))
    })
}

pub fn library_set_pin_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, lane: Option<i64>) -> Change {
    wiping.check()?;
    pin_change(&state, &undo, &appid, lane)
}

/// `due` is an ISO date; `None` clears it.
#[tauri::command]
pub async fn library_set_due(app: tauri::AppHandle, appid: String, due: Option<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_due", move |app| library_set_due_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, due)).await
}

pub(crate) fn due_change(state: &AppState, undo: &UndoStore, appid: &str, due: Option<&str>) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_due(prefs, &w.members(appid), due)?;
        Ok(toasts::due_set(w.lang(), &name_of(w, appid), due.is_some()))
    })
}

pub fn library_set_due_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, due: Option<String>) -> Change {
    wiping.check()?;
    due_change(&state, &undo, &appid, due.as_deref())
}

/// `mode` is `finish_run` or `new_run`; `length` is `main`, `extras` or `complete`. The date is set with `library_set_due`.
#[tauri::command]
pub async fn library_set_goal(app: tauri::AppHandle, appid: String, mode: String, length: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_goal", move |app| library_set_goal_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, mode, length)).await
}

pub fn library_set_goal_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, mode: String, length: String) -> Change {
    wiping.check()?;
    let mode = match mode.as_str() {
        "finish_run" => moth_core::goal::Mode::FinishRun,
        "new_run" => moth_core::goal::Mode::NewRun,
        _ => return Err("mode must be finish_run or new_run".to_string()),
    };
    let length = match length.as_str() {
        "main" => moth_core::goal::Length::Main,
        "extras" => moth_core::goal::Length::Extras,
        "complete" => moth_core::goal::Length::Complete,
        _ => return Err("length must be main, extras or complete".to_string()),
    };
    change(&state, &undo, Some(&appid), |w, prefs| {
        known(w, &appid)?;
        library_ops::set_goal(prefs, &w.members(&appid), mode, length, chrono::Local::now().date_naive())?;
        Ok(toasts::game_goal_set(w.lang(), &name_of(w, &appid)))
    })
}

#[tauri::command]
pub async fn library_fix_hours(app: tauri::AppHandle, appid: String, fix: HoursFix) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_fix_hours", move |app| library_fix_hours_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, fix)).await
}

pub fn library_fix_hours_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, fix: HoursFix) -> Change {
    wiping.check()?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        let members = w.members(&appid);
        let cards: Vec<_> = members.iter().filter_map(|m| w.card(m)).collect();
        let primary = cards.first().ok_or("no such game")?;
        let tracked = primary.played_hours - primary.hour_fix;
        let others: f64 = cards.iter().skip(1).map(|c| c.played_hours).sum();
        let live = w.live.as_ref().filter(|l| members.contains(&l.appid)).map_or(0.0, |l| l.played_secs(chrono::Utc::now()) / 3600.0);
        library_ops::fix_hours(prefs, &members, &fix, tracked, others, live)?;
        Ok(toasts::hours_fixed(w.lang(), &name_of(w, &appid), matches!(fix, HoursFix::UseTracked)))
    })
}

pub(crate) fn copy_ownership_change(state: &AppState, undo: &UndoStore, appid: &str, copy_appid: &str, kind: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        library_ops::set_copy_ownership(prefs, &w.members(appid), copy_appid, kind)?;
        let label = moth_core::game_card::ownership_label(kind).unwrap_or(kind);
        Ok(toasts::copy_ownership_set(w.lang(), &name_of(w, appid), moth_core::stores::store_of(copy_appid), label))
    })
}

/// One copy's ownership: Digital, Physical, Game Pass, PS Plus or Borrowed.
#[tauri::command]
pub async fn library_set_copy_ownership(app: tauri::AppHandle, appid: String, copy_appid: String, kind: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_copy_ownership", move |app| library_set_copy_ownership_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, copy_appid, kind)).await
}

pub fn library_set_copy_ownership_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, copy_appid: String, kind: String) -> Change {
    wiping.check()?;
    copy_ownership_change(&state, &undo, &appid, &copy_appid, &kind)
}

pub(crate) fn hide_change(state: &AppState, undo: &UndoStore, appid: &str, reason: &str) -> Change {
    let reason = HideReason::from_key(reason).ok_or("reason must be not_a_game or dont_want")?;
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::hide(prefs, &w.members(appid), reason);
        Ok(toasts::game_hidden(w.lang(), &name_of(w, appid), reason))
    })
}

/// "Hide from library": `not_a_game` keeps the title out of the statistics too, `dont_want` only out of the grid.
#[tauri::command]
pub async fn library_hide(app: tauri::AppHandle, appid: String, reason: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_hide", move |app| library_hide_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, reason)).await
}

pub fn library_hide_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, reason: String) -> Change {
    wiping.check()?;
    hide_change(&state, &undo, &appid, &reason)
}

pub(crate) fn show_again_change(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::show_again(prefs, &w.members(appid), !w.counts_as_game(appid));
        Ok(toasts::game_shown_again(w.lang(), &name_of(w, appid)))
    })
}

/// Library → Hidden → Show again, for either reason.
#[tauri::command]
pub async fn library_show_again(app: tauri::AppHandle, appid: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_show_again", move |app| library_show_again_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn library_show_again_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String) -> Change {
    wiping.check()?;
    show_again_change(&state, &undo, &appid)
}

#[tauri::command]
pub async fn library_create_shelf(app: tauri::AppHandle, name: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_create_shelf", move |app| library_create_shelf_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name)).await
}

pub fn library_create_shelf_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| library_ops::create_shelf(prefs, &name).map(|made| toasts::shelf_made(w.lang(), &made)))
}

#[tauri::command]
pub async fn library_delete_shelf(app: tauri::AppHandle, name: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_delete_shelf", move |app| library_delete_shelf_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name)).await
}

pub fn library_delete_shelf_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::delete_shelf(prefs, &name);
        Ok(toasts::shelf_deleted(w.lang(), &name))
    })
}

fn all_members(w: &World, appids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = appids.iter().flat_map(|a| w.members(a)).collect();
    out.sort();
    out.dedup();
    out
}

#[tauri::command]
pub async fn library_shelf_add(app: tauri::AppHandle, name: String, appids: Vec<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_shelf_add", move |app| library_shelf_add_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appids)).await
}

pub fn library_shelf_add_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appids: Vec<String>) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::shelf_add(prefs, &name, &all_members(w, &appids))?;
        Ok(toasts::shelf_added(w.lang(), &name, appids.len()))
    })
}

#[tauri::command]
pub async fn library_shelf_remove(app: tauri::AppHandle, name: String, appids: Vec<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_shelf_remove", move |app| library_shelf_remove_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appids)).await
}

pub fn library_shelf_remove_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appids: Vec<String>) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::shelf_remove(prefs, &name, &all_members(w, &appids));
        Ok(toasts::shelf_removed(w.lang(), &name, appids.len()))
    })
}

/// What the bulk bar does to every selected game, as one undo step.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BulkAction {
    UpNext,
    Finished,
    /// Finished long ago, before Moth was watching.
    FinishedBeforeMoth,
    Aside,
    /// Back to Playing / Never played: clears the status, the game's own hours decide which of the two it reads as.
    Playing,
    Never,
    Endless,
    Dropped,
    Shelf { name: String },
    /// Keep these out of the games (soundtracks, tools...).
    NotGame,
    /// Count these as games after all.
    IsGame,
}

pub(crate) fn apply_bulk(w: &World, prefs: &mut Prefs, appids: &[String], action: &BulkAction) -> Result<String, String> {
    let today = w.today().to_string();
    for appid in appids {
        known(w, appid)?;
        let members = w.members(appid);
        match action {
            BulkAction::UpNext => library_ops::up_next_add(prefs, &members),
            BulkAction::Finished => library_ops::set_status(prefs, &members, Status::Finished, &today),
            BulkAction::FinishedBeforeMoth => {
                library_ops::set_status(prefs, &members, Status::Finished, &today);
                library_ops::set_finished_before_moth(prefs, &members, true);
            }
            BulkAction::Aside => library_ops::set_status(prefs, &members, Status::Aside, &today),
            BulkAction::Playing => library_ops::set_status(prefs, &members, Status::Playing, &today),
            BulkAction::Never => library_ops::set_status(prefs, &members, Status::Never, &today),
            BulkAction::Endless => library_ops::set_status(prefs, &members, Status::Endless, &today),
            BulkAction::Dropped => library_ops::set_status(prefs, &members, Status::Dropped, &today),
            BulkAction::Shelf { name } => library_ops::shelf_add(prefs, name, &members)?,
            BulkAction::NotGame => library_ops::set_kind_choice(prefs, &members, Some(Choice::NotGame)),
            BulkAction::IsGame => library_ops::set_kind_choice(prefs, &members, Some(Choice::Game)),
        }
    }
    let count = appids.len();
    let lang = w.lang();
    Ok(match action {
        BulkAction::UpNext => toasts::bulk_up_next(lang, count),
        BulkAction::Finished => toasts::bulk_status(lang, count, Status::Finished.label()),
        BulkAction::FinishedBeforeMoth => toasts::bulk_finished_before_moth(lang, count),
        BulkAction::Aside => toasts::bulk_status(lang, count, Status::Aside.label()),
        BulkAction::Playing => toasts::bulk_status(lang, count, Status::Playing.label()),
        BulkAction::Never => toasts::bulk_status(lang, count, Status::Never.label()),
        BulkAction::Endless => toasts::bulk_status(lang, count, Status::Endless.label()),
        BulkAction::Dropped => toasts::bulk_status(lang, count, Status::Dropped.label()),
        BulkAction::Shelf { name } => toasts::shelf_added(lang, name, count),
        BulkAction::NotGame => toasts::bulk_kind(lang, count, false),
        BulkAction::IsGame => toasts::bulk_kind(lang, count, true),
    })
}

#[tauri::command]
pub async fn library_bulk(app: tauri::AppHandle, appids: Vec<String>, action: BulkAction) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_bulk", move |app| library_bulk_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appids, action)).await
}

pub fn library_bulk_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appids: Vec<String>, action: BulkAction) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| apply_bulk(w, prefs, &appids, &action))
}

/// What a store-hours alert asks for.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StoreCheckAction {
    Ignore,
    Fix,
}

fn local_span(day: &str, from: &str, minutes: f64) -> Result<(String, String), String> {
    span_from(day, from, minutes, crate::views::local_stamp)
}

fn span_from(day: &str, from: &str, minutes: f64, stamp: impl Fn(NaiveDateTime) -> Result<chrono::DateTime<chrono::FixedOffset>, String>) -> Result<(String, String), String> {
    let start = NaiveDateTime::parse_from_str(&format!("{day}T{from}:00"), "%Y-%m-%dT%H:%M:%S").map_err(|_| format!("not a day and time: {day} {from}"))?;
    let start = stamp(start)?;
    let end = start + Duration::seconds((minutes * 60.0).round() as i64);
    Ok((start.to_rfc3339(), end.to_rfc3339()))
}

/// A session added from the card or the Log a session dialog.
struct Logged<'a> {
    /// The card to answer with.
    card: &'a str,
    appid: &'a str,
    span: (String, String),
    minutes: f64,
    source: &'a str,
    device: &'a str,
    kind: &'a str,
}

fn add_session_change(state: &AppState, undo: &UndoStore, s: Logged, toast: impl FnOnce(&World) -> String) -> Change {
    let (mut conn, w) = load(state)?;
    let new = repo::NewSession { appid: s.appid, start: &s.span.0, end: &s.span.1, minutes: moth_core::numeric::round(s.minutes, 1), source: Some(s.source), edited: false, kind: s.kind, device: Some(s.device) };
    let id = repo::append_session_row(&conn, &new, None).map_err(err)?;
    crate::placement::reduce_placed_or_warn(&conn);
    respond(state, &mut conn, undo, UndoEntry::SessionsById { before: vec![], after_ids: vec![id] }, Some(s.card), toast(&w))
}

fn find_mismatch(w: &World, members: &[String], copy_appid: &str, store: &str, store_minutes: i64) -> Result<moth_core::recon::Mismatch, String> {
    library::store_mismatches(w, members)
        .into_iter()
        .find(|m| m.appid == copy_appid && m.store == store && (m.store_hours * 60.0).round() as i64 == store_minutes)
        .ok_or_else(|| format!("{store}'s hours changed since this alert; check again"))
}

#[tauri::command]
pub async fn library_store_check(app: tauri::AppHandle, appid: String, copy_appid: String, store: String, store_minutes: i64, action: StoreCheckAction) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_store_check", move |app| library_store_check_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, copy_appid, store, store_minutes, action)).await
}

#[allow(clippy::too_many_arguments)]
pub fn library_store_check_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, copy_appid: String, store: String, store_minutes: i64, action: StoreCheckAction) -> Change {
    wiping.check()?;
    let (conn, w) = load(&state)?;
    let members = w.members(&appid);
    let m = find_mismatch(&w, &members, &copy_appid, &store, store_minutes)?;
    match (action, m.diff_hours > 0.0) {
        (StoreCheckAction::Ignore, true) => change(&state, &undo, Some(&appid), |w, p| {
            library_ops::ignore_store_hours(p, &copy_appid, &store, store_minutes);
            Ok(toasts::store_hours_kept(w.lang(), &name_of(w, &appid)))
        }),
        (StoreCheckAction::Ignore, false) => change(&state, &undo, Some(&appid), |w, p| {
            library_ops::keep_moths_excess(p, &copy_appid, &store, -m.diff_hours);
            Ok(toasts::store_hours_kept(w.lang(), &name_of(w, &appid)))
        }),
        (StoreCheckAction::Fix, false) => Err("Moth counted more than the store; there is nothing to add.".to_string()),
        (StoreCheckAction::Fix, true) => {
            if m.held {
                return Err("Needs you already asks about these hours; place them there.".to_string());
            }
            let minutes = m.diff_hours * 60.0;
            let end = crate::placement::store_read_end(&conn, &copy_appid, chrono::Local::now());
            let start = end - Duration::seconds((minutes * 60.0).round() as i64);
            let device = store_default_device(&store);
            let span = (start.to_rfc3339(), end.to_rfc3339());
            add_session_change(&state, &undo, Logged { card: &appid, appid: &copy_appid, span, minutes, source: "store-check", device, kind: repo::KIND_UNTRACKED }, |w| toasts::hours_fixed(w.lang(), &name_of(w, &appid), false))
        }
    }
}

/// The Log a session form as the dialog sends it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LogSession {
    pub appid: String,
    /// ISO day
    pub day: String,
    /// "20:14"
    pub from: String,
    pub minutes: f64,
    /// "Manual" or a store name.
    pub store: String,
    pub device: String,
    /// `manual` or `untracked`.
    pub kind: String,
    /// The pad form has no start-time field: a session that would end after now is moved back to end at now.
    #[serde(default)]
    pub ends_now: bool,
}

/// `span` moved earlier so it ends no later than `now`, keeping its length.
fn ending_by(span: (String, String), now: chrono::DateTime<chrono::FixedOffset>) -> Result<(String, String), String> {
    let (start, end) = (chrono::DateTime::parse_from_rfc3339(&span.0).map_err(err)?, chrono::DateTime::parse_from_rfc3339(&span.1).map_err(err)?);
    if end <= now {
        return Ok(span);
    }
    let start = now - (end - start);
    Ok((start.to_rfc3339(), now.to_rfc3339()))
}

const MIN_LOG_MINUTES: f64 = 5.0;
const MAX_LOG_MINUTES: f64 = 24.0 * 60.0;

fn validate_log(entry: &LogSession) -> Result<(), String> {
    if !(MIN_LOG_MINUTES..=MAX_LOG_MINUTES).contains(&entry.minutes) {
        return Err(format!("a session runs {MIN_LOG_MINUTES} minutes to 24 hours"));
    }
    if ![repo::KIND_MANUAL, repo::KIND_UNTRACKED].contains(&entry.kind.as_str()) {
        return Err(format!("a logged session is manual or untracked, not {}", entry.kind));
    }
    Ok(())
}

fn reject_future(end: &str, now: chrono::DateTime<chrono::FixedOffset>) -> Result<(), String> {
    let end = chrono::DateTime::parse_from_rfc3339(end).map_err(err)?;
    if end > now {
        return Err("a logged session can't end in the future".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn library_log_session(app: tauri::AppHandle, entry: LogSession) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_log_session", move |app| library_log_session_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), entry)).await
}

pub fn library_log_session_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, entry: LogSession) -> Change {
    wiping.check()?;
    validate_log(&entry)?;
    crate::commands::ensure_game_known(&state.open()?, &entry.appid)?;
    let mut span = local_span(&entry.day, &entry.from, entry.minutes)?;
    if entry.ends_now {
        span = ending_by(span, chrono::Local::now().fixed_offset())?;
    }
    reject_future(&span.1, chrono::Local::now().fixed_offset())?;
    let source = if entry.store == "Manual" { "manual" } else { entry.store.as_str() };
    add_session_change(&state, &undo, Logged { card: &entry.appid, appid: &entry.appid, span, minutes: entry.minutes, source, device: &entry.device, kind: &entry.kind }, |w| toasts::session_logged(w.lang(), &name_of(w, &entry.appid), entry.minutes))
}

/// Where a new game goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AddTo {
    Library,
    Wishlist,
}

fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() { Err("name is required".to_string()) } else { Ok(n.to_string()) }
}

/// A wishlist game becomes a Library game by leaving the wishlist.
fn adopt_wishlist(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        prefs.wishlist.retain(|a| a != appid);
        Ok(toasts::game_added(w.lang(), &name_of(w, appid), false))
    })
}

fn add_by_name(state: &AppState, undo: &UndoStore, name: &str, to: AddTo) -> Change {
    let (mut conn, w) = load(state)?;
    if w.cards.iter().any(|c| c.ownership != "wishlist" && c.name.to_lowercase() == name.to_lowercase()) {
        return Err(format!("{name} is already in your Library"));
    }
    let local_before = repo::load_local_games(&conn).map_err(err)?;
    let before = w.prefs.clone();
    let mut after = before.clone();
    let appid = match to {
        AddTo::Library => {
            crate::commands::refuse_merged_alias(&conn, name)?;
            let appid = crate::commands::resolve_or_create_appid(&conn, name, None)?;
            after.wishlist.retain(|a| *a != appid);
            appid
        }
        AddTo::Wishlist => {
            crate::commands::refuse_merged_alias(&conn, name)?;
            crate::commands::add_to_wishlist_cmd(&conn, &mut after, name, None)?
        }
    };
    let created = !local_before.contains_key(&appid);
    let mut entries = vec![];
    if created {
        entries.push(UndoEntry::Import { session_ids: vec![], local_games: vec![appid.clone()] });
    }
    if after.wishlist != before.wishlist {
        entries.push(save_prefs_change(&conn, before, after)?);
    }
    let shown = repo::game_name(&conn, &appid).ok().filter(|n| *n != appid).unwrap_or_else(|| name.to_string());
    let toast = toasts::game_added(repo::language(&conn), &shown, to == AddTo::Wishlist);
    respond(state, &mut conn, undo, UndoEntry::Many(entries), Some(&appid), toast)
}

#[tauri::command]
pub async fn library_add_game(app: tauri::AppHandle, name: String, appid: Option<String>, to: AddTo) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_add_game", move |app| library_add_game_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appid, to)).await
}

pub fn library_add_game_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appid: Option<String>, to: AddTo) -> Change {
    wiping.check()?;
    match appid.filter(|a| !a.is_empty()) {
        Some(appid) if to == AddTo::Library => adopt_wishlist(&state, &undo, &appid),
        _ => add_by_name(&state, &undo, &clean_name(&name)?, to),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_session_that_would_end_after_now_is_moved_back_to_end_at_now() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap();
        let now = at("2026-10-14T21:14:00+00:00");
        let (start, end) = super::ending_by(("2026-10-14T20:14:00+00:00".into(), "2026-10-14T22:14:00+00:00".into()), now).unwrap();
        assert_eq!((at(&start), at(&end)), (at("2026-10-14T19:14:00+00:00"), now));
        let kept = ("2026-10-14T19:00:00+00:00".to_string(), "2026-10-14T20:00:00+00:00".to_string());
        assert_eq!(super::ending_by(kept.clone(), now).unwrap(), kept);
    }

    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_logged_session_needs_a_sane_length_and_kind() {
        let ok = LogSession { appid: "1".into(), day: "2026-10-14".into(), from: "20:00".into(), minutes: 60.0, store: "Manual".into(), device: "PC".into(), kind: "manual".into(), ends_now: false };
        assert!(validate_log(&ok).is_ok());
        assert!(validate_log(&LogSession { minutes: 2.0, ..ok.clone() }).is_err());
        assert!(validate_log(&LogSession { kind: "auto".into(), ..ok }).is_err());
    }

    #[test]
    fn bulk_finished_before_moth_finishes_every_copy_with_the_flag() {
        let dir = std::env::temp_dir().join(format!("moth-bulk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        let toast = apply_bulk(&w, &mut prefs, &["1".into()], &BulkAction::FinishedBeforeMoth).unwrap();
        assert_eq!(toast, "1 game marked finished, from before Moth.");
        apply_bulk(&w, &mut prefs, &["2".into()], &BulkAction::Finished).unwrap();
        assert!(prefs.completed.contains_key("1") && prefs.completed.contains_key("2"));
        assert_eq!(prefs.finished_before_moth, ["1"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bulk_status_sets_and_clears_every_selected_game() {
        let dir = std::env::temp_dir().join(format!("moth-bulk-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        let both: Vec<String> = vec!["1".into(), "2".into()];
        let toast = apply_bulk(&w, &mut prefs, &both, &BulkAction::Dropped).unwrap();
        assert_eq!(toast, "2 games marked Dropped.");
        assert!(prefs.dropped.contains_key("1") && prefs.dropped.contains_key("2"));
        apply_bulk(&w, &mut prefs, &both, &BulkAction::Endless).unwrap();
        assert!(prefs.dropped.is_empty() && prefs.endless == ["1", "2"]);
        apply_bulk(&w, &mut prefs, &both, &BulkAction::Playing).unwrap();
        assert!(prefs.endless.is_empty() && prefs.dropped.is_empty() && prefs.set_aside.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn spans_use_the_local_day_and_time() {
        let (start, end) = local_span("2026-10-14", "20:00", 90.0).unwrap();
        let (s, e) = (crate::dateutil::parse_dt(&start), crate::dateutil::parse_dt(&end));
        assert_eq!((e - s).num_minutes(), 90);
        assert!(local_span("nope", "20:00", 5.0).is_err());
    }

    fn eu_stamp(local: NaiveDateTime) -> Result<chrono::DateTime<chrono::FixedOffset>, String> {
        let offset = |hours: i32| chrono::FixedOffset::east_opt(hours * 3600).unwrap();
        let at = |m, d, h| chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, 0, 0).unwrap();
        moth_core::dateutil::resolve_local(local, |t| {
            let (spring, autumn) = (at(3, 29, 2), at(10, 25, 2));
            if *t >= spring && *t < spring + Duration::hours(1) {
                chrono::LocalResult::None
            } else if *t >= autumn && *t < autumn + Duration::hours(1) {
                chrono::LocalResult::Ambiguous(offset(2).from_local_datetime(t).unwrap(), offset(1).from_local_datetime(t).unwrap())
            } else if *t > spring && *t < autumn {
                offset(2).from_local_datetime(t)
            } else {
                offset(1).from_local_datetime(t)
            }
        })
    }

    #[test]
    fn a_session_logged_in_october_for_a_july_day_keeps_the_summer_offset() {
        let (start, end) = span_from("2026-07-10", "20:00", 60.0, eu_stamp).unwrap();
        assert_eq!((start.as_str(), end.as_str()), ("2026-07-10T20:00:00+02:00", "2026-07-10T21:00:00+02:00"));
        assert_eq!(span_from("2026-01-10", "20:00", 60.0, eu_stamp).unwrap().0, "2026-01-10T20:00:00+01:00");
    }

    #[test]
    fn logging_across_a_clock_change_is_deterministic() {
        assert_eq!(span_from("2026-10-25", "02:30", 60.0, eu_stamp).unwrap().0, "2026-10-25T02:30:00+02:00", "ambiguous: the earlier one");
        assert_eq!(span_from("2026-03-29", "02:30", 60.0, eu_stamp).unwrap().0, "2026-03-29T03:00:00+02:00", "missing: the next moment that exists");
        let (start, end) = span_from("2026-10-25", "02:30", 120.0, eu_stamp).unwrap();
        assert_eq!(end, "2026-10-25T04:30:00+02:00", "{start}: the same instant as 03:30 winter time");
    }

    #[test]
    fn a_logged_session_cannot_end_in_the_future() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-14T12:00:00+02:00").unwrap();
        assert!(reject_future("2026-10-14T11:59:59+02:00", now).is_ok());
        assert!(reject_future("2026-10-14T12:00:01+02:00", now).is_err());
        assert!(reject_future("garbage", now).is_err());
    }

    #[test]
    fn adding_a_wishlisted_game_to_the_library_takes_it_off_the_wishlist() {
        let dir = std::env::temp_dir().join(format!("moth-add-wish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let undo = UndoStore::default();
        add_by_name(&state, &undo, "Silksong", AddTo::Wishlist).unwrap();
        let conn = state.open().unwrap();
        let user = repo::current_user(&conn).unwrap();
        assert_eq!(repo::load_prefs(&conn, &user).unwrap().wishlist.len(), 1);
        let done = add_by_name(&state, &undo, "Silksong", AddTo::Library).unwrap();
        assert!(done.toast.contains("Silksong"));
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.wishlist.is_empty(), "it is in the Library now, not on the wishlist");
        let w = World::load(&conn, &dir).unwrap();
        assert!(w.cards.iter().any(|c| c.name == "Silksong" && c.ownership != "wishlist"));
        std::fs::remove_dir_all(&dir).ok();
    }


    fn scratch_state(games: &[(&str, &str)]) -> (AppState, UndoStore) {
        let dir = std::env::temp_dir().join(format!("moth-card-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir };
        let conn = state.open().unwrap();
        for (id, name) in games {
            repo::insert_local_game(&conn, id, name).unwrap();
        }
        (state, UndoStore::default())
    }

    fn undo_it(state: &AppState, undo: &UndoStore, token: &str) {
        let mut conn = state.open().unwrap();
        crate::undo::apply(&mut conn, undo.take(token).unwrap()).unwrap();
    }

    fn copies(change: &LibraryChange) -> Vec<(String, String)> {
        change.card.as_ref().unwrap().details.sections.copies.rows.iter().map(|r| (r.appid.clone(), r.ownership.clone())).collect()
    }

    #[test]
    fn commands_that_name_a_game_refuse_one_that_is_not_in_the_library_and_leave_prefs_alone() {
        let (state, undo) = scratch_state(&[("1", "Hades")]);
        let before = serde_json::to_value(&load(&state).unwrap().1.prefs).unwrap();
        let nope = "999";
        let refused = [
            set_up_next_change(&state, &undo, nope, true),
            set_up_next_change(&state, &undo, nope, false),
            move_to_front_change(&state, &undo, nope),
            release_alert_change(&state, &undo, nope, true),
            pin_change(&state, &undo, nope, Some(0)),
            due_change(&state, &undo, nope, Some("2026-12-01")),
            hide_change(&state, &undo, nope, "dont_want"),
            show_again_change(&state, &undo, nope),
            adopt_wishlist(&state, &undo, nope),
            change(&state, &undo, None, |w, prefs| apply_bulk(w, prefs, &["1".to_string(), nope.to_string()], &BulkAction::UpNext)),
        ];
        assert!(refused.iter().all(|r| r.is_err()));
        assert_eq!(serde_json::to_value(&load(&state).unwrap().1.prefs).unwrap(), before);
        assert!(set_up_next_change(&state, &undo, "1", true).is_ok() && pin_change(&state, &undo, "1", Some(0)).is_ok());
        std::fs::remove_dir_all(&state.data_dir).ok();
    }

    #[test]
    fn ownership_is_set_per_copy_shows_on_the_card_and_undoes() {
        let (state, undo) = scratch_state(&[("1", "Hades"), ("gog:1", "Hades")]);
        let done = copy_ownership_change(&state, &undo, "1", "gog:1", "physical").unwrap();
        assert_eq!(copies(&done), [("1".to_string(), "digital".to_string()), ("gog:1".to_string(), "physical".to_string())]);
        assert!(done.toast.contains("GOG") && done.toast.contains("Physical"), "{}", done.toast);
        let done2 = copy_ownership_change(&state, &undo, "1", "1", "game_pass").unwrap();
        assert_eq!(copies(&done2)[0].1, "game_pass");
        assert_eq!(copies(&done2)[1].1, "physical", "the other copy keeps its own");
        assert!(copy_ownership_change(&state, &undo, "1", "epic:x", "borrowed").is_err());
        assert!(copy_ownership_change(&state, &undo, "1", "1", "stolen").is_err());
        undo_it(&state, &undo, &done2.undo);
        let (_, w) = load(&state).unwrap();
        assert_eq!(library::card_view(&w, "1").unwrap().details.sections.copies.rows[0].ownership, "digital");
        undo_it(&state, &undo, &done.undo);
        let (_, w) = load(&state).unwrap();
        assert!(w.prefs.ownership.is_empty());
        std::fs::remove_dir_all(&state.data_dir).ok();
    }

    #[test]
    fn hide_as_dont_want_keeps_counting_and_not_a_game_stops_counting() {
        let (state, undo) = scratch_state(&[("1", "Hades"), ("2", "Hades OST")]);
        let want = hide_change(&state, &undo, "1", "dont_want").unwrap();
        let card = want.card.as_ref().unwrap();
        assert_eq!(card.actions.hide_reason, Some(moth_core::game_card::HideReason::DontWant));
        let (_, w) = load(&state).unwrap();
        assert!(w.counts_as_game("1"), "the stats keep counting a game you only don't want to see");
        assert!(w.prefs.hidden.contains(&"1".to_string()));
        assert!(want.toast.contains("still count"));

        let not = hide_change(&state, &undo, "2", "not_a_game").unwrap();
        assert_eq!(not.card.as_ref().unwrap().actions.hide_reason, Some(moth_core::game_card::HideReason::NotAGame));
        let (_, w) = load(&state).unwrap();
        assert!(!w.counts_as_game("2"));
        assert!(!w.prefs.hidden.contains(&"2".to_string()));
        assert!(hide_change(&state, &undo, "2", "remove").is_err());

        let back = show_again_change(&state, &undo, "2").unwrap();
        assert_eq!(back.card.as_ref().unwrap().actions.hide_reason, None);
        let (_, w) = load(&state).unwrap();
        assert!(w.counts_as_game("2"));
        undo_it(&state, &undo, &back.undo);
        let (_, w) = load(&state).unwrap();
        assert!(!w.counts_as_game("2"), "undoing Show again hides it as before");
        undo_it(&state, &undo, &not.undo);
        let (_, w) = load(&state).unwrap();
        assert!(w.counts_as_game("2"));

        let back = show_again_change(&state, &undo, "1").unwrap();
        assert_eq!(back.card.as_ref().unwrap().actions.hide_reason, None);
        let (_, w) = load(&state).unwrap();
        assert!(w.prefs.hidden.is_empty());
        undo_it(&state, &undo, &back.undo);
        let (_, w) = load(&state).unwrap();
        assert!(w.prefs.hidden.contains(&"1".to_string()));
        std::fs::remove_dir_all(&state.data_dir).ok();
    }

    #[test]
    fn a_response_that_cannot_load_takes_the_change_back_instead_of_leaving_it_without_undo() {
        let dir = std::env::temp_dir().join(format!("moth-respond-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let undo = UndoStore::default();
        let (mut conn, world) = load(&state).unwrap();
        let before = world.prefs.clone();
        let mut after = before.clone();
        after.hidden.push("A".into());
        let entry = save_prefs_change(&conn, before, after).unwrap();
        conn.execute("DROP TABLE local_games", []).unwrap();
        let err = respond(&state, &mut conn, &undo, entry, None, "Hidden.".into()).unwrap_err();
        assert!(err.contains("Nothing was changed"), "{err}");
        let user = repo::current_user(&conn).unwrap();
        assert!(repo::load_prefs(&conn, &user).unwrap().hidden.is_empty());
        assert_eq!(undo.held(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_command_that_changes_the_library_refuses_while_data_is_being_deleted() {
        for source in [include_str!("library_commands.rs"), include_str!("library_identity.rs"), include_str!("manual_game.rs")] {
            let lines: Vec<&str> = source.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.starts_with("pub fn ") && line.contains("State<UndoStore>") && lines[i - 1].contains("tauri::command") {
                    assert!(lines[i + 1].contains("wiping.check()?") || lines[i + 1].contains("wiping.check()"), "{line}");
                }
            }
        }
    }
}
