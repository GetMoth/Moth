//! Connecting itch.io and Xbox (OpenXBL) with a pasted API key. The key is checked for shape,
//! tested with one call to the service, and saved as `<store>_auth.json` in the data folder
//! (mode 600, written through a temp file and a rename). It goes in and never comes back out:
//! the webview gets the masked tail and the account name only. Disconnect removes the file and
//! the account link and keeps every game and session. See src-tauri/README.md "itch.io and Xbox
//! connectors".

use crate::ipc::{IpcError, IpcResult};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use moth_core::api_key::{check_key, key_store, unknown_account_text};
use moth_core::connect_copy::{api_key_dialog, ApiKeyDialogCopy};
use moth_core::steam_setup::mask_key;
use moth_core::stores::Store;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::key_http::{client, get_json, ConnectorNet};
use crate::wiping::Wiping;

/// What the dialog shows. The key itself never leaves Rust.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct KeyStoreSetup {
    pub connected: bool,
    /// `•••• 1234`.
    pub masked_key: Option<String>,
    /// The itch.io username or the gamertag.
    pub account: Option<String>,
    pub dialog: ApiKeyDialogCopy,
}

/// A saved key with the account it belongs to. Debug never prints the key.
#[derive(Clone, Serialize, Deserialize)]
pub struct KeyAuth {
    api_key: String,
    pub user_id: String,
    pub username: String,
}

impl std::fmt::Debug for KeyAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyAuth").field("api_key", &"<hidden>").field("user_id", &self.user_id).field("username", &self.username).finish()
    }
}

impl KeyAuth {
    pub fn key(&self) -> &str {
        &self.api_key
    }

    /// The `store_account` this account's games and snapshots are kept under.
    pub fn bucket(&self, store: Store) -> String {
        moth_core::api_key::bucket(store, &self.user_id)
    }
}

pub fn auth_path(data_dir: &Path, store: Store) -> PathBuf {
    data_dir.join(format!("{}_auth.json", store.id()))
}

/// The saved key, or none when the store is not connected or the file cannot be read.
pub fn read_auth(data_dir: &Path, store: Store) -> Option<KeyAuth> {
    let text = crate::secrets::load_text(&auth_path(data_dir, store))?;
    serde_json::from_str::<KeyAuth>(&text).ok().filter(|a| !a.api_key.is_empty() && !a.user_id.is_empty())
}

pub fn is_connected(data_dir: &Path, store: Store) -> bool {
    read_auth(data_dir, store).is_some()
}

fn save_auth(data_dir: &Path, store: Store, auth: &KeyAuth) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = auth_path(data_dir, store);
    crate::secrets::save(&path, &serde_json::to_vec_pretty(&json!(auth))?)
}

pub fn read_setup(lang: moth_core::i18n::Lang, data_dir: &Path, store: Store) -> KeyStoreSetup {
    let auth = read_auth(data_dir, store);
    let masked = auth.as_ref().map(|a| mask_key(a.key()));
    let account = auth.as_ref().map(|a| a.username.clone());
    KeyStoreSetup { connected: auth.is_some(), dialog: api_key_dialog(lang, store, masked.as_deref(), account.as_deref()), masked_key: masked, account }
}

/// The test call: the account the key belongs to, as `(id, name)`.
fn who_is(lang: moth_core::i18n::Lang, net: &ConnectorNet, store: Store, key: &str) -> Result<(String, String), String> {
    let http = client(net.timeout).map_err(|f| f.sentence(lang, store))?;
    if store == Store::Xbox {
        let body = get_json(&http, store, &format!("{}/account", net.xbox), key).map_err(|f| f.sentence(lang, store))?;
        let account = moth_core::xbox::parse_account(&body).ok_or_else(|| unknown_account_text(lang, store))?;
        return Ok((account.xuid, account.gamertag));
    }
    let body = get_json(&http, store, &format!("{}/profile", net.itch), key).map_err(|f| f.sentence(lang, store))?;
    let profile = moth_core::itch::parse_profile(&body).ok_or_else(|| unknown_account_text(lang, store))?;
    Ok((profile.id, profile.username))
}

/// Format check, the one test call, then save. Nothing is written unless the service accepted the key.
pub fn connect(lang: moth_core::i18n::Lang, data_dir: &Path, net: &ConnectorNet, wiping: &Wiping, store: Store, key: &str) -> Result<KeyStoreSetup, String> {
    wiping.check()?;
    let key = check_key(lang, store, key)?;
    let (user_id, username) = who_is(lang, net, store, &key)?;
    wiping.check()?;
    log::info!("key accepted store={}", store.name());
    save_auth(data_dir, store, &KeyAuth { api_key: key, user_id, username }).map_err(|e| format!("{} accepted the key but it could not be saved: {e:#}", store.name()))?;
    Ok(read_setup(lang, data_dir, store))
}

pub fn link_account(conn: &Connection, store: Store, external_id: &str) -> Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, ?2, ?3) ON CONFLICT(uuid, platform) DO UPDATE SET external_id = excluded.external_id", rusqlite::params![uuid, store.id(), external_id])?;
    Ok(())
}

/// Removes the key file and unlinks the account. Games, snapshots and sessions are not touched, so
/// connecting the same account again brings the library straight back.
pub fn disconnect(data_dir: &Path, conn: &Connection, store: Store) -> Result<()> {
    let path = auth_path(data_dir, store);
    crate::secrets::remove(&path).with_context(|| format!("removing the {} key", store.name()))?;
    conn.execute("DELETE FROM linked_accounts WHERE platform = ?1", [store.id()])?;
    Ok(())
}

fn store_of(id: &str) -> Result<Store, String> {
    key_store(id).ok_or_else(|| format!("{id} does not connect with a key."))
}

/// Tests the key with one call to the service and, if it accepts it, saves it and links the account.
#[tauri::command]
pub async fn set_store_key(app: AppHandle, wiping: tauri::State<'_, Wiping>, store: String, key: String) -> IpcResult<KeyStoreSetup> {
    let store = store_of(&store)?;
    wiping.check()?;
    let conn = app.state::<AppState>().open_read()?;
    if crate::repo::connector_off(&conn, store.id()) {
        return Err(moth_core::unofficial::turned_off_message(crate::repo::language(&conn), store.name()).into());
    }
    let (data_dir, flag) = (app.state::<AppState>().data_dir.clone(), wiping.inner().clone());
    let lang = crate::repo::language(&*app.state::<AppState>().open_read()?);
    let setup = tauri::async_runtime::spawn_blocking(move || connect(lang, &data_dir, &ConnectorNet::default(), &flag, store, &key))
        .await
        .map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))??;
    let state = app.state::<AppState>();
    if let Some(auth) = read_auth(&state.data_dir, store) {
        link_account(&state.open()?, store, &auth.user_id).map_err(|e| e.to_string())?;
    }
    Ok(setup)
}

#[tauri::command(async)]
pub fn get_store_setup(state: tauri::State<AppState>, store: String) -> IpcResult<KeyStoreSetup> {
    Ok(read_setup(crate::repo::language(&*state.open_read()?), &state.data_dir, store_of(&store)?))
}

#[cfg(test)]
mod tests;
