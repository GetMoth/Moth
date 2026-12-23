use super::*;

use crate::ipc::IpcResult;

use anyhow::Result;

use crate::commands::AppState;

/// Saves the choice and the peer list together (nothing is saved when any peer is not an address) and
/// starts or stops the listener at once.
#[tauri::command]
pub async fn sync_lan_set(app: tauri::AppHandle, listen: bool, peers: Vec<String>) -> IpcResult<crate::device_sync::SyncView> {
    crate::writer::run(&app, "sync_lan_set", move |app| sync_lan_set_now(app, listen, peers)).await
}

pub fn sync_lan_set_now(app: &tauri::AppHandle, listen: bool, peers: Vec<String>) -> Result<crate::device_sync::SyncView, String> {
    use tauri::Manager;
    app.state::<crate::wiping::Wiping>().check()?;
    let state = app.state::<AppState>();
    let conn = state.open()?;
    let prev_peers = super::peers(&conn).unwrap_or_default();
    check_peers(&peers).map_err(|e| format!("{e:#}"))?;
    let dropped: Vec<String> = prev_peers.into_iter().filter(|p| !peers.iter().any(|c| c == p)).collect();
    crate::db::write_msg(&conn, |conn| {
        set_listening(conn, listen).map_err(|e| e.to_string())?;
        store_peers(conn, &peers).map_err(|e| e.to_string())?;
        crate::sync_problems::prune_network(conn, &dropped, peers.is_empty());
        Ok(())
    })?;
    reconcile_silences(&conn);
    apply_listening(app, listen)?;
    crate::phone_glance::nudge(app);
    crate::device_sync::view(&state)
}
