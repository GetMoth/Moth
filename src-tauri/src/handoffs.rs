//! Store hand-offs on the game card (Phase 14d): "Open install folder", "Uninstall…" (handed to
//! whatever installed the game; Moth never deletes a game), "Show in store" and "Install" (G3, handed
//! to Steam, Heroic or the itch app when one is on this computer; Moth installs nothing, and a phone
//! offers no Install). The words and links are `moth_core::handoff`'s. Behind the Settings switch
//! "Folder and Uninstall on the game card". See src-tauri/README.md "Store hand-offs".

use crate::ipc::IpcResult;
use std::path::{Path, PathBuf};

use moth_core::handoff::{self, HandoffIn, Housekeeping, InstallHelpers, InstallVia};
use moth_core::installed::launchers::Launcher;
use moth_core::installed::locations::{locations, PathEnv};
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use crate::commands::AppState;
use crate::installed_scan::Env;
use crate::repo;
use crate::undo::{UndoEntry, UndoStore};

pub const TOGGLE_KEY: &str = "card_housekeeping";

/// Android reports itself as Linux; no launcher there installs a PC game.
const PHONE: bool = cfg!(target_os = "android");

fn shown(conn: &Connection) -> bool {
    repo::current_user(conn).and_then(|u| repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(TOGGLE_KEY).copied()).unwrap_or(true)
}

fn process_env() -> Env {
    Env::from_process(None, vec![])
}

/// Heroic's folders on this computer, while its switch in Settings → Stores is on.
fn heroic_places(conn: &Connection, paths: &PathEnv) -> Vec<PathBuf> {
    let pref = crate::launcher_places::load_one(conn, Launcher::Heroic).unwrap_or_default();
    if !pref.enabled {
        return Vec::new();
    }
    crate::launcher_places::places(paths, &pref, Launcher::Heroic)
}

fn helpers(conn: &Connection, env: &Env, phone: bool) -> InstallHelpers {
    if phone {
        return InstallHelpers::default();
    }
    let paths = &env.paths;
    let itch_app = locations(paths).itch.iter().any(|d| Path::new(d).join("db").join("butler.db").is_file());
    InstallHelpers { steam: crate::installed_scan::steam_found(env), heroic: !heroic_places(conn, paths).is_empty(), itch_app }
}

fn owned(conn: &Connection, appid: &str) -> Result<bool, String> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM owned_games WHERE appid = ?1)", [appid], |r| r.get(0)).map_err(|e| e.to_string())
}

/// Heroic's per-game Epic records read when Install is pressed: at most this many, each at most this large.
const MAX_EPIC_RECORDS: usize = 5000;
const MAX_EPIC_RECORD_BYTES: u64 = 4 << 20;

/// Heroic's app name for an Epic catalogue item, from Legendary's `metadata/*.json` in each Heroic folder.
fn heroic_epic_app_name(conn: &Connection, paths: &PathEnv, item_id: &str) -> Option<String> {
    for place in heroic_places(conn, paths) {
        let Ok(entries) = std::fs::read_dir(place.join("legendaryConfig").join("legendary").join("metadata")) else { continue };
        for entry in entries.flatten().take(MAX_EPIC_RECORDS) {
            let path = entry.path();
            let small_file = entry.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_EPIC_RECORD_BYTES);
            if path.extension().is_none_or(|e| e != "json") || !small_file {
                continue;
            }
            let Ok(text) = crate::bounded::read_file_text(&path, MAX_EPIC_RECORD_BYTES) else { continue };
            if let Some(name) = text.contains(item_id).then(|| handoff::legendary_app_name(&text, item_id)).flatten() {
                return Some(name);
            }
        }
    }
    None
}

fn with_input<T>(conn: &Connection, appid: &str, f: impl FnOnce(&HandoffIn) -> T) -> Result<T, String> {
    with_input_at(conn, appid, &process_env(), PHONE, f)
}

fn with_input_at<T>(conn: &Connection, appid: &str, env: &Env, phone: bool, f: impl FnOnce(&HandoffIn) -> T) -> Result<T, String> {
    let install = crate::launcher::facts(conn, appid).map_err(|e| e.to_string())?;
    let via = repo::installed_via(conn, appid).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let folder = install.folder.filter(|f| Path::new(f).is_dir());
    let input = HandoffIn {
        appid,
        name: &name,
        os: crate::commands::current_os(),
        phone,
        source: install.source,
        folder: folder.as_deref(),
        installed_via: via.as_ref(),
        owned: owned(conn, appid)?,
        helpers: helpers(conn, env, phone),
        lang: repo::language(conn),
    };
    Ok(f(&input))
}

#[tauri::command(async)]
pub fn get_housekeeping(state: State<AppState>, appid: String) -> IpcResult<Housekeeping> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    if !shown(&conn) {
        return Ok(Housekeeping { open_folder: None, uninstall: None, store: None, remove_install: None, install: None, install_hint: None });
    }
    Ok(with_input(&conn, &appid, handoff::housekeeping)?)
}

#[tauri::command(async)]
pub fn open_install_folder(state: State<AppState>, appid: String) -> IpcResult<()> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let folder = crate::launcher::facts(&conn, &appid).map_err(|e| e.to_string())?.folder.filter(|f| Path::new(f).is_dir()).ok_or_else(|| moth_core::i18n::tr(repo::language(&conn), "The game's folder is no longer there."))?;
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
    Ok(note.ok_or_else(|| moth_core::i18n::tr(repo::language(&conn), "Moth doesn't know what installed this game."))?)
}

/// "Remove from installed"'s answer: the toast and the token that puts the rows back.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstallRemoved {
    pub toast: String,
    pub undo: String,
}

/// Takes a game whose folder was deleted by hand off the installed list; the game and its history stay. Undoable.
#[tauri::command]
pub async fn remove_from_installed(app: tauri::AppHandle, appid: String) -> IpcResult<InstallRemoved> {
    crate::writer::run(&app, "remove_from_installed", move |app| remove_from_installed_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn remove_from_installed_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, appid: String) -> Result<InstallRemoved, String> {
    let conn = state.open()?;
    let done = remove_in(&conn, &undo, &appid)?;
    let _ = tauri::Emitter::emit(&app, crate::events::INSTALLED_CHANGED, ());
    Ok(done)
}

fn remove_in(conn: &Connection, undo: &UndoStore, appid: &str) -> Result<InstallRemoved, String> {
    crate::commands::ensure_game_known(conn, appid)?;
    let note = with_input(conn, appid, |i| handoff::housekeeping(i).remove_install.and_then(|b| b.note))?.ok_or_else(|| moth_core::i18n::tr(repo::language(&conn), "This game's folder is still there; uninstall it instead."))?;
    let removed = crate::installed_store::remove_game(conn, appid).map_err(|e| e.to_string())?;
    let token = undo.push(UndoEntry::RemovedInstall { appid: appid.to_string(), removed: Box::new(removed) });
    Ok(InstallRemoved { toast: note, undo: token })
}

/// What Install opens and the toast it shows: the launcher's link, or the store page when Heroic doesn't list an Epic game yet.
fn install_plan(conn: &Connection, appid: &str, env: &Env, phone: bool) -> Result<(String, String), String> {
    with_input_at(conn, appid, env, phone, |i| {
        let app_name = (handoff::install_via(i) == Some(InstallVia::HeroicEpic)).then(|| heroic_epic_app_name(conn, &env.paths, moth_core::stores::external_id(appid))).flatten();
        match (handoff::install_url(i, app_name.as_deref()), handoff::install_note(i)) {
            (Some(url), Some(note)) => Ok((url, note)),
            (None, Some(_)) => handoff::store_url(appid, i.name, i.os).map(|url| (url, handoff::install_fallback_note(i.lang, i.name))).ok_or_else(|| moth_core::i18n::tr(repo::language(&conn), "Moth knows no store page for this game.")),
            _ => Err(moth_core::i18n::tr(repo::language(&conn), "No launcher on this computer can install this game.")),
        }
    })?
}

/// Hands installing to Steam, Heroic or the itch app; answers the sentence to show.
#[tauri::command(async)]
pub fn install_game(state: State<AppState>, appid: String) -> IpcResult<String> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let (url, note) = install_plan(&conn, &appid, &process_env(), PHONE)?;
    crate::outer_env::open_url(&url)?;
    Ok(note)
}

#[tauri::command(async)]
pub fn show_in_store(state: State<AppState>, appid: String) -> IpcResult<()> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let name = repo::game_name(&conn, &appid).map_err(|e| e.to_string())?;
    let url = handoff::store_url(&appid, &name, crate::commands::current_os()).ok_or_else(|| moth_core::i18n::tr(repo::language(&conn), "Moth knows no store page for this game."))?;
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

    #[test]
    fn remove_from_installed_answers_an_undo_that_brings_the_hand_picked_program_and_folder_back() {
        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let undo = UndoStore::default();
        let gone = std::env::temp_dir().join(format!("moth-removed-{}", uuid::Uuid::new_v4()));
        let dir = gone.to_string_lossy().into_owned();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).unwrap();
        crate::installed_store::mark_manual(&conn, "local:celeste", Some(&dir), "2026-10-16").unwrap();
        repo::set_game_dir(&conn, "local:celeste", &dir).unwrap();
        repo::set_exe_path(&conn, "local:celeste", &format!("{dir}/Celeste.exe")).unwrap();
        let before = crate::installed_store::location_state(&conn, "local:celeste").unwrap();

        let done = remove_in(&conn, &undo, "local:celeste").unwrap();
        assert!(done.toast.contains("Celeste is no longer listed as installed"));
        let after = crate::installed_store::location_state(&conn, "local:celeste").unwrap();
        assert_eq!(after, crate::installed_store::LocationState::default());

        crate::undo::apply(&mut conn, undo.take(&done.undo).unwrap()).unwrap();
        assert_eq!(crate::installed_store::location_state(&conn, "local:celeste").unwrap(), before);
        assert_eq!(undo.held(), 0, "the token is one-shot");
    }

    #[test]
    fn remove_from_installed_refuses_a_game_whose_folder_is_there_and_hands_out_no_undo() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let undo = UndoStore::default();
        let dir = std::env::temp_dir().join(format!("moth-kept-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).unwrap();
        crate::installed_store::mark_manual(&conn, "local:celeste", Some(&dir.to_string_lossy()), "2026-10-16").unwrap();
        assert!(remove_in(&conn, &undo, "local:celeste").is_err());
        assert_eq!(undo.held(), 0);
        assert!(crate::installed_store::location_state(&conn, "local:celeste").unwrap().installed.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn linux_env(home: &Path) -> Env {
        let paths = PathEnv { os: moth_core::launch::Os::Linux, home: Some(home.to_string_lossy().into_owned()), vars: Default::default() };
        Env { paths, registry: Box::new(crate::installed_scan::NoRegistry), epic_wine_prefix: None, folders: vec![], launchers: Default::default() }
    }

    #[test]
    fn install_goes_to_steam_heroic_or_the_store_page() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let home = std::env::temp_dir().join(format!("moth-install-{}", uuid::Uuid::new_v4()));
        let env = linux_env(&home);
        std::fs::create_dir_all(home.join(".local/share/Steam/steamapps")).unwrap();
        for (appid, name) in [("620", "Portal 2"), ("gog:1207658930", "Hades"), ("epic:4b5461ca", "Quail Game"), ("epic:unknown", "Other")] {
            conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', ?1, ?2, 0)", [appid, name]).unwrap();
        }
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).ok();

        assert_eq!(install_plan(&conn, "620", &env, false).unwrap(), ("steam://install/620".to_string(), "Steam asks where to install Portal 2.".to_string()));
        assert!(with_input_at(&conn, "gog:1207658930", &env, false, handoff::housekeeping).unwrap().install.is_none(), "no Heroic here");
        assert!(with_input_at(&conn, "local:celeste", &env, false, handoff::housekeeping).unwrap().install.is_none(), "not a store game");

        let metadata = home.join(".config/heroic/legendaryConfig/legendary/metadata");
        std::fs::create_dir_all(&metadata).unwrap();
        std::fs::write(metadata.join("Quail.json"), r#"{"app_name": "Quail", "metadata": {"id": "4b5461ca"}}"#).unwrap();
        assert_eq!(install_plan(&conn, "gog:1207658930", &env, false).unwrap().0, "heroic://launch?appName=1207658930&runner=gog");
        assert_eq!(install_plan(&conn, "epic:4b5461ca", &env, false).unwrap().0, "heroic://launch?appName=Quail&runner=legendary");
        let (url, note) = install_plan(&conn, "epic:unknown", &env, false).unwrap();
        assert!(url.starts_with("https://store.epicgames.com/") && note.contains("Heroic doesn't list Other"));

        crate::launcher_places::save(&conn, Launcher::Heroic, &crate::launcher_places::LauncherPref { enabled: false, folder: None }).unwrap();
        assert!(with_input_at(&conn, "gog:1207658930", &env, false, handoff::housekeeping).unwrap().install.is_none(), "Heroic switched off in Settings");
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn steam_install_needs_steam_on_this_computer_and_never_shows_on_a_phone() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let home = std::env::temp_dir().join(format!("moth-steam-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        let env = linux_env(&home);
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', '620', 'Portal 2', 0)", []).unwrap();
        let card = |phone| with_input_at(&conn, "620", &env, phone, handoff::housekeeping).unwrap();

        assert!(!crate::installed_scan::steam_found(&env));
        let no_steam = card(false);
        assert!(no_steam.install.is_none(), "PC without Steam: no Install");
        assert_eq!(no_steam.install_hint.as_deref(), Some("Install it from Steam. Moth can't find Steam on this computer."));
        assert_eq!(install_plan(&conn, "620", &env, false).unwrap_err(), "No launcher on this computer can install this game.");

        std::fs::create_dir_all(home.join(".steam/steam")).unwrap();
        assert!(!crate::installed_scan::steam_found(&env), "a Steam root without steamapps is not Steam");
        std::fs::create_dir_all(home.join(".steam/steam/steamapps")).unwrap();
        assert!(crate::installed_scan::steam_found(&env));
        let with_steam = card(false);
        assert_eq!(with_steam.install.unwrap().label, "Install", "PC with Steam: Install");
        assert!(with_steam.install_hint.is_none());

        let phone = card(true);
        assert!(phone.install.is_none(), "Android: no Install even with a Steam folder");
        assert_eq!(phone.install_hint.as_deref(), Some("Install it from Steam on a computer."));
        assert!(install_plan(&conn, "620", &env, true).is_err());
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn snap_steam_alone_gets_install() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let home = std::env::temp_dir().join(format!("moth-snap-steam-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(home.join("snap/steam/common/.local/share/Steam/steamapps")).unwrap();
        let env = linux_env(&home);
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', '620', 'Portal 2', 0)", []).unwrap();
        let card = with_input_at(&conn, "620", &env, false, handoff::housekeeping).unwrap();
        assert_eq!(card.install.unwrap().label, "Install", "Snap Steam: Install");
        assert!(card.install_hint.is_none());
        assert_eq!(install_plan(&conn, "620", &env, false).unwrap().0, "steam://install/620");
        std::fs::remove_dir_all(&home).ok();
    }
}
