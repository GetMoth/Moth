//! Store hand-offs on the game card (Phase 14d): "Open install folder", "Uninstall…" (handed to
//! whatever installed the game; Moth never deletes a game) and "Show in store". The words and links
//! are `moth_core::handoff`'s. Behind the Settings switch "Folder and Uninstall on the game card".

use crate::ipc::IpcResult;
use std::path::Path;

use moth_core::handoff::{self, HandoffIn, Housekeeping};
use rusqlite::Connection;
use tauri::State;

use crate::commands::AppState;
use crate::repo;

pub const TOGGLE_KEY: &str = "card_housekeeping";

fn shown(conn: &Connection) -> bool {
    repo::current_user(conn).and_then(|u| repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(TOGGLE_KEY).copied()).unwrap_or(true)
}

fn with_input<T>(conn: &Connection, appid: &str, f: impl FnOnce(&HandoffIn) -> T) -> Result<T, String> {
    let install = crate::launcher::facts(conn, appid).map_err(|e| e.to_string())?;
    let via = repo::installed_via(conn, appid).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let folder = install.folder.filter(|f| Path::new(f).is_dir());
    let input = HandoffIn { appid, name: &name, os: crate::commands::current_os(), source: install.source, folder: folder.as_deref(), installed_via: via.as_ref() };
    Ok(f(&input))
}

#[tauri::command(async)]
pub fn get_housekeeping(state: State<AppState>, appid: String) -> IpcResult<Housekeeping> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    if !shown(&conn) {
        return Ok(Housekeeping { open_folder: None, uninstall: None, store: None, remove_install: None });
    }
    Ok(with_input(&conn, &appid, handoff::housekeeping)?)
}

#[tauri::command(async)]
pub fn open_install_folder(state: State<AppState>, appid: String) -> IpcResult<()> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let folder = crate::launcher::facts(&conn, &appid).map_err(|e| e.to_string())?.folder.filter(|f| Path::new(f).is_dir()).ok_or("The game's folder is no longer there.")?;
    Ok(tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|e| e.to_string())?)
}

/// Hands uninstalling to the launcher that installed the game; answers the sentence to show.
#[tauri::command(async)]
pub fn uninstall_game(state: State<AppState>, appid: String) -> IpcResult<String> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let (url, note) = with_input(&conn, &appid, |i| (handoff::uninstall_url(i), handoff::housekeeping(i).uninstall.and_then(|b| b.note)))?;
    if let Some(url) = url {
        crate::outer_env::open_url(&url)?;
    }
    Ok(note.ok_or_else(|| "Moth doesn't know what installed this game.".to_string())?)
}

/// Takes a game whose folder was deleted by hand off the installed list; the game and its history stay.
#[tauri::command]
pub async fn remove_from_installed(app: tauri::AppHandle, appid: String) -> IpcResult<String> {
    crate::writer::run(&app, "remove_from_installed", move |app| remove_from_installed_now(app.clone(), tauri::Manager::state(app), appid)).await
}

pub fn remove_from_installed_now(app: tauri::AppHandle, state: State<AppState>, appid: String) -> Result<String, String> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let note = with_input(&conn, &appid, |i| handoff::housekeeping(i).remove_install.and_then(|b| b.note))?.ok_or("This game's folder is still there; uninstall it instead.")?;
    crate::installed_store::forget_game(&conn, &appid).map_err(|e| e.to_string())?;
    let _ = tauri::Emitter::emit(&app, crate::events::INSTALLED_CHANGED, ());
    Ok(note)
}

#[tauri::command(async)]
pub fn show_in_store(state: State<AppState>, appid: String) -> IpcResult<()> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let name = repo::game_name(&conn, &appid).map_err(|e| e.to_string())?;
    let url = handoff::store_url(&appid, &name, crate::commands::current_os()).ok_or("Moth knows no store page for this game.")?;
    Ok(crate::outer_env::open_url(&url)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_follow_the_install_and_the_switch() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-handoffs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).ok();
        crate::installed_store::mark_manual(&conn, "local:celeste", Some(&dir.to_string_lossy()), "2026-10-16").unwrap();
        let h = with_input(&conn, "local:celeste", handoff::housekeeping).unwrap();
        assert!(h.open_folder.is_some() && h.store.is_none());
        assert!(h.uninstall.unwrap().note.unwrap().contains("Moth didn't install"));
        assert!(shown(&conn));
        let user = repo::current_user(&conn).unwrap();
        repo::set_settings_toggle(&conn, &user, TOGGLE_KEY, false).unwrap();
        assert!(!shown(&conn));
        assert!(h.remove_install.is_none());
        std::fs::remove_dir_all(&dir).ok();
        let gone = with_input(&conn, "local:celeste", handoff::housekeeping).unwrap();
        assert!(gone.open_folder.is_none() && gone.uninstall.is_none());
        assert!(gone.remove_install.unwrap().note.unwrap().contains("play history"));
    }
}
