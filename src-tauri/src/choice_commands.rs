//! The commands behind the Needs-you choice questions and Settings > Data "Remembered choices".

use chrono::Utc;
use moth_core::choices::{ChoiceKind, ChoiceQuestions, RememberedChoices};
use tauri::State;

use crate::commands::AppState;
use crate::ipc::IpcResult;
use crate::wiping::Wiping;
use crate::{choice_apply, choice_questions, choice_rules};

fn err(e: impl ToString) -> String {
    e.to_string()
}

#[tauri::command(async)]
pub fn get_choice_questions(state: State<AppState>) -> IpcResult<ChoiceQuestions> {
    Ok(choice_questions::pending(&state.open()?).map_err(err)?)
}

#[tauri::command(async)]
pub fn get_remembered_choices(state: State<AppState>) -> IpcResult<RememberedChoices> {
    Ok(choice_questions::view(&state.open()?, Utc::now()).map_err(err)?)
}

#[tauri::command]
pub async fn answer_choice(app: tauri::AppHandle, id: String, option: String, remember: Option<String>) -> IpcResult<String> {
    let lang = crate::steam_login_window::app_lang(&app);
    crate::writer::run(&app, "answer_choice", move |app| answer_choice_now(tauri::Manager::state(app), tauri::Manager::state(app), id, option, remember)).await.map_err(|e| e.translated(lang))
}

pub fn answer_choice_now(state: State<AppState>, wiping: State<Wiping>, id: String, option: String, remember: Option<String>) -> Result<String, String> {
    wiping.check()?;
    let conn = state.open()?;
    crate::live::locked(|| {
        crate::db::write(&conn, |tx| {
            let answered = choice_questions::answer(tx, &id, &option, remember.as_deref())?;
            choice_apply::apply(tx, &answered)
        })
    })
    .map_err(err)
}

#[tauri::command]
pub async fn forget_choice(app: tauri::AppHandle, kind: String, scope: String) -> IpcResult<RememberedChoices> {
    let lang = crate::steam_login_window::app_lang(&app);
    crate::writer::run(&app, "forget_choice", move |app| forget_choice_now(tauri::Manager::state(app), tauri::Manager::state(app), kind, scope)).await.map_err(|e| e.translated(lang))
}

pub fn forget_choice_now(state: State<AppState>, wiping: State<Wiping>, kind: String, scope: String) -> Result<RememberedChoices, String> {
    wiping.check()?;
    let conn = state.open()?;
    let kind = ChoiceKind::from_key(&kind).ok_or(moth_core::i18n::i18n_key("That is not a saved choice."))?;
    choice_rules::forget_here(&conn, kind, &scope).map_err(err)?;
    choice_questions::view(&conn, Utc::now()).map_err(err)
}

#[tauri::command]
pub async fn undo_decided(app: tauri::AppHandle, id: String) -> IpcResult<RememberedChoices> {
    let lang = crate::steam_login_window::app_lang(&app);
    crate::writer::run(&app, "undo_decided", move |app| undo_decided_now(tauri::Manager::state(app), tauri::Manager::state(app), id)).await.map_err(|e| e.translated(lang))
}

pub fn undo_decided_now(state: State<AppState>, wiping: State<Wiping>, id: String) -> Result<RememberedChoices, String> {
    wiping.check()?;
    let conn = state.open()?;
    let id: i64 = id.parse().map_err(|_| moth_core::i18n::i18n_key("That decision is gone."))?;
    undo_decided_in(&conn, id)
}

pub(crate) fn undo_decided_in(conn: &rusqlite::Connection, id: i64) -> Result<RememberedChoices, String> {
    crate::live::locked(|| {
        crate::db::write(conn, |tx| {
            let (kind, payload) = choice_questions::take_undo(tx, id)?;
            choice_apply::undo(tx, kind, &payload)
        })
    })
    .map_err(err)?;
    choice_questions::view(conn, Utc::now()).map_err(err)
}
