use anyhow::Result;
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::sync_failure::{describe, SyncFailure, SyncFailureView, SyncStep, SyncVia};
use serde::Serialize;
use tauri::{Manager, State};

use crate::ipc::IpcResult;
use crate::commands::AppState;
use crate::repo;
use super::*;

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SyncView {
    pub folder: Option<String>,
    pub lan_listening: bool,
    pub lan_peers: Vec<String>,
    pub drive_available: bool,
    pub drive_connected: bool,
    /// Drive reads as not connected only because the keychain holding its sign-in is locked.
    pub drive_locked: bool,
}

#[derive(Serialize, Default)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DeviceSyncOutcome {
    pub exported: usize,
    pub imported: usize,
    pub rejected: usize,
    pub problems: Vec<String>,
    pub failures: Vec<SyncFailureView>,
    /// The failures as they are kept until a sync goes through (`sync_problems`).
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub kept: Vec<SyncFailure>,
}

pub(crate) fn view(state: &AppState) -> Result<SyncView, String> {
    let conn = state.open()?;
    let e = |e: anyhow::Error| e.to_string();
    let drive = crate::drive_sync::token_state(&state.data_dir);
    Ok(SyncView {
        folder: chosen_folder(&conn).map_err(e)?.map(|p| p.display().to_string()),
        lan_listening: crate::lan_sync::listening(&conn).map_err(e)?,
        lan_peers: crate::lan_sync::peers(&conn).map_err(e)?,
        drive_available: crate::drive_sync::available(&state.data_dir),
        drive_connected: drive == moth_core::secrets::SecretState::Present,
        drive_locked: matches!(drive, moth_core::secrets::SecretState::Locked(_)),
    })
}

#[tauri::command(async)]
pub fn get_sync_view(state: State<AppState>) -> IpcResult<SyncView> {
    Ok(view(&state)?)
}

/// Opens the native folder dialog (the page never supplies a path); cancelling changes nothing.
#[tauri::command]
pub async fn sync_pick_folder(app: tauri::AppHandle) -> IpcResult<SyncView> {
    let picked = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || crate::platform::pick_folder(&app)).await.map_err(|e| e.to_string())?
    };
    let text = match picked {
        Some(picked) => {
            let path = picked.into_path().map_err(|e| e.to_string())?;
            Some(path.to_str().ok_or_else(|| tr(app.state::<AppState>().open().map(|c| repo::language(&c)).unwrap_or_default(), "that folder's name isn't text Moth can keep"))?.to_string())
        }
        None => None,
    };
    crate::writer::run(&app, "sync_pick_folder", move |app| {
        let view = sync_pick_folder_now(tauri::Manager::state(app), tauri::Manager::state(app), text)?;
        crate::phone_glance::nudge(app);
        Ok(view)
    })
    .await
}

pub fn sync_pick_folder_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>, text: Option<String>) -> Result<SyncView, String> {
    wiping.check()?;
    if let Some(text) = text {
        choose_folder(&state.open()?, Some(&text)).map_err(|e| e.to_string())?;
    }
    view(&state)
}

#[tauri::command]
pub async fn sync_clear_folder(app: tauri::AppHandle) -> IpcResult<SyncView> {
    crate::writer::run(&app, "sync_clear_folder", move |app| {
        let view = sync_clear_folder_now(tauri::Manager::state(app), tauri::Manager::state(app))?;
        crate::phone_glance::nudge(app);
        Ok(view)
    })
    .await
}

pub fn sync_clear_folder_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<SyncView, String> {
    wiping.check()?;
    choose_folder(&state.open()?, None).map_err(|e| e.to_string())?;
    view(&state)
}

/// The failures one pass over `via` ended with: each device's trouble, or the step an error stopped at.
pub(crate) fn failures_of(via: SyncVia, result: &Result<Option<Report>>) -> Vec<SyncFailure> {
    match result {
        Ok(Some(r)) => r.trouble.iter().map(|t| SyncFailure { step: t.step, reason: t.reason, via, device: Some(t.device.clone()), detail: None }).collect(),
        Ok(None) => Vec::new(),
        Err(e) => e.downcast_ref::<StepError>().map(|step| SyncFailure { step: step.step, reason: step.reason, via, device: step.device.clone(), detail: None }).into_iter().collect(),
    }
}

pub(super) fn add(lang: Lang, total: &mut DeviceSyncOutcome, via: SyncVia, who: &str, result: Result<Option<Report>>) {
    let failures = failures_of(via, &result);
    total.failures.extend(failures.iter().map(|f| describe(lang, f, None)));
    total.kept.extend(failures);
    match result {
        Ok(Some(r)) => {
            total.exported += r.exported;
            total.imported += r.imported;
            total.rejected += r.rejected;
            if r.paused > 0 {
                total.problems.push(tr_with(lang, "{}: another device saves in a newer format; update Moth here to receive its changes", &[who]));
            }
        }
        Ok(None) => {}
        Err(e) => total.problems.push(tr_with(lang, "{}: {}", &[who, &format!("{e:#}")])),
    }
}

/// One pass over every way this device is set up to sync.
#[tauri::command(async)]
pub fn sync_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> IpcResult<DeviceSyncOutcome> {
    wiping.check()?;
    let conn = state.open()?;
    let mut total = DeviceSyncOutcome::default();
    let lang = crate::repo::language(&conn);
    add(lang, &mut total, SyncVia::Folder, &tr(lang, "Folder"), run_if_chosen(&conn, &state.data_dir, &|| wiping.active()));
    add(lang, &mut total, SyncVia::Drive, &tr(lang, "Google Drive"), crate::drive_sync::run_if_connected(&state, &|| wiping.active()));
    let network = crate::lan_sync::run_if_any(&conn, &state.data_dir, &|| wiping.active());
    add_network(lang, &mut total, network);
    crate::sync_problems::record(&conn, &crate::sync_problems::ALL_WAYS, total.kept.clone());
    let names = crate::sync_peers::names_by_owner(&conn).map(|(names, _)| names).unwrap_or_default();
    total.failures = total.kept.iter().map(|f| describe(lang, f, f.device.as_deref().and_then(|d| names.get(d)).map(String::as_str))).collect();
    Ok(total)
}

pub(super) fn add_network(lang: Lang, total: &mut DeviceSyncOutcome, result: Result<Option<crate::lan_sync::PeerPass>>) {
    match result {
        Ok(Some(pass)) => {
            let network = tr(lang, "Network");
            add(lang, total, SyncVia::Network, &network, Ok(Some(pass.report)));
            for f in pass.failures {
                total.problems.push(tr_with(lang, "{}: {}", &[&network, &f.sentence]));
                let failure = SyncFailure { step: SyncStep::Reach, reason: moth_core::sync_failure::reason_of_fault(f.fault), via: SyncVia::Network, device: None, detail: Some(f.peer) };
                total.failures.push(describe(lang, &failure, None));
                total.kept.push(failure);
            }
        }
        Ok(None) => {}
        Err(e) => total.problems.push(tr_with(lang, "{}: {}", &[&tr(lang, "Network"), &format!("{e:#}")])),
    }
}

/// The code to type or scan on another device to give it this profile's key.
#[tauri::command]
pub async fn sync_show_code(app: tauri::AppHandle) -> IpcResult<String> {
    crate::writer::run(&app, "sync_show_code", move |app| sync_show_code_now(tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn sync_show_code_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<String, String> {
    wiping.check()?;
    log::info!("pairing code shown");
    load_or_create_key(&key_path(&state.data_dir)).map(|k| k.to_code()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_enter_code(app: tauri::AppHandle, code: String) -> IpcResult<()> {
    crate::writer::run(&app, "sync_enter_code", move |app| {
        sync_enter_code_now(tauri::Manager::state(app), tauri::Manager::state(app), code)?;
        crate::lan_sync::reannounce(app);
        Ok(())
    })
    .await
}

pub fn sync_enter_code_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>, code: String) -> Result<(), String> {
    wiping.check()?;
    adopt_key(&key_path(&state.data_dir), &code).map_err(|e| e.to_string())?;
    crate::sync_peers::forget_none(&state.open()?).map_err(|e| e.to_string())
}

/// Replaces this device's sync code with a fresh one, clears this device's old-key chunks from any chosen
/// shared folder, and re-announces mDNS under the new code. Returns the new code so the user can enter it on
/// their remaining devices.
#[tauri::command]
pub async fn sync_rotate_code(app: tauri::AppHandle) -> IpcResult<String> {
    crate::writer::run(&app, "sync_rotate_code", move |app| {
        let code = sync_rotate_code_now(tauri::Manager::state(app), tauri::Manager::state(app))?;
        crate::lan_sync::reannounce(app);
        crate::phone_glance::nudge(app);
        Ok(code)
    })
    .await
}

pub fn sync_rotate_code_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<String, String> {
    wiping.check()?;
    let _block = block_passes();
    let key = rotate_key(&key_path(&state.data_dir)).map_err(|e| e.to_string())?;
    if let Ok(conn) = state.open() {
        clear_own_folder_streams(&conn);
    }
    Ok(key.to_code())
}
