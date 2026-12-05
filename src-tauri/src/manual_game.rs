//! A game that is part of no store, added by hand: a name and, optionally, the folder or program it
//! runs from. Rust opens the native dialog and keeps the chosen path; the page only ever sees its
//! label. With a location the game counts as installed and the watcher can record it. See
//! src-tauri/README.md "Installed games".

use crate::ipc::IpcResult;
use std::path::{Path, PathBuf};

use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::installed::{copy, programs};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::AppState;
use crate::installed_run::{InstalledScanner, Pick};
use crate::installed_scan;
use crate::installed_store as store;
use crate::library_commands::{err, load, respond, Change};
use crate::repo;
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    Folder,
    Program,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PickedLocation {
    /// The file or folder name, for the dialog; never the path.
    pub label: String,
    pub program: bool,
}

/// A chosen location made safe to keep: it exists, is the right kind, is absolute and not a system
/// folder or shell. The stored path is the resolved one with any Windows `\\?\` prefix dropped.
pub fn check_location(lang: Lang, chosen: &Path, kind: LocationKind, home: Option<&str>) -> Result<Pick, String> {
    match kind {
        LocationKind::Folder => {
            let path = installed_scan::check_folder(chosen, home).map_err(|p| p.message_in(lang))?;
            Ok(Pick { path: PathBuf::from(path), program: false })
        }
        LocationKind::Program => check_program(lang, chosen),
    }
}

fn check_program(lang: Lang, chosen: &Path) -> Result<Pick, String> {
    let resolved = std::fs::canonicalize(chosen).ok().filter(|p| p.is_file()).ok_or_else(|| copy::program_problem(lang, true))?;
    let shown = installed_scan::strip_verbatim(&resolved.to_string_lossy());
    programs::check_program_text(&shown).map_err(|p| p.message_in(lang))?;
    Ok(Pick { path: PathBuf::from(shown), program: true })
}

fn label_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

fn home() -> Option<String> {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok().filter(|h| !h.is_empty())
}

/// Opens the native dialog for a folder or a program and remembers the choice. `None` when closed.
#[tauri::command]
pub async fn pick_game_location(app: AppHandle, kind: LocationKind) -> IpcResult<Option<PickedLocation>> {
    let scanner = app.state::<InstalledScanner>();
    let picked = match kind {
        LocationKind::Folder => crate::platform::pick_folder(&app),
        LocationKind::Program => app.dialog().file().blocking_pick_file(),
    };
    let Some(picked) = picked else { return Ok(None) };
    let pick = check_location(crate::steam_login_window::app_lang(&app), &picked.into_path().map_err(|e| e.to_string())?, kind, home().as_deref())?;
    let label = label_of(&pick.path);
    let program = pick.program;
    scanner.set_pick(Some(pick));
    Ok(Some(PickedLocation { label, program }))
}

#[tauri::command]
pub fn clear_game_location(scanner: State<InstalledScanner>) {
    scanner.set_pick(None);
}

fn location_text(pick: &Pick) -> String {
    pick.path.to_string_lossy().into_owned()
}

/// Registers the game, its program or folder, and its installed mark; returns the new appid.
pub fn register(conn: &rusqlite::Connection, name: &str, pick: Option<&Pick>, now: &str) -> Result<String, String> {
    let before = repo::load_local_games(conn).map_err(err)?;
    crate::commands::refuse_merged_alias(conn, name)?;
    let appid = crate::commands::resolve_or_create_appid(conn, name, None)?;
    if before.contains_key(&appid) && !on_wishlist(conn, &appid)? {
        return Err(tr_with(repo::language(conn), "{} is already in your Library.", &[name]));
    }
    if let Some(pick) = pick {
        let text = location_text(pick);
        if pick.program {
            repo::set_exe_path(conn, &appid, &text).map_err(err)?;
        } else {
            repo::set_game_dir(conn, &appid, &text).map_err(err)?;
        }
        store::mark_manual(conn, &appid, Some(&text), now).map_err(err)?;
    }
    Ok(appid)
}

fn on_wishlist(conn: &rusqlite::Connection, appid: &str) -> Result<bool, String> {
    let user = repo::current_user(conn).map_err(err)?;
    Ok(repo::load_prefs(conn, &user).map_err(err)?.wishlist.iter().any(|a| a == appid))
}

/// A wishlisted game that is being added to the Library leaves the wishlist and keeps its row.
/// Answers the undo step for that, `None` when the game was not wishlisted.
fn adopt_from_wishlist(conn: &rusqlite::Connection, appid: &str) -> Result<Option<UndoEntry>, String> {
    let user = repo::current_user(conn).map_err(err)?;
    let before = repo::load_prefs(conn, &user).map_err(err)?;
    if !before.wishlist.iter().any(|a| a == appid) {
        return Ok(None);
    }
    let mut after = before.clone();
    after.wishlist.retain(|a| a != appid);
    repo::save_prefs(conn, &user, &after).map_err(err)?;
    Ok(Some(UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(after) }))
}

/// The game is registered (or adopted from the wishlist) in one step; the undo entry that matches.
pub fn add_game(conn: &mut rusqlite::Connection, name: &str, pick: Option<&Pick>, now: &str) -> Result<(String, UndoEntry), String> {
    crate::db::write_msg(conn, |c| {
        let known = crate::commands::local_appid_for(c, name).map_err(err)?;
        let existed = repo::load_local_games(c).map_err(err)?.contains_key(&known);
        let location_before = store::location_state(c, &known).map_err(err)?;
        let appid = register(c, name, pick, now)?;
        let adopted = adopt_from_wishlist(c, &appid)?;
        let entry = match adopted {
            Some(prefs) if existed => {
                let after = store::location_state(c, &appid).map_err(err)?;
                if after == location_before {
                    prefs
                } else {
                    UndoEntry::Many(vec![UndoEntry::GameLocation { appid: appid.clone(), before: Box::new(location_before), after: Box::new(after) }, prefs])
                }
            }
            Some(prefs) => UndoEntry::Many(vec![UndoEntry::Import { session_ids: vec![], local_games: vec![appid.clone()] }, prefs]),
            None => UndoEntry::Import { session_ids: vec![], local_games: vec![appid.clone()] },
        };
        Ok((appid, entry))
    })
}

/// Adds a game that is in no store to the Library; undone with the one undo token. The chosen folder or
/// program is only used up when the add worked.
#[tauri::command]
pub async fn library_add_manual_game(app: tauri::AppHandle, name: String, use_location: bool) -> IpcResult<crate::library_commands::LibraryChange> {
    crate::writer::run(&app, "library_add_manual_game", move |app| library_add_manual_game_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, use_location)).await
}

pub fn library_add_manual_game_now(state: State<AppState>, undo: State<UndoStore>, scanner: State<InstalledScanner>, wiping: State<Wiping>, name: String, use_location: bool) -> Change {
    wiping.check()?;
    let lang = crate::change_cover::lang_of(&state);
    let name = copy::manual_name(lang, &name)?;
    let pick = if use_location { Some(scanner.take_pick().ok_or_else(|| tr(lang, "Choose the folder or program again."))?) } else { None };
    let added = (|| {
        let (mut conn, w) = load(&state)?;
        if w.cards.iter().any(|c| c.ownership != "wishlist" && c.name.to_lowercase() == name.to_lowercase()) {
            return Err(tr_with(lang, "{} is already in your Library.", &[&name]));
        }
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let (appid, entry) = add_game(&mut conn, &name, pick.as_ref(), &now)?;
        Ok((conn, appid, entry))
    })();
    let (mut conn, appid, entry) = match added {
        Ok(done) => done,
        Err(e) => {
            if pick.is_some() {
                scanner.set_pick(pick);
            }
            return Err(e);
        }
    };
    respond(&state, &mut conn, &undo, entry, Some(&appid), copy::manual_added(lang, &name, pick.is_some()))
}


#[cfg(test)]
mod tests;
