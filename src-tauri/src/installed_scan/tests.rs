use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Tree(pub PathBuf);

impl Tree {
    pub fn new(name: &str) -> Tree {
        let dir = std::env::temp_dir().join(format!("moth-installed-{name}-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir_all(&dir).unwrap();
        Tree(dir)
    }

    pub fn dir(&self, rel: &str) -> PathBuf {
        let p = self.0.join(rel);
        fs::create_dir_all(&p).unwrap();
        p
    }

    pub fn file(&self, rel: &str, content: &str) -> PathBuf {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }

    pub fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        #[cfg(unix)]
        make_writable(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn make_writable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            make_writable(&e.path());
        }
    }
}

struct FakeRegistry(BTreeMap<String, String>);

impl Registry for FakeRegistry {
    fn query(&self, key: &str, _args: &[&str]) -> Option<String> {
        self.0.get(key).cloned()
    }
}

fn env(os: Os, home: &Tree, vars: &[(&str, String)], registry: BTreeMap<String, String>) -> Env {
    Env {
        paths: PathEnv { os, home: Some(home.text()), vars: vars.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() },
        registry: Box::new(FakeRegistry(registry)),
        epic_wine_prefix: None,
        folders: vec![],
        launchers: Default::default(),
    }
}

fn linux(home: &Tree) -> Env {
    env(Os::Linux, home, &[], BTreeMap::new())
}

fn vdf_text(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\")
}

fn acf(appid: &str, name: &str, dir: &str, flags: u32) -> String {
    format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"installdir\"\t\t\"{dir}\"\n\t\"SizeOnDisk\"\t\t\"1000\"\n}}\n")
}

fn steam_tree(home: &Tree, lib2: &Tree) {
    let root = ".local/share/Steam/steamapps";
    home.file(&format!("{root}/libraryfolders.vdf"), &format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", vdf_text(&home.0.join(".local/share/Steam")), vdf_text(&lib2.0)));
    home.file(&format!("{root}/appmanifest_1245620.acf"), &acf("1245620", "ELDEN RING", "ELDEN RING", 4));
    home.dir(&format!("{root}/common/ELDEN RING"));
    home.file(&format!("{root}/appmanifest_228980.acf"), &acf("228980", "Steamworks Common Redistributables", "Steamworks Shared", 4));
    home.dir(&format!("{root}/common/Steamworks Shared"));
    home.file(&format!("{root}/appmanifest_5.acf"), &acf("5", "Half Done", "Half Done", 1026));
    home.dir(&format!("{root}/common/Half Done"));
    home.file(&format!("{root}/appmanifest_6.acf"), &acf("6", "Moved Away", "Moved Away", 4));
    lib2.file("steamapps/appmanifest_1030300.acf", &acf("1030300", "Hollow Knight: Silksong", "Silksong", 4));
    lib2.dir("steamapps/common/Silksong");
    lib2.file("steamapps/appmanifest_77.acf", "garbage {{{ \"unterminated");
}

fn names(scan: &Scan) -> Vec<String> {
    let mut out: Vec<String> = scan.found.iter().map(|f| format!("{}:{}", f.source.id(), f.ids.first().cloned().unwrap_or_else(|| f.name.clone()))).collect();
    out.sort();
    out
}

#[test]
fn steam_libraries_come_from_libraryfolders_and_only_full_installs_of_games_count() {
    let home = Tree::new("steam-home");
    let lib2 = Tree::new("steam-lib2");
    steam_tree(&home, &lib2);
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["steam:1030300", "steam:1245620"]);
    assert!(scan.readable >= 1);
    let elden = scan.found.iter().find(|f| f.ids[0] == "1245620").unwrap();
    assert_eq!(elden.path.as_deref().map(Path::new), Some(home.0.join(".local/share/Steam/steamapps/common/ELDEN RING").as_path()));
}

#[cfg(unix)]
#[test]
fn a_symlinked_steam_root_is_read_once() {
    let home = Tree::new("steam-link");
    let lib2 = Tree::new("steam-link2");
    steam_tree(&home, &lib2);
    fs::create_dir_all(home.0.join(".steam")).unwrap();
    std::os::unix::fs::symlink(home.0.join(".local/share/Steam"), home.0.join(".steam/steam")).unwrap();
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["steam:1030300", "steam:1245620"], "no duplicates through ~/.steam/steam");
}

#[test]
fn flatpak_steam_is_found() {
    let home = Tree::new("steam-flatpak");
    home.file(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/appmanifest_9.acf", &acf("9", "Flat Game", "Flat Game", 4));
    home.dir(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common/Flat Game");
    assert_eq!(names(&scan(&linux(&home))), ["steam:9"]);
}

#[test]
fn snap_steam_is_found() {
    let home = Tree::new("steam-snap");
    home.file("snap/steam/common/.local/share/Steam/steamapps/appmanifest_7.acf", &acf("7", "Snap Game", "Snap Game", 4));
    home.dir("snap/steam/common/.local/share/Steam/steamapps/common/Snap Game");
    let env = linux(&home);
    assert!(steam_found(&env));
    assert_eq!(names(&scan(&env)), ["steam:7"]);
}

#[test]
fn flatpak_steam_alone_counts_as_steam() {
    let home = Tree::new("steam-flatpak-found");
    assert!(!steam_found(&linux(&home)));
    home.dir(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps");
    assert!(steam_found(&linux(&home)));
}

#[test]
fn windows_steam_comes_from_the_registry_path() {
    let home = Tree::new("steam-win");
    let steam = Tree::new("steam-win-root");
    steam.file("steamapps/appmanifest_3.acf", &acf("3", "Win Game", "Win Game", 4));
    steam.dir("steamapps/common/Win Game");
    let reg = BTreeMap::from([(r"HKCU\Software\Valve\Steam".to_string(), format!("\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\n    SteamPath    REG_SZ    {}\n", steam.text()))]);
    assert_eq!(names(&scan(&env(Os::Windows, &home, &[], reg))), ["steam:3"]);
}

#[test]
fn heroic_and_its_flatpak_variant_are_read() {
    let home = Tree::new("heroic");
    home.file(".config/heroic/legendaryConfig/legendary/installed.json", r#"{"Sugar":{"app_name":"Sugar","title":"Hades II","install_path":"/g/h2","executable":"h2.exe"}}"#);
    home.file(".var/app/com.heroicgameslauncher.hgl/config/heroic/gog_store/installed.json", r#"{"installed":[{"appName":"1207658924","install_path":"/g/cp","executable":""}]}"#);
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["heroic:1207658924", "heroic:Sugar"]);
    let sugar = scan.found.iter().find(|f| f.ids[0] == "Sugar").unwrap();
    assert_eq!((sugar.store, sugar.name.as_str(), sugar.path.as_deref()), (Some(Store::Epic), "Hades II", Some("/g/h2")));
}

fn make_lutris(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch("CREATE TABLE games (name TEXT, slug TEXT, executable TEXT, directory TEXT, installed INTEGER, service TEXT, service_id TEXT);
        INSERT INTO games VALUES ('Zenless Zone Zero', 'zzz', NULL, '/g/zzz', 1, NULL, NULL), ('Gone', 'gone', NULL, '/g/gone', 0, NULL, NULL);").unwrap();
}

#[test]
fn lutris_installed_games_are_read_including_the_flatpak_database() {
    let home = Tree::new("lutris");
    make_lutris(&home.0.join(".var/app/net.lutris.Lutris/data/lutris/pga.db"));
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["lutris:zzz"]);
    assert_eq!(scan.found[0].store, Some(Store::Local));
}

#[test]
fn a_launcher_place_that_failed_to_read_is_not_counted_as_read_so_its_installs_are_kept() {
    let home = Tree::new("failedread");
    home.file(".local/share/lutris/pga.db", "this is not sqlite");
    let broken = scan(&linux(&home));
    assert!(broken.found.is_empty());
    assert_eq!(broken.readable, 0, "a malformed database says nothing about what is installed");

    let heroic = Tree::new("failedheroic");
    heroic.file(".config/heroic/gog_store/installed.json", "{\"installed\": [{\"appName\":\"1\"");
    assert_eq!(scan(&linux(&heroic)).readable, 0, "Heroic mid-rewrite");

    let ok = Tree::new("okheroic");
    ok.file(".config/heroic/gog_store/installed.json", r#"{"installed":[]}"#);
    assert_eq!(scan(&linux(&ok)).readable, 1, "a place that reads fine and is empty is a real answer");

    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    let installs = [moth_core::installed::Install { appid: "heroic-1".into(), source: Source::Heroic, path: Some("/g/1".into()), name: "One".into(), exe: None }];
    crate::installed_store::apply_scan(&conn, &installs, "t1", true).unwrap();
    let out = crate::installed_store::apply_scan(&conn, &[], "t2", broken.readable > 0).unwrap();
    assert_eq!(out.removed, 0);
    assert_eq!(crate::installed_store::load_installed(&conn).unwrap().len(), 1);
}

#[test]
fn a_lutris_row_that_cannot_be_read_fails_the_whole_read_so_nothing_is_removed() {
    let home = Tree::new("badrow");
    let db = home.0.join(".local/share/lutris/pga.db");
    make_lutris(&db);
    rusqlite::Connection::open(&db).unwrap().execute_batch("INSERT INTO games VALUES (x'0102', 'blobname', NULL, '/g/a', 1, NULL, NULL);").unwrap();
    let s = scan(&linux(&home));
    assert_eq!(s.readable, 0, "a row error is not a place that was read");
}

#[test]
fn one_lutris_row_without_a_name_or_slug_is_skipped_not_fatal() {
    let home = Tree::new("nullrow");
    let db = home.0.join(".local/share/lutris/pga.db");
    make_lutris(&db);
    rusqlite::Connection::open(&db).unwrap().execute_batch("INSERT INTO games VALUES (NULL, 'noname', NULL, '/g/a', 1, NULL, NULL), ('Noslug', NULL, NULL, '/g/b', 1, NULL, NULL);").unwrap();
    let s = scan(&linux(&home));
    assert_eq!(names(&s), ["lutris:zzz"]);
    assert_eq!(s.readable, 1);
}

fn make_butler(path: &Path, install_root: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE games (id INTEGER PRIMARY KEY, title TEXT);
         CREATE TABLE install_locations (id TEXT PRIMARY KEY, path TEXT);
         CREATE TABLE caves (id TEXT PRIMARY KEY, game_id INTEGER, install_location_id TEXT, install_folder_name TEXT);
         INSERT INTO games VALUES (7421, 'Beeswing'), (8000, 'Uninstalled');
         INSERT INTO install_locations VALUES ('loc', '{}');
         INSERT INTO caves VALUES ('c1', 7421, 'loc', 'beeswing'), ('c2', 8000, 'loc', 'removed');",
        install_root.display()
    ))
    .unwrap();
}

#[test]
fn itch_installs_come_from_the_butler_database_and_leftovers_without_a_folder_are_dropped() {
    let home = Tree::new("itch");
    let apps = home.dir("apps");
    fs::create_dir_all(apps.join("beeswing")).unwrap();
    make_butler(&home.0.join(".config/itch/db/butler.db"), &apps);
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["itch:7421"]);
    assert_eq!(scan.found[0].name, "Beeswing");
}

#[test]
fn a_butler_database_with_another_schema_is_skipped() {
    let home = Tree::new("itch-odd");
    let db = home.0.join(".config/itch/db/butler.db");
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    rusqlite::Connection::open(&db).unwrap().execute_batch("CREATE TABLE other (x INTEGER);").unwrap();
    assert!(scan(&linux(&home)).found.is_empty());
}

fn epic_item(name: &str, id: &str, location: &Path, incomplete: bool) -> String {
    format!("{{\"bIsIncompleteInstall\":{incomplete},\"DisplayName\":\"{name}\",\"InstallLocation\":{},\"CatalogItemId\":\"{id}\",\"AppName\":\"App{id}\"}}", serde_json::to_string(&location.to_string_lossy()).unwrap())
}

#[test]
fn epic_manifests_on_windows_need_a_finished_install_whose_folder_exists() {
    let home = Tree::new("epic-home");
    let data = Tree::new("epic-data");
    let (a, b) = (data.dir("games/a"), data.0.join("games/missing"));
    let manifests = "Epic/EpicGamesLauncher/Data/Manifests";
    data.file(&format!("{manifests}/a.item"), &epic_item("Alpha", "aaa", &a, false));
    data.file(&format!("{manifests}/b.item"), &epic_item("Beta", "bbb", &b, false));
    data.file(&format!("{manifests}/c.item"), &epic_item("Gamma", "ccc", &a, true));
    data.file(&format!("{manifests}/d.item"), "{ not json");
    data.file(&format!("{manifests}/note.txt"), "ignored");
    let loc = Locations { epic_manifests: vec![data.0.join(manifests).to_string_lossy().into_owned()], ..Locations::default() };
    let mut found = Scan::default();
    epic(&env(Os::Windows, &home, &[], BTreeMap::new()), &loc, &mut found);
    assert_eq!(names(&found), ["epic:aaa"]);
    assert_eq!(found.found[0].ids, ["aaa", "Appaaa"]);
}

fn native_line(id: &str, item: &str, dir: &Path, complete: bool) -> String {
    format!("{{\"installationId\":\"{id}\",\"complete\":{complete},\"dir\":{},\"platform\":\"Windows\",\"itemId\":\"{item}\",\"launchExecutable\":\"Game.exe\"}}\n", serde_json::to_string(&dir.to_string_lossy()).unwrap())
}

#[test]
fn the_native_epic_launcher_record_marks_games_whose_folder_exists_and_nothing_else_is_opened() {
    let home = Tree::new("epic-native");
    let (here, gone, half) = (home.dir("Games/DeathStranding"), home.0.join("Games/Gone"), home.dir("Games/Half"));
    let base = ".local/share/com.epicgames.eglv2";
    let log = "{\"version\":1,\"entries\":0}\n".to_string() + &native_line("A", "761fe", &here, true) + &native_line("B", "gone1", &gone, true) + &native_line("C", "half1", &half, false);
    home.file(&format!("{base}/installations.jsonl"), &log);
    let secret = home.file(&format!("{base}/auth/auth.json"), "");
    fs::write(&secret, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let before = fs::metadata(&secret).unwrap().modified().unwrap();
    for sibling in ["cookies", "device.json", "logs/launcher.log", "settings/s.json"] {
        home.file(&format!("{base}/{sibling}"), "{ not json at all");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for sibling in ["auth/auth.json", "cookies", "device.json", "logs/launcher.log", "settings/s.json"] {
            fs::set_permissions(home.0.join(base).join(sibling), fs::Permissions::from_mode(0o000)).unwrap();
        }
    }
    let scan = scan(&linux(&home));
    assert_eq!(names(&scan), ["epic:761fe"]);
    assert_eq!((scan.found[0].name.as_str(), scan.found[0].path.as_deref()), ("DeathStranding", here.to_str()));
    assert!(scan.readable >= 1);
    assert_eq!(fs::metadata(&secret).unwrap().modified().unwrap(), before);
}

#[test]
fn a_native_epic_log_past_the_byte_cap_still_yields_its_newest_lines() {
    let home = Tree::new("epic-native-big");
    let here = home.dir("Games/Newest");
    let base = ".local/share/com.epicgames.eglv2";
    let filler = format!("{}\n", "x".repeat(5 * 1024 * 1024));
    let log = filler + &native_line("N", "newest1", &here, true);
    home.file(&format!("{base}/installations.jsonl"), &log);
    assert_eq!(names(&scan(&linux(&home))), ["epic:newest1"]);
}

#[test]
fn a_missing_native_epic_record_is_skipped_quietly() {
    let home = Tree::new("epic-native-none");
    let scan = scan(&linux(&home));
    assert!(scan.found.is_empty() && scan.readable == 0);
}

#[test]
fn epic_in_a_wine_prefix_uses_the_launcher_installed_file() {
    let home = Tree::new("epic-wine-home");
    let prefix = Tree::new("epic-wine");
    prefix.file("drive_c/ProgramData/Epic/UnrealEngineLauncher/LauncherInstalled.dat", r#"{"InstallationList":[{"ItemId":"abc","InstallLocation":"C:\\Games\\Some Epic Game"}]}"#);
    prefix.dir("drive_c/Games/Some Epic Game");
    let mut e = linux(&home);
    e.epic_wine_prefix = Some(prefix.text());
    let scan = scan(&e);
    assert_eq!((names(&scan), scan.found[0].name.as_str()), (vec!["epic:abc".to_string()], "Some Epic Game"));
}

#[test]
fn an_epic_wine_manifest_over_4_mb_is_a_failed_read_that_keeps_epic_installs() {
    let home = Tree::new("epic-wine-big-home");
    let prefix = Tree::new("epic-wine-big");
    let pad = " ".repeat(MAX_FILE_BYTES as usize);
    prefix.file("drive_c/ProgramData/Epic/UnrealEngineLauncher/LauncherInstalled.dat", &format!(r#"{{"InstallationList":[{{"ItemId":"abc","InstallLocation":"C:\\Games\\Some Epic Game"}}]}}{pad}"#));
    prefix.dir("drive_c/Games/Some Epic Game");
    let mut e = linux(&home);
    e.epic_wine_prefix = Some(prefix.text());
    let s = scan(&e);
    assert!(s.found.is_empty() && s.failed.contains(&Source::Epic), "{:?} {:?}", s.read, s.failed);
    assert_eq!(crate::fetch::epic_installed_ids(Some(&prefix.text())), None, "unknown, not nothing installed");
}

#[test]
fn a_half_written_epic_wine_manifest_is_a_failed_read_and_a_prefix_without_one_has_nothing_installed() {
    let home = Tree::new("epic-wine-cut-home");
    let prefix = Tree::new("epic-wine-cut");
    prefix.dir("drive_c/Games/Some Epic Game");
    let mut e = linux(&home);
    e.epic_wine_prefix = Some(prefix.text());
    let none = scan(&e);
    assert!(none.found.is_empty() && none.read.contains(&Source::Epic) && !none.failed.contains(&Source::Epic), "no manifest: read whole, nothing installed");
    prefix.file("drive_c/ProgramData/Epic/UnrealEngineLauncher/LauncherInstalled.dat", r#"{"InstallationList":[{"ItemId":"abc","InstallLoc"#);
    let cut = scan(&e);
    assert!(cut.found.is_empty() && cut.failed.contains(&Source::Epic), "{:?} {:?}", cut.read, cut.failed);
    assert_eq!(crate::fetch::epic_installed_ids(Some(&prefix.text())), None, "unknown, not nothing installed");
}

#[test]
fn gog_on_windows_comes_from_the_registry_records_with_existing_folders() {
    let home = Tree::new("gog-home");
    let games = Tree::new("gog-games");
    games.dir("cp");
    let text = format!("\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com\\Games\\1207658924\n    gameID    REG_SZ    1207658924\n    gameName    REG_SZ    Cyberpunk 2077\n    path    REG_SZ    {}\n\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com\\Games\\5\n    gameID    REG_SZ    5\n    path    REG_SZ    {}\n", games.0.join("cp").display(), games.0.join("gone").display());
    let reg = BTreeMap::from([(registry::GOG_KEY.to_string(), text)]);
    assert_eq!(names(&scan(&env(Os::Windows, &home, &[], reg))), ["gog:1207658924"]);
}

#[test]
fn xbox_folders_are_named_by_their_manifest() {
    let games = Tree::new("xbox");
    games.file("Grounded/Content/MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="Grounded"/></Game>"#);
    games.dir("Halo Infinite/Content");
    fs::write(games.0.join("loose-file.txt"), "x").unwrap();
    let loc = Locations { xbox: vec![games.text()], ..Locations::default() };
    let mut s = Scan::default();
    xbox(&loc, &mut s);
    let mut found: Vec<String> = s.found.iter().map(|f| f.name.clone()).collect();
    found.sort();
    assert_eq!(found, ["Grounded", "Halo Infinite"]);
    assert!(s.found.iter().all(|f| f.store.is_none() && f.source == Source::Xbox));
}

#[test]
fn a_half_written_xbox_config_keeps_the_installs_instead_of_falling_back_to_the_folder_name() {
    let games = Tree::new("xbox-cut");
    games.file("Limitless/Content/MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="Forza Horizon 5"/></Game>"#);
    games.file("Grounded/Content/MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="Grounded"/></Game>"#);
    let loc = Locations { xbox: vec![games.text()], ..Locations::default() };
    let whole = {
        let mut s = Scan::default();
        xbox(&loc, &mut s);
        s
    };
    let xbox_removable = |s: &Scan| s.read.contains(&Source::Xbox) && !s.failed.contains(&Source::Xbox);
    assert!(xbox_removable(&whole), "read whole: Xbox installs it no longer sees may go");
    for cut in ["", "<?xml version=\"1.0\"?>\n<Game><ShellVis", "<Game><Identity Name=\"Microsoft.Limitless\"/>"] {
        games.file("Limitless/Content/MicrosoftGame.config", cut);
        let mut s = Scan::default();
        xbox(&loc, &mut s);
        let names: Vec<&str> = s.found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Grounded"], "{cut:?}: no install named after the folder");
        assert!(!xbox_removable(&s), "{cut:?}: the Forza install is kept for this scan");
    }
    games.file("Limitless/Content/MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="ms-resource:Title"/></Game>"#);
    let mut s = Scan::default();
    xbox(&loc, &mut s);
    let mut names: Vec<&str> = s.found.iter().map(|f| f.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Grounded", "Limitless"], "a whole config without a usable title still names the folder, at every scan");
    assert!(xbox_removable(&s));
}

#[test]
fn mac_gog_application_folders_are_named_without_the_app_suffix() {
    let apps = Tree::new("gog-mac");
    apps.dir("Cyberpunk 2077.app");
    let loc = Locations { gog_folders: vec![apps.text()], ..Locations::default() };
    let env = env(Os::Mac, &Tree::new("mac-home"), &[], BTreeMap::new());
    let mut s = Scan::default();
    gog(&env, &loc, &mut s);
    assert_eq!((s.found[0].name.as_str(), s.found[0].source), ("Cyberpunk 2077", Source::Gog));
}

#[test]
fn user_folders_list_each_game_folder_one_level_deep_and_skip_files_and_hidden_ones() {
    let home = Tree::new("folders-home");
    let games = Tree::new("folders");
    games.dir("Hades_v1.2.3");
    games.dir("Celeste");
    games.dir(".cache");
    games.dir("Celeste/nested/deep");
    fs::write(games.0.join("readme.txt"), "x").unwrap();
    let mut e = linux(&home);
    e.folders = vec![games.text(), "/definitely/not/here".into()];
    let scan = scan(&e);
    let mut found: Vec<String> = scan.found.iter().map(|f| f.name.clone()).collect();
    found.sort();
    assert_eq!(found, ["Celeste", "Hades"]);
    assert_eq!(scan.readable, 1, "the missing folder is skipped");
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_a_game_folder_is_not_followed() {
    let home = Tree::new("symlink-home");
    let games = Tree::new("symlink-games");
    games.dir("Real");
    std::os::unix::fs::symlink("/etc", games.0.join("Sneaky")).unwrap();
    let mut e = linux(&home);
    e.folders = vec![games.text()];
    let found = scan(&e).found;
    assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Real"]);
}

#[test]
fn malformed_and_oversized_files_never_panic_and_find_nothing() {
    let home = Tree::new("junk");
    let root = ".local/share/Steam/steamapps";
    home.file(&format!("{root}/libraryfolders.vdf"), &"\"libraryfolders\" { ".repeat(10_000));
    home.file(&format!("{root}/appmanifest_1.acf"), &"x".repeat(MAX_FILE_BYTES as usize + 10));
    home.file(&format!("{root}/appmanifest_2.acf"), "\u{0}\u{0}\u{1}");
    home.file(".config/heroic/legendaryConfig/legendary/installed.json", "[[[");
    home.file(".config/heroic/gog_store/installed.json", "{\"installed\": 5}");
    home.file(".local/share/lutris/pga.db", "this is not sqlite");
    home.file(".config/itch/db/butler.db", "nor is this");
    assert!(scan(&linux(&home)).found.is_empty());
    assert!(read_capped(&home.0.join(format!("{root}/appmanifest_1.acf"))).is_none());
}

#[test]
fn missing_locations_are_skipped_and_the_scan_says_it_read_nothing() {
    let home = Tree::new("nothing");
    let s = scan(&linux(&home));
    assert!(s.found.is_empty() && s.readable == 0);
    let no_home = Env { paths: PathEnv { os: Os::Linux, home: None, vars: BTreeMap::new() }, registry: Box::new(NoRegistry), epic_wine_prefix: None, folders: vec![], launchers: Default::default() };
    assert!(scan(&no_home).found.is_empty());
}

fn snapshot(dir: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime)>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let meta = e.metadata().unwrap();
        let stamp = if cfg!(windows) && meta.is_dir() { std::time::UNIX_EPOCH } else { meta.modified().unwrap() };
        out.push((e.path(), meta.len(), stamp));
        if meta.is_dir() {
            snapshot(&e.path(), out);
        }
    }
    out.sort();
}

#[test]
fn a_scan_changes_nothing_in_any_launcher_folder() {
    let home = Tree::new("readonly-home");
    let lib2 = Tree::new("readonly-lib2");
    steam_tree(&home, &lib2);
    make_lutris(&home.0.join(".local/share/lutris/pga.db"));
    make_butler(&home.0.join(".config/itch/db/butler.db"), &home.dir("apps"));
    home.file(".config/heroic/legendaryConfig/legendary/installed.json", r#"{"X":{"app_name":"X","title":"X","install_path":"/g/x"}}"#);
    let (mut before, mut before2) = (vec![], vec![]);
    snapshot(&home.0, &mut before);
    snapshot(&lib2.0, &mut before2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fn lock(dir: &Path) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    lock(&e.path());
                }
            }
            fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
        }
        lock(&home.0);
        lock(&lib2.0);
    }
    let found = scan(&linux(&home)).found;
    assert!(found.len() >= 4, "the read-only tree was still read: {found:?}");
    let (mut after, mut after2) = (vec![], vec![]);
    snapshot(&home.0, &mut after);
    snapshot(&lib2.0, &mut after2);
    assert_eq!((before, before2), (after, after2), "no file was created, changed or touched");
}

#[test]
fn sqlite_uris_are_immutable_and_escape_awkward_characters() {
    assert_eq!(sqlite_uri(Path::new("/home/m/it ch/db?#.db")), "file:/home/m/it%20ch/db%3F%23.db?mode=ro&immutable=1");
    assert_eq!(sqlite_uri(Path::new(r"C:\Users\M\butler.db")), "file:/C:/Users/M/butler.db?mode=ro&immutable=1");
}

#[test]
fn a_chosen_folder_is_resolved_and_checked() {
    use moth_core::installed::folders::Problem;
    let home = Tree::new("check-home");
    let games = home.dir("Games");
    let file = home.file("notes.txt", "x");
    let ok = check_folder(&games, Some(&home.text())).unwrap();
    assert_eq!(ok, strip_verbatim(&fs::canonicalize(&games).unwrap().to_string_lossy()));
    assert_eq!(check_folder(&home.0.join("nope"), None), Err(Problem::Missing));
    assert_eq!(check_folder(&file, None), Err(Problem::NotAFolder));
    assert_eq!(check_folder(&home.0, Some(&home.text())), Err(Problem::HomeFolder));
    assert_eq!(check_folder(&games.join("..").join("Games"), None).as_deref(), Ok(ok.as_str()), "dot-dot is resolved, not stored");
    #[cfg(unix)]
    {
        assert_eq!(check_folder(Path::new("/"), None), Err(Problem::SystemFolder));
        assert_eq!(check_folder(Path::new("/etc"), None), Err(Problem::SystemFolder));
        std::os::unix::fs::symlink("/etc", home.0.join("etc-link")).unwrap();
        assert_eq!(check_folder(&home.0.join("etc-link"), None), Err(Problem::SystemFolder), "a link to a system folder is judged by where it leads");
    }
}

#[test]
fn verbatim_windows_prefixes_are_removed() {
    assert_eq!(strip_verbatim(r"\\?\C:\Games"), r"C:\Games");
    assert_eq!(strip_verbatim(r"\\?\UNC\nas\games"), r"\\nas\games");
    assert_eq!(strip_verbatim("/home/m"), "/home/m");
}

#[cfg(unix)]
#[test]
fn a_fifo_or_a_link_to_one_is_skipped_instead_of_blocking_the_scan() {
    let t = Tree::new("fifo");
    let fifo = t.0.join("manifest.acf");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status().is_ok_and(|s| s.success());
    if !made {
        return;
    }
    assert_eq!(read_capped(&fifo), None, "opening a FIFO would wait for a writer forever");
    let link = t.0.join("link.acf");
    std::os::unix::fs::symlink(&fifo, &link).unwrap();
    assert_eq!(read_capped(&link), None);
    assert_eq!(read_capped(&t.0), None, "a folder is not a file");
    let real = t.file("real.acf", "ok");
    assert_eq!(read_capped(&real).as_deref(), Some("ok"));
}

fn row(appid: &str, source: Source, path: &str) -> moth_core::installed::Install {
    moth_core::installed::Install { appid: appid.into(), source, path: Some(path.into()), name: appid.into(), exe: None }
}

fn seeded(rows: &[moth_core::installed::Install]) -> Connection {
    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    crate::installed_store::apply_scan(&conn, rows, "t1", true).unwrap();
    conn
}

fn left(conn: &Connection) -> Vec<String> {
    let mut ids: Vec<String> = crate::installed_store::load_installed(conn).unwrap().into_keys().collect();
    ids.sort();
    ids
}

fn rescan(conn: &mut Connection, scan: &Scan) {
    crate::installed_store::apply_scan_removing(conn, &[], "t2", &scan.removable()).unwrap();
}

#[test]
fn an_unreadable_itch_database_keeps_itch_installs_while_a_readable_steam_still_removes_its_own() {
    let home = Tree::new("per-source-itch");
    home.file(".local/share/Steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { }");
    home.file(".config/itch/db/butler.db", "not sqlite");
    let s = scan(&linux(&home));
    assert!(s.failed.contains(&Source::Itch) && s.read.contains(&Source::Steam));
    let main = home.dir(".local/share/Steam/steamapps/common");
    let mut conn = seeded(&[row("itch:1", Source::Itch, "/i/1"), row("111", Source::Steam, &main.join("111").to_string_lossy())]);
    rescan(&mut conn, &s);
    assert_eq!(left(&conn), ["itch:1"], "steam was read and shows nothing; itch could not be read");
}

#[test]
fn an_unreadable_epic_launcher_file_keeps_epic_installs() {
    let home = Tree::new("per-source-epic");
    home.file(".local/share/Steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { }");
    let file = home.file(".local/share/com.epicgames.eglv2/installations.jsonl", "x");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(&file).unwrap();
    let s = scan(&linux(&home));
    assert!(s.failed.contains(&Source::Epic), "a launcher file that is there but cannot be read");
    let mut conn = seeded(&[row("epic:a", Source::Epic, "/e/a")]);
    rescan(&mut conn, &s);
    assert_eq!(left(&conn), ["epic:a"]);
}

#[test]
fn an_unreadable_epic_manifest_keeps_epic_installs_and_a_missing_launcher_file_is_not_a_failure() {
    let home = Tree::new("per-source-epic-win");
    let data = Tree::new("per-source-epic-data");
    let items = data.dir("Epic/EpicGamesLauncher/Data/Manifests");
    std::fs::write(items.join("a.item"), "x".repeat(MAX_FILE_BYTES as usize + 10)).unwrap();
    let loc = Locations { epic_manifests: vec![items.to_string_lossy().into_owned()], ..Locations::default() };
    let mut s = Scan::default();
    epic(&env(Os::Windows, &home, &[], BTreeMap::new()), &loc, &mut s);
    assert!(s.failed.contains(&Source::Epic), "{:?} {:?}", s.read, s.failed);
    let plain = scan(&linux(&Tree::new("per-source-none")));
    assert!(plain.failed.is_empty());
}

#[test]
fn a_steam_library_that_is_not_there_keeps_the_installs_under_it_and_only_those() {
    let home = Tree::new("per-source-steam");
    let gone = Tree::new("per-source-steam-gone");
    let gone_path = gone.text();
    let gone_vdf = vdf_text(&gone.0);
    home.file(".local/share/Steam/steamapps/libraryfolders.vdf", &format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{gone_vdf}\"\n\t}}\n}}\n"));
    drop(gone);
    let s = scan(&linux(&home));
    let main = home.dir(".local/share/Steam/steamapps/common");
    let mut conn = seeded(&[row("1", Source::Steam, &format!("{gone_path}/steamapps/common/One")), row("2", Source::Steam, &main.join("Two").to_string_lossy())]);
    rescan(&mut conn, &s);
    assert_eq!(left(&conn), ["1"], "the unplugged drive's game stays, the uninstalled one goes");
}

#[test]
fn a_library_the_launcher_still_lists_keeps_its_installs_even_after_the_absent_drive_grace_has_passed() {
    let home = Tree::new("per-source-steam-long");
    let gone = Tree::new("per-source-steam-long-gone");
    let gone_path = gone.text();
    let gone_vdf = vdf_text(&gone.0);
    home.file(".local/share/Steam/steamapps/libraryfolders.vdf", &format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{gone_vdf}\"\n\t}}\n}}\n"));
    drop(gone);
    let s = scan(&linux(&home));
    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    crate::installed_store::apply_scan(&conn, &[row("1", Source::Steam, &format!("{gone_path}/steamapps/common/One"))], "2026-01-01T00:00:00+00:00", true).unwrap();
    crate::installed_store::apply_scan_removing(&conn, &[], "2026-10-01T00:00:00+00:00", &s.removable()).unwrap();
    assert_eq!(left(&conn), ["1"], "still listed by Steam, so a long-unplugged drive is not read as deleted");
}

#[test]
fn a_source_read_in_part_removes_nothing_of_its_own() {
    let present = Tree::new("part-read");
    let parent = present.dir("Games");
    let mut s = Scan::default();
    s.read_ok(Source::Steam);
    s.read_failed(Source::Steam);
    let mut conn = seeded(&[row("1", Source::Steam, &parent.join("Gone").to_string_lossy())]);
    rescan(&mut conn, &s);
    assert_eq!(left(&conn), ["1"]);
}

#[test]
fn a_game_folder_that_cannot_be_listed_keeps_folder_installs() {
    let home = Tree::new("per-source-folder");
    home.file(".local/share/Steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { }");
    let mut e = linux(&home);
    e.folders = vec![home.0.join("not-there").to_string_lossy().into_owned()];
    let s = scan(&e);
    assert!(s.failed.contains(&Source::Folder));
    let mut conn = seeded(&[row("local:x", Source::Folder, "/g/x")]);
    rescan(&mut conn, &s);
    assert_eq!(left(&conn), ["local:x"]);
}

#[test]
fn a_steam_install_folder_cannot_leave_steamapps_common() {
    let home = Tree::new("steam-escape");
    let outside = home.dir("outside");
    let root = ".local/share/Steam/steamapps";
    home.file(&format!("{root}/libraryfolders.vdf"), "\"libraryfolders\" { }");
    home.file(&format!("{root}/appmanifest_1.acf"), &acf("1", "Up", "../../../outside", 4));
    home.file(&format!("{root}/appmanifest_2.acf"), &acf("2", "Abs", &outside.to_string_lossy(), 4));
    home.file(&format!("{root}/appmanifest_3.acf"), &acf("3", "Dot", ".", 4));
    home.file(&format!("{root}/appmanifest_4.acf"), &acf("4", "Nested", "a/b", 4));
    home.file(&format!("{root}/appmanifest_5.acf"), &acf("5", "Fine", "Fine", 4));
    home.dir(&format!("{root}/common/Fine"));
    home.dir(&format!("{root}/common/a/b"));
    assert_eq!(names(&scan(&linux(&home))), ["steam:5"]);
}

#[test]
fn an_unreadable_libraryfolders_file_lets_only_the_main_steam_library_be_judged() {
    for vdf in [None, Some("garbage {{{ \"unterminated"), Some("\"other\" { }")] {
        let home = Tree::new("steam-no-vdf");
        let lib2 = Tree::new("steam-no-vdf-lib2");
        let main = home.dir(".local/share/Steam/steamapps/common");
        let second = lib2.dir("steamapps/common");
        if let Some(text) = vdf {
            home.file(".local/share/Steam/steamapps/libraryfolders.vdf", text);
        }
        let s = scan(&linux(&home));
        assert!(s.read.contains(&Source::Steam));
        let mut conn = seeded(&[row("1", Source::Steam, &main.join("Gone").to_string_lossy()), row("2", Source::Steam, &second.join("Gone").to_string_lossy())]);
        rescan(&mut conn, &s);
        assert_eq!(left(&conn), ["2"], "the library list could not be read, so the other libraries are not judged ({vdf:?})");
    }
}

#[test]
fn an_install_on_an_absent_drive_is_kept_for_every_source_and_a_vanished_folder_on_a_present_drive_is_not() {
    let present = Tree::new("drive-present");
    let parent = present.dir("Games");
    let absent = Tree::new("drive-absent");
    let absent_path = absent.text();
    drop(absent);
    for source in [Source::Steam, Source::Epic, Source::Gog, Source::Itch, Source::Xbox, Source::Heroic, Source::Lutris, Source::Bottles, Source::Faugus, Source::Folder] {
        let mut s = Scan::default();
        s.read_ok(source);
        let mut conn = seeded(&[row("on-absent", source, &format!("{absent_path}/Games/X")), row("on-present", source, &parent.join("Gone").to_string_lossy())]);
        rescan(&mut conn, &s);
        assert_eq!(left(&conn), ["on-absent"], "{source:?}");
    }
}

#[cfg(unix)]
#[test]
fn bottles_native_and_flatpak_folders_are_found_without_manual_setup() {
    let home = Tree::new("bottles-auto");
    let hades_dir = home.dir("Games/Hades");
    let drive_game = home.dir(".var/app/com.usebottles.bottles/data/bottles/bottles/Indie/drive_c/Games/Celeste");
    home.file(
        ".local/share/bottles/bottles/Games/bottle.yml",
        &format!(
            "Name: Games\nExternal_Programs:\n    p1:\n        id: p1\n        name: Hades\n        folder: {}\n        path: {}/Hades.exe\n        executable: Hades.exe\n    p2:\n        id: p2\n        name: Battle.net Launcher\n        executable: Battle.net.exe\n",
            hades_dir.display(),
            hades_dir.display(),
        ),
    );
    home.file(
        ".var/app/com.usebottles.bottles/data/bottles/bottles/Indie/bottle.yml",
        "Name: Indie\nExternal_Programs:\n    p3:\n        id: p3\n        name: Celeste\n        path: C:\\Games\\Celeste\\Celeste.exe\n        executable: Celeste.exe\n",
    );
    let s = scan(&linux(&home));
    let mut found: Vec<(String, Option<String>)> = s.found.iter().map(|f| (f.name.clone(), f.path.clone())).collect();
    found.sort();
    assert_eq!(
        found,
        vec![
            ("Celeste".to_string(), Some(drive_game.to_string_lossy().into_owned())),
            ("Hades".to_string(), Some(hades_dir.to_string_lossy().into_owned())),
        ]
    );
}

#[cfg(unix)]
#[test]
fn faugus_native_and_flatpak_folders_are_found_without_manual_setup() {
    let home = Tree::new("faugus-auto");
    let hades_dir = home.dir("Games/Hades/x64");
    let celeste_dir = home.dir("Faugus/celeste/drive_c/Games/Celeste");
    let hollow_dir = home.dir("Games/HollowKnight");
    home.file(
        ".local/share/faugus-launcher/games.json",
        &serde_json::json!([
            {
                "gameid": "hades",
                "title": "Hades",
                "path": hades_dir.join("Hades.exe").to_string_lossy(),
                "prefix": home.0.join("Faugus/hades").to_string_lossy()
            },
            {
                "gameid": "battle-net",
                "title": "Battle.net",
                "path": home.0.join("Faugus/bnet/drive_c/Battle.net.exe").to_string_lossy()
            }
        ])
        .to_string(),
    );
    home.file(
        ".var/app/io.github.Faugus.faugus-launcher/data/faugus-launcher/games.json",
        &serde_json::json!([
            {
                "gameid": "celeste",
                "title": "Celeste",
                "path": "C:\\Games\\Celeste\\Celeste.exe",
                "prefix": home.0.join("Faugus/celeste").to_string_lossy()
            }
        ])
        .to_string(),
    );
    home.file(
        ".var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher/games.json",
        &serde_json::json!([
            {
                "gameid": "hk",
                "title": "Hollow Knight",
                "path": hollow_dir.join("hollow_knight.exe").to_string_lossy()
            }
        ])
        .to_string(),
    );
    let s = scan(&linux(&home));
    let mut found: Vec<(String, Option<String>)> = s.found.iter().map(|f| (f.name.clone(), f.path.clone())).collect();
    found.sort();
    assert_eq!(
        found,
        vec![
            ("Celeste".to_string(), Some(celeste_dir.to_string_lossy().into_owned())),
            ("Hades".to_string(), Some(hades_dir.to_string_lossy().into_owned())),
            ("Hollow Knight".to_string(), Some(hollow_dir.to_string_lossy().into_owned())),
        ]
    );
}


