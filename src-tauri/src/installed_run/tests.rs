use std::collections::BTreeMap;

use super::*;
use crate::installed_scan::tests::Tree;
use crate::installed_scan::NoRegistry;
use crate::repo;
use moth_core::installed::locations::PathEnv;
use moth_core::launch::Os;

fn db() -> Connection {
    crate::db::open(std::path::Path::new(":memory:")).unwrap()
}

fn env(home: &Tree, folders: Vec<String>) -> Env {
    Env { paths: PathEnv { os: Os::Linux, home: Some(home.text()), vars: BTreeMap::new() }, registry: Box::new(NoRegistry), epic_wine_prefix: None, folders, launchers: Default::default() }
}

fn acf(appid: &str, name: &str, dir: &str) -> String {
    format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n")
}

fn own(conn: &Connection, appid: &str, name: &str) {
    conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', ?1, ?2, 0)", [appid, name]).unwrap();
}

const STEAMAPPS: &str = ".local/share/Steam/steamapps";

fn steam_game(home: &Tree, appid: &str, name: &str) {
    home.file(&format!("{STEAMAPPS}/appmanifest_{appid}.acf"), &acf(appid, name, name));
    home.dir(&format!("{STEAMAPPS}/common/{name}"));
}

#[test]
fn only_one_scan_runs_at_a_time_and_manual_scans_ignore_the_debounce() {
    let s = InstalledScanner::default();
    let t0 = Instant::now();
    let first = s.begin(Trigger::Startup, t0).expect("first scan starts");
    assert!(s.begin(Trigger::Manual, t0).is_none(), "even a manual scan waits for the running one");
    drop(first);
    assert!(s.begin(Trigger::AfterSync, t0 + Duration::from_secs(5)).is_none(), "an automatic scan right after another is skipped");
    assert!(s.begin(Trigger::Timer, t0 + Duration::from_secs(5)).is_none());
    let manual = s.begin(Trigger::Manual, t0 + Duration::from_secs(5));
    assert!(manual.is_some(), "Scan now always runs");
    drop(manual);
    assert!(s.begin(Trigger::Timer, t0 + Duration::from_secs(5) + AUTO_GAP).is_some(), "after the gap automatic scans run again");
}

#[test]
fn the_time_since_the_last_scan_is_known_once_one_finished() {
    let s = InstalledScanner::default();
    assert_eq!(s.minutes_since_scan(Instant::now()), None);
    drop(s.begin(Trigger::Manual, Instant::now()));
    assert_eq!(s.minutes_since_scan(Instant::now()), Some(0));
    assert_eq!(s.minutes_since_scan(Instant::now() + Duration::from_secs(185)), Some(3));
}

#[test]
fn the_pending_location_is_taken_once() {
    let s = InstalledScanner::default();
    s.set_pick(Some(Pick { path: "/x".into(), program: false }));
    assert!(s.take_pick().is_some() && s.take_pick().is_none());
}

#[test]
fn a_scan_records_installed_games_and_reports_matches_and_leftovers() {
    let home = Tree::new("run-home");
    let games = Tree::new("run-games");
    steam_game(&home, "1245620", "ELDEN RING");
    steam_game(&home, "999", "Not In Library");
    games.dir("Celeste_v1.4");
    let mut conn = db();
    own(&conn, "1245620", "Elden Ring");
    repo::insert_local_game(&conn, "local:celeste", "Celeste").unwrap();
    let (summary, applied) = run_scan(&mut conn, &env(&home, vec![games.text()]), &Wiping::default()).unwrap();
    assert_eq!((summary.outcome, summary.found, summary.matched), (ScanOutcome::Done, 3, 2));
    assert_eq!(summary.unmatched, ["Not In Library"]);
    assert_eq!(applied.added, 2);
    let rows = store::load_installed(&conn).unwrap();
    assert_eq!(rows["1245620"].source, "steam");
    assert_eq!(rows["local:celeste"].source, "folder");
    let dirs = repo::load_game_dirs(&conn).unwrap();
    assert_eq!(dirs["local:celeste"], games.0.join("Celeste_v1.4").to_string_lossy());
}

#[test]
fn an_uninstalled_game_disappears_on_the_next_scan_and_a_repeat_scan_changes_nothing() {
    let home = Tree::new("run-uninstall");
    steam_game(&home, "1", "Alpha");
    steam_game(&home, "2", "Beta");
    let mut conn = db();
    own(&conn, "1", "Alpha");
    own(&conn, "2", "Beta");
    let e = env(&home, vec![]);
    run_scan(&mut conn, &e, &Wiping::default()).unwrap();
    assert!(!run_scan(&mut conn, &e, &Wiping::default()).unwrap().1.any());
    std::fs::remove_file(home.0.join(format!("{STEAMAPPS}/appmanifest_2.acf"))).unwrap();
    let (_, applied) = run_scan(&mut conn, &e, &Wiping::default()).unwrap();
    assert_eq!(applied.removed, 1);
    assert_eq!(store::load_installed(&conn).unwrap().keys().collect::<Vec<_>>(), ["1"]);
}

#[test]
fn a_scan_that_can_read_nowhere_keeps_what_was_known_and_hand_added_games_always_stay() {
    let home = Tree::new("run-nowhere");
    let mut conn = db();
    own(&conn, "1", "Alpha");
    store::mark_manual(&conn, "local:x", Some("/x"), "t").unwrap();
    conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES ('1', 'steam', '/s', 't', 't')", []).unwrap();
    let (summary, applied) = run_scan(&mut conn, &env(&home, vec![]), &Wiping::default()).unwrap();
    assert_eq!((summary.found, applied.removed), (0, 0));
    assert_eq!(store::load_installed(&conn).unwrap().len(), 2);
}

#[test]
fn a_scan_during_a_wipe_does_nothing() {
    let home = Tree::new("run-wipe");
    steam_game(&home, "1", "Alpha");
    let mut conn = db();
    own(&conn, "1", "Alpha");
    let wiping = Wiping::default();
    wiping.begin();
    let (summary, applied) = run_scan(&mut conn, &env(&home, vec![]), &wiping).unwrap();
    assert_eq!(summary.outcome, ScanOutcome::Stopped);
    assert!(!applied.any() && store::load_installed(&conn).unwrap().is_empty());
}

#[test]
fn during_a_wipe_the_database_is_not_even_opened() {
    let wiping = Wiping::default();
    wiping.begin();
    let opened = std::cell::Cell::new(false);
    let result = scan_unless_wiping(moth_core::i18n::Lang::English, &wiping, || {
        opened.set(true);
        Err("opened".into())
    });
    assert!(!opened.get() && result.is_ok());
    wiping.end();
    assert_eq!(scan_unless_wiping(moth_core::i18n::Lang::English, &wiping, || Err("opened".into())).unwrap_err(), "opened", "without a wipe it does try to open");
}

#[test]
fn the_settings_row_shows_the_stored_list() {
    let conn = db();
    let scanner = InstalledScanner::default();
    store::add_folder(&conn, "/home/m/Games", "t").unwrap();
    store::mark_manual(&conn, "local:x", None, "t").unwrap();
    let v = view(&conn, &scanner).unwrap();
    assert_eq!(v.status, "1 found · not scanned yet");
    assert_eq!(v.folders[0].label, "Games");
}

#[test]
fn the_settings_count_leaves_out_what_moth_keeps_out_of_the_library() {
    let conn = db();
    let scanner = InstalledScanner::default();
    own(&conn, "1", "Hades");
    own(&conn, "2", "Some Tool");
    store::mark_manual(&conn, "1", None, "t").unwrap();
    store::mark_manual(&conn, "2", None, "t").unwrap();
    let user = repo::current_user(&conn).unwrap();
    let mut prefs = repo::load_prefs(&conn, &user).unwrap();
    prefs.kind_choice.insert("2".into(), "not_game".into());
    repo::save_prefs(&conn, &user, &prefs).unwrap();
    let v = view(&conn, &scanner).unwrap();
    assert_eq!(v.status, "1 found · not scanned yet");
    assert_eq!(v.sources.iter().map(|s| s.count).sum::<u32>(), 1);
}

#[test]
fn adding_a_folder_stores_the_resolved_path_once_and_refuses_bad_ones() {
    let conn = db();
    let home = Tree::new("run-folders");
    let games = home.dir("Games");
    let (path, added) = add_checked(&conn, &games).unwrap();
    assert!(added);
    assert_eq!(add_checked(&conn, &games.join("..").join("Games")).unwrap(), (path, false));
    assert!(add_checked(&conn, &home.0.join("missing")).unwrap_err().contains("doesn't exist"));
    assert!(add_checked(&conn, std::path::Path::new("/")).unwrap_err().contains("system folder"));
    for i in 0..moth_core::installed::folders::MAX_FOLDERS {
        store::add_folder(&conn, &format!("/f/{i}"), "t").unwrap();
    }
    assert!(add_checked(&conn, &home.dir("More")).unwrap_err().contains("up to 32"));
}

#[test]
fn a_scan_outcome_announces_changes_and_manual_scans_but_not_failures() {
    let quiet = || Ok((copy::refused_summary(moth_core::i18n::Lang::English, ScanOutcome::Stopped), store::Applied::default()));
    let changed = || Ok((copy::refused_summary(moth_core::i18n::Lang::English, ScanOutcome::Stopped), store::Applied { added: 1, removed: 0, changed: 0 }));
    assert!(!scan_outcome(moth_core::i18n::Lang::English, quiet(), Trigger::Timer).1, "nothing changed on a timer scan");
    assert!(scan_outcome(moth_core::i18n::Lang::English, quiet(), Trigger::Manual).1, "a manual scan always answers");
    assert!(scan_outcome(moth_core::i18n::Lang::English, changed(), Trigger::Startup).1);
    let (summary, announce) = scan_outcome(moth_core::i18n::Lang::English, Err("disk".into()), Trigger::Manual);
    assert!(!announce, "a failed scan announces nothing even when manual");
    assert_eq!(summary.line, "Moth couldn't look for installed games just now.");
}
