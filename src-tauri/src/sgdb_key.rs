//! The person's optional SteamGridDB API key, kept in the OS keychain like the other secrets
//! (`secrets.rs`). Without a key no SteamGridDB request is made at all.

use std::path::{Path, PathBuf};

use moth_core::secrets::SecretState;

use crate::art_fetch::{self, Endpoints};
use crate::art_net::{Fetcher, HttpFetcher};
use crate::cover_files::MissKind;
use crate::wiping::Wiping;

pub const FIELD: &str = "sgdb_api_key";

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FIELD)
}

pub fn load(data_dir: &Path) -> Option<String> {
    crate::secrets::load_text(&path(data_dir)).map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

/// Keys are short ASCII tokens; anything else is a paste mistake and could not be a header value anyway.
pub fn looks_valid(key: &str) -> bool {
    !key.is_empty() && key.len() <= 128 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// One search call with the key. A 401 means SteamGridDB does not know it; a network failure
/// proves nothing, so the key is kept and the next fill finds out.
pub fn verify(fetcher: &dyn Fetcher, endpoints: &Endpoints, key: &str) -> Result<(), String> {
    if looks_valid(key) {
        art_fetch::sgdb_search(fetcher, endpoints, "Portal");
    }
    if fetcher.key_rejected() { Err(moth_core::ipc_error::english(moth_core::ipc_error::KEY_REFUSED, "SteamGridDB")) } else { Ok(()) }
}

/// Format check, one test call, then save, and forget the "no cover" markers of earlier runs (they may
/// have been written without a key, or with a wrong one).
pub fn save_checked(data_dir: &Path, fetcher: &dyn Fetcher, endpoints: &Endpoints, key: &str, wiping: &Wiping) -> Result<(), String> {
    let key = key.trim();
    if !looks_valid(key) {
        return Err(moth_core::i18n::i18n_key("That does not look like a SteamGridDB key.").into());
    }
    wiping.check()?;
    verify(fetcher, endpoints, key)?;
    wiping.check()?;
    crate::secrets::save(&path(data_dir), key.as_bytes()).map_err(|e| e.to_string())?;
    crate::cover_files::clear_all_misses(&data_dir.join("art"), MissKind::Sgdb);
    Ok(())
}

pub fn clear(data_dir: &Path) -> Result<(), String> {
    crate::secrets::remove(&path(data_dir)).map_err(|e| e.to_string())
}

/// Present or absent; a locked keychain is an error, not "no key".
pub fn saved(data_dir: &Path) -> Result<bool, String> {
    match crate::secrets::state(&path(data_dir)) {
        SecretState::Present => Ok(true),
        SecretState::Absent => Ok(false),
        SecretState::Locked(_) => Err(moth_core::i18n::i18n_key("Your keychain is locked, so Moth cannot tell whether a SteamGridDB key is saved.").into()),
    }
}

/// Whether a key is saved. The key itself never leaves Rust.
#[tauri::command(async)]
pub fn get_sgdb_key_saved(state: tauri::State<crate::commands::AppState>, wiping: tauri::State<Wiping>) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    Ok(saved(&state.data_dir).map_err(|e| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), e))?)
}

/// Tests the key with one call to SteamGridDB and, if it accepts it, saves it. The blocking client is built and used off the async workers.
#[tauri::command]
pub async fn set_sgdb_key(app: tauri::AppHandle, wiping: tauri::State<'_, Wiping>, api_key: String) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    let data_dir = tauri::Manager::state::<crate::commands::AppState>(&app).data_dir.clone();
    let wiping = wiping.inner().clone();
    let lang = crate::steam_login_window::app_lang(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let key = api_key.trim().to_string();
        let fetcher = HttpFetcher::new().with_sgdb_key(Some(key.clone()));
        save_checked(&data_dir, &fetcher, &Endpoints::default(), &key, &wiping)
    })
    .await
    .map_err(|_| crate::ipc::IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))?
    .map_err(|e| crate::ipc::IpcError::from(moth_core::ipc_error::classify_named(lang, &e, &["SteamGridDB"])))?;
    crate::covers::spawn_fill(app);
    Ok(true)
}

#[tauri::command(async)]
pub fn clear_sgdb_key(state: tauri::State<crate::commands::AppState>, wiping: tauri::State<Wiping>) -> crate::ipc::IpcResult<bool> {
    wiping.check()?;
    clear(&state.data_dir)?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_a_key_asks_for_a_cover_fill() {
        let src = include_str!("sgdb_key.rs");
        let body = crate::test_support::body_of(src, "pub async fn set_sgdb_key(");
        let (saved, spawned) = (body.find("classify_named(").expect("set_sgdb_key must propagate the save error"), body.find("spawn_fill(").expect("set_sgdb_key must spawn a cover fill after saving"));
        assert!(saved < spawned, "the fill is spawned only after a successful save");
    }

    use crate::stub_http::{serve_raw, Answer};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-sgdbkey-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("art")).unwrap();
        d
    }

    fn check(stub: &crate::stub_http::Stub, dir: &Path, key: &str, wiping: &Wiping) -> Result<(), String> {
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some(key.into()));
        save_checked(dir, &net, &Endpoints::for_stub(&stub.base), key, wiping)
    }

    #[test]
    fn a_key_the_service_refuses_is_not_saved_but_a_network_failure_does_not_block_saving() {
        let dir = scratch("refused");
        let stub = serve_raw(|_| Answer::status(401));
        assert!(check(&stub, &dir, "badkey", &Wiping::default()).is_err());
        assert_eq!(saved(&dir), Ok(false));
        let forbidden = serve_raw(|_| Answer::status(403));
        assert_eq!(check(&forbidden, &dir, "badkey", &Wiping::default()), Ok(()), "a 403 is not proof the key is wrong");
        clear(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let dir = scratch("accepted");
        let ok = serve_raw(|_| Answer::json(r#"{"success":true,"data":[]}"#));
        assert_eq!(check(&ok, &dir, "goodkey", &Wiping::default()), Ok(()));
        assert_eq!(saved(&dir), Ok(true));
        assert!(ok.heads()[0].to_lowercase().contains("authorization: bearer goodkey"));
        let busy = serve_raw(|_| Answer::status(503));
        assert_eq!(check(&busy, &dir, "otherkey", &Wiping::default()), Ok(()), "a busy service proves nothing about the key");
        clear(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saving_a_key_forgets_the_steamgriddb_markers_and_keeps_every_other_file() {
        let dir = scratch("markers");
        let art = dir.join("art");
        for name in ["local_a_sgdb.miss", "10_sgdb.miss", "local_a_lutris.miss", "10_cover.miss", "10_sgdb.png"] {
            std::fs::write(art.join(name), b"x").unwrap();
        }
        let ok = serve_raw(|_| Answer::json(r#"{"success":true,"data":[]}"#));
        check(&ok, &dir, "goodkey", &Wiping::default()).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&art).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["10_cover.miss", "10_sgdb.png", "local_a_lutris.miss"]);
        clear(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_wipe_in_progress_refuses_the_key_before_any_request() {
        let dir = scratch("wiping");
        let stub = serve_raw(|_| Answer::json("{}"));
        let wiping = Wiping::default();
        wiping.begin();
        assert!(check(&stub, &dir, "goodkey", &wiping).is_err());
        assert!(stub.requests().is_empty());
        assert_eq!(saved(&dir), Ok(false));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_plain_token_characters_are_accepted() {
        assert!(looks_valid("abc123-_XYZ"));
        assert!(!looks_valid(""));
        assert!(!looks_valid("has space"));
        assert!(!looks_valid("new\nline"));
        assert!(!looks_valid(&"a".repeat(129)));
    }
}
