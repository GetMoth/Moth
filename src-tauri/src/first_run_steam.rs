//! The first-run "Found your Steam library" step: what Steam's own files on this computer hold,
//! which account is the person's, and the commands that take it in or leave it. Reads go through
//! `steam_local_read`; nothing here writes Steam's files. See src-tauri/README.md "Steam library
//! from the PC".

use std::collections::{HashMap, HashSet};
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
    /// Most recent first. Names and dates only: no totals per account, the PC may be shared.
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

/// The account the person picked on the several-accounts screen, and what this run's accepts linked and found already there.
#[derive(Default)]
pub struct FirstRunSteam(Mutex<Option<String>>, Mutex<Option<Accepted>>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Accepted {
    run: Option<String>,
    linked: String,
    shared_before: HashMap<String, (String, i64)>,
    owned_before: HashMap<String, HashSet<String>>,
}

fn run_of(conn: &rusqlite::Connection) -> anyhow::Result<Option<String>> {
    let user = crate::repo::current_user(conn)?;
    Ok(crate::first_run_state::load(conn, &user)?.map(|r| r.started_at))
}

fn shared_rows(conn: &rusqlite::Connection) -> anyhow::Result<HashMap<String, (String, i64)>> {
    let mut stmt = conn.prepare("SELECT appid, name, minutes FROM shared_games")?;
    let out = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, String>(1)?, r.get::<_, i64>(2)?))))?.collect::<rusqlite::Result<_>>()?;
    Ok(out)
}

fn record_of_accept(prev: Option<Accepted>, conn: &rusqlite::Connection, id: &str) -> anyhow::Result<Option<Accepted>> {
    let run = run_of(conn)?;
    let prev = prev.filter(|p| p.run == run);
    let owned = || crate::repo::owned_appids(conn, id).map(|v| v.into_iter().collect::<HashSet<String>>());
    let mut next = match crate::repo::linked_steam_id(conn)? {
        None => Accepted { run, linked: id.to_string(), shared_before: shared_rows(conn)?, owned_before: HashMap::new() },
        Some(current) => match prev {
            Some(p) if p.linked == current => Accepted { linked: id.to_string(), ..p },
            other => return Ok(other),
        },
    };
    if !next.owned_before.contains_key(id) {
        next.owned_before.insert(id.to_string(), owned()?);
    }
    Ok(Some(next))
}

fn no_key() -> SteamKeyStatus {
    SteamKeyStatus { state: SteamKeyState::None, owned: None, shared: None }
}

fn accounts_view(accounts: &[moth_core::installed::steam_local::LocalAccount], now: i64) -> Vec<SteamLocalAccount> {
    accounts
        .iter()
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
    build(local, picked, chrono::Utc::now().timestamp(), folder.is_some(), crate::installed_scan::steam_manifest_count(&roots), key_status(state))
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
    accept(&app.state::<FirstRunSteam>(), &state.data_dir, &conn, &id).map_err(|e| format!("{e:#}"))?;
    Ok(read)
}

fn accept(kept: &FirstRunSteam, data_dir: &Path, conn: &rusqlite::Connection, id: &str) -> anyhow::Result<()> {
    let mut slot = kept.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let next = record_of_accept(slot.clone(), conn, id)?;
    crate::steam_setup::connect_local(data_dir, conn, id)?;
    *slot = next;
    Ok(())
}

/// Takes back a link this run's accept made and the games its import wrote. A saved key or sign-in, a different account or a later run means the person connected Steam some other way since, and it stays.
fn undo_accept(repo_root: &Path, data_dir: &Path, conn: &rusqlite::Connection, accepted: &Accepted) -> anyhow::Result<()> {
    let other_way = crate::steam_setup::steam_key(repo_root, data_dir).is_some() || crate::steam_qr::signed_in(data_dir);
    if other_way || run_of(conn)? != accepted.run || crate::repo::linked_steam_id(conn)?.as_deref() != Some(accepted.linked.as_str()) {
        return Ok(());
    }
    crate::steam_setup::disconnect(repo_root, data_dir, conn)?;
    forget_imports(conn, accepted)
}

struct Elsewhere {
    kept: bool,
    name: Option<String>,
    minutes: i64,
}

fn elsewhere(conn: &rusqlite::Connection, own: &str, appid: &str) -> anyhow::Result<Elsewhere> {
    use moth_core::events::sessions::owner_of;
    let key = |list: &str| moth_core::events::sets::pref_key(list, &[appid.to_string()]);
    let by_other = |key: &str| -> anyhow::Result<bool> { Ok(crate::session_events::latest_event_of(conn, key)?.is_some_and(|id| owner_of(id.device.as_str()) != owner_of(own))) };
    let (games, minutes) = (key("shared_games"), key("shared_minutes"));
    let Some(value) = crate::session_events::latest_value_of(conn, &games)? else { return Ok(Elsewhere { kept: false, name: None, minutes: 0 }) };
    let named_there = by_other(&games)?;
    let timed_there = crate::session_events::latest_value_of(conn, &minutes)?.is_some() && by_other(&minutes)?;
    let theirs = crate::session_events::set_values_by_others(conn, &minutes, own)?.iter().filter_map(serde_json::Value::as_i64).max();
    Ok(Elsewhere { kept: named_there || timed_there, name: value.as_str().filter(|_| named_there).map(str::to_string), minutes: theirs.unwrap_or(0) })
}

fn forget_imports(conn: &rusqlite::Connection, accepted: &Accepted) -> anyhow::Result<()> {
    crate::db::write(conn, |tx| {
        let mut imported = HashSet::new();
        for (account, before) in &accepted.owned_before {
            for appid in crate::repo::owned_appids(tx, account)? {
                if moth_core::stores::Store::of(&appid) != moth_core::stores::Store::Steam {
                    continue;
                }
                if !before.contains(&appid) {
                    tx.execute("DELETE FROM owned_games WHERE store_account = ?1 AND appid = ?2", [account, &appid])?;
                }
                imported.insert(appid);
            }
        }
        let own = crate::session_events::device_id(tx)?;
        for appid in &imported {
            let there = elsewhere(tx, own.as_str(), appid)?;
            let before = accepted.shared_before.get(appid);
            if before.is_none() && !there.kept {
                tx.execute("DELETE FROM shared_games WHERE appid = ?1 AND NOT EXISTS (SELECT 1 FROM owned_games WHERE appid = ?1)", [appid])?;
                continue;
            }
            let name = there.name.or_else(|| before.map(|b| b.0.clone()));
            let minutes = before.map_or(0, |b| b.1).max(there.minutes);
            tx.execute("UPDATE shared_games SET name = coalesce(?2, name), minutes = ?3 WHERE appid = ?1", rusqlite::params![appid, name, minutes])?;
        }
        Ok(())
    })
}

/// Adds nothing from Steam, takes back an earlier accept and forgets the account choice.
#[tauri::command(async)]
pub fn first_run_steam_skip(app: AppHandle, wiping: State<crate::wiping::Wiping>) -> IpcResult<()> {
    wiping.check()?;
    let kept = app.state::<FirstRunSteam>();
    if let Ok(mut slot) = kept.0.lock() {
        *slot = None;
    }
    let added = kept.1.lock().ok().and_then(|g| g.clone());
    if let Some(accepted) = added {
        let state = app.state::<AppState>();
        let conn = crate::db::open(&state.db_path()).map_err(|e| e.to_string())?;
        undo_accept(&state.repo_root, &state.data_dir, &conn, &accepted).map_err(|e| format!("{e:#}"))?;
        if let Ok(mut slot) = kept.1.lock() {
            *slot = None;
        }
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
    fn every_account_on_the_pc_can_be_picked() {
        let accounts = (1..=5).map(|n| account(&format!("7656119800000000{n}"), 100 - n)).collect();
        assert_eq!(build(found(accounts), None, 100, false, 0, no_key()).accounts.len(), 5);
    }

    #[test]
    fn nothing_found_no_account_and_unreadable_files_are_their_own_states() {
        assert_eq!(build(LocalRead::NotInstalled, None, 0, false, 0, no_key()).state, SteamLibraryState::Nothing);
        assert_eq!(build(LocalRead::NoAccount, None, 0, false, 0, no_key()).state, SteamLibraryState::NoAccount);
        assert_eq!(build(LocalRead::Unreadable, None, 0, false, 4, no_key()).state, SteamLibraryState::InstalledOnly);
    }

    #[test]
    fn installed_games_in_extra_library_folders_are_counted_once() {
        let dir = std::env::temp_dir().join(format!("moth-steamlibs-{}", uuid::Uuid::new_v4()));
        let (root, extra) = (dir.join("Steam"), dir.join("More"));
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(extra.join("steamapps")).unwrap();
        std::fs::write(root.join("steamapps/appmanifest_10.acf"), "").unwrap();
        std::fs::write(extra.join("steamapps/appmanifest_10.acf"), "").unwrap();
        std::fs::write(extra.join("steamapps/appmanifest_20.acf"), "").unwrap();
        let listed = |p: &std::path::Path| p.display().to_string().replace('\\', "\\\\");
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\"0\" {{ \"path\" \"{}\" }}\n\"1\" {{ \"path\" \"{}\" }}\n}}\n", listed(&root), listed(&extra))).unwrap();
        assert_eq!(crate::installed_scan::steam_manifest_count(&[root.clone(), root]), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const FIRST: &str = "76561198000000001";
    const SECOND: &str = "76561198000000002";

    fn run_at(tag: &str) -> (PathBuf, rusqlite::Connection, FirstRunSteam) {
        let dir = std::env::temp_dir().join(format!("moth-steamskip-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let user = crate::repo::current_user(&conn).unwrap();
        crate::first_run_state::set_step(&conn, &user, 0, "2026-12-09T10:00:00Z").unwrap();
        (dir, conn, FirstRunSteam::default())
    }

    fn accepted(kept: &FirstRunSteam) -> Accepted {
        kept.1.lock().unwrap().clone().unwrap()
    }

    fn imported(conn: &rusqlite::Connection, account: &str, appids: &[&str]) {
        let games = appids.iter().map(|a| (a.to_string(), crate::repo::OwnedGame { name: format!("g{a}"), playtime_minutes: 5, installed: None })).collect();
        crate::repo::replace_owned_games(conn, account, &games).unwrap();
    }

    fn shared(conn: &rusqlite::Connection) -> Vec<String> {
        let mut all: Vec<String> = shared_rows(conn).unwrap().into_keys().collect();
        all.sort();
        all
    }

    #[test]
    fn skipping_after_accepting_unlinks_only_what_the_accept_linked() {
        let (dir, conn, kept) = run_at("link");
        accept(&kept, &dir, &conn, FIRST).unwrap();
        let record = accepted(&kept);
        undo_accept(&dir, &dir, &conn, &Accepted { linked: SECOND.into(), ..record.clone() }).unwrap();
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap().as_deref(), Some(FIRST));
        crate::secrets::save(&crate::steam_setup::key_path(&dir), b"0123456789ABCDEF0123456789ABCD12").unwrap();
        undo_accept(&dir, &dir, &conn, &record).unwrap();
        assert!(crate::repo::linked_steam_id(&conn).unwrap().is_some(), "a key added since keeps Steam");
        crate::secrets::remove(&crate::steam_setup::key_path(&dir)).unwrap();
        undo_accept(&dir, &dir, &conn, &record).unwrap();
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_replayed_setup_never_takes_back_a_link_from_the_finished_run() {
        let (dir, conn, kept) = run_at("replay");
        accept(&kept, &dir, &conn, FIRST).unwrap();
        imported(&conn, FIRST, &["10"]);
        let user = crate::repo::current_user(&conn).unwrap();
        crate::first_run_state::mark_finished(&conn, &user, "2026-12-09T10:05:00Z").unwrap();
        crate::first_run_state::start_replay(&conn, &user, "2026-12-09T11:00:00Z").unwrap();
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap().as_deref(), Some(FIRST));
        accept(&kept, &dir, &conn, FIRST).unwrap();
        assert!(kept.1.lock().unwrap().is_none(), "accepting an already linked account records nothing to take back");
        assert_eq!(shared(&conn), ["10"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn skipping_after_switching_accounts_unlinks_the_second_and_takes_back_both_imports() {
        let (dir, conn, kept) = run_at("switch");
        accept(&kept, &dir, &conn, FIRST).unwrap();
        imported(&conn, FIRST, &["10"]);
        accept(&kept, &dir, &conn, SECOND).unwrap();
        imported(&conn, SECOND, &["10", "20"]);
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert_eq!(crate::repo::linked_steam_id(&conn).unwrap(), None);
        assert!(shared(&conn).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn peer_sets(conn: &rusqlite::Connection, sets: &[(&str, &str, serde_json::Value)]) {
        use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
        let (source, precision) = moth_core::events::sessions::classify(Some("manual"));
        let wall_ms = chrono::Utc::now().timestamp_millis() as u64;
        let events: Vec<Event> = sets
            .iter()
            .enumerate()
            .map(|(i, (list, appid, value))| {
                let id = EventId { device: DeviceId::new("dotherpc").unwrap(), seq: i as u64 + 1 };
                let key = moth_core::events::sets::pref_key(list, &[appid.to_string()]);
                Event { id: id.clone(), hlc: Hlc { wall_ms, counter: i as u32, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::Set { key, value: value.clone() }), extra: Default::default(), payload_extra: Default::default() }
            })
            .collect();
        crate::session_events::import_at(conn, &events, wall_ms).unwrap();
    }

    fn row(conn: &rusqlite::Connection, appid: &str) -> (String, i64) {
        shared_rows(conn).unwrap()[appid].clone()
    }

    #[test]
    fn skipping_keeps_a_shared_game_another_device_wrote_last_as_that_device_has_it() {
        let (dir, conn, kept) = run_at("peer");
        accept(&kept, &dir, &conn, FIRST).unwrap();
        peer_sets(&conn, &[("shared_games", "10", "Their name".into()), ("shared_minutes", "10", 3.into())]);
        imported(&conn, FIRST, &["10", "20"]);
        assert_eq!(row(&conn, "10"), ("g10".to_string(), 5));
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert_eq!(shared(&conn), ["10"]);
        assert_eq!(row(&conn, "10"), ("Their name".to_string(), 3));
        assert!(crate::repo::owned_appids(&conn, FIRST).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_removal_or_leftover_minutes_from_another_device_keep_nothing() {
        let (dir, conn, kept) = run_at("gone");
        accept(&kept, &dir, &conn, FIRST).unwrap();
        peer_sets(&conn, &[("shared_games", "10", serde_json::Value::Null), ("shared_minutes", "10", 3.into()), ("shared_minutes", "20", 3.into())]);
        imported(&conn, FIRST, &["10", "20"]);
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert!(shared(&conn).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn skipping_gives_a_row_that_was_there_before_its_own_name_and_minutes_back() {
        let (dir, conn, kept) = run_at("restore");
        conn.execute("INSERT INTO shared_games (appid, name, minutes) VALUES ('30', 'From a phone', 2)", []).unwrap();
        accept(&kept, &dir, &conn, FIRST).unwrap();
        imported(&conn, FIRST, &["30"]);
        assert_eq!(row(&conn, "30"), ("g30".to_string(), 5));
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert_eq!(row(&conn, "30"), ("From a phone".to_string(), 2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn skipped_games_leave_the_shared_list_and_what_was_there_before_stays() {
        let (dir, conn, kept) = run_at("shared");
        imported(&conn, FIRST, &["10"]);
        conn.execute("INSERT INTO shared_games (appid, name) VALUES ('30', 'From a phone')", []).unwrap();
        accept(&kept, &dir, &conn, FIRST).unwrap();
        imported(&conn, FIRST, &["10", "20", "30"]);
        undo_accept(&dir, &dir, &conn, &accepted(&kept)).unwrap();
        assert_eq!(shared(&conn), ["10", "30"]);
        assert_eq!(crate::repo::owned_appids(&conn, FIRST).unwrap(), ["10"]);
        std::fs::remove_dir_all(&dir).unwrap();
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
