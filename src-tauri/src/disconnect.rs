//! Disconnect a store from Settings: the login or key goes, the library and the session log
//! stay. Steam removes its key from the secret store (and any left in `files/config.json`) and unlinks the profile's
//! Steam account; GOG and Epic delete their token file; itch.io and Xbox delete their key file
//! and unlink their account. Refused while a wipe is running.
//! See src-tauri/README.md "Disconnecting a store".

use crate::ipc::IpcResult;
use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use moth_core::settings_view::{self, SettingsView};

use crate::commands::AppState;
use crate::wiping::Wiping;

/// The fresh Settings view and the sentence that says what stayed. No Undo: a key cannot be put back.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct StoreChange {
    pub view: SettingsView,
    pub toast: String,
}

/// Removes the store's login. Returns the toast. Nothing changes when a wipe is running or the
/// store has no login to remove.
/// The stores whose login can be removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DisconnectStore {
    Steam,
    Gog,
    Epic,
    Itch,
    Xbox,
}

impl DisconnectStore {
    fn id(self) -> &'static str {
        match self {
            DisconnectStore::Steam => "steam",
            DisconnectStore::Gog => "gog",
            DisconnectStore::Epic => "epic",
            DisconnectStore::Itch => "itch",
            DisconnectStore::Xbox => "xbox",
        }
    }
}

static STORE_LOGINS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Held while a GOG or Epic login is removed, and by every writer that would save a login or a
/// store's state after a network call; they re-check that the login still exists once they hold it.
pub(crate) fn guard() -> std::sync::MutexGuard<'static, ()> {
    STORE_LOGINS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

static GENERATIONS: std::sync::Mutex<Option<std::collections::HashMap<(std::path::PathBuf, &'static str), u64>>> = std::sync::Mutex::new(None);

fn store_key(store: &str) -> Option<&'static str> {
    match store {
        "gog" => Some("gog"),
        "epic" => Some("epic"),
        _ => None,
    }
}

/// How many times the store's login has been removed or replaced under this data folder; 0 for stores
/// without a token file.
pub(crate) fn generation(data_dir: &Path, store: &str) -> u64 {
    let Some(store) = store_key(store) else { return 0 };
    let map = GENERATIONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    map.as_ref().and_then(|m| m.get(&(data_dir.to_path_buf(), store)).copied()).unwrap_or(0)
}

/// Marks the store's login as changed so a refresh or read that started before discards its result.
/// Called with `guard()` held.
pub(crate) fn bump_generation(data_dir: &Path, store: &str) {
    let Some(store) = store_key(store) else { return };
    let mut map = GENERATIONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *map.get_or_insert_with(Default::default).entry((data_dir.to_path_buf(), store)).or_insert(0) += 1;
}

pub fn disconnect(store: DisconnectStore, wiping: &Wiping, repo_root: &Path, data_dir: &Path, conn: &Connection) -> Result<String, String> {
    let lang = crate::repo::language(conn);
    wiping.check().map_err(|e| moth_core::i18n::tr(lang, &e))?;
    let failed = |english: &str, args: &[&str], e: String| {
        log::warn!("disconnect failed reason={}", moth_core::diag_log::value(&e));
        moth_core::i18n::tr_with(lang, english, args)
    };
    match store {
        DisconnectStore::Steam => crate::steam_setup::disconnect(repo_root, data_dir, conn).map_err(|e| failed("{} could not be disconnected.", &["Steam"], format!("{e:#}")))?,
        DisconnectStore::Gog | DisconnectStore::Epic => {
            let _held = guard();
            if store == DisconnectStore::Epic {
                crate::epic_sync::clear_all(conn).map_err(|e| failed("{} could not be disconnected.", &["Epic"], e.to_string()))?;
            }
            let path = data_dir.join(format!("{}_auth.json", store.id()));
            crate::secrets::remove(&path).map_err(|e| failed("Could not remove the sign-in.", &[], e.to_string()))?;
            bump_generation(data_dir, store.id());
        }
        DisconnectStore::Itch | DisconnectStore::Xbox => {
            let kind = moth_core::api_key::key_store(store.id()).ok_or("Unknown store.")?;
            crate::key_connector::disconnect(data_dir, conn, kind).map_err(|e| failed("{} could not be disconnected.", &[kind.name()], format!("{e:#}")))?
        }
    }
    Ok(settings_view::disconnect_toast(crate::repo::language(conn), store.id()))
}

#[tauri::command]
pub async fn disconnect_store(app: tauri::AppHandle, store: DisconnectStore) -> IpcResult<StoreChange> {
    crate::writer::run(&app, "disconnect_store", move |app| disconnect_store_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), store)).await
}

pub fn disconnect_store_now(app: tauri::AppHandle, state: State<AppState>, wiping: State<Wiping>, store: DisconnectStore) -> Result<StoreChange, String> {
    let conn = state.open()?;
    let toast = disconnect(store, &wiping, &state.repo_root, &state.data_dir, &conn)?;
    let permission = crate::notify_permission::current(&app, &conn).map_err(|e| e.to_string())?;
    let view = crate::settings::build_view(&conn, &state.data_dir, &state.repo_root, permission).map_err(|e| e.to_string())?;
    Ok(StoreChange { view, toast })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths;

    const KEY: &str = "0123456789ABCDEF0123456789ABCD12";
    const ID: &str = "76561198000000000";

    struct Tree(std::path::PathBuf);

    impl Tree {
        fn new() -> Tree {
            let root = std::env::temp_dir().join(format!("moth-disconnect-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("files").join("data")).unwrap();
            std::fs::write(paths::config_path(&root), r#"{"game_roots":["/g"]}"#).unwrap();
            crate::secrets::save(&crate::steam_setup::key_path(&root.join("files").join("data")), KEY.as_bytes()).unwrap();
            Tree(root)
        }

        fn data(&self) -> std::path::PathBuf {
            self.0.join("files").join("data")
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn steam_disconnect_keeps_the_library_and_the_other_config_and_says_so() {
        let t = Tree::new();
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) SELECT uuid, 'steam', ?1 FROM profiles", [ID]).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES (?1, '10', 'Counter-Strike', 60)", [ID]).unwrap();
        let toast = disconnect(DisconnectStore::Steam, &Wiping::default(), &t.0, &t.data(), &conn).unwrap();
        assert!(toast.starts_with("Steam disconnected.") && !toast.contains(KEY));
        let config = crate::json_io::read_json(&paths::config_path(&t.0)).unwrap();
        assert!(config.get("steam_api_key").is_none() && config.get("steam_id").is_none() && config["game_roots"][0] == "/g");
        assert!(!crate::steam_setup::key_path(&t.data()).exists());
        assert!(crate::steam_setup::steam_key(&t.0, &t.data()).is_none());
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM owned_games", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap(), None);
    }

    #[test]
    fn a_running_wipe_refuses_every_disconnect_and_changes_nothing() {
        let t = Tree::new();
        std::fs::write(t.data().join("gog_auth.json"), "{}").unwrap();
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        let wiping = Wiping::default();
        wiping.begin();
        for store in [DisconnectStore::Steam, DisconnectStore::Gog] {
            assert!(disconnect(store, &wiping, &t.0, &t.data(), &conn).unwrap_err().contains("deleting its data"));
        }
        assert!(t.data().join("gog_auth.json").is_file());
        assert_eq!(crate::steam_setup::steam_key(&t.0, &t.data()).as_deref(), Some(KEY));
    }

    #[test]
    fn gog_and_epic_lose_their_token_file_and_unknown_stores_are_refused() {
        let t = Tree::new();
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        std::fs::write(t.data().join("epic_auth.json"), "{}").unwrap();
        assert_eq!(disconnect(DisconnectStore::Epic, &Wiping::default(), &t.0, &t.data(), &conn).unwrap(), "Epic disconnected. Your games and sessions stay on this device.");
        assert!(!t.data().join("epic_auth.json").exists());
        conn.execute("INSERT INTO epic_state VALUES ('a', 'tok', '2026-01-01T00:00:00+00:00')", []).unwrap();
        disconnect(DisconnectStore::Epic, &Wiping::default(), &t.0, &t.data(), &conn).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(disconnect(DisconnectStore::Gog, &Wiping::default(), &t.0, &t.data(), &conn).is_ok());
        assert!(serde_json::from_value::<DisconnectStore>(serde_json::json!("playstation")).is_err());
    }

    #[test]
    fn a_disconnect_bumps_only_its_stores_generation() {
        let t = Tree::new();
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        let data = t.data();
        let (gog, epic) = (generation(&data, "gog"), generation(&data, "epic"));
        disconnect(DisconnectStore::Gog, &Wiping::default(), &t.0, &data, &conn).unwrap();
        assert_eq!(generation(&data, "gog"), gog + 1);
        assert_eq!(generation(&data, "epic"), epic);
        assert_eq!(generation(&data, "steam"), 0);
    }

    #[test]
    fn a_disconnect_that_failed_does_not_move_the_generation() {
        let t = Tree::new();
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        conn.execute("DROP TABLE epic_state", []).unwrap();
        let data = t.data();
        let before = generation(&data, "epic");
        assert!(disconnect(DisconnectStore::Epic, &Wiping::default(), &t.0, &data, &conn).is_err());
        assert_eq!(generation(&data, "epic"), before);
    }

    #[test]
    fn two_data_folders_keep_separate_generations() {
        let (a, b) = (Tree::new(), Tree::new());
        let conn = crate::db::open(&a.data().join("moth.sqlite3")).unwrap();
        disconnect(DisconnectStore::Gog, &Wiping::default(), &a.0, &a.data(), &conn).unwrap();
        assert_eq!(generation(&a.data(), "gog"), 1);
        assert_eq!(generation(&b.data(), "gog"), 0);
    }
}
