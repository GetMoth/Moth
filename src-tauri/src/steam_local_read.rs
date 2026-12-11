//! Reads the signed-in Steam account's library from Steam's own files on this PC: no key, no
//! sign-in, no network, nothing written. Only `config/loginusers.vdf`, the account's
//! `localconfig.vdf` and `shortcuts.vdf`, `appcache/appinfo.vdf` and the folder names in
//! `appcache/librarycache` are opened; `config.vdf`, `ssfn*` and `licensecache` never are. See src-tauri/README.md,
//! "Steam library from the PC".

use std::io::Read;
use std::path::{Path, PathBuf};

use moth_core::installed::locations::locations;
use moth_core::installed::steam_local::{self, LocalAccount, LocalGame};
use moth_core::installed::steam_shortcuts::{self, LocalShortcut};

use crate::installed_scan::{read_capped, steam_roots, Env};

/// Steam's `appinfo.vdf` grows with every app the client has seen; real ones are a few MB.
const MAX_APPINFO_BYTES: u64 = 256 * 1024 * 1024;
/// A `shortcuts.vdf` with icons and tags for hundreds of entries stays well under a megabyte.
const MAX_SHORTCUTS_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalRead {
    /// No Steam folder on this computer.
    NotInstalled,
    /// Steam is here but no account has signed in.
    NoAccount,
    /// The files are there but in a shape this version does not know: use the key instead.
    Unreadable,
    Found { accounts: Vec<LocalAccount>, chosen: LocalAccount, games: Vec<LocalGame> },
}

fn read_binary_capped(path: &Path, max: u64) -> Option<Vec<u8>> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

fn cached_folder_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).collect()
}

/// `want` is a SteamID the person picked; the most recent account is used when it is `None` or
/// not among the accounts on this PC.
pub fn read(env: &Env, want: Option<&str>) -> LocalRead {
    read_in(steam_roots(env, &locations(&env.paths)), want)
}

/// The same read over the person's own Steam folder, tried before the usual places.
pub fn read_with_folder(env: &Env, want: Option<&str>, folder: Option<&Path>) -> LocalRead {
    let mut roots: Vec<PathBuf> = folder.map(Path::to_path_buf).into_iter().collect();
    roots.extend(steam_roots(env, &locations(&env.paths)));
    read_in(roots, want)
}

/// Whether `folder` holds a Steam install this reader can use.
pub fn is_steam_folder(folder: &Path) -> bool {
    folder.join("steamapps").is_dir() || folder.join("config").is_dir()
}

/// The Steam root, its accounts and the picked one, the way `read` chooses them.
fn root_and_account(roots: &[PathBuf], want: Option<&str>) -> Result<(PathBuf, Vec<LocalAccount>, LocalAccount), LocalRead> {
    let Some(root) = roots.iter().find(|r| is_steam_folder(r)) else {
        return Err(LocalRead::NotInstalled);
    };
    let accounts = read_capped(&root.join("config").join("loginusers.vdf")).map(|t| steam_local::accounts(&t)).unwrap_or_default();
    let Some(chosen) = want.and_then(|w| accounts.iter().find(|a| a.steam_id == w)).or_else(|| accounts.first()).cloned() else {
        return Err(LocalRead::NoAccount);
    };
    Ok((root.clone(), accounts, chosen))
}

fn account_config(root: &Path, chosen: &LocalAccount) -> Option<PathBuf> {
    steam_local::account_folder(&chosen.steam_id).map(|folder| root.join("userdata").join(folder).join("config"))
}

/// The non-Steam games the picked account added to Steam, with the play time Steam kept for each.
/// Empty when there is no Steam, no account, no readable `shortcuts.vdf`, or `want` is not an account on this PC
/// (another account's shortcuts are never read in its place); read-only like `read`.
pub fn read_shortcuts(env: &Env, want: Option<&str>, folder: Option<&Path>) -> Vec<LocalShortcut> {
    let mut roots: Vec<PathBuf> = folder.map(Path::to_path_buf).into_iter().collect();
    roots.extend(steam_roots(env, &locations(&env.paths)));
    shortcuts_in(&roots, want)
}

fn shortcuts_in(roots: &[PathBuf], want: Option<&str>) -> Vec<LocalShortcut> {
    let Ok((root, _, chosen)) = root_and_account(roots, want) else { return vec![] };
    if want.is_some_and(|w| w != chosen.steam_id) {
        return vec![];
    }
    let Some(config) = account_config(&root, &chosen) else { return vec![] };
    let Some(list) = read_binary_capped(&config.join("shortcuts.vdf"), MAX_SHORTCUTS_BYTES).and_then(|b| steam_shortcuts::shortcuts(&b)) else {
        return vec![];
    };
    let played = read_capped(&config.join("localconfig.vdf")).map(|t| steam_local::playtimes(&t)).unwrap_or_default();
    steam_shortcuts::with_playtime(list, &played)
}

fn read_in(roots: Vec<PathBuf>, want: Option<&str>) -> LocalRead {
    let (root, accounts, chosen) = match root_and_account(&roots, want) {
        Ok(found) => found,
        Err(why) => return why,
    };
    let Some(config) = account_config(&root, &chosen).and_then(|c| read_capped(&c.join("localconfig.vdf"))) else {
        return LocalRead::Unreadable;
    };
    let Some(names) = read_binary_capped(&root.join("appcache").join("appinfo.vdf"), MAX_APPINFO_BYTES).and_then(|b| steam_local::game_names(&b)) else {
        return LocalRead::Unreadable;
    };
    let folders = cached_folder_names(&root.join("appcache").join("librarycache"));
    let cached = steam_local::cached_ids(folders.iter().map(String::as_str));
    let played = steam_local::playtimes(&config);
    let mut games = steam_local::library(&names, &cached, &played);
    if accounts.len() > 1 {
        games.retain(|g| played.contains_key(&g.appid));
    }
    if games.is_empty() {
        return LocalRead::Unreadable;
    }
    LocalRead::Found { accounts, chosen, games }
}

/// Lays what Steam's files on this PC hold over the key's list: a local game the key does not list is added and named family-shared. With no local read at all (Steam is not on this device) the rows already marked shared are kept, so a sync from this device does not drop them. Returns the shared appids.
pub fn family_shared(
    local: &[LocalGame],
    remembered: &std::collections::HashSet<String>,
    saved: &std::collections::HashMap<String, crate::repo::OwnedGame>,
    games: &mut std::collections::HashMap<String, crate::repo::OwnedGame>,
) -> std::collections::HashSet<String> {
    let mut family = std::collections::HashSet::new();
    for g in local {
        let id = g.appid.to_string();
        if !games.contains_key(&id) {
            games.insert(id.clone(), crate::repo::OwnedGame { name: g.name.clone(), playtime_minutes: i64::try_from(g.minutes).unwrap_or(i64::MAX), installed: None });
            family.insert(id);
        }
    }
    for id in remembered {
        if let (false, Some(row)) = (games.contains_key(id), saved.get(id)) {
            games.insert(id.clone(), row.clone());
            family.insert(id.clone());
        }
    }
    family
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_scan::NoRegistry;
    use moth_core::installed::locations::PathEnv;
    use moth_core::launch::Os;
    use std::collections::BTreeMap;

    fn appinfo_v28(rows: &[(u32, &str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(0x0756_4428u32.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        for (id, kind, name) in rows {
            let mut data = vec![0u8; 60];
            data.extend(b"\0appinfo\0\0common\0");
            data.extend(format!("\u{1}type\0{kind}\0\u{1}name\0{name}\0").as_bytes());
            data.extend([8, 8, 8]);
            out.extend(id.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
        }
        out.extend(0u32.to_le_bytes());
        out
    }

    fn env(home: &Path) -> Env {
        Env {
            paths: PathEnv { os: Os::Linux, home: Some(home.to_string_lossy().into_owned()), vars: BTreeMap::new() },
            registry: Box::new(NoRegistry),
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
        }
    }

    fn steam(home: &Path, with_users: bool) -> std::path::PathBuf {
        let root = home.join(".local/share/Steam");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();
        if with_users {
            let users = "\"users\" { \"76561198000000001\" { \"AccountName\" \"login\" \"PersonaName\" \"Mira\" \"Timestamp\" \"5\" } }";
            std::fs::write(root.join("config/loginusers.vdf"), users).unwrap();
        }
        root
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-steamlocal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_signed_in_steam_gives_its_games_with_minutes_and_nothing_else_is_opened() {
        let home = tmp("found");
        let root = steam(&home, true);
        let cfg = root.join("userdata/39734273/config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("localconfig.vdf"), r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "10" { "Playtime" "90" } } } } } }"#).unwrap();
        std::fs::create_dir_all(root.join("appcache/librarycache/10")).unwrap();
        std::fs::create_dir_all(root.join("appcache/librarycache/11")).unwrap();
        std::fs::write(root.join("appcache/appinfo.vdf"), appinfo_v28(&[(10, "game", "Hades"), (11, "DLC", "Soundtrack")])).unwrap();
        match read(&env(&home), None) {
            LocalRead::Found { chosen, games, accounts } => {
                assert_eq!((accounts.len(), chosen.display_name.as_str()), (1, "Mira"));
                assert_eq!(games.len(), 1);
                assert_eq!((games[0].name.as_str(), games[0].minutes), ("Hades", 90));
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn with_two_accounts_only_the_games_the_picked_one_played_are_listed() {
        let home = tmp("two");
        let root = steam(&home, false);
        let users = "\"users\" { \"76561198000000001\" { \"PersonaName\" \"Mira\" \"Timestamp\" \"5\" } \"76561198000000002\" { \"PersonaName\" \"Sam\" \"Timestamp\" \"4\" } }";
        std::fs::write(root.join("config/loginusers.vdf"), users).unwrap();
        let cfg = root.join("userdata/39734273/config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("localconfig.vdf"), r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "10" { "Playtime" "90" } } } } } }"#).unwrap();
        std::fs::create_dir_all(root.join("appcache/librarycache/10")).unwrap();
        std::fs::create_dir_all(root.join("appcache/librarycache/12")).unwrap();
        std::fs::write(root.join("appcache/appinfo.vdf"), appinfo_v28(&[(10, "game", "Hades"), (12, "game", "Theirs")])).unwrap();
        match read(&env(&home), None) {
            LocalRead::Found { games, .. } => assert_eq!(games.iter().map(|g| g.appid).collect::<Vec<_>>(), [10]),
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    fn shortcuts_vdf(rows: &[(i32, &str, &str)]) -> Vec<u8> {
        let mut out = b"\0shortcuts\0".to_vec();
        for (i, (appid, name, exe)) in rows.iter().enumerate() {
            out.extend(format!("\0{i}\0").as_bytes());
            out.extend(b"\x02appid\0");
            out.extend(appid.to_le_bytes());
            out.extend(format!("\x01AppName\0{name}\0\x01Exe\0\"{exe}\"\0\x01StartDir\0\"/games\"\0").as_bytes());
            out.push(8);
        }
        out.extend([8, 8]);
        out
    }

    #[test]
    fn the_picked_accounts_non_steam_games_come_with_steams_play_time() {
        let home = tmp("shortcuts");
        let root = steam(&home, true);
        let cfg = root.join("userdata/39734273/config");
        std::fs::create_dir_all(&cfg).unwrap();
        assert!(read_shortcuts(&env(&home), None, None).is_empty(), "no shortcuts.vdf: nothing");
        std::fs::write(cfg.join("shortcuts.vdf"), shortcuts_vdf(&[(-100, "Celeste", "/games/celeste"), (-200, "RetroArch", "/usr/bin/retroarch")])).unwrap();
        let id = (-100i32) as u32;
        std::fs::write(cfg.join("localconfig.vdf"), format!(r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{id}" {{ "Playtime" "42" }} }} }} }} }} }}"#)).unwrap();
        let found = read_shortcuts(&env(&home), None, None);
        let shown: Vec<_> = found.iter().map(|s| (s.shortcut.name.as_str(), s.shortcut.exe.as_str(), s.minutes)).collect();
        assert_eq!(shown, [("Celeste", "/games/celeste", 42), ("RetroArch", "/usr/bin/retroarch", 0)]);
        assert_eq!(read_shortcuts(&env(&home), Some("76561198000000001"), None).len(), 2);
        assert!(read_shortcuts(&env(&home), Some("76561198000000009"), None).is_empty(), "an account not on this PC reads no other account's shortcuts");
        std::fs::write(cfg.join("shortcuts.vdf"), b"not a shortcuts file").unwrap();
        assert!(read_shortcuts(&env(&home), None, None).is_empty(), "a damaged file reads as none");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn no_steam_no_account_and_an_unknown_format_each_say_so() {
        let none = tmp("none");
        assert_eq!(read(&env(&none), None), LocalRead::NotInstalled);
        let home = tmp("noacct");
        steam(&home, false);
        assert_eq!(read(&env(&home), None), LocalRead::NoAccount);
        let root = steam(&home, true);
        assert_eq!(read(&env(&home), None), LocalRead::Unreadable, "no localconfig");
        let cfg = root.join("userdata/39734273/config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("localconfig.vdf"), "x").unwrap();
        std::fs::create_dir_all(root.join("appcache")).unwrap();
        std::fs::write(root.join("appcache/appinfo.vdf"), [0xde, 0xad, 0xbe, 0xef, 0, 0, 0, 0]).unwrap();
        assert_eq!(read(&env(&home), None), LocalRead::Unreadable, "unknown appinfo version");
        for d in [none, home] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn row(name: &str, minutes: i64) -> crate::repo::OwnedGame {
        crate::repo::OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None }
    }

    fn local(appid: u32, name: &str, minutes: u64) -> LocalGame {
        LocalGame { appid, name: name.into(), minutes, last_played: None }
    }

    #[test]
    fn a_local_game_the_key_does_not_list_is_added_as_family_shared_and_a_listed_one_keeps_the_keys_minutes() {
        let mut games = std::collections::HashMap::from([("10".to_string(), row("Mine", 60))]);
        let family = family_shared(&[local(10, "Mine", 90), local(20, "Hers", 30)], &Default::default(), &Default::default(), &mut games);
        assert_eq!(family, ["20".to_string()].into());
        assert_eq!((games["10"].playtime_minutes, games["20"].playtime_minutes), (60, 30));
    }

    #[test]
    fn with_no_local_read_the_games_already_marked_shared_are_kept() {
        let saved = std::collections::HashMap::from([("20".to_string(), row("Hers", 30)), ("30".to_string(), row("Gone", 5))]);
        let mut games = std::collections::HashMap::from([("10".to_string(), row("Mine", 60))]);
        let family = family_shared(&[], &["20".to_string()].into(), &saved, &mut games);
        assert_eq!(family, ["20".to_string()].into());
        assert!(games.contains_key("20") && !games.contains_key("30"));
    }

    #[test]
    fn the_shared_mark_is_stored_per_row_and_set_replaces_it() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let games = std::collections::HashMap::from([("10".to_string(), row("A", 1)), ("20".to_string(), row("B", 2))]);
        crate::repo::replace_owned_games(&conn, "acct", &games).unwrap();
        assert!(crate::repo::load_family_shared(&conn, "acct").unwrap().is_empty());
        crate::repo::set_family_shared(&conn, "acct", &["20".to_string()].into()).unwrap();
        assert_eq!(crate::repo::load_family_shared(&conn, "acct").unwrap(), ["20".to_string()].into());
        crate::repo::set_family_shared(&conn, "acct", &["10".to_string()].into()).unwrap();
        assert_eq!(crate::repo::load_family_shared(&conn, "acct").unwrap(), ["10".to_string()].into());
    }
}
