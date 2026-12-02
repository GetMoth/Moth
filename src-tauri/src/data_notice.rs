//! The one-time "Moth copied your data from <path>" notice. See src-tauri/README.md "Install paths".

use crate::ipc::IpcResult;
use tauri::State;

use crate::commands::AppState;
use crate::paths;

/// The folder the first launch copied data from, until the shell dismisses it.
#[tauri::command(async)]
pub fn get_data_copy_notice(state: State<AppState>) -> Option<String> {
    paths::read_copy_notice(&state.repo_root)
}

#[tauri::command]
pub async fn dismiss_data_copy_notice(app: tauri::AppHandle) -> IpcResult<()> {
    crate::writer::run(&app, "dismiss_data_copy_notice", move |app| dismiss_data_copy_notice_now(tauri::Manager::state(app))).await
}

pub fn dismiss_data_copy_notice_now(state: State<AppState>) -> Result<(), String> {
    paths::clear_copy_notice(&state.repo_root).map_err(|e| e.to_string())
}
