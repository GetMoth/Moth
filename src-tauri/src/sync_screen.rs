use crate::ipc::IpcResult;
use anyhow::Result;
use rusqlite::Connection;
use std::path::Path;
use tauri::State;

use crate::commands::AppState;
use moth_core::sync_status::{self, FolderIn, FolderState, NetworkIn, StatusIn, SyncStatusView};

const NETWORK_FOUND_WITHIN_SECS: i64 = 600;

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from)
}

pub(crate) fn tilde(path: &Path) -> String {
    match home().and_then(|h| path.strip_prefix(&h).ok().map(|p| p.to_path_buf())) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// A folder another sync tool already shares in the home folder, offered when none is chosen. Never offered
/// on Android, where there is no shared folder.
pub(crate) fn detected_folder() -> Option<std::path::PathBuf> {
    if cfg!(target_os = "android") {
        return None;
    }
    let home = home()?;
    let existing: Vec<String> = moth_core::shared_folder::candidate_names().into_iter().filter(|name| crate::device_sync::real_dir(&home.join(name))).map(String::from).collect();
    moth_core::shared_folder::pick(&existing).map(|f| home.join(f.dir_name))
}

fn folder_state(path: &Path) -> FolderState {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() && !meta.permissions().readonly() => FolderState::Ok,
        Ok(meta) if meta.is_dir() => FolderState::ReadOnly,
        _ => FolderState::Missing,
    }
}

fn last_wrote(folder: &Path, peers: &[moth_core::sync_status::PeerFacts], now: i64) -> Option<(String, i64)> {
    let root = crate::device_sync::shared_devices_dir(folder)?;
    peers
        .iter()
        .filter_map(|p| {
            let newest = crate::device_sync::chunk_files(&root.join(&p.id)).into_iter().filter_map(|(_, _, f)| std::fs::metadata(f).ok()?.modified().ok()).filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).max()?;
            Some((p.name.clone(), (now - newest).max(0)))
        })
        .min_by_key(|(_, age)| *age)
}

pub fn build(conn: &Connection, data_dir: &Path) -> Result<SyncStatusView> {
    let now = chrono::Utc::now().timestamp();
    let mut roster = crate::sync_peers::roster(conn, now)?;
    let running = crate::device_sync::pass_running();
    for p in &mut roster.peers {
        p.syncing = running && p.behind_by > 0;
    }
    let chosen = crate::device_sync::chosen_folder(conn)?;
    let on_android = cfg!(target_os = "android");
    let folder = FolderIn {
        available: !on_android,
        state: chosen.as_deref().map_or(FolderState::Ok, folder_state),
        last_wrote: chosen.as_deref().and_then(|f| last_wrote(f, &roster.peers, now)),
        suggestion: chosen.is_none().then(detected_folder).flatten().map(|p| tilde(&p)),
        path: chosen.as_deref().map(tilde),
    };
    let found = roster.peers.iter().filter(|p| p.via == moth_core::sync_status::Via::Network && p.last_seen_secs.is_some_and(|s| s < NETWORK_FOUND_WITHIN_SECS)).min_by_key(|p| p.last_seen_secs).map(|p| p.name.clone());
    let lang = crate::repo::language(conn);
    let names: std::collections::HashMap<String, String> = roster.peers.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    let last_problems = crate::sync_problems::view(conn, lang, &|id| names.get(id).cloned());
    let key_tail = (!crate::secrets::background_paused()).then(|| crate::device_sync::existing_key(&crate::device_sync::key_path(data_dir))).flatten().map(|key| sync_status::key_tail(&key.fingerprint()));
    let input = StatusIn {
        this_name: roster.this_name,
        this_kind: crate::sync_peers::this_kind(),
        this_os: crate::sync_peers::this_os().into(),
        paused: crate::needs_repair::is_set(conn),
        peers: roster.peers,
        progress: None,
        pass_running: running,
        folder,
        network: NetworkIn { on: crate::lan_sync::listening(conn)?, found },
        decisions: crate::session_twins::count(conn) as u32,
        last_sync_secs: crate::device_sync::last_ok_secs(),
        key_tail,
        last_problems,
    };
    Ok(sync_status::status(lang, &input))
}

#[tauri::command(async)]
pub fn get_sync_status(state: State<AppState>) -> IpcResult<SyncStatusView> {
    let conn = state.open_read()?;
    Ok(build(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

/// Asks another device, through the shared folder, to write its sync files again after this one found one
/// damaged. Answers the sentence to show.
#[tauri::command]
pub async fn ask_sync_resend(app: tauri::AppHandle, device: String) -> IpcResult<String> {
    crate::writer::run(&app, "ask_sync_resend", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let peer = moth_core::events::DeviceId::new(&device).map_err(|e| e.to_string())?;
        let folder = crate::device_sync::chosen_folder(&conn).map_err(|e| e.to_string())?.ok_or(moth_core::i18n::i18n_key("Choose a sync folder first."))?;
        crate::device_sync::ask_resend(&conn, &folder, &peer, chrono::Utc::now().timestamp()).map_err(|e| e.to_string())?;
        let names = crate::sync_peers::names_by_owner(&conn).map(|(names, _)| names).unwrap_or_default();
        let name = names.get(peer.as_str()).cloned().unwrap_or(device);
        Ok(moth_core::i18n::tr_with(lang, "Asked {} to send again. Moth syncs when it answers.", &[&name]))
    })
    .await
}

#[tauri::command]
pub async fn rename_sync_device(app: tauri::AppHandle, id: String, name: String) -> IpcResult<SyncStatusView> {
    crate::writer::run(&app, "rename_sync_device", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let device = (id != "this").then_some(id.as_str());
        crate::sync_peers::rename(&conn, device, &name).map_err(|e| e.to_string())?;
        build(&conn, &state.data_dir).map_err(|e| e.to_string())
    })
    .await
}

/// Stops syncing with one device and drops it from the list. Its past events stay. When `rotate` is true,
/// also generates a fresh sync code, clears this device's old-key folder chunks, and re-announces mDNS so
/// the forgotten device can no longer connect or decrypt new chunks.
#[tauri::command]
pub async fn forget_sync_device(app: tauri::AppHandle, id: String, rotate: Option<bool>) -> IpcResult<SyncStatusView> {
    crate::writer::run(&app, "forget_sync_device", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let wiping: State<crate::wiping::Wiping> = tauri::Manager::state(app);
        wiping.check()?;
        let owner = moth_core::events::sessions::owner_of(&id);
        if owner.is_empty() || owner == "origin" {
            return Err("that device is not paired".into());
        }
        if rotate == Some(true) {
            let _block = crate::device_sync::block_passes();
            let conn = state.open()?;
            crate::device_sync::rotate_key(&crate::device_sync::key_path(&state.data_dir)).map_err(|e| e.to_string())?;
            crate::device_sync::clear_own_folder_streams(&conn);
            crate::lan_sync::reannounce(app);
            log::info!("device forgotten peer={} rotated=true", moth_core::diag_log::short_id(&id));
            crate::sync_peers::forget(&conn, &id).map_err(|e| e.to_string())?;
            crate::lan_sync::tell_screens_of_peer_game(app, &conn);
            crate::phone_glance::nudge(app);
            return build(&conn, &state.data_dir).map_err(|e| e.to_string());
        }
        let conn = state.open()?;
        log::info!("device forgotten peer={} rotated=false", moth_core::diag_log::short_id(&id));
        crate::sync_peers::forget(&conn, &id).map_err(|e| e.to_string())?;
        crate::lan_sync::tell_screens_of_peer_game(app, &conn);
        crate::phone_glance::nudge(app);
        build(&conn, &state.data_dir).map_err(|e| e.to_string())
    })
    .await
}

/// Chooses the folder another sync tool already shares (the page never supplies a path).
#[tauri::command]
pub async fn sync_use_detected_folder(app: tauri::AppHandle) -> IpcResult<SyncStatusView> {
    crate::writer::run(&app, "sync_use_detected_folder", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let folder = detected_folder().ok_or(moth_core::i18n::i18n_key("No shared folder was found. Choose one instead."))?;
        crate::device_sync::choose_folder(&conn, folder.to_str()).map_err(|e| e.to_string())?;
        crate::phone_glance::nudge(app);
        build(&conn, &state.data_dir).map_err(|e| e.to_string())
    })
    .await
}

/// Turns finding Moth on the same network on or off, keeping the typed peer addresses.
#[tauri::command]
pub async fn sync_network_toggle(app: tauri::AppHandle, on: bool) -> IpcResult<SyncStatusView> {
    crate::writer::run(&app, "sync_network_toggle", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let peers = crate::lan_sync::peers(&state.open()?).map_err(|e| e.to_string())?;
        crate::lan_sync::sync_lan_set_now(app, on, peers)?;
        build(&state.open()?, &state.data_dir).map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_install_reads_as_only_on_this_device_with_its_sync_code_tail() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-screen-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::device_sync::load_or_create_key(&crate::device_sync::key_path(&dir)).unwrap();
        let view = build(&conn, &dir).unwrap();
        assert_eq!(view.status, sync_status::SyncState::Empty);
        assert_eq!(view.devices.len(), 1);
        let tail = view.advanced.unwrap().code_line;
        assert!(tail.starts_with("Sync code on this device ends with ") && tail.len() == "Sync code on this device ends with ".len() + 8, "{tail}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_status_screen_never_makes_the_sync_code() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-screen-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let view = build(&conn, &dir).unwrap();
        assert!(view.advanced.is_none());
        assert!(!crate::secrets::exists(&crate::device_sync::key_path(&dir)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chosen_folder_that_vanished_is_missing_and_a_readonly_one_is_said_so() {
        let dir = std::env::temp_dir().join(format!("moth-screen-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(folder_state(&dir), FolderState::Ok);
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&dir, perms.clone()).unwrap();
        assert_eq!(folder_state(&dir), FolderState::ReadOnly);
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&dir, perms).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(folder_state(&dir), FolderState::Missing);
    }

    #[test]
    fn home_paths_are_shown_with_a_tilde() {
        if let Some(h) = home() {
            assert_eq!(tilde(&h.join("Dropbox")), "~/Dropbox");
        }
    }
}
