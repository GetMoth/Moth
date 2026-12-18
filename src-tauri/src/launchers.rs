use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use rusqlite::{Connection, OpenFlags};

pub struct DiscoveredGame {
    pub appid: String,
    pub name: String,
    pub directory: Option<String>,
    pub executable: Option<String>,
    pub installed_via: Option<moth_core::launch::InstalledVia>,
}

pub fn resolve_appid(service: Option<&str>, service_id: Option<&str>, slug: &str) -> String {
    match (service, service_id) {
        (Some("gog"), Some(id)) if !id.is_empty() => format!("gog:{id}"),
        (Some("epic") | Some("egs"), Some(id)) if !id.is_empty() => format!("epic:{id}"),
        (Some("steam"), Some(id)) if !id.is_empty() => id.to_string(),
        _ => format!("local:{slug}"),
    }
}

pub fn read_bottles_games(base: &Path) -> Option<Vec<DiscoveredGame>> {
    let files = crate::launcher_imports::read_bottles_folder(base)
        .map_err(|e| log::debug!("bottles folder not readable at {}: {e}", base.display()))
        .ok()?;
    let base_text = base.to_string_lossy();
    let games = moth_core::installed::bottles::games(&files, &base_text)
        .into_iter()
        .map(|g| DiscoveredGame {
            appid: format!("local:bottles-{}", g.id),
            name: g.name,
            directory: g.directory,
            executable: g.executable,
            installed_via: None,
        })
        .collect();
    Some(games)
}

pub fn read_faugus_games(games_json: &Path) -> Option<Vec<DiscoveredGame>> {
    let text = crate::bounded::read_file_text(games_json, crate::bounded::LAUNCHER_FILE)
        .map_err(|e| log::debug!("faugus games.json not readable at {}: {e}", games_json.display()))
        .ok()?;
    let games = moth_core::installed::faugus::games(&text)?
        .into_iter()
        .map(|g| DiscoveredGame {
            appid: format!("local:faugus-{}", g.id),
            name: g.name,
            directory: g.directory,
            executable: g.executable,
            installed_via: None,
        })
        .collect();
    Some(games)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(PathBuf::from)
}

pub fn default_heroic_config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".config/heroic"))
}

fn same_dir(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

pub fn read_lutris_games(pga_db_path: &Path, exclude_dirs: &[String]) -> Result<Vec<DiscoveredGame>> {
    if !pga_db_path.exists() {
        return Ok(vec![]);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(crate::installed_scan::sqlite_uri(pga_db_path), flags)?;
    let mut stmt = conn.prepare("SELECT name, slug, executable, directory, service, service_id FROM games WHERE installed = 1")?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
        ))
    })?;

    let mut games = Vec::new();
    for row in rows {
        let (name, slug, executable, directory, service, service_id) = row?;
        let (Some(name), Some(slug)) = (name, slug) else { continue };
        if let Some(dir) = &directory {
            if exclude_dirs.iter().any(|ex| same_dir(ex, dir)) {
                continue;
            }
        }
        let appid = resolve_appid(service.as_deref(), service_id.as_deref(), &slug);
        let installed_via = Some(moth_core::launch::InstalledVia::Lutris(slug));
        games.push(DiscoveredGame { appid, name, directory, executable, installed_via });
    }
    Ok(games)
}

/// Lutris's own play time per installed game, in minutes, keyed like `read_lutris_games`. Empty when the
/// database is missing or has no `games.playtime` column; a value that is not a positive number of hours is skipped.
pub fn read_lutris_playtime(pga_db_path: &Path) -> HashMap<String, f64> {
    let read = || -> rusqlite::Result<HashMap<String, f64>> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(crate::installed_scan::sqlite_uri(pga_db_path), flags)?;
        let mut stmt = conn.prepare("SELECT slug, service, service_id, playtime FROM games WHERE installed = 1 AND typeof(playtime) IN ('real', 'integer') AND playtime > 0")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, f64>(3)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (Some(slug), service, service_id, hours) = row? else { continue };
            if moth_core::data_io::hours_ok(hours) {
                let minutes = out.entry(resolve_appid(service.as_deref(), service_id.as_deref(), &slug)).or_insert(0.0_f64);
                *minutes = minutes.max(hours * 60.0);
            }
        }
        Ok(out)
    };
    if !pga_db_path.is_file() {
        return HashMap::new();
    }
    read().unwrap_or_else(|e| {
        log::debug!("lutris play time not read at {}: {e}", pga_db_path.display());
        HashMap::new()
    })
}

/// Heroic's own play time per game it installed, in minutes, from `store/timestamp.json` of one Heroic folder, keyed
/// like `games` (Heroic's app name to the game's appid). A missing, over-cap or damaged file gives nothing.
pub fn read_heroic_playtime(heroic_config_dir: &Path, games: &[DiscoveredGame]) -> HashMap<String, f64> {
    let Ok(text) = crate::bounded::read_file_text(&heroic_config_dir.join("store").join("timestamp.json"), crate::bounded::LAUNCHER_FILE) else { return HashMap::new() };
    let minutes = moth_core::installed::heroic::play_minutes(&text);
    games
        .iter()
        .filter_map(|g| match &g.installed_via {
            Some(moth_core::launch::InstalledVia::Heroic { app_name, .. }) => Some((g.appid.clone(), *minutes.get(app_name)? as f64)),
            _ => None,
        })
        .filter(|(_, m)| *m > 0.0 && moth_core::data_io::hours_ok(m / 60.0))
        .collect()
}

/// Heroic's `installed.json` records carry no `title`; the display name lives in the separate
/// `store_cache/*_library.json` catalogue, keyed by the same id. See src-tauri/README.md.
pub fn heroic_titles(heroic_config_dir: &Path, library_file: &str) -> HashMap<String, String> {
    let path = heroic_config_dir.join("store_cache").join(library_file);
    let Ok(text) = crate::bounded::read_file_text(&path, crate::bounded::LIBRARY) else { return HashMap::new() };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else { return HashMap::new() };
    let games = doc.get("games").and_then(|g| g.as_array()).or_else(|| doc.as_array());
    let Some(games) = games else { return HashMap::new() };
    games
        .iter()
        .filter_map(|g| {
            let id = g.get("app_name").or_else(|| g.get("appName"))?.as_str()?;
            let title = g.get("title")?.as_str()?.trim();
            (!title.is_empty()).then(|| (id.to_string(), title.to_string()))
        })
        .collect()
}

fn heroic_entry(v: &serde_json::Value, id_field: &str, appid_prefix: &str, runner: &str, titles: &HashMap<String, String>) -> Option<DiscoveredGame> {
    let id = v.get(id_field)?.as_str()?.to_string();
    let name = v
        .get("title")
        .and_then(|t| t.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
        .or_else(|| titles.get(&id).cloned())
        .unwrap_or_else(|| id.clone());
    let executable = v.get("executable").and_then(|e| e.as_str()).map(str::trim).filter(|e| !e.is_empty()).map(String::from);
    let directory = v.get("install_path").and_then(|p| p.as_str()).map(String::from);
    let installed_via = Some(moth_core::launch::InstalledVia::Heroic { runner: runner.to_string(), app_name: id.clone() });
    Some(DiscoveredGame { appid: format!("{appid_prefix}:{id}"), name, directory, executable, installed_via })
}

pub fn read_heroic_epic_games(heroic_config_dir: &Path) -> Result<Vec<DiscoveredGame>> {
    let path = heroic_config_dir.join("legendaryConfig").join("legendary").join("installed.json");
    let Some(text) = record_text(&path, crate::bounded::LAUNCHER_FILE)? else { return Ok(vec![]) };
    let doc: serde_json::Value = serde_json::from_str(&text)?;
    let Some(obj) = doc.as_object() else { return Ok(vec![]) };
    let titles = heroic_titles(heroic_config_dir, "legendary_library.json");
    Ok(obj.values().filter_map(|v| heroic_entry(v, "app_name", "epic", "legendary", &titles)).collect())
}

pub fn read_heroic_gog_games(heroic_config_dir: &Path) -> Result<Vec<DiscoveredGame>> {
    let path = heroic_config_dir.join("gog_store").join("installed.json");
    let Some(text) = record_text(&path, crate::bounded::LAUNCHER_FILE)? else { return Ok(vec![]) };
    let doc: serde_json::Value = serde_json::from_str(&text)?;
    let arr = doc.get("installed").and_then(|v| v.as_array()).or_else(|| doc.as_array());
    let Some(arr) = arr else { return Ok(vec![]) };
    let titles = heroic_titles(heroic_config_dir, "gog_library.json");
    Ok(arr.iter().filter_map(|v| heroic_entry(v, "appName", "gog", "gog", &titles)).collect())
}

fn heroic_app_game(app: moth_core::installed::heroic::HeroicApp) -> DiscoveredGame {
    let appid = format!("local:{}", crate::commands::legacy_slugify(&app.title));
    let installed_via = Some(moth_core::launch::InstalledVia::Heroic { runner: app.runner.to_string(), app_name: app.app_name });
    DiscoveredGame { appid, name: app.title, directory: app.folder, executable: app.program, installed_via }
}

/// A Heroic record file's text, `None` only when the file is not there; one that is there but over `cap`,
/// unreadable, not UTF-8 or not JSON (Heroic rewriting it), or that cannot be looked up (a folder on the
/// way without search permission, a link to nothing), is an error, not "nothing installed".
fn record_text(path: &Path, cap: u64) -> Result<Option<String>> {
    match crate::bounded::read_file_text(path, cap) {
        Ok(text) => {
            serde_json::from_str::<serde::de::IgnoredAny>(&text)?;
            Ok(Some(text))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && absent(path) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// True when nothing is at `path`: neither it nor any folder above it is a link to nothing, and none
/// of them failed to be looked up for another reason.
fn absent(path: &Path) -> bool {
    path.ancestors().filter(|p| !p.as_os_str().is_empty()).all(|p| match std::fs::symlink_metadata(p) {
        Ok(m) => !m.file_type().is_symlink() || std::fs::metadata(p).is_ok(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    })
}

/// Amazon games Heroic installed (`nile_config/nile/`). Amazon has no store namespace in Moth, so
/// they are `local:` games named as in Heroic. The name is also the appid (`local:<slug>`), so a
/// `library.json` that is there but cannot be read makes the read fail: names that fell back to the
/// product id would be other games.
pub fn read_heroic_amazon_games(heroic_config_dir: &Path) -> Result<Vec<DiscoveredGame>> {
    let nile = heroic_config_dir.join("nile_config").join("nile");
    let Some(installed) = record_text(&nile.join("installed.json"), crate::bounded::LAUNCHER_FILE)? else { return Ok(vec![]) };
    let library = record_text(&nile.join("library.json"), crate::bounded::LIBRARY)?;
    Ok(moth_core::installed::heroic::amazon(&installed, library.as_deref()).into_iter().map(heroic_app_game).collect())
}

/// Programs added to Heroic by hand (`sideload_apps/library.json`), as `local:` games.
pub fn read_heroic_sideload_games(heroic_config_dir: &Path) -> Result<Vec<DiscoveredGame>> {
    let Some(text) = record_text(&heroic_config_dir.join("sideload_apps").join("library.json"), crate::bounded::LAUNCHER_FILE)? else { return Ok(vec![]) };
    Ok(moth_core::installed::heroic::sideload(&text).into_iter().map(heroic_app_game).collect())
}

type HeroicReader = fn(&Path) -> Result<Vec<DiscoveredGame>>;

fn heroic_readers() -> [HeroicReader; 4] {
    [read_heroic_epic_games, read_heroic_gog_games, read_heroic_amazon_games, read_heroic_sideload_games]
}

/// Everything one Heroic folder installed: Epic, GOG, Amazon and sideloaded games, or `None` when any
/// store file that exists couldn't be read or parsed (Heroic rewriting it, a half-written file): what
/// that read found is not the whole truth.
pub fn read_heroic_games_checked(heroic_config_dir: &Path) -> Option<Vec<DiscoveredGame>> {
    let mut games = Vec::new();
    for read in heroic_readers() {
        games.extend(read(heroic_config_dir).ok()?);
    }
    Some(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heroic_play_time_is_keyed_by_the_game_heroic_installed() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-played-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("store")).unwrap();
        std::fs::write(dir.join("store/timestamp.json"), r#"{"amzn1":{"totalPlayed":90,"lastPlayed":""},"side":{"totalPlayed":0},"gone":{"totalPlayed":30}}"#).unwrap();
        let game = |appid: &str, app_name: &str| DiscoveredGame { appid: appid.into(), name: appid.into(), directory: None, executable: None, installed_via: Some(moth_core::launch::InstalledVia::Heroic { runner: "nile".into(), app_name: app_name.into() }) };
        let lutris = DiscoveredGame { installed_via: Some(moth_core::launch::InstalledVia::Lutris("gone".into())), ..game("local:gone", "gone") };
        let played = read_heroic_playtime(&dir, &[game("local:amazon-game", "amzn1"), game("local:side", "side"), lutris]);
        assert_eq!(played, HashMap::from([("local:amazon-game".to_string(), 90.0)]));
        assert!(read_heroic_playtime(&dir.join("missing"), &[game("local:amazon-game", "amzn1")]).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn resolve_appid_gog_uses_service_id() {
        assert_eq!(resolve_appid(Some("gog"), Some("1429058266"), "quasimorph"), "gog:1429058266");
    }

    #[test]
    fn resolve_appid_steam_uses_bare_id() {
        assert_eq!(resolve_appid(Some("steam"), Some("2001120"), "split-fiction"), "2001120");
    }

    #[test]
    fn resolve_appid_epic_or_egs_uses_epic_namespace() {
        assert_eq!(resolve_appid(Some("epic"), Some("abc"), "slug"), "epic:abc");
        assert_eq!(resolve_appid(Some("egs"), Some("abc"), "slug"), "epic:abc");
    }

    #[test]
    fn resolve_appid_no_service_falls_back_to_local_slug() {
        assert_eq!(resolve_appid(None, None, "chaos-zero-nightmare--1"), "local:chaos-zero-nightmare--1");
    }

    #[test]
    fn resolve_appid_service_without_id_falls_back_to_local() {
        assert_eq!(resolve_appid(Some("gog"), None, "quasimorph"), "local:quasimorph");
    }

    #[test]
    fn heroic_gog_name_comes_from_the_library_catalogue() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-title-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::create_dir_all(dir.join("store_cache")).unwrap();
        std::fs::write(
            dir.join("gog_store").join("installed.json"),
            r#"{"installed":[{"appName":"1084933262","install_path":"/games/heroic/CoreKeeper","executable":"","platform":"windows"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("store_cache").join("gog_library.json"),
            r#"{"games":[{"app_name":"1084933262","title":"Core Keeper","is_installed":false}],"__timestamp":0}"#,
        )
        .unwrap();
        let games = read_heroic_gog_games(&dir).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].appid, "gog:1084933262");
        assert_eq!(games[0].name, "Core Keeper");
        assert_eq!(games[0].executable, None, "empty executable must not suppress the directory fallback");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn heroic_gog_name_falls_back_to_the_id_when_no_catalogue_exists() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-notitle-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::write(
            dir.join("gog_store").join("installed.json"),
            r#"{"installed":[{"appName":"999","install_path":"/games/heroic/X","executable":""}]}"#,
        )
        .unwrap();
        let games = read_heroic_gog_games(&dir).unwrap();
        assert_eq!(games[0].name, "999");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_heroic_file_over_its_cap_makes_the_folder_read_unknown_and_a_missing_one_does_not() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-cap-{}", uuid::Uuid::new_v4()));
        let nile = dir.join("nile_config").join("nile");
        std::fs::create_dir_all(&nile).unwrap();
        assert_eq!(read_heroic_games_checked(&dir).map(|g| g.len()), Some(0), "no files: nothing installed, read whole");
        std::fs::write(nile.join("installed.json"), " ".repeat(crate::bounded::LAUNCHER_FILE as usize + 1)).unwrap();
        let Err(err) = read_heroic_amazon_games(&dir) else { panic!("an over-cap file is an error") };
        assert_eq!(err.to_string(), "installed.json is larger than 4 MB");
        assert!(read_heroic_games_checked(&dir).is_none(), "an over-cap file is not the whole truth");
        std::fs::write(nile.join("installed.json"), "[]").unwrap();
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::write(dir.join("gog_store").join("installed.json"), " ".repeat(crate::bounded::LAUNCHER_FILE as usize + 1)).unwrap();
        assert!(read_heroic_gog_games(&dir).is_err());
        assert!(read_heroic_games_checked(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_half_written_amazon_or_sideload_record_makes_the_folder_read_unknown_not_empty() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-cut-{}", uuid::Uuid::new_v4()));
        let nile = dir.join("nile_config").join("nile");
        let sideload = dir.join("sideload_apps");
        std::fs::create_dir_all(&nile).unwrap();
        std::fs::create_dir_all(&sideload).unwrap();
        for cut in ["", r#"[{"id":"amzn1.adg.product.9","path":"/g/am"#] {
            std::fs::write(nile.join("installed.json"), cut).unwrap();
            assert!(read_heroic_amazon_games(&dir).is_err(), "{cut:?}");
            assert!(read_heroic_games_checked(&dir).is_none(), "{cut:?}: not the whole truth");
        }
        std::fs::write(nile.join("installed.json"), [0xff, 0xfe, b'[', b']']).unwrap();
        assert!(read_heroic_games_checked(&dir).is_none(), "not UTF-8");
        std::fs::write(nile.join("installed.json"), r#"[{"id":"amzn1.adg.product.9","path":"/g/amazon/Quell"}]"#).unwrap();
        let ids = |dir: &Path| read_heroic_games_checked(dir).map(|g| g.into_iter().map(|g| g.appid).collect::<Vec<_>>());
        assert_eq!(ids(&dir), Some(vec!["local:amzn1-adg-product-9".to_string()]), "no catalogue: named by its id, as before");
        std::fs::write(nile.join("library.json"), r#"[{"id":"e","product":{"id":"amzn1.adg.product.9","title":"Quell"}}]"#).unwrap();
        assert_eq!(ids(&dir), Some(vec!["local:quell".to_string()]));
        std::fs::write(nile.join("library.json"), r#"[{"id":"e","product":{"id":"amzn1.adg.pro"#).unwrap();
        assert_eq!(ids(&dir), None, "a half-written catalogue would rename the game to its id: unknown instead");
        std::fs::write(nile.join("library.json"), "[]").unwrap();
        std::fs::write(sideload.join("library.json"), r#"{"games":[{"app_name":"xY1","#).unwrap();
        assert!(read_heroic_sideload_games(&dir).is_err());
        assert!(read_heroic_games_checked(&dir).is_none());
        std::fs::write(sideload.join("library.json"), r#"{"games":[]}"#).unwrap();
        assert_eq!(ids(&dir), Some(vec!["local:amzn1-adg-product-9".to_string()]), "whole again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_heroic_record_that_cannot_be_looked_up_reads_unknown_and_a_missing_one_reads_empty() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("moth-heroic-lookup-{}", uuid::Uuid::new_v4()));
        let legendary = dir.join("legendaryConfig").join("legendary");
        let gog = dir.join("gog_store");
        std::fs::create_dir_all(&legendary).unwrap();
        std::fs::create_dir_all(&gog).unwrap();
        assert_eq!(read_heroic_games_checked(&dir).map(|g| g.len()), Some(0), "no record files: nothing installed");
        symlink(dir.join("nowhere.json"), gog.join("installed.json")).unwrap();
        assert!(read_heroic_gog_games(&dir).is_err(), "a link to nothing is not a missing file");
        assert!(read_heroic_games_checked(&dir).is_none());
        std::fs::remove_file(gog.join("installed.json")).unwrap();
        symlink(dir.join("gone"), dir.join("sideload_apps")).unwrap();
        assert!(read_heroic_sideload_games(&dir).is_err(), "a folder on the way that links to nothing");
        std::fs::remove_file(dir.join("sideload_apps")).unwrap();
        std::fs::write(legendary.join("installed.json"), r#"{"a":{"app_name":"a","title":"A","install_path":"/g/a"}}"#).unwrap();
        assert_eq!(read_heroic_epic_games(&dir).unwrap().len(), 1);
        std::fs::set_permissions(&legendary, std::fs::Permissions::from_mode(0o600)).unwrap();
        if std::fs::metadata(legendary.join("installed.json")).is_err() {
            assert!(read_heroic_epic_games(&dir).is_err(), "a folder without search permission hides the file, it does not empty it");
            assert!(read_heroic_games_checked(&dir).is_none());
        }
        std::fs::set_permissions(&legendary, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_file(legendary.join("installed.json")).unwrap();
        assert_eq!(read_heroic_games_checked(&dir).map(|g| g.len()), Some(0), "missing again: nothing installed");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn make_pga_db(dir: &Path) -> PathBuf {
        let db_path = dir.join("pga.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, sortname TEXT, slug TEXT, installer_slug TEXT,
             parent_slug TEXT, platform TEXT, runner TEXT, executable TEXT, directory TEXT, updated DATETIME,
             lastplayed INTEGER, installed INTEGER, installed_at INTEGER, year INTEGER, configpath TEXT,
             has_custom_banner INTEGER, has_custom_icon INTEGER, has_custom_coverart_big INTEGER, playtime REAL,
             service TEXT, service_id TEXT, discord_id TEXT)",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO games (name, slug, runner, executable, directory, installed, service, service_id) VALUES
             ('Chaos Zero Nightmare', 'chaos-zero-nightmare--1', 'wine', NULL, '/games/lutris/chaos-zero-nightmare--1', 1, NULL, NULL),
             ('Epic Games Store', 'epic-games-store', 'wine', NULL, '/games/lutris/epic-games-store', 1, NULL, NULL),
             ('Not Installed Game', 'not-installed', 'wine', NULL, '/games/lutris/not-installed', 0, NULL, NULL),
             ('Split Fiction', 'split-fiction', 'steam', NULL, NULL, 1, 'steam', '2001120'),
             ('Quasimorph', 'quasimorph', 'wine', NULL, '/games/lutris/gog/quasimorph', 1, 'gog', '1429058266')",
            [],
        )
        .unwrap();
        db_path
    }

    #[test]
    fn read_lutris_games_maps_real_schema_shape() {
        let dir = std::env::temp_dir().join(format!("moth-launchers-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = make_pga_db(&dir);

        let games = read_lutris_games(&db_path, &["/games/lutris/epic-games-store".to_string()]).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(games.len(), 3, "excludes the launcher wrapper entry and the not-installed row");
        let by_appid: std::collections::HashMap<&str, &DiscoveredGame> = games.iter().map(|g| (g.appid.as_str(), g)).collect();
        assert_eq!(by_appid["local:chaos-zero-nightmare--1"].directory.as_deref(), Some("/games/lutris/chaos-zero-nightmare--1"));
        assert_eq!(by_appid["2001120"].name, "Split Fiction");
        assert_eq!(by_appid["gog:1429058266"].directory.as_deref(), Some("/games/lutris/gog/quasimorph"));
    }

    #[test]
    fn reading_the_lutris_database_leaves_no_journal_files_beside_it() {
        let dir = std::env::temp_dir().join(format!("moth-launchers-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = make_pga_db(&dir);
        let before: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(read_lutris_games(&db_path, &[]).unwrap().len(), 4);
        let mut after: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        let mut before = before;
        before.sort();
        after.sort();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(before, after, "no -wal, -shm or -journal appeared");
        assert_eq!(after.len(), 1);
    }

    #[test]
    fn lutris_play_time_reads_positive_hours_of_installed_games_and_skips_the_rest() {
        let dir = std::env::temp_dir().join(format!("moth-launchers-playtime-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = make_pga_db(&dir);
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "UPDATE games SET playtime = 2.5 WHERE slug = 'chaos-zero-nightmare--1';
             UPDATE games SET playtime = 0 WHERE slug = 'split-fiction';
             UPDATE games SET playtime = 'about an hour' WHERE slug = 'quasimorph';
             UPDATE games SET playtime = 9 WHERE slug = 'not-installed';",
        )
        .unwrap();
        drop(conn);
        let played = read_lutris_playtime(&db_path);
        assert_eq!(played, HashMap::from([("local:chaos-zero-nightmare--1".to_string(), 150.0)]), "zero, NULL, text and uninstalled rows give nothing");
        let old = dir.join("old.db");
        Connection::open(&old).unwrap().execute_batch("CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, slug TEXT, installed INTEGER)").unwrap();
        assert!(read_lutris_playtime(&old).is_empty(), "a schema with no playtime column is skipped");
        assert!(read_lutris_playtime(&dir.join("missing.db")).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn read_lutris_games_missing_db_returns_empty() {
        let games = read_lutris_games(Path::new("/nonexistent/pga.db"), &[]).unwrap();
        assert!(games.is_empty());
    }

    #[test]
    fn read_heroic_epic_games_parses_legendary_installed_json() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("legendaryConfig").join("legendary")).unwrap();
        std::fs::write(
            dir.join("legendaryConfig").join("legendary").join("installed.json"),
            r#"{"abcd1234": {"app_name": "abcd1234", "title": "Some Epic Game", "install_path": "/home/user/Games/Heroic/Some Epic Game", "executable": "SomeGame.exe"}}"#,
        )
        .unwrap();

        let games = read_heroic_epic_games(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(games.len(), 1);
        assert_eq!(games[0].appid, "epic:abcd1234");
        assert_eq!(games[0].name, "Some Epic Game");
        assert_eq!(games[0].executable.as_deref(), Some("SomeGame.exe"));
    }

    #[test]
    fn read_heroic_gog_games_parses_gog_store_installed_json() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-gog-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::write(
            dir.join("gog_store").join("installed.json"),
            r#"{"installed": [{"platform": "windows", "executable": "", "install_path": "/games/heroic/CoreKeeper",
                "install_size": "795.62 MiB", "is_dlc": false, "version": "1.3.0.2-182b", "appName": "1084933262",
                "installedDLCs": [], "language": "en-US", "buildId": "60064365282358133"}]}"#,
        )
        .unwrap();

        let games = read_heroic_gog_games(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(games.len(), 1);
        assert_eq!(games[0].appid, "gog:1084933262");
        assert_eq!(games[0].directory.as_deref(), Some("/games/heroic/CoreKeeper"));
        assert_eq!(games[0].executable, None, "empty executable string must not be stored as a value");
    }

    #[test]
    fn read_heroic_gog_games_accepts_bare_array_shape_defensively() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-gog-bare-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gog_store")).unwrap();
        std::fs::write(
            dir.join("gog_store").join("installed.json"),
            r#"[{"appName": "1234567890", "title": "Some GOG Game", "install_path": "/home/user/Games/Heroic/Some GOG Game", "executable": "game.exe"}]"#,
        )
        .unwrap();

        let games = read_heroic_gog_games(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(games.len(), 1);
        assert_eq!(games[0].appid, "gog:1234567890");
        assert_eq!(games[0].executable.as_deref(), Some("game.exe"));
    }

    #[test]
    fn read_heroic_games_missing_files_return_empty() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-missing-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_heroic_epic_games(&dir).unwrap().is_empty());
        assert!(read_heroic_gog_games(&dir).unwrap().is_empty());
        assert!(read_heroic_games_checked(&dir).is_some_and(|games| games.is_empty()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn amazon_and_sideloaded_games_start_through_heroic_as_local_games() {
        let dir = std::env::temp_dir().join(format!("moth-heroic-nile-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("nile_config").join("nile")).unwrap();
        std::fs::create_dir_all(dir.join("sideload_apps")).unwrap();
        std::fs::write(dir.join("nile_config/nile/installed.json"), r#"[{"id":"amzn1.adg.product.9","version":"1","path":"/g/amazon/Quell","size":1}]"#).unwrap();
        std::fs::write(dir.join("nile_config/nile/library.json"), r#"[{"id":"e","product":{"id":"amzn1.adg.product.9","title":"Quell"}}]"#).unwrap();
        std::fs::write(dir.join("sideload_apps/library.json"), r#"{"games":[{"app_name":"xY1","title":"Genshin Impact","install":{"executable":"/g/genshin/GenshinImpact.exe"},"is_installed":true}]}"#).unwrap();
        let games = read_heroic_games_checked(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let by: std::collections::HashMap<&str, &DiscoveredGame> = games.iter().map(|g| (g.appid.as_str(), g)).collect();
        assert_eq!(by.len(), 2);
        let quell = by["local:quell"];
        assert_eq!(quell.installed_via, Some(moth_core::launch::InstalledVia::Heroic { runner: "nile".into(), app_name: "amzn1.adg.product.9".into() }));
        assert_eq!(quell.directory.as_deref(), Some("/g/amazon/Quell"));
        let genshin = by["local:genshin-impact"];
        assert_eq!(genshin.executable.as_deref(), Some("/g/genshin/GenshinImpact.exe"));
        assert_eq!(genshin.installed_via, Some(moth_core::launch::InstalledVia::Heroic { runner: "sideload".into(), app_name: "xY1".into() }));
    }
}
