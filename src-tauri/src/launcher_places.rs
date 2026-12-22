//! Local launchers (Heroic, Lutris, Bottles, Faugus Launcher): every place each launcher keeps its
//! records, the person's switch and chosen folder per launcher, and the Settings rows that show
//! them. The installed-games scan reads all four through `discover`, while the watcher's launcher
//! check reads Heroic and Lutris through `enabled_games`. See src-tauri/README.md "Launchers on
//! this computer".

use crate::ipc::IpcResult;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use moth_core::installed::launchers::{self, Launcher, LauncherIn, LaunchersView, Place};
use moth_core::installed::locations::{locations, PathEnv};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::launchers::DiscoveredGame;
use crate::undo::{UndoEntry, UndoStore};

/// One launcher's switch and chosen folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherPref {
    pub enabled: bool,
    pub folder: Option<String>,
}

impl Default for LauncherPref {
    fn default() -> Self {
        LauncherPref { enabled: true, folder: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherPrefs {
    pub heroic: LauncherPref,
    pub lutris: LauncherPref,
    pub bottles: LauncherPref,
    pub faugus: LauncherPref,
}

impl LauncherPrefs {
    pub fn get(&self, launcher: Launcher) -> &LauncherPref {
        match launcher {
            Launcher::Heroic => &self.heroic,
            Launcher::Lutris => &self.lutris,
            Launcher::Bottles => &self.bottles,
            Launcher::Faugus => &self.faugus,
        }
    }
}

pub fn load_one(conn: &Connection, launcher: Launcher) -> rusqlite::Result<LauncherPref> {
    let row = conn
        .query_row("SELECT enabled, folder FROM launcher_prefs WHERE launcher = ?1", [launcher.id()], |r| Ok(LauncherPref { enabled: r.get(0)?, folder: r.get(1)? }))
        .optional()?;
    Ok(row.unwrap_or_default())
}

pub fn load(conn: &Connection) -> rusqlite::Result<LauncherPrefs> {
    Ok(LauncherPrefs {
        heroic: load_one(conn, Launcher::Heroic)?,
        lutris: load_one(conn, Launcher::Lutris)?,
        bottles: load_one(conn, Launcher::Bottles)?,
        faugus: load_one(conn, Launcher::Faugus)?,
    })
}

/// Writes one launcher's preference; the default (on, no folder) leaves no row behind.
pub fn save(conn: &Connection, launcher: Launcher, pref: &LauncherPref) -> rusqlite::Result<()> {
    if *pref == LauncherPref::default() {
        conn.execute("DELETE FROM launcher_prefs WHERE launcher = ?1", [launcher.id()])?;
    } else {
        conn.execute(
            "INSERT INTO launcher_prefs (launcher, enabled, folder) VALUES (?1, ?2, ?3)
             ON CONFLICT(launcher) DO UPDATE SET enabled = excluded.enabled, folder = excluded.folder",
            params![launcher.id(), pref.enabled, pref.folder],
        )?;
    }
    Ok(())
}

fn record_in(launcher: Launcher, folder: &str) -> PathBuf {
    match launcher {
        Launcher::Heroic | Launcher::Bottles => PathBuf::from(folder),
        Launcher::Lutris => Path::new(folder).join("pga.db"),
        Launcher::Faugus => Path::new(folder).join("games.json"),
    }
}

pub fn places(paths: &PathEnv, pref: &LauncherPref, launcher: Launcher) -> Vec<PathBuf> {
    let loc = locations(paths);
    let usual = match launcher {
        Launcher::Heroic => loc.heroic,
        Launcher::Lutris => loc.lutris_dbs,
        Launcher::Bottles => loc.bottles,
        Launcher::Faugus => loc.faugus,
    };
    let chosen = pref.folder.as_deref().map(|f| record_in(launcher, f));
    let mut seen = HashSet::new();
    usual
        .into_iter()
        .map(PathBuf::from)
        .chain(chosen)
        .filter(|p| match launcher {
            Launcher::Heroic => p.is_dir(),
            Launcher::Lutris | Launcher::Faugus => p.is_file(),
            Launcher::Bottles => p.join("library.yml").is_file() || p.join("bottles").is_dir(),
        })
        .filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .collect()
}

pub fn read_place_checked(launcher: Launcher, place: &Path, exclude: &[String]) -> Option<Vec<DiscoveredGame>> {
    match launcher {
        Launcher::Heroic => crate::launchers::read_heroic_games_checked(place),
        Launcher::Lutris => crate::launchers::read_lutris_games(place, exclude)
            .map_err(|e| log::debug!("lutris database not readable at {}: {e}", place.display()))
            .ok(),
        Launcher::Bottles => crate::launchers::read_bottles_games(place),
        Launcher::Faugus => crate::launchers::read_faugus_games(place),
    }
}

pub struct Found {
    pub launcher: Launcher,
    pub place: PathBuf,
    pub games: Vec<DiscoveredGame>,
    /// The place was read without error; false keeps the installs it showed before.
    pub read_ok: bool,
}

/// Every launcher place and its games; switched-off launchers are left out unless `all`.
pub fn discover(paths: &PathEnv, prefs: &LauncherPrefs, exclude: &[String], all: bool) -> Vec<Found> {
    Launcher::ALL
        .into_iter()
        .filter(|l| all || prefs.get(*l).enabled)
        .flat_map(|launcher| places(paths, prefs.get(launcher), launcher).into_iter().map(move |place| (launcher, place)))
        .map(|(launcher, place)| {
            let read = read_place_checked(launcher, &place, exclude);
            Found { launcher, read_ok: read.is_some(), games: read.unwrap_or_default(), place }
        })
        .collect()
}

/// The games of Heroic and Lutris when switched on, for the watcher's launcher check.
/// Bottles and Faugus match existing owned/local games during the installed scan rather than creating `local:*` entries.
pub fn enabled_games(paths: &PathEnv, prefs: &LauncherPrefs, exclude: &[String]) -> Vec<DiscoveredGame> {
    discover(paths, prefs, exclude, false)
        .into_iter()
        .filter(|f| matches!(f.launcher, Launcher::Heroic | Launcher::Lutris))
        .flat_map(|f| f.games)
        .collect()
}

fn text(p: &Path) -> String {
    crate::installed_scan::strip_verbatim(&p.to_string_lossy())
}

pub fn view_from(lang: moth_core::i18n::Lang, paths: &PathEnv, prefs: &LauncherPrefs, exclude: &[String]) -> LaunchersView {
    let found = discover(paths, prefs, exclude, true);
    let inputs: Vec<LauncherIn> = Launcher::ALL
        .into_iter()
        .map(|launcher| LauncherIn {
            launcher,
            places: found.iter().filter(|f| f.launcher == launcher).map(|f| Place { path: text(&f.place), games: u32::try_from(f.games.len()).unwrap_or(u32::MAX) }).collect(),
            enabled: prefs.get(launcher).enabled,
            chosen: prefs.get(launcher).folder.clone(),
        })
        .collect();
    launchers::view(lang, &inputs)
}

fn exclude(state: &AppState) -> Vec<String> {
    crate::bridge::read_epic_wine_prefix(&state.repo_root).ok().flatten().into_iter().collect()
}

fn paths() -> PathEnv {
    crate::installed_scan::Env::from_process(None, vec![]).paths
}

fn view(conn: &Connection, state: &AppState) -> Result<LaunchersView, String> {
    Ok(view_from(crate::repo::language(conn), &paths(), &load(conn).map_err(|e| e.to_string())?, &exclude(state)))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LaunchersChange {
    pub view: LaunchersView,
    pub toast: Option<String>,
    pub undo: Option<String>,
}

fn launcher_of(id: &str) -> Result<Launcher, String> {
    Launcher::from_id(id).ok_or_else(|| format!("unknown launcher: {id}"))
}

/// Saves a launcher's new preference, keeps the old one for Undo and rescans.
fn change(app: &AppHandle, launcher: Launcher, edit: impl FnOnce(&mut LauncherPref), toast: impl FnOnce(moth_core::i18n::Lang, &LauncherPref) -> String) -> Result<LaunchersChange, String> {
    let state = app.state::<AppState>();
    let conn = state.open()?;
    let before = load_one(&conn, launcher).map_err(|e| e.to_string())?;
    let mut after = before.clone();
    edit(&mut after);
    save(&conn, launcher, &after).map_err(|e| e.to_string())?;
    let undo = app.state::<UndoStore>().push(UndoEntry::LauncherPref { launcher: launcher.id().into(), enabled: before.enabled, folder: before.folder });
    crate::installed_run::request(app, crate::installed_run::Trigger::Manual);
    Ok(LaunchersChange { view: view(&conn, &state)?, toast: Some(toast(crate::repo::language(&conn), &after)), undo: Some(undo) })
}

/// Undo: puts a launcher's switch and folder back.
pub fn restore(conn: &Connection, id: &str, enabled: bool, folder: Option<String>) -> anyhow::Result<()> {
    let launcher = Launcher::from_id(id).ok_or_else(|| anyhow::anyhow!("unknown launcher: {id}"))?;
    Ok(save(conn, launcher, &LauncherPref { enabled, folder })?)
}

#[tauri::command(async)]
pub fn get_launchers(state: State<AppState>) -> IpcResult<LaunchersView> {
    Ok(view(&state.open()?, &state)?)
}

#[tauri::command(async)]
pub fn set_launcher_use(app: AppHandle, id: String, on: bool) -> IpcResult<LaunchersChange> {
    let launcher = launcher_of(&id)?;
    Ok(change(&app, launcher, |p| p.enabled = on, |lang, p| launchers::use_toast(lang, launcher, p.enabled))?)
}

/// A chosen folder, resolved and checked like a game folder, that must hold this launcher's records.
pub fn check_launcher_folder(lang: moth_core::i18n::Lang, launcher: Launcher, chosen: &Path) -> Result<String, String> {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok();
    let resolved = crate::installed_scan::check_folder(chosen, home.as_deref()).map_err(|p| p.message_in(lang))?;
    let children: Vec<String> = std::fs::read_dir(&resolved).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    if !launchers::looks_like(launcher, &children) {
        return Err(launchers::not_its_folder(lang, launcher));
    }
    Ok(resolved)
}

/// Opens the native folder dialog (the page never supplies a path) and remembers the folder.
#[tauri::command]
pub async fn choose_launcher_folder(app: AppHandle, id: String) -> IpcResult<LaunchersChange> {
    let launcher = launcher_of(&id)?;
    let Some(picked) = crate::platform::pick_folder(&app) else {
        let state = app.state::<AppState>();
        return Ok(LaunchersChange { view: view(&state.open()?, &state)?, toast: None, undo: None });
    };
    let folder = check_launcher_folder(crate::steam_login_window::app_lang(&app), launcher, &picked.into_path().map_err(|e| e.to_string())?)?;
    Ok(change(&app, launcher, |p| p.folder = Some(folder.clone()), |lang, p| launchers::folder_toast(lang, launcher, p.folder.as_deref()))?)
}

#[tauri::command]
pub async fn forget_launcher_folder(app: tauri::AppHandle, id: String) -> IpcResult<LaunchersChange> {
    crate::writer::run(&app, "forget_launcher_folder", move |app| forget_launcher_folder_now(app.clone(), id)).await
}

pub fn forget_launcher_folder_now(app: AppHandle, id: String) -> Result<LaunchersChange, String> {
    let launcher = launcher_of(&id)?;
    change(&app, launcher, |p| p.folder = None, |lang, _| launchers::folder_toast(lang, launcher, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::launch::Os;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-launcher-places-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env(home: &Path, vars: &[(&str, &str)]) -> PathEnv {
        PathEnv { os: Os::Linux, home: Some(home.to_string_lossy().into_owned()), vars: vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }

    fn heroic_gog(dir: &Path, id: &str) {
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::write(dir.join("gog_store/installed.json"), format!(r#"{{"installed":[{{"appName":"{id}","install_path":"/g/{id}","executable":""}}]}}"#)).unwrap();
    }

    #[test]
    fn every_heroic_install_is_read_native_flatpak_xdg_and_a_chosen_folder() {
        let home = temp("every");
        heroic_gog(&home.join(".config/heroic"), "1");
        heroic_gog(&home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"), "2");
        heroic_gog(&home.join("xdg/heroic"), "3");
        heroic_gog(&home.join("portable/heroic"), "4");
        let paths = env(&home, &[("XDG_CONFIG_HOME", &home.join("xdg").to_string_lossy())]);
        let prefs = LauncherPrefs { heroic: LauncherPref { enabled: true, folder: Some(home.join("portable/heroic").to_string_lossy().into_owned()) }, ..Default::default() };
        let mut ids: Vec<String> = enabled_games(&paths, &prefs, &[]).into_iter().map(|g| g.appid).collect();
        ids.sort();
        assert_eq!(ids, ["gog:1", "gog:2", "gog:3", "gog:4"]);
        let off = LauncherPrefs { heroic: LauncherPref { enabled: false, folder: None }, ..Default::default() };
        assert!(enabled_games(&paths, &off, &[]).is_empty(), "a switched-off launcher's games are left alone");
        let view = view_from(moth_core::i18n::Lang::English, &paths, &off, &[]);
        assert_eq!(view.rows[0].status, "Found in 3 places · 3 games", "the row still says what is there");
        assert!(!view.rows[0].on);
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn the_same_folder_twice_is_read_once() {
        let home = temp("once");
        heroic_gog(&home.join(".config/heroic"), "1");
        let paths = env(&home, &[("XDG_CONFIG_HOME", &home.join(".config").to_string_lossy())]);
        let prefs = LauncherPrefs { heroic: LauncherPref { enabled: true, folder: Some(home.join(".config/heroic").to_string_lossy().into_owned()) }, ..Default::default() };
        assert_eq!(places(&paths, &prefs.heroic, Launcher::Heroic).len(), 1);
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn prefs_round_trip_and_the_default_leaves_no_row() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        assert_eq!(load(&conn).unwrap(), LauncherPrefs::default());
        let pref = LauncherPref { enabled: false, folder: Some("/mnt/lutris".into()) };
        save(&conn, Launcher::Lutris, &pref).unwrap();
        assert_eq!(load(&conn).unwrap().lutris, pref);
        restore(&conn, "lutris", true, None).unwrap();
        let rows: i64 = conn.query_row("SELECT COUNT(*) FROM launcher_prefs", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn a_chosen_folder_must_hold_the_launchers_records() {
        let dir = temp("check");
        let lutris = dir.join("lutris");
        std::fs::create_dir_all(&lutris).unwrap();
        assert!(check_launcher_folder(moth_core::i18n::Lang::English, Launcher::Lutris, &lutris).unwrap_err().contains("pga.db"));
        std::fs::write(lutris.join("pga.db"), b"").unwrap();
        assert!(check_launcher_folder(moth_core::i18n::Lang::English, Launcher::Lutris, &lutris).is_ok());
        assert!(check_launcher_folder(moth_core::i18n::Lang::English, Launcher::Heroic, &lutris).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn enabled_games_excludes_bottles_and_faugus_while_discover_reads_them() {
        let home = temp("bf-filter");
        let faugus = home.join(".config/faugus-launcher");
        std::fs::create_dir_all(&faugus).unwrap();
        std::fs::write(faugus.join("games.json"), r#"[{"gameid":"hades","title":"Hades","path":"/games/Hades.exe"}]"#).unwrap();
        let paths = env(&home, &[]);
        let prefs = LauncherPrefs::default();
        assert!(enabled_games(&paths, &prefs, &[]).is_empty(), "Faugus games must not pollute watcher local_games");
        let found = discover(&paths, &prefs, &[], false);
        assert!(found.iter().any(|f| f.launcher == Launcher::Faugus && f.games.len() == 1));
        std::fs::remove_dir_all(home).ok();
    }
}
