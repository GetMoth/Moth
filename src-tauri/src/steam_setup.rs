//! Connecting Steam from inside the app: the Web API key and SteamID are checked, tested with
//! one call to Steam and saved: the key in the secret store (OS keychain, owner-only file where there is
//! none), the SteamID as the profile's Steam link. The key goes in and is never sent back to
//! the webview, only its masked tail. See src-tauri/README.md "Steam setup".

use crate::ipc::{IpcError, IpcResult};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use moth_core::connect_copy::{steam_dialog, steam_state, SteamDialogCopy};
use moth_core::i18n::{tr, Lang};
use moth_core::ipc_error::{INTERRUPTED, NO_CONNECTION};
use moth_core::steam_setup::{check_key, check_steam_id, explain_status, mask_key};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::paths;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SteamSetup {
    pub connected: bool,
    /// `•••• 1234`; the key itself never leaves Rust.
    pub masked_key: Option<String>,
    pub steam_id: Option<String>,
    /// Every word of the Connect / Change key dialog, with the mask in its "saved" line.
    pub dialog: SteamDialogCopy,
}

const KEY_FIELD: &str = "steam_api_key";
const ID_FIELD: &str = "steam_id";

fn str_field<'a>(config: &'a Value, name: &str) -> Option<&'a str> {
    config.get(name).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The Web API key: the secret store first, then a key still sitting in the legacy `config.json`
/// field (before the one-time move has run or when the keychain was locked at that moment).
pub fn steam_key(repo_root: &Path, data_dir: &Path) -> Option<String> {
    let kept = crate::secrets::load_text(&key_path(data_dir)).map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    kept.or_else(|| {
        let config = crate::json_io::read_json(&paths::config_path(repo_root)).ok()?;
        str_field(&config, KEY_FIELD).map(String::from)
    })
}

/// The keyless connection: a file holding the public SteamID, written when Steam is connected by the
/// sign-in window or a profile name. It is not a secret.
pub fn profile_marker(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("steam_profile")
}

/// The marker holds the SteamID on its first line and the profile name, when known, on the second.
pub fn public_steam_id(data_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(profile_marker(data_dir)).ok()?;
    let id = text.lines().next()?.trim();
    moth_core::steam_public::is_steam_id(id).then(|| id.to_string())
}

/// The SteamID of a Steam connected without a key, counted only while this build connects Steam that way
/// (`moth_core::steam_openid::STEAM_PROFILE_SHIPPED`). With it off such a Steam is not a connection (`needs_key`).
pub fn keyless_steam_id(data_dir: &Path) -> Option<String> {
    moth_core::steam_openid::STEAM_PROFILE_SHIPPED.then(|| public_steam_id(data_dir)).flatten()
}

/// Steam was linked by the Steam window or a profile name and has no key, in a build where the key is the only way to
/// connect it. It reads as needing a key, not as a failure; the link and the games stay, and saving a key connects it.
pub fn needs_key(repo_root: &Path, data_dir: &Path) -> bool {
    !moth_core::steam_openid::STEAM_PROFILE_SHIPPED && public_steam_id(data_dir).is_some() && steam_key(repo_root, data_dir).is_none()
}

pub fn public_steam_name(data_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(profile_marker(data_dir)).ok()?;
    text.lines().nth(1).map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// Links the account and records the keyless connection. Both or neither: a failed marker write
/// puts the link back.
pub fn connect_public(data_dir: &Path, conn: &rusqlite::Connection, steam_id: &str, name: Option<&str>) -> Result<()> {
    if !moth_core::steam_public::is_steam_id(steam_id) {
        anyhow::bail!("not a SteamID");
    }
    let _linking = crate::disconnect::guard();
    let previous = crate::repo::linked_steam_id(conn)?;
    link_account(conn, steam_id)?;
    if let Err(e) = std::fs::create_dir_all(data_dir).and_then(|_| std::fs::write(profile_marker(data_dir), format!("{steam_id}\n{}", name.unwrap_or("").replace(['\n', '\r'], " ")))) {
        let _ = match previous {
            Some(old) => link_account(conn, &old),
            None => conn.execute("DELETE FROM linked_accounts WHERE platform = 'steam'", []).map(|_| ()).map_err(Into::into),
        };
        return Err(e).context("saving the Steam connection");
    }
    move_cloud_games(data_dir, conn, previous.as_deref(), steam_id);
    Ok(())
}

/// Links the account Steam's own files on this PC name, with no key and no sign-in: the library comes from those files.
pub fn connect_local(data_dir: &Path, conn: &rusqlite::Connection, steam_id: &str) -> Result<()> {
    if !moth_core::steam_public::is_steam_id(steam_id) {
        anyhow::bail!("not a SteamID");
    }
    let _linking = crate::disconnect::guard();
    let previous = crate::repo::linked_steam_id(conn)?;
    link_account(conn, steam_id)?;
    if public_steam_id(data_dir).is_some_and(|marked| marked != steam_id) {
        let _ = std::fs::remove_file(profile_marker(data_dir));
    }
    move_cloud_games(data_dir, conn, previous.as_deref(), steam_id);
    Ok(())
}

pub fn key_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join(KEY_FIELD)
}

pub fn read_setup(repo_root: &Path, data_dir: &Path, conn: &rusqlite::Connection) -> Result<SteamSetup> {
    let key = steam_key(repo_root, data_dir);
    let masked = key.as_deref().map(mask_key);
    let steam_id = match crate::repo::linked_steam_id(conn)? {
        Some(id) => Some(id),
        None => crate::json_io::read_json(&paths::config_path(repo_root)).ok().and_then(|c| str_field(&c, ID_FIELD).map(String::from)),
    };
    let last_error = crate::sync_state::load(conn)?.remove("steam").and_then(|s| s.last_error);
    let state = steam_state(last_error.as_deref(), needs_key(repo_root, data_dir));
    Ok(SteamSetup { connected: key.is_some(), dialog: steam_dialog(crate::repo::language(conn), masked.as_deref(), steam_id.as_deref(), state), masked_key: masked, steam_id })
}

/// One GetPlayerSummaries call: Steam answers 403 for a wrong key and an empty list for an
/// unknown SteamID. Errors are fixed sentences, because reqwest's own text includes the key.
fn test_with_steam(lang: Lang, api_key: &str, steam_id: &str) -> Result<(), IpcError> {
    test_at(lang, "https://api.steampowered.com", api_key, steam_id)
}

fn test_at(lang: Lang, base: &str, api_key: &str, steam_id: &str) -> Result<(), IpcError> {
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(15)).build().map_err(|_| IpcError::localized(lang, NO_CONNECTION))?;
    let resp = client
        .get(format!("{base}/ISteamUser/GetPlayerSummaries/v2/"))
        .query(&[("key", api_key), ("steamids", steam_id)])
        .send()
        .map_err(|_| IpcError::from(moth_core::ipc_error::unreachable(lang, "Steam")))?;
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = explain_status(lang, status);
        return Err(if matches!(status, 401 | 403) { IpcError::invalid(text) } else { IpcError::new(moth_core::ipc_error::ErrorCode::Network, text) });
    }
    let body: Value = crate::bounded::json(resp, crate::bounded::ANSWER).map_err(|_| IpcError::from(moth_core::ipc_error::unreadable(lang, "Steam")))?;
    let found = body.pointer("/response/players").and_then(Value::as_array).is_some_and(|p| !p.is_empty());
    if found { Ok(()) } else { Err(IpcError::invalid(tr(lang, "Steam accepted the key but doesn't know that SteamID. Copy the 17 digits again."))) }
}

fn write_config(path: &Path, config: &Value) -> Result<()> {
    let dir = path.parent().context("config.json has no folder")?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("config.json.tmp");
    crate::secret_file::save_atomically(path, &tmp, &serde_json::to_vec_pretty(config)?)
}

/// What the one-time move did, for the log and the tests.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub key: bool,
    pub steam_id: bool,
}

/// Moves a key and SteamID left in `config.json` by an older version: the key into the secret store (and
/// read back before the file is touched), the SteamID into the profile's Steam link. A field leaves the file
/// only once its new home holds it; a corrupt file is left alone. A key already in the store wins.
pub fn migrate_legacy(repo_root: &Path, data_dir: &Path, conn: &rusqlite::Connection) -> Result<Moved> {
    let path = paths::config_path(repo_root);
    if !path.exists() {
        return Ok(Moved::default());
    }
    let mut config = crate::json_io::read_json(&path).context("config.json exists but is not valid JSON; Moth will not overwrite it")?;
    let mut moved = Moved::default();
    let Some(map) = config.as_object_mut() else { return Ok(moved) };
    if let Some(key) = map.get(KEY_FIELD).and_then(Value::as_str).filter(|k| !k.is_empty()).map(String::from) {
        let stored = crate::secrets::load_text(&key_path(data_dir)).filter(|k| !k.trim().is_empty());
        let safe = match stored {
            Some(_) => true,
            None => crate::secrets::save(&key_path(data_dir), key.as_bytes()).is_ok() && crate::secrets::load_text(&key_path(data_dir)).as_deref() == Some(key.as_str()),
        };
        if safe {
            map.remove(KEY_FIELD);
            moved.key = true;
        }
    }
    if let Some(id) = map.get(ID_FIELD).and_then(Value::as_str).filter(|k| !k.is_empty()).map(String::from) {
        let linked = crate::repo::linked_steam_id(conn)?;
        if linked.is_some() || link_account(conn, &id).is_ok() {
            map.remove(ID_FIELD);
            moved.steam_id = true;
        }
    }
    if moved != Moved::default() {
        write_config(&path, &config)?;
        log::info!("steam credentials moved out of config.json key={} steam_id={}", moved.key, moved.steam_id);
    }
    Ok(moved)
}

/// Disconnect Steam: drops the key and the Steam app sign-in (Steam is asked to revoke it only while the QR sign-in is on) from the secret store (and any legacy key or SteamID still in
/// `config.json`, every other key stays) and unlinks the profile's Steam account. Owned games, snapshots and
/// sessions are kept, and the GOG and Epic games filed under the SteamID move to the no-Steam bucket so they stay
/// in the Library; connecting a SteamID again brings them back.
pub fn disconnect(repo_root: &Path, data_dir: &Path, conn: &rusqlite::Connection) -> Result<()> {
    crate::secrets::remove(&key_path(data_dir)).context("removing the Steam key")?;
    crate::steam_qr::forget(data_dir).context("removing the Steam sign-in")?;
    match std::fs::remove_file(profile_marker(data_dir)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).context("removing the Steam connection"),
    }
    let path = paths::config_path(repo_root);
    if path.exists() {
        let mut config = crate::json_io::read_json(&path).context("config.json exists but is not valid JSON; Moth will not overwrite it")?;
        if let Some(map) = config.as_object_mut() {
            if map.remove(KEY_FIELD).is_some() | map.remove(ID_FIELD).is_some() {
                write_config(&path, &config)?;
            }
        }
    }
    let _unlinking = crate::disconnect::guard();
    let linked = crate::repo::linked_steam_id(conn)?;
    crate::db::write(conn, |tx| {
        tx.execute("DELETE FROM linked_accounts WHERE platform = 'steam'", [])?;
        if let Some(id) = &linked {
            crate::repo::release_cloud_games(tx, id)?;
        }
        Ok(())
    })
}

/// Format check, then `test`, then link the account, then save the key. Nothing is written unless Steam
/// accepted the pair, and the two writes stand or fall together: if the key cannot be stored the link goes
/// back to what it was, and if the account cannot be linked the key is never stored.
pub fn connect(repo_root: &Path, data_dir: &Path, conn: &rusqlite::Connection, wiping: &crate::wiping::Wiping, api_key: &str, steam_id: &str, test: impl FnOnce(&str, &str) -> Result<(), IpcError>) -> Result<SteamSetup, IpcError> {
    let lang = crate::repo::language(conn);
    let key = check_key(api_key).map_err(|e| IpcError::localized(lang, e))?;
    let id = check_steam_id(steam_id).map_err(|e| IpcError::localized(lang, e))?;
    test(&key, &id)?;
    wiping.check().map_err(|e| IpcError::localized(lang, e))?;
    let _linking = crate::disconnect::guard();
    let not_linked = |e: anyhow::Error| IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(lang, KEY_NOT_LINKED), format!("{e:#}"));
    let previous = crate::repo::linked_steam_id(conn).map_err(not_linked)?;
    link_account(conn, &id).map_err(not_linked)?;
    if let Err(e) = crate::secrets::save(&key_path(data_dir), key.as_bytes()) {
        let _ = match previous {
            Some(old) => link_account(conn, &old),
            None => conn.execute("DELETE FROM linked_accounts WHERE platform = 'steam'", []).map(|_| ()).map_err(Into::into),
        };
        return Err(IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(lang, KEY_NOT_SAVED), format!("{e:#}")));
    }
    if public_steam_id(data_dir).is_some_and(|marked| marked != id) {
        let _ = std::fs::remove_file(profile_marker(data_dir));
    }
    move_cloud_games(data_dir, conn, previous.as_deref(), &id);
    if let Err(e) = crate::sync_state::forget_success(conn, "steam") {
        log::warn!("could not reset Steam's last read: {e:#}");
    }
    log::info!("steam connected key_stored=true");
    Ok(read_setup(repo_root, data_dir, conn).map_err(|e| e.to_string())?)
}

const KEY_NOT_LINKED: &str = moth_core::i18n::i18n_key("Steam accepted the key but Moth could not link the account.");
const KEY_NOT_SAVED: &str = moth_core::i18n::i18n_key("Steam accepted the key but it could not be saved.");
const SIGNED_IN_NO_ID: &str = moth_core::i18n::i18n_key("Steam signed you in but sent no SteamID Moth could use.");
const SIGNED_IN_NOT_LINKED: &str = moth_core::i18n::i18n_key("Steam signed you in but Moth could not link the account.");
pub(crate) const SIGNED_IN_NOT_SAVED: &str = moth_core::i18n::i18n_key("Steam signed you in but Moth could not save it.");

/// A sign-in that could not be kept: the raw error goes to the log, the page gets the fixed English sentence, translated where it is shown.
pub(crate) fn sign_in_failed(english: &'static str, e: &dyn std::fmt::Display) -> String {
    log::warn!("steam sign-in not kept reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    english.to_string()
}

/// Steam signed in with the Steam app (QR): links the account and saves the sign-in, both or neither, as
/// `connect` does for a key. A different account's GOG and Epic games and achievements follow as they do there.
pub fn connect_session(data_dir: &Path, conn: &rusqlite::Connection, wiping: &crate::wiping::Wiping, steam_id: &str, refresh_token: &str) -> Result<(), String> {
    if !moth_core::steam_qr::STEAM_QR_SHIPPED {
        return Err(moth_core::steam_qr::NO_SIGN_IN.to_string());
    }
    if !moth_core::steam_public::is_steam_id(steam_id) {
        return Err(SIGNED_IN_NO_ID.to_string());
    }
    wiping.check()?;
    let _linking = crate::disconnect::guard();
    let previous = crate::repo::linked_steam_id(conn).map_err(|e| sign_in_failed(SIGNED_IN_NOT_LINKED, &e))?;
    link_account(conn, steam_id).map_err(|e| sign_in_failed(SIGNED_IN_NOT_LINKED, &e))?;
    if let Err(e) = crate::steam_qr::save_session(data_dir, refresh_token) {
        let _ = match previous {
            Some(old) => link_account(conn, &old),
            None => conn.execute("DELETE FROM linked_accounts WHERE platform = 'steam'", []).map(|_| ()).map_err(Into::into),
        };
        return Err(sign_in_failed(SIGNED_IN_NOT_SAVED, &e));
    }
    if public_steam_id(data_dir).is_some_and(|marked| marked != steam_id) {
        let _ = std::fs::remove_file(profile_marker(data_dir));
    }
    move_cloud_games(data_dir, conn, previous.as_deref(), steam_id);
    log::info!("steam connected by the Steam app sign_in_stored=true");
    Ok(())
}

fn forget_steam_achievements(data_dir: &Path) {
    let path = data_dir.join("achievements.json");
    let Ok(mut doc) = crate::json_io::read_json(&path) else { return };
    let Some(map) = doc.as_object_mut() else { return };
    let before = map.len();
    map.retain(|appid, _| !appid.bytes().all(|b| b.is_ascii_digit()));
    if map.len() != before {
        if let Err(e) = crate::json_io::write_json(&path, &doc) {
            log::warn!("steam link: the old account's achievements could not be cleared reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    }
}

fn move_cloud_games(data_dir: &Path, conn: &rusqlite::Connection, previous: Option<&str>, steam_id: &str) {
    let marker = data_dir.join("achievements_steam_id");
    let owner = std::fs::read_to_string(&marker).ok().map(|t| t.trim().to_string());
    if previous.is_some_and(|old| old != steam_id) || owner.as_deref().is_some_and(|o| o != steam_id) || (owner.is_none() && previous.is_none()) {
        forget_steam_achievements(data_dir);
    }
    if owner.as_deref() != Some(steam_id) {
        let _ = std::fs::write(&marker, steam_id);
    }
    let moved = crate::db::write(conn, |tx| {
        if let Some(old) = previous.filter(|old| *old != steam_id) {
            crate::repo::release_cloud_games(tx, old)?;
        }
        crate::repo::adopt_cloud_bucket(tx, steam_id)
    });
    if let Err(e) = moved {
        log::warn!("steam link: moving the cloud games failed, they stay where they were reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn link_account(conn: &rusqlite::Connection, steam_id: &str) -> Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', ?2) ON CONFLICT(uuid, platform) DO UPDATE SET external_id = excluded.external_id", rusqlite::params![uuid, steam_id])?;
    Ok(())
}

/// Checks the key and SteamID with one call to Steam and, if Steam accepts them, saves them.
#[tauri::command]
pub async fn set_steam_credentials(app: AppHandle, wiping: tauri::State<'_, crate::wiping::Wiping>, api_key: String, steam_id: String) -> IpcResult<SteamSetup> {
    wiping.check()?;
    let state = app.state::<AppState>();
    let (repo_root, data_dir, db) = (state.repo_root.clone(), state.data_dir.clone(), state.db_path());
    let wiping = wiping.inner().clone();
    let lang = state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = crate::db::open(&db).map_err(|e| e.to_string())?;
        if crate::repo::connector_off(&conn, "steam") {
            return Err(moth_core::unofficial::turned_off_message(lang, "Steam").into());
        }
        connect(&repo_root, &data_dir, &conn, &wiping, &api_key, &steam_id, |k, i| test_with_steam(lang, k, i))
    })
    .await
    .map_err(|_| IpcError::localized(lang, INTERRUPTED))?
}

#[tauri::command(async)]
pub fn get_steam_setup(state: tauri::State<AppState>) -> IpcResult<SteamSetup> {
    let conn = state.open_read()?;
    Ok(read_setup(&state.repo_root, &state.data_dir, &conn).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wiping::Wiping;

    const KEY: &str = "0123456789ABCDEF0123456789ABCD12";
    const ID: &str = "76561198000000000";

    fn conn() -> rusqlite::Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn root(name: &str) -> std::path::PathBuf {
        let r = std::env::temp_dir().join(format!("moth-steam-test-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&r).ok();
        std::fs::create_dir_all(r.join("files")).unwrap();
        r
    }

    fn data(r: &Path) -> std::path::PathBuf {
        let d = r.join("files").join("data");
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_answer_steam_sends_that_moth_cannot_read_is_said_in_the_readers_language() {
        let stub = crate::stub_http::serve(|_| (200, "<html>not json</html>".to_string()));
        let err = test_at(Lang::German, &stub.base, KEY, ID).unwrap_err();
        let german = moth_core::i18n::tr_with(Lang::German, moth_core::ipc_error::ANSWER_UNREADABLE, &["Steam"]);
        assert_eq!((err.code, err.message.as_str()), (moth_core::ipc_error::ErrorCode::Network, german.as_str()));
        assert_ne!(err.message, crate::steam_public_fetch::STEAM_UNREADABLE);
        assert!(stub.requests()[0].contains("/ISteamUser/GetPlayerSummaries/v2/"));
    }

    #[test]
    fn a_key_steam_accepted_that_cannot_be_saved_is_said_in_the_readers_language_and_links_nothing() {
        let r = root("unsaved-de");
        let d = r.join("files").join("not-a-folder");
        std::fs::write(&d, b"").unwrap();
        let c = conn();
        crate::repo::set_settings_value(&c, &crate::repo::current_user(&c).unwrap(), "language", "de").unwrap();
        let e = connect(&r, &d, &c, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (moth_core::ipc_error::ErrorCode::Internal, "Steam hat den Schlüssel angenommen, aber er konnte nicht gespeichert werden."));
        assert!(e.detail.is_some(), "the raw error stays in the log");
        assert!(crate::repo::linked_steam_id(&c).unwrap().is_none());
        for english in [KEY_NOT_LINKED, SIGNED_IN_NO_ID, SIGNED_IN_NOT_LINKED, SIGNED_IN_NOT_SAVED] {
            assert_ne!(moth_core::i18n::tr(Lang::German, english), english, "{english} has a German line");
        }
        assert_eq!(sign_in_failed(SIGNED_IN_NOT_SAVED, &"disk said no"), SIGNED_IN_NOT_SAVED, "the page gets the fixed sentence, not the raw error");
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_good_pair_is_stored_outside_config_json_and_only_the_mask_comes_back() {
        let r = root("ok");
        let d = data(&r);
        std::fs::write(paths::config_path(&r), r#"{"game_roots":["/games"],"epic_wine_prefix":"/w"}"#).unwrap();
        let c = conn();
        let setup = connect(&r, &d, &c, &Wiping::default(), &KEY.to_lowercase(), &format!(" {ID} "), |k, i| {
            assert_eq!((k, i), (KEY, ID));
            Ok(())
        })
        .unwrap();
        assert_eq!((setup.connected, setup.masked_key.as_deref(), setup.steam_id.as_deref()), (true, Some("•••• CD12"), Some(ID)));
        assert_eq!(setup.dialog.saved.as_deref(), Some("Steam is connected with key •••• CD12 for SteamID 76561198000000000."));
        assert!(!serde_json::to_string(&setup).unwrap().contains("0123456789ABCDEF"));
        assert_eq!(crate::secrets::load_text(&key_path(&d)).as_deref(), Some(KEY));
        assert_eq!(crate::repo::linked_steam_id(&c).unwrap().as_deref(), Some(ID));
        let config_text = std::fs::read_to_string(paths::config_path(&r)).unwrap();
        assert!(!config_text.contains(KEY) && !config_text.contains("steam_api_key") && !config_text.contains(ID), "{config_text}");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(key_path(&d)).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn relinking_with_a_key_to_another_steam_id_drops_the_old_profile_marker() {
        let r = root("marker");
        let d = data(&r);
        let c = conn();
        connect_public(&d, &c, "76561198000000001", Some("Old")).unwrap();
        connect(&r, &d, &c, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert_eq!(public_steam_id(&d), None);
        connect_public(&d, &c, ID, Some("Same")).unwrap();
        connect(&r, &d, &c, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert_eq!(public_steam_id(&d).as_deref(), Some(ID));
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_delete_that_starts_during_the_steam_call_stops_the_save() {
        let r = root("wipe");
        let d = data(&r);
        let c = conn();
        let wiping = Wiping::default();
        let w = wiping.clone();
        let e = connect(&r, &d, &c, &wiping, KEY, ID, move |_, _| {
            w.begin();
            Ok(())
        })
        .unwrap_err();
        assert!(e.message.contains("deleting"), "{e}");
        assert!(!read_setup(&r, &d, &c).unwrap().connected && crate::repo::linked_steam_id(&c).unwrap().is_none());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_rejected_or_malformed_pair_stores_nothing() {
        let r = root("bad");
        let d = data(&r);
        assert!(connect(&r, &d, &conn(), &Wiping::default(), "short", ID, |_, _| panic!("no call for a bad format")).unwrap_err().message.contains("32"));
        assert!(connect(&r, &d, &conn(), &Wiping::default(), KEY, "123", |_, _| panic!("no call for a bad format")).unwrap_err().message.contains("17 digits"));
        let refused = connect(&r, &d, &conn(), &Wiping::default(), KEY, ID, |_, _| Err(IpcError::invalid(explain_status(Lang::English, 403)))).unwrap_err();
        assert_eq!((refused.code, refused.message.as_str()), (moth_core::ipc_error::ErrorCode::Invalid, "Steam didn't accept this key. Copy the whole key and paste it again."));
        assert!(!paths::config_path(&r).exists() && !key_path(&d).exists());
        let idle = read_setup(&r, &d, &conn()).unwrap();
        assert!(!idle.connected && idle.masked_key.is_none() && idle.steam_id.is_none() && idle.dialog.saved.is_none());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_steam_app_sign_in_is_refused_and_nothing_is_linked_or_saved_while_qr_is_off() {
        let r = root("session-off");
        let d = data(&r);
        let c = conn();
        let token = moth_core::steam_qr::wire::token(ID, 4_000_000_000);
        assert_eq!(connect_session(&d, &c, &Wiping::default(), ID, &token).unwrap_err(), moth_core::steam_qr::NO_SIGN_IN);
        assert!(crate::repo::linked_steam_id(&c).unwrap().is_none());
        assert!(!crate::steam_qr::session_path(&d).exists() && !crate::steam_qr::signed_in(&d));
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_corrupt_config_is_left_alone_by_the_move_and_by_disconnect() {
        let r = root("corrupt");
        let d = data(&r);
        std::fs::write(paths::config_path(&r), "{ not json").unwrap();
        let c = conn();
        assert!(migrate_legacy(&r, &d, &c).unwrap_err().to_string().contains("not valid JSON"));
        assert!(disconnect(&r, &d, &c).is_err());
        assert_eq!(std::fs::read_to_string(paths::config_path(&r)).unwrap(), "{ not json");
        connect(&r, &d, &c, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert_eq!(std::fs::read_to_string(paths::config_path(&r)).unwrap(), "{ not json");
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn an_old_config_is_moved_once_and_keeps_its_other_keys() {
        let r = root("migrate");
        let d = data(&r);
        std::fs::write(paths::config_path(&r), format!(r#"{{"steam_api_key":"{KEY}","steam_id":"{ID}","game_roots":["/games"],"lookup_limit_per_run":7}}"#)).unwrap();
        let c = conn();
        assert_eq!(steam_key(&r, &d).as_deref(), Some(KEY), "before the move the legacy key still works");
        assert_eq!(migrate_legacy(&r, &d, &c).unwrap(), Moved { key: true, steam_id: true });
        let text = std::fs::read_to_string(paths::config_path(&r)).unwrap();
        assert!(!text.contains(KEY) && !text.contains(ID), "{text}");
        let saved = crate::json_io::read_json(&paths::config_path(&r)).unwrap();
        assert_eq!((saved["game_roots"][0].as_str(), saved["lookup_limit_per_run"].as_i64()), (Some("/games"), Some(7)));
        assert_eq!(crate::secrets::load_text(&key_path(&d)).as_deref(), Some(KEY));
        assert_eq!(crate::repo::linked_steam_id(&c).unwrap().as_deref(), Some(ID));
        assert_eq!(steam_key(&r, &d).as_deref(), Some(KEY));
        assert_eq!(migrate_legacy(&r, &d, &c).unwrap(), Moved::default());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn the_move_keeps_the_key_in_the_file_when_the_store_cannot_hold_it() {
        let r = root("migrate-fail");
        let d = r.join("files").join("no-such-folder").join("deeper");
        std::fs::write(paths::config_path(&r), format!(r#"{{"steam_api_key":"{KEY}"}}"#)).unwrap();
        std::fs::write(r.join("files").join("no-such-folder"), "a file where a folder should be").unwrap();
        assert_eq!(migrate_legacy(&r, &d, &conn()).unwrap(), Moved::default());
        assert!(std::fs::read_to_string(paths::config_path(&r)).unwrap().contains(KEY));
        assert_eq!(steam_key(&r, &d).as_deref(), Some(KEY));
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_key_already_in_the_store_wins_over_a_stale_one_in_the_file() {
        let r = root("migrate-twice");
        let d = data(&r);
        crate::secrets::save(&key_path(&d), b"NEWERKEY0123456789ABCDEF01234567").unwrap();
        std::fs::write(paths::config_path(&r), format!(r#"{{"steam_api_key":"{KEY}"}}"#)).unwrap();
        assert_eq!(migrate_legacy(&r, &d, &conn()).unwrap(), Moved { key: true, steam_id: false });
        assert_eq!(steam_key(&r, &d).as_deref(), Some("NEWERKEY0123456789ABCDEF01234567"));
        assert!(!std::fs::read_to_string(paths::config_path(&r)).unwrap().contains(KEY));
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn the_key_is_among_the_secrets_delete_all_clears() {
        assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&KEY_FIELD));
    }

    #[test]
    fn linking_the_account_makes_the_steam_id_visible_to_the_library() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        link_account(&conn, ID).unwrap();
        link_account(&conn, ID).unwrap();
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap().as_deref(), Some(ID));
    }

    #[test]
    fn disconnecting_drops_the_key_and_the_link_and_keeps_every_row_of_the_library() {
        let r = root("disconnect");
        let d = data(&r);
        std::fs::write(paths::config_path(&r), format!(r#"{{"steam_api_key":"{KEY}","steam_id":"{ID}","game_roots":["/games"],"lookup_limit_per_run":7}}"#)).unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES (?1, '10', 'Counter-Strike', 600)", [ID]).unwrap();
        let count = |table: &str| conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap();
        let before = (count("owned_games"), count("sessions"), count("profiles"));
        disconnect(&r, &d, &conn).unwrap();
        let saved = crate::json_io::read_json(&paths::config_path(&r)).unwrap();
        assert!(saved.get(KEY_FIELD).is_none() && saved.get(ID_FIELD).is_none());
        assert_eq!((saved["game_roots"][0].as_str(), saved["lookup_limit_per_run"].as_i64()), (Some("/games"), Some(7)));
        assert!(!key_path(&d).exists());
        assert!(!read_setup(&r, &d, &conn).unwrap().connected);
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap(), None);
        assert_eq!((count("owned_games"), count("sessions"), count("profiles")), before);
        assert!(!r.join("files").join("config.json.tmp").exists());
        disconnect(&r, &d, &conn).unwrap();
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn gog_and_epic_games_follow_the_library_to_the_cloud_bucket_on_disconnect_and_back_on_connect() {
        let r = root("cloud-bucket");
        let d = data(&r);
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        for (bucket, appid) in [(ID, "10"), (ID, "gog:5"), (ID, "epic:7"), ("cloud", "gog:5")] {
            conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES (?1, ?2, 'G', 0)", [bucket, appid]).unwrap();
        }
        let shown = |conn: &rusqlite::Connection| -> Vec<(String, String)> { conn.prepare("SELECT store_account, appid FROM owned_games ORDER BY 1, 2").unwrap().query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
        disconnect(&r, &d, &conn).unwrap();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(shown(&conn), vec![pair(ID, "10"), pair("cloud", "epic:7"), pair("cloud", "gog:5")]);
        assert_eq!(crate::repo::current_shown_buckets(&conn).unwrap(), ["cloud"]);
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert_eq!(shown(&conn), vec![pair(ID, "10"), pair(ID, "epic:7"), pair(ID, "gog:5")]);
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn switching_to_another_steam_id_moves_gog_and_epic_games_with_it() {
        let r = root("switch-id");
        let d = data(&r);
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES (?1, 'gog:5', 'G', 0)", [ID]).unwrap();
        let other = "76561198000000001";
        connect(&r, &d, &conn, &Wiping::default(), KEY, other, |_, _| Ok(())).unwrap();
        let owner: String = conn.query_row("SELECT store_account FROM owned_games WHERE appid = 'gog:5'", [], |row| row.get(0)).unwrap();
        assert_eq!(owner, other);
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn switching_to_another_steam_id_forgets_the_old_accounts_achievements_but_not_gogs() {
        let r = root("switch-ach");
        let d = data(&r);
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        let path = d.join("achievements.json");
        crate::json_io::write_json(&path, &serde_json::json!({"570": {"unlocked": 3}, "gog:5": {"unlocked": 1}})).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert!(crate::json_io::read_json(&path).unwrap().get("570").is_some());
        connect(&r, &d, &conn, &Wiping::default(), KEY, "76561198000000001", |_, _| Ok(())).unwrap();
        let doc = crate::json_io::read_json(&path).unwrap();
        assert!(doc.get("570").is_none() && doc.get("gog:5").is_some());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn connecting_another_steam_id_after_a_disconnect_still_forgets_the_old_accounts_achievements() {
        let r = root("switch-ach-gap");
        let d = data(&r);
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        let path = d.join("achievements.json");
        crate::json_io::write_json(&path, &serde_json::json!({"570": {"unlocked": 3}})).unwrap();
        disconnect(&r, &d, &conn).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap();
        assert!(crate::json_io::read_json(&path).unwrap().get("570").is_some());
        disconnect(&r, &d, &conn).unwrap();
        connect(&r, &d, &conn, &Wiping::default(), KEY, "76561198000000001", |_, _| Ok(())).unwrap();
        assert!(crate::json_io::read_json(&path).unwrap().get("570").is_none());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn answers_about_store_hours_follow_their_games_to_the_steam_id_and_back() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let delta = "INSERT INTO store_deltas (store_account, appid, from_at, to_at, store, minutes, status, decided_at) VALUES (?1, 'gog:5', '2026-10-02', '2026-10-05', 'gog', 120, 'placed', '2026-10-05')";
        conn.execute(delta, ["cloud"]).unwrap();
        crate::repo::adopt_cloud_bucket(&conn, ID).unwrap();
        let owner = |conn: &rusqlite::Connection| conn.query_row("SELECT store_account FROM store_deltas", [], |row| row.get::<_, String>(0)).unwrap();
        assert_eq!(owner(&conn), ID);
        crate::repo::release_cloud_games(&conn, ID).unwrap();
        assert_eq!(owner(&conn), "cloud");
    }

    #[test]
    fn disconnecting_with_no_config_file_creates_nothing() {
        let r = root("disconnect-none");
        let d = data(&r);
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        disconnect(&r, &d, &conn).unwrap();
        assert!(!paths::config_path(&r).exists());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_database_that_cannot_link_stores_no_key() {
        let r = root("link-fail");
        let d = data(&r);
        let broken = conn();
        broken.execute("DROP TABLE linked_accounts", []).unwrap();
        let e = connect(&r, &d, &broken, &Wiping::default(), KEY, ID, |_, _| Ok(())).unwrap_err();
        assert!(e.message.contains("could not link"), "{e}");
        assert!(!key_path(&d).exists(), "no key without a linked account");
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_key_that_cannot_be_stored_puts_the_old_link_back() {
        let r = root("save-fail");
        let d = r.join("files").join("blocked").join("deeper");
        std::fs::write(r.join("files").join("blocked"), "a file where a folder should be").unwrap();
        let c = conn();
        link_account(&c, "76561198000000001").unwrap();
        assert!(connect(&r, &d, &c, &Wiping::default(), KEY, ID, |_, _| Ok(())).is_err());
        assert_eq!(crate::repo::linked_steam_id(&c).unwrap().as_deref(), Some("76561198000000001"));
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn the_dialog_shows_the_key_form_only_and_the_reconnect_line_from_the_stored_steam_error() {
        let r = root("why");
        let d = data(&r);
        let c = conn();
        assert!(read_setup(&r, &d, &c).unwrap().dialog.why.is_none());
        crate::sync_state::record_error(&c, "steam", moth_core::steam_public::PRIVATE_ERROR).unwrap();
        let private = read_setup(&r, &d, &c).unwrap().dialog;
        assert!(private.profile.is_none() && private.why.is_none(), "no profile-name form and no private box");
        crate::sync_state::record_error(&c, "steam", "Steam sign-in expired: sign in again").unwrap();
        let again = read_setup(&r, &d, &c).unwrap().dialog;
        assert_eq!(again.title, "Reconnect Steam");
        assert_eq!(again.why.as_deref(), Some("Steam stopped accepting the saved key. Add a key to connect again."));
        assert!(again.saved.is_none());
        std::fs::remove_dir_all(&r).ok();
    }

    #[test]
    fn a_steam_linked_by_profile_without_a_key_opens_reconnect_with_its_steam_id_filled_in() {
        let r = root("needs-key");
        let d = data(&r);
        let c = conn();
        connect_public(&d, &c, ID, Some("Mira")).unwrap();
        crate::sync_state::record_error(&c, "steam", moth_core::steam_public::PRIVATE_ERROR).unwrap();
        let setup = read_setup(&r, &d, &c).unwrap();
        assert!(!setup.connected && setup.masked_key.is_none());
        assert_eq!(setup.steam_id.as_deref(), Some(ID), "the SteamID is filled in from the old link");
        assert_eq!(setup.dialog.title, "Reconnect Steam");
        assert_eq!(setup.dialog.why.as_deref(), Some("Steam needs a Web API key now. Add a key to connect again."));
        assert_eq!(setup.dialog.submit_label, "Connect Steam");
        assert!(setup.dialog.profile.is_none(), "no profile-name way");
        std::fs::remove_dir_all(&r).ok();
    }
}
