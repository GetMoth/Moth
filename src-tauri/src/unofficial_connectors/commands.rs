use std::path::Path;

use chrono::Utc;
use moth_core::nintendo;
use moth_core::unofficial::{self, Connector, ConnectorIn, ExperimentalView};
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::{auth_path, b64url, bucket, load_row, random, running, save_row, switch_on, sync_one_recorded, Claim, Ctx, Net, NintendoLogin, APP_VERSION};
use crate::commands::AppState;
use crate::ipc::{IpcError, IpcResult};
use crate::repo;
use crate::wiping::Wiping;

fn ago(at: Option<&str>) -> Option<String> {
    at.and_then(|a| crate::sync_state::seconds_since(a, Utc::now())).map(moth_core::sync::ago)
}

pub fn view(conn: &Connection) -> Result<ExperimentalView, String> {
    let on = switch_on(conn);
    let mut inputs = vec![];
    for c in Connector::all() {
        if c == Connector::XboxLive && !crate::xbox_live::available() {
            continue;
        }
        let row = load_row(conn, c).map_err(|e| e.to_string())?;
        let games = row.account.as_deref().map(|a| repo::load_owned_games(conn, &bucket(c, a)).map(|g| g.len()).unwrap_or(0)).unwrap_or(0) as u32;
        inputs.push((c, ConnectorIn { connected: row.connected, games, synced: ago(row.last_sync.as_deref()), last_error: row.last_error, sign_in_expired: row.sign_in_expired, broken_in: row.broken_in, off: repo::connector_off_by_user(conn, c.id()), last_sync_secs: row.last_sync.as_deref().and_then(|a| crate::sync_state::seconds_since(a, Utc::now())), off_remote: crate::updates::remote_off(c.id()) }));
    }
    Ok(unofficial::view(repo::language(conn), on, &inputs))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ExperimentalChange {
    pub view: ExperimentalView,
    pub toast: Option<String>,
}

fn connector(id: &str) -> Result<Connector, String> {
    Connector::from_id(id).ok_or_else(|| format!("unknown connector: {id}"))
}

/// Refuses anything unofficial while the switch is off.
pub(super) fn require_switch(conn: &Connection) -> Result<(), String> {
    if switch_on(conn) {
        Ok(())
    } else {
        Err(moth_core::i18n::tr(repo::language(conn), "Turn on experimental connectors in Settings → Stores first."))
    }
}

/// Refuses a call to one connector while its own off switch is on.
pub(super) fn require_on(conn: &Connection, c: Connector) -> Result<(), String> {
    require_switch(conn)?;
    if repo::connector_off(conn, c.id()) {
        return Err(unofficial::turned_off_message(repo::language(conn), c.name()));
    }
    Ok(())
}

#[tauri::command(async)]
pub fn get_experimental(state: State<AppState>) -> IpcResult<ExperimentalView> {
    Ok(view(&state.open()?)?)
}

#[tauri::command(async)]
pub fn get_connect_copy(state: State<AppState>, id: String) -> IpcResult<moth_core::unofficial::ConnectCopy> {
    let c = connector(&id)?;
    Ok(unofficial::connect_copy(repo::language(&state.open_read()?), c))
}

/// The switch itself; off keeps the tokens and rows and stops syncing.
#[tauri::command]
pub async fn set_experimental(app: tauri::AppHandle, on: bool) -> IpcResult<ExperimentalChange> {
    crate::writer::run(&app, "set_experimental", move |app| set_experimental_now(tauri::Manager::state(app), on)).await
}

pub fn set_experimental_now(state: State<AppState>, on: bool) -> Result<ExperimentalChange, String> {
    let conn = state.open()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    repo::set_settings_toggle(&conn, &user, unofficial::TOGGLE_KEY, on).map_err(|e| e.to_string())?;
    let lang = repo::language(&conn);
    let toast = if on { moth_core::i18n::tr(lang, "Experimental connectors on. They're unofficial: read each one's note before connecting.") } else { moth_core::i18n::tr(lang, "Experimental connectors off. Nothing unofficial refreshes.") };
    Ok(ExperimentalChange { view: view(&conn)?, toast: Some(toast) })
}

/// The per-connector off switch (device-local): `store` is `gog`, `epic`, `playstation` or `nintendo`.
#[tauri::command]
pub async fn set_connector_off(app: tauri::AppHandle, store: String, off: bool) -> IpcResult<ExperimentalChange> {
    crate::writer::run(&app, "set_connector_off", move |app| set_connector_off_now(tauri::Manager::state(app), &store, off)).await
}

pub fn set_connector_off_now(state: State<AppState>, store: &str, off: bool) -> Result<ExperimentalChange, String> {
    let key = moth_core::device_settings::connector_off_key(store).ok_or_else(|| format!("{store} has no off switch"))?;
    let conn = state.open()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    repo::set_settings_toggle(&conn, &user, key, off).map_err(|e| e.to_string())?;
    let toast = unofficial::off_toast(repo::language(&conn), store, off);
    Ok(ExperimentalChange { view: view(&conn)?, toast: Some(toast) })
}

/// Opens the Nintendo Account sign-in in the browser; the link it ends on is pasted back.
#[tauri::command(async)]
pub fn start_nintendo_login(state: State<AppState>, login: State<NintendoLogin>) -> IpcResult<()> {
    require_on(&state.open()?, Connector::Nintendo)?;
    let (st, verifier) = (random(32), random(32));
    let challenge = b64url(&<sha2::Sha256 as sha2::Digest>::digest(verifier.as_bytes()));
    *login.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((st.clone(), verifier));
    Ok(crate::outer_env::open_url(&nintendo::authorize_url(&st, &challenge))?)
}

/// Opens the page a connector's first step names in the browser: PlayStation's or EA's token page.
#[tauri::command(async)]
pub fn open_connector_page(state: State<AppState>, id: String) -> IpcResult<()> {
    let c = connector(&id)?;
    let conn = state.open()?;
    require_on(&conn, c)?;
    let url = c.open_url();
    if url.is_empty() {
        return Err(moth_core::i18n::tr_with(repo::language(&conn), "{} has no page to open.", &[c.name()]).into());
    }
    Ok(crate::outer_env::open_url(url)?)
}

/// Connects with what the person pasted: the PlayStation token, or the Nintendo link.
#[tauri::command]
pub async fn connect_experimental(app: AppHandle, id: String, pasted: String) -> IpcResult<ExperimentalChange> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || connect_experimental_blocking(app, id, pasted))
        .await
        .map_err(|e| IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(crate::steam_login_window::app_lang(&handle), "The connection did not finish."), e.to_string()))?
}

fn connect_experimental_blocking(app: AppHandle, id: String, pasted: String) -> IpcResult<ExperimentalChange> {
    let c = connector(&id)?;
    let state = app.state::<AppState>();
    let wiping = app.state::<Wiping>();
    wiping.check()?;
    let conn_for_lang = state.open()?;
    require_on(&conn_for_lang, c)?;
    let pasted = crate::connectors::of(c).sign_in(&state, &wiping, &pasted)?;
    let _claim = Claim::take(&state.data_dir, c).ok_or_else(|| unofficial::already_syncing(repo::language(&conn_for_lang), c))?;
    let _one_at_a_time = running(c);
    let mut conn = state.open()?;
    require_on(&conn, c)?;
    let games = crate::connectors::of(c).connect(&mut conn, &state, &wiping, &app, &pasted)?;
    Ok(ExperimentalChange { view: view(&conn)?, toast: Some(unofficial::connected_toast(repo::language(&conn), c, games)) })
}

#[tauri::command]
pub async fn sync_experimental(app: AppHandle, id: String) -> IpcResult<ExperimentalChange> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || sync_experimental_blocking(app, id))
        .await
        .map_err(|e| IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(crate::steam_login_window::app_lang(&handle), "The refresh did not finish."), e.to_string()))?
}

fn sync_experimental_blocking(app: AppHandle, id: String) -> IpcResult<ExperimentalChange> {
    let (state, wiping) = (app.state::<AppState>(), app.state::<Wiping>());
    let c = connector(&id)?;
    wiping.check()?;
    let mut conn = state.open()?;
    require_on(&conn, c)?;
    let row = load_row(&conn, c).map_err(|e| e.to_string())?;
    if !unofficial::may_sync(row.broken_in.as_deref(), APP_VERSION) {
        return Ok(ExperimentalChange { view: view(&conn)?, toast: Some(unofficial::stopped_working(repo::language(&conn), c)) });
    }
    let outcome = sync_one_recorded(&mut conn, &state.data_dir, c, &Ctx { net: &Net::live(), wiping: &wiping, now: Utc::now() });
    let toast = match &outcome {
        Ok(n) => unofficial::synced_toast(repo::language(&conn), c, *n),
        Err(f) => f.sentence(repo::language(&conn), c),
    };
    Ok(ExperimentalChange { view: view(&conn)?, toast: Some(toast) })
}

/// Deletes the token. The games and the hours already imported stay. It waits for a sync in flight
/// first, so that sync can't write the token back or record on the disconnected row.
#[tauri::command]
pub async fn disconnect_experimental(app: AppHandle, id: String) -> IpcResult<ExperimentalChange> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let c = connector(&id)?;
        let conn = state.open()?;
        disconnect(&conn, &state.data_dir, c)?;
        Ok(ExperimentalChange { view: view(&conn)?, toast: Some(unofficial::disconnect_toast(repo::language(&conn), c)) })
    })
    .await
    .map_err(|e| IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(crate::steam_login_window::app_lang(&handle), "The disconnect did not finish."), e.to_string()))?
}

pub(super) fn disconnect(conn: &Connection, data_dir: &Path, c: Connector) -> Result<(), String> {
    let _one_at_a_time = running(c);
    crate::secrets::remove(&auth_path(data_dir, c)).map_err(|e| {
        log::warn!("unofficial: could not remove the login reason={}", moth_core::diag_log::value(&e.to_string()));
        moth_core::i18n::tr(repo::language(conn), "Could not remove the sign-in.")
    })?;
    let mut row = load_row(conn, c).map_err(|e| e.to_string())?;
    row.connected = false;
    row.last_error = None;
    save_row(conn, c, &row).map_err(|e| e.to_string())?;
    if c == Connector::PlayStation {
        crate::choice::psn::withdraw(conn).map_err(|e| e.to_string())?;
    }
    Ok(())
}
