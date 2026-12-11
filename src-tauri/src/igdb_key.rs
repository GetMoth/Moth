//! The person's optional Twitch developer Client ID and Secret for IGDB, kept in the OS keychain like
//! the other secrets (`secrets.rs`), as one entry. Without them no IGDB or Twitch request is made at
//! all. Mirrors `sgdb_key.rs`.

use std::path::{Path, PathBuf};

use moth_core::secrets::SecretState;

use crate::igdb::{Credentials, IgdbEndpoints, NetError};
use crate::wiping::Wiping;

pub const FIELD: &str = "igdb_api_key";

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FIELD)
}

pub fn load(data_dir: &Path) -> Option<Credentials> {
    parse(&crate::secrets::load_text(&path(data_dir))?)
}

/// The saved entry's text as a usable pair; `None` for anything that is not one.
pub fn parse(text: &str) -> Option<Credentials> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = |k: &str| v.get(k).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let creds = Credentials { client_id: field("client_id")?, client_secret: field("client_secret")? };
    moth_core::igdb::looks_valid(&creds.client_id, &creds.client_secret).then_some(creds)
}

/// One token call with the pair. Twitch refusing it means the pair is wrong; a network failure proves
/// nothing, so the pair is kept and the next lookup finds out.
pub fn verify(endpoints: &IgdbEndpoints, creds: &Credentials) -> Result<(), String> {
    let Ok(http) = reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(std::time::Duration::from_secs(15)).build() else { return Ok(()) };
    match crate::igdb::fetch_token(&http, endpoints, creds) {
        Err(NetError::Refused) => Err(moth_core::i18n::i18n_key("Twitch did not accept that Client ID and Secret.").into()),
        _ => Ok(()),
    }
}

/// Format check, one test call, then save.
pub fn save_checked(data_dir: &Path, endpoints: &IgdbEndpoints, client_id: &str, client_secret: &str, wiping: &Wiping) -> Result<(), String> {
    let creds = Credentials { client_id: client_id.trim().to_string(), client_secret: client_secret.trim().to_string() };
    if !moth_core::igdb::looks_valid(&creds.client_id, &creds.client_secret) {
        return Err(moth_core::i18n::i18n_key("That does not look like a Twitch Client ID and Secret.").into());
    }
    wiping.check()?;
    verify(endpoints, &creds)?;
    wiping.check()?;
    let text = serde_json::json!({ "client_id": creds.client_id, "client_secret": creds.client_secret }).to_string();
    crate::secrets::save(&path(data_dir), text.as_bytes()).map_err(|e| e.to_string())?;
    endpoints.tokens.clear();
    Ok(())
}

pub fn clear(data_dir: &Path) -> Result<(), String> {
    crate::igdb::forget_tokens();
    crate::secrets::remove(&path(data_dir)).map_err(|e| e.to_string())
}

/// Present or absent; a locked keychain is an error, not "no key".
pub fn saved(data_dir: &Path) -> Result<bool, String> {
    match crate::secrets::state(&path(data_dir)) {
        SecretState::Present => Ok(true),
        SecretState::Absent => Ok(false),
        SecretState::Locked(_) => Err(moth_core::i18n::i18n_key("Your keychain is locked, so Moth cannot tell whether an IGDB key is saved.").into()),
    }
}

/// Whether a pair is saved. The pair itself never leaves Rust.
#[tauri::command(async)]
pub fn get_igdb_key_saved(state: tauri::State<crate::commands::AppState>, wiping: tauri::State<Wiping>) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    saved(&state.data_dir).map_err(|e| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), e))
}

/// Tests the pair with one token call to Twitch and, unless Twitch refuses it, saves it. The next sync
/// uses it. The blocking client is built and used off the async workers.
#[tauri::command]
pub async fn set_igdb_key(app: tauri::AppHandle, wiping: tauri::State<'_, Wiping>, client_id: String, client_secret: String) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    let data_dir = tauri::Manager::state::<crate::commands::AppState>(&app).data_dir.clone();
    let wiping = wiping.inner().clone();
    let lang = crate::steam_login_window::app_lang(&app);
    tauri::async_runtime::spawn_blocking(move || save_checked(&data_dir, &IgdbEndpoints::production(), &client_id, &client_secret, &wiping))
        .await
        .map_err(|_| crate::ipc::IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))?
        .map_err(|e| crate::ipc::IpcError::localized(lang, e))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn clear_igdb_key(state: tauri::State<crate::commands::AppState>, wiping: tauri::State<Wiping>) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    clear(&state.data_dir)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_raw, Answer, Stub};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-igdbkey-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn endpoints(stub: &Stub) -> IgdbEndpoints {
        IgdbEndpoints { token: format!("{}/oauth2/token", stub.base), api: format!("{}/v4", stub.base), relay: String::new(), pace: std::time::Duration::ZERO, tokens: Box::leak(Box::new(crate::igdb::TokenCache::new())), relay_wait: Box::leak(Box::new(crate::igdb::RelayWait::new())) }
    }

    #[test]
    fn a_pair_twitch_refuses_is_not_saved_but_a_network_failure_does_not_block_saving() {
        let dir = scratch("refused");
        for status in [400, 403] {
            let stub = serve_raw(move |_| Answer::status(status));
            assert!(save_checked(&dir, &endpoints(&stub), "cid", "secret", &Wiping::default()).is_err(), "{status}");
            assert_eq!(saved(&dir), Ok(false));
        }
        let busy = serve_raw(|_| Answer::status(503));
        assert_eq!(save_checked(&dir, &endpoints(&busy), "cid", "secret", &Wiping::default()), Ok(()), "a busy service proves nothing about the pair");
        let ok = serve_raw(|_| Answer::json(r#"{"access_token":"t","expires_in":100}"#));
        assert_eq!(save_checked(&dir, &endpoints(&ok), " cid2 ", "secret2\n", &Wiping::default()), Ok(()));
        assert_eq!(saved(&dir), Ok(true));
        assert_eq!(load(&dir), Some(Credentials { client_id: "cid2".into(), client_secret: "secret2".into() }));
        assert!(!ok.heads()[0].lines().next().unwrap().contains("secret2"), "the secret is not in the address");
        clear(&dir).unwrap();
        assert_eq!((saved(&dir), load(&dir)), (Ok(false), None));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_pasted_mistake_is_refused_before_any_call() {
        let dir = scratch("format");
        let stub = serve_raw(|_| Answer::json("{}"));
        for (id, secret) in [("", "s"), ("c i d", "s"), ("cid", "")] {
            assert!(save_checked(&dir, &endpoints(&stub), id, secret, &Wiping::default()).is_err());
        }
        assert!(stub.requests().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
