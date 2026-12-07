//! The first-run "Found your Steam library" step: what Steam's own files on this computer hold,
//! which account is the person's, and the commands that take it in or leave it. Reads go through
//! `steam_local_read`; nothing here writes Steam's files. See src-tauri/README.md "Steam library
//! from the PC".

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moth_core::installed::steam_local::LocalGame;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::installed_scan::Env;
use crate::ipc::IpcResult;
use crate::steam_local_read::{self, LocalRead};

const FOLDER_FILE: &str = "steam_folder";
const COVERS: usize = 9;
const SHOWN_ACCOUNTS: usize = 3;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SteamLibraryState {
    Found,
    SeveralAccounts,
    NoAccount,
    InstalledOnly,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SteamLocalAccount {
    /// SteamID64, never the login name.
    pub id: String,
    pub display_name: String,
    pub last_signed_in: i64,
    /// Whole days since that sign-in, for the copy ("today", "3 weeks ago", "last year").
    pub days_ago: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SteamKeyState {
    None,
    Added,
    /// A key is saved but Steam shows no games: the profile's game details are private.
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SteamKeyStatus {
    pub state: SteamKeyState,
    /// Games the key lists as owned, and local games it does not list (family-shared); none until a keyed read has succeeded.
    pub owned: Option<u32>,
    pub shared: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SteamLibraryRead {
    pub state: SteamLibraryState,
    /// Most recent first, at most three. Names and dates only: no totals per account, the PC may be shared.
    pub accounts: Vec<SteamLocalAccount>,
    /// The account the figures belong to.
    pub chosen: Option<String>,
    pub games: u32,
    /// Total play minutes of the chosen account; none when only installed games are known.
    pub minutes: Option<u64>,
    pub installed: u32,
    /// Up to nine appids for the side picture, most played first.
    pub covers: Vec<String>,
    pub folder_custom: bool,
    pub key: SteamKeyStatus,
}

/// The account the person picked on the several-accounts screen, kept until first run is done.
#[derive(Default)]
pub struct FirstRunSteam(Mutex<Option<String>>);

fn no_key() -> SteamKeyStatus {
    SteamKeyStatus { state: SteamKeyState::None, owned: None, shared: None }
}

fn installed_games(roots: &[PathBuf]) -> u32 {
    roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r.join("steamapps")).ok())
        .flat_map(|d| d.filter_map(Result::ok))
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf")))
        .count()
        .try_into()
        .unwrap_or(u32::MAX)
}

fn accounts_view(accounts: &[moth_core::installed::steam_local::LocalAccount], now: i64) -> Vec<SteamLocalAccount> {
    accounts
        .iter()
        .take(SHOWN_ACCOUNTS)
        .map(|a| SteamLocalAccount { id: a.steam_id.clone(), display_name: a.display_name.clone(), last_signed_in: a.last_seen, days_ago: u32::try_from(((now - a.last_seen).max(0)) / DAY).unwrap_or(u32::MAX) })
        .collect()
}

fn covers(games: &[LocalGame]) -> Vec<String> {
    let mut by_play: Vec<&LocalGame> = games.iter().collect();
    by_play.sort_by(|a, b| b.minutes.cmp(&a.minutes).then(a.appid.cmp(&b.appid)));
    by_play.into_iter().take(COVERS).map(|g| g.appid.to_string()).collect()
}

/// What the screen shows for one read. `picked` is the account the person chose, if they were asked.
pub fn build(read: LocalRead, picked: Option<&str>, now: i64, folder_custom: bool, installed: u32, key: SteamKeyStatus) -> SteamLibraryRead {
    let empty = |state| SteamLibraryRead { state, accounts: vec![], chosen: None, games: 0, minutes: None, installed, covers: vec![], folder_custom, key: no_key() };
    match read {
        LocalRead::NotInstalled => empty(SteamLibraryState::Nothing),
        LocalRead::NoAccount => empty(SteamLibraryState::NoAccount),
        LocalRead::Unreadable => empty(SteamLibraryState::InstalledOnly),
        LocalRead::Found { accounts, chosen, games } => {
            let several = accounts.len() > 1 && picked.is_none_or(|p| !accounts.iter().any(|a| a.steam_id == p));
            SteamLibraryRead {
                state: if several { SteamLibraryState::SeveralAccounts } else { SteamLibraryState::Found },
                accounts: accounts_view(&accounts, now),
                chosen: Some(chosen.steam_id),
                games: u32::try_from(games.len()).unwrap_or(u32::MAX),
                minutes: Some(games.iter().fold(0u64, |t, g| t.saturating_add(g.minutes))),
                installed,
                covers: covers(&games),
                folder_custom,
                key,
            }
        }
    }
}

pub fn remembered_folder(data_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(data_dir.join(FOLDER_FILE)).ok()?;
    let path = PathBuf::from(text.trim());
    steam_local_read::is_steam_folder(&path).then_some(path)
}

fn remember_folder(data_dir: &Path, folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    std::fs::write(data_dir.join(FOLDER_FILE), folder.to_string_lossy().as_bytes())
}

fn key_status(state: &AppState) -> SteamKeyStatus {
    if crate::steam_setup::steam_key(&state.repo_root, &state.data_dir).is_none() {
        return no_key();
    }
    match state.open_read() {
        Ok(conn) => key_status_in(&conn),
        Err(_) => SteamKeyStatus { state: SteamKeyState::Added, owned: None, shared: None },
    }
}

/// A saved key's state and counts. The counts stay none until a keyed read has succeeded, so a failed or
/// unfinished first read shows no figure rather than a false 0.
fn key_status_in(conn: &rusqlite::Connection) -> SteamKeyStatus {
    let sync = crate::sync_state::load(conn).ok().and_then(|mut s| s.remove("steam"));
    let read_once = sync.as_ref().is_some_and(|s| s.last_sync_at.is_some());
    let private = sync.and_then(|s| s.last_error).is_some_and(|e| e == moth_core::steam_public::PRIVATE_ERROR);
    let counts = (|| {
        if !read_once {
            return None;
        }
        let id = crate::repo::linked_steam_id(conn).ok().flatten()?;
        let shared = crate::repo::load_family_shared(conn, &id).ok()?.len();
        let all = crate::repo::load_owned_games(conn, &id).ok()?.keys().filter(|a| moth_core::stores::Store::of(a) == moth_core::stores::Store::Steam).count();
        Some((u32::try_from(all.saturating_sub(shared)).ok()?, u32::try_from(shared).ok()?))
    })();
    let state = if private { SteamKeyState::Private } else { SteamKeyState::Added };
    SteamKeyStatus { state, owned: counts.map(|c| c.0), shared: counts.map(|c| c.1) }
}

fn read_now(state: &AppState, picked: Option<&str>, folder: Option<&Path>) -> SteamLibraryRead {
    let env = Env::from_process(None, vec![]);
    let local = steam_local_read::read_with_folder(&env, picked, folder);
    let roots: Vec<PathBuf> = folder.map(Path::to_path_buf).into_iter().chain(crate::installed_scan::steam_roots(&env, &moth_core::installed::locations::locations(&env.paths))).collect();
    build(local, picked, chrono::Utc::now().timestamp(), folder.is_some(), installed_games(&roots), key_status(state))
}

fn current(app: &AppHandle) -> SteamLibraryRead {
    let state = app.state::<AppState>();
    let picked = app.state::<FirstRunSteam>().0.lock().map(|g| g.clone()).unwrap_or_default();
    read_now(&state, picked.as_deref(), remembered_folder(&state.data_dir).as_deref())
}

#[tauri::command(async)]
pub fn first_run_steam_library(app: AppHandle) -> IpcResult<SteamLibraryRead> {
    Ok(current(&app))
}

/// Reads Steam's files again; the window regaining focus and "Look again" both land here.
#[tauri::command(async)]
pub fn first_run_steam_rescan(app: AppHandle) -> IpcResult<SteamLibraryRead> {
    Ok(current(&app))
}

#[tauri::command(async)]
pub fn first_run_steam_pick(app: AppHandle, picked: State<FirstRunSteam>, account_id: String) -> IpcResult<SteamLibraryRead> {
    if !moth_core::steam_public::is_steam_id(&account_id) {
        return Err("not a Steam account".to_string().into());
    }
    if let Ok(mut slot) = picked.0.lock() {
        *slot = Some(account_id);
    }
    Ok(current(&app))
}

/// The person's Steam folder, read at once; a folder that holds no Steam library changes nothing.
#[tauri::command]
pub async fn first_run_steam_choose_folder(app: AppHandle) -> IpcResult<SteamLibraryRead> {
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || crate::platform::pick_folder(&dialog_app)).await.map_err(|e| e.to_string())?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else { return Ok(current(&app)) };
    if !steam_local_read::is_steam_folder(&path) {
        return Err("That folder doesn't hold a Steam library.".to_string().into());
    }
    let state = app.state::<AppState>();
    remember_folder(&state.data_dir, &path).map_err(|e| e.to_string())?;
    Ok(current(&app))
}

/// Takes the chosen account's library in as the Steam source: links the account without a key.
#[tauri::command(async)]
pub fn first_run_steam_accept(app: AppHandle, wiping: State<crate::wiping::Wiping>) -> IpcResult<SteamLibraryRead> {
    wiping.check()?;
    let read = current(&app);
    let picked = app.state::<FirstRunSteam>().0.lock().ok().and_then(|g| g.clone());
    let (Some(id), true) = (read.chosen.clone(), read.state == SteamLibraryState::Found || (read.state == SteamLibraryState::SeveralAccounts && picked.as_deref() == read.chosen.as_deref())) else {
        return Err("Steam has no library on this computer to add.".to_string().into());
    };
    let state = app.state::<AppState>();
    let conn = crate::db::open(&state.db_path()).map_err(|e| e.to_string())?;
    crate::steam_setup::connect_local(&state.data_dir, &conn, &id).map_err(|e| format!("{e:#}"))?;
    Ok(read)
}

/// Adds nothing from Steam and forgets the account choice.
#[tauri::command(async)]
pub fn first_run_steam_skip(picked: State<FirstRunSteam>) -> IpcResult<()> {
    if let Ok(mut slot) = picked.0.lock() {
        *slot = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::installed::steam_local::LocalAccount;

    #[test]
    fn the_private_state_comes_from_the_error_the_keyed_read_stores_and_counts_wait_for_a_good_read() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let stub = |body: &'static str| {
            use std::io::{Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/owned", listener.local_addr().unwrap());
            std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
            url
        };
        let err = crate::fetch::fetch_owned_games_from(&stub(r#"{"response":{}}"#), "0123456789ABCDEF0123456789ABCD12", "76561198000000000").unwrap_err();
        let stored = moth_core::sync::short_reason(&crate::bounded::reason_in(moth_core::i18n::Lang::English, &err));
        crate::sync_state::record_error(&conn, "steam", &stored).unwrap();
        let k = key_status_in(&conn);
        assert_eq!((k.state, k.owned, k.shared), (SteamKeyState::Private, None, None));
        crate::sync_state::record_error(&conn, "steam", "Steam sign-in expired: sign in again").unwrap();
        assert_eq!(key_status_in(&conn).state, SteamKeyState::Added);
    }

    fn account(id: &str, seen: i64) -> LocalAccount {
        LocalAccount { steam_id: id.into(), display_name: format!("name-{id}"), last_seen: seen }
    }

    fn game(appid: u32, minutes: u64) -> LocalGame {
        LocalGame { appid, name: "g".into(), minutes, last_played: None }
    }

    fn found(accounts: Vec<LocalAccount>) -> LocalRead {
        LocalRead::Found { chosen: accounts[0].clone(), accounts, games: vec![game(1, 60), game(2, 600), game(3, 0)] }
    }

    #[test]
    fn one_account_is_found_with_totals_and_the_most_played_covers_first() {
        let v = build(found(vec![account("76561198000000001", 1_000_000)]), None, 1_000_000 + 3 * DAY, false, 2, no_key());
        assert_eq!((v.state, v.games, v.minutes, v.installed), (SteamLibraryState::Found, 3, Some(660), 2));
        assert_eq!(v.covers, ["2", "1", "3"]);
        assert_eq!(v.accounts[0].days_ago, 3);
    }

    #[test]
    fn several_accounts_ask_until_one_is_picked_and_carry_no_totals() {
        let accounts = vec![account("76561198000000001", 20), account("76561198000000002", 10)];
        let asked = build(found(accounts.clone()), None, 100, false, 0, no_key());
        assert_eq!(asked.state, SteamLibraryState::SeveralAccounts);
        let picked = build(found(accounts), Some("76561198000000002"), 100, false, 0, no_key());
        assert_eq!(picked.state, SteamLibraryState::Found);
    }

    #[test]
    fn at_most_three_accounts_are_shown() {
        let accounts = (1..=5).map(|n| account(&format!("7656119800000000{n}"), 100 - n)).collect();
        assert_eq!(build(found(accounts), None, 100, false, 0, no_key()).accounts.len(), 3);
    }

    #[test]
    fn nothing_found_no_account_and_unreadable_files_are_their_own_states() {
        assert_eq!(build(LocalRead::NotInstalled, None, 0, false, 0, no_key()).state, SteamLibraryState::Nothing);
        assert_eq!(build(LocalRead::NoAccount, None, 0, false, 0, no_key()).state, SteamLibraryState::NoAccount);
        assert_eq!(build(LocalRead::Unreadable, None, 0, false, 4, no_key()).state, SteamLibraryState::InstalledOnly);
    }

    #[test]
    fn a_remembered_folder_counts_only_while_it_still_holds_steam() {
        let dir = std::env::temp_dir().join(format!("moth-steamfolder-{}", uuid::Uuid::new_v4()));
        let steam = dir.join("Steam");
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        remember_folder(&dir, &steam).unwrap();
        assert_eq!(remembered_folder(&dir), Some(steam.clone()));
        std::fs::remove_dir_all(&steam).unwrap();
        assert_eq!(remembered_folder(&dir), None);
        std::fs::remove_dir_all(&dir).ok();
    }
}
