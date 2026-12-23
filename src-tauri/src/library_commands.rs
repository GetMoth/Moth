//! Commands for the Library, the game card and their dialogs. Every change
//! answers with the fresh Library (and the card it came from) plus an undo
//! token, the way `TonightChange` does for Tonight.

use crate::ipc::IpcResult;
use std::sync::Arc;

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

mod add;
mod fields;
mod sessions;
mod shelves;
#[cfg(test)]
mod test_support;

pub use add::*;
pub use fields::*;
pub use sessions::*;
pub use shelves::*;

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LibraryChange {
    pub library: LibraryView,
    /// The card the change came from, when it came from one.
    pub card: Option<GameCardView>,
    /// What the toast says.
    pub toast: String,
    pub undo: String,
    /// Set when logging a session overlaps already-recorded play and no saved rule decides it yet.
    /// Nothing was written; the dialog asks inline and sends `overlap_choice` back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub overlap: Option<moth_core::choices::ChoiceQuestion>,
}

pub(crate) type Change = Result<LibraryChange, String>;

pub(crate) fn err(e: impl ToString) -> String {
    e.to_string()
}

pub(crate) fn load(state: &AppState) -> Result<(Connection, Arc<World>), String> {
    let conn = state.open()?;
    let world = World::shared(&conn, &state.data_dir).map_err(err)?;
    Ok((conn, world))
}

pub(crate) fn load_read(state: &AppState) -> Result<(crate::db::ReadConn, Arc<World>), String> {
    let conn = state.open_read()?;
    let world = World::shared(&conn, &state.data_dir).map_err(err)?;
    Ok((conn, world))
}

pub(crate) fn respond(state: &AppState, conn: &mut Connection, undo: &UndoStore, entry: UndoEntry, card: Option<&str>, toast: String) -> Change {
    let (built, token) = crate::undo::push_then_build(conn, undo, entry, |c| {
        let w = World::shared(c, &state.data_dir).map_err(err)?;
        Ok((library::library_view(&w), card.and_then(|a| library::card_view(&w, a))))
    })?;
    Ok(LibraryChange { library: built.0, card: built.1, toast, undo: token, overlap: None })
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
        let world = World::shared(c, &state.data_dir).map_err(err)?;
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
    let (conn, w) = load_read(&state)?;
    let mut card = library::card_view(&w, &appid).ok_or_else(|| format!("no game {appid}"))?;
    let out = w.cards.iter().find(|c| c.appid == appid).is_none_or(|c| c.release_status.days_until.is_none_or(|d| d <= 0));
    if card.actions.is_wishlist && out {
        card.price = crate::itad_commands::card_price(&conn, &state.data_dir, &appid, &card.header.name).ok();
    }
    Ok(card)
}

#[tauri::command(async)]
pub fn get_card_sessions(state: State<AppState>, appid: String, limit: u32) -> IpcResult<moth_core::game_card::SessionsPage> {
    let (_, w) = load_read(&state)?;
    let clamped = (limit as usize).clamp(1, moth_core::game_card::MAX_SESSIONS_PAGE);
    library::card_sessions_page(&w, &appid, clamped).ok_or_else(|| format!("no game {appid}").into())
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

fn known(w: &World, appid: &str) -> Result<(), String> {
    w.card(appid).map(|_| ()).ok_or_else(|| format!("no game {appid}"))
}

/// The main-story time the person typed for a game no source had one for (or to change one typed
/// earlier). It wins over HowLongToBeat and IGDB and syncs like the other per-game edits.
#[tauri::command]
pub async fn library_set_main_time(app: tauri::AppHandle, appid: String, hours: f64) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_main_time", move |app| library_set_main_time_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, hours)).await
}

pub fn library_set_main_time_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, hours: f64) -> Change {
    wiping.check()?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        known(w, &appid)?;
        library_ops::set_main_time(prefs, &w.members(&appid), hours)?;
        Ok(toasts::main_time_set(w.lang(), &name_of(w, &appid)))
    })
}

/// The HowLongToBeat length this game's estimate counts: `main` (the default), `extras` or `complete`. The choice
/// is per game and synced; Person and IGDB times stay main-story only whatever is stored.
#[tauri::command]
pub async fn library_set_length_choice(app: tauri::AppHandle, appid: String, length: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_length_choice", move |app| library_set_length_choice_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, length)).await
}

pub fn library_set_length_choice_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, length: String) -> Change {
    wiping.check()?;
    let length = moth_core::goal::Length::from_key(&length).ok_or_else(|| "length must be main, extras or complete".to_string())?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        known(w, &appid)?;
        library_ops::set_length_choice(prefs, &w.members(&appid), length);
        Ok(toasts::length_choice_set(w.lang(), &name_of(w, &appid)))
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_commands::test_support::*;

    #[test]
    fn a_chosen_length_is_synced_per_game_and_changes_the_estimate_only_for_howlongtobeat_times() {
        let dir = std::env::temp_dir().join(format!("moth-length-choice-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "local:1", "Hades").unwrap();
        repo::insert_local_game(&conn, "local:2", "Celeste").unwrap();
        for appid in ["local:1", "local:2"] {
            conn.execute("INSERT INTO hltb_times (appid, main_hours, main_extra_hours, completionist_hours) VALUES (?1, 10.0, 15.0, 20.0)", [appid]).unwrap();
        }
        conn.execute("UPDATE hltb_times SET source = 'igdb' WHERE appid = 'local:2'", []).unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let basis = |w: &World, appid: &str| library::card_view(w, appid).unwrap().overview.lengths.unwrap();
        assert_eq!(basis(&w, "local:1").choice.selected, "main", "every game starts on the main story");
        let mut prefs = w.prefs.clone();
        library_ops::set_length_choice(&mut prefs, &w.members("local:1"), moth_core::goal::Length::Complete);
        library_ops::set_length_choice(&mut prefs, &w.members("local:2"), moth_core::goal::Length::Complete);
        save_prefs_change(&conn, w.prefs.clone(), prefs).unwrap();
        let rows: Vec<(String, String)> = conn.prepare("SELECT appid, length FROM prefs_length_choice ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, [("local:1".to_string(), "complete".to_string()), ("local:2".to_string(), "complete".to_string())]);
        let w = World::load(&conn, &dir).unwrap();
        let hltb = basis(&w, "local:1");
        assert_eq!((hltb.choice.selected.as_str(), hltb.choice.used.as_str(), hltb.choice.enabled), ("complete", "complete", true));
        let estimate = w.cards.iter().find(|c| c.appid == "local:1").and_then(|c| c.prediction.clone()).unwrap();
        assert_eq!((estimate.total, estimate.basis.as_str()), (20.0, "HowLongToBeat completionist"));
        let igdb = basis(&w, "local:2");
        assert_eq!((igdb.choice.selected.as_str(), igdb.choice.enabled, igdb.choice.note.is_some()), ("main", false, true), "IGDB times stay main story only");
        let mut prefs = w.prefs.clone();
        library_ops::set_length_choice(&mut prefs, &w.members("local:1"), moth_core::goal::Length::Main);
        save_prefs_change(&conn, w.prefs.clone(), prefs).unwrap();
        let left: i64 = conn.query_row("SELECT count(*) FROM prefs_length_choice WHERE appid = 'local:1'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "the main story is the default and stores nothing");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_typed_main_time_is_stored_in_the_synced_lengths_and_wins_on_the_card() {
        let dir = std::env::temp_dir().join(format!("moth-main-time-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "local:1", "Hades").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        assert_eq!(library::card_view(&w, "local:1").unwrap().overview.main_time.map(|e| e.hours), Some(None), "no time yet: the box is offered");
        let mut prefs = w.prefs.clone();
        library_ops::set_main_time(&mut prefs, &w.members("local:1"), 12.0).unwrap();
        save_prefs_change(&conn, w.prefs.clone(), prefs).unwrap();
        let synced: f64 = conn.query_row("SELECT hours FROM prefs_manual_times WHERE appid = 'local:1'", [], |r| r.get(0)).unwrap();
        assert_eq!(synced, 12.0);
        let w = World::load(&conn, &dir).unwrap();
        let card = library::card_view(&w, "local:1").unwrap();
        assert_eq!(card.overview.main_time.map(|e| e.hours), Some(Some(12.0)));
        assert_eq!(card.details.source_line, "Main story time typed by you.");
        std::fs::remove_dir_all(&dir).ok();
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
        for source in [include_str!("library_commands.rs"), include_str!("library_commands/fields.rs"), include_str!("library_commands/shelves.rs"), include_str!("library_commands/sessions.rs"), include_str!("library_commands/add.rs"), include_str!("library_identity.rs"), include_str!("manual_game.rs")] {
            let lines: Vec<&str> = source.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.starts_with("pub fn ") && line.contains("State<UndoStore>") && lines[i - 1].contains("tauri::command") {
                    assert!(lines[i + 1].contains("wiping.check()?") || lines[i + 1].contains("wiping.check()"), "{line}");
                }
            }
        }
    }
}
