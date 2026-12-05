use super::*;
use moth_core::installed::folders;
use crate::installed_scan::tests::Tree;
use crate::undo;

fn db() -> rusqlite::Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

#[test]
fn a_location_must_exist_be_the_right_kind_and_not_a_system_folder() {
    let t = Tree::new("manual-check");
    let folder = t.dir("Games/Dwarf Fortress");
    let program = t.file("Games/Dwarf Fortress/df.exe", "x");
    let ok = check_location(moth_core::i18n::Lang::English, &folder, LocationKind::Folder, None).unwrap();
    assert!(!ok.program && ok.path.is_absolute());
    assert!(check_location(moth_core::i18n::Lang::English, &program, LocationKind::Program, None).unwrap().program);
    assert!(check_location(moth_core::i18n::Lang::English, &program, LocationKind::Folder, None).is_err(), "a program is not a folder");
    assert!(check_location(moth_core::i18n::Lang::English, &folder, LocationKind::Program, None).is_err(), "a folder is not a program");
    assert!(check_location(moth_core::i18n::Lang::English, &t.0.join("nope"), LocationKind::Folder, None).unwrap_err().contains("doesn't exist"));
    assert!(check_location(moth_core::i18n::Lang::English, Path::new("relative/path"), LocationKind::Program, None).is_err());
    assert!(check_location(moth_core::i18n::Lang::English, Path::new("/"), LocationKind::Folder, None).unwrap_err().contains("system folder"));
    assert!(check_location(moth_core::i18n::Lang::English, &t.0, LocationKind::Folder, t.0.to_str()).unwrap_err().contains("home folder"));
}

#[test]
fn windows_system_and_home_folders_are_refused_even_with_the_verbatim_prefix() {
    let home = r"C:\Users\Mira";
    for bad in [r"C:\", r"C:\Windows", r"\\?\C:\Windows", r"\\?\C:\", r"\\?\C:\Windows\System32", r"c:/windows", r"\\?\C:\Program Files"] {
        assert!(installed_scan::check_resolved_text(bad, Some(home)).is_err(), "{bad}");
    }
    for home_form in [r"C:\Users\Mira", r"\\?\C:\Users\Mira", r"c:\users\mira\"] {
        assert_eq!(installed_scan::check_resolved_text(r"\\?\C:\Users\Mira", Some(home_form)), Err(folders::Problem::HomeFolder), "{home_form}");
    }
    assert_eq!(installed_scan::check_resolved_text(r"\\?\D:\Games\Hades", Some(home)).as_deref(), Ok(r"D:\Games\Hades"));
}

#[test]
fn a_chosen_folder_is_stored_as_the_resolved_path_check_folder_returns() {
    let t = Tree::new("manual-resolved");
    let folder = t.dir("Games/../Games/Hades");
    let pick = check_location(moth_core::i18n::Lang::English, &folder, LocationKind::Folder, None).unwrap();
    assert_eq!(pick.path, PathBuf::from(installed_scan::check_folder(&folder, None).unwrap()));
    assert!(!pick.path.to_string_lossy().contains(".."));
}

#[test]
fn a_shell_a_system_program_or_a_generic_name_is_not_kept_as_a_games_program() {
    let t = Tree::new("manual-programs");
    for bad in ["bash", "Launcher.exe", "game.exe", "setup.exe", "run.sh", "a.s"] {
        let file = t.file(&format!("g/{bad}"), "x");
        assert!(check_location(moth_core::i18n::Lang::English, &file, LocationKind::Program, None).is_err(), "{bad}");
    }
    let launcher = t.file("g/EpicGamesLauncher.exe", "x");
    assert!(check_location(moth_core::i18n::Lang::English, &launcher, LocationKind::Program, None).is_ok());
    #[cfg(unix)]
    assert!(check_location(moth_core::i18n::Lang::English, Path::new("/bin/sh"), LocationKind::Program, None).is_err());
}

#[test]
fn a_program_is_recorded_for_the_watcher_and_counts_as_installed() {
    let conn = db();
    let pick = Pick { path: "/games/df/df".into(), program: true };
    let appid = register(&conn, "Dwarf Fortress", Some(&pick), "t").unwrap();
    assert_eq!(appid, "local:dwarf-fortress");
    assert_eq!(repo::load_exe_paths(&conn).unwrap()[&appid], "/games/df/df");
    assert!(repo::load_game_dirs(&conn).unwrap().is_empty());
    let installed = store::load_installed(&conn).unwrap();
    assert_eq!(installed[&appid].source, "manual");
    assert!(repo::is_detectable(&conn, &appid).unwrap());
}

#[test]
fn a_folder_goes_to_game_dirs() {
    let conn = db();
    let appid = register(&conn, "Cataclysm", Some(&Pick { path: "/games/cdda".into(), program: false }), "t").unwrap();
    assert_eq!(repo::load_game_dirs(&conn).unwrap()[&appid], "/games/cdda");
    assert!(repo::load_exe_paths(&conn).unwrap().is_empty());
}

#[test]
fn without_a_location_the_game_is_added_but_not_marked_installed() {
    let conn = db();
    let appid = register(&conn, "Boxed Copy", None, "t").unwrap();
    assert!(repo::load_local_games(&conn).unwrap().contains_key(&appid));
    assert!(store::load_installed(&conn).unwrap().is_empty());
    assert!(!repo::is_detectable(&conn, &appid).unwrap());
}

#[test]
fn a_game_that_already_exists_is_refused_even_under_another_spelling() {
    let conn = db();
    register(&conn, "Half-Life", None, "t").unwrap();
    assert!(register(&conn, "Half Life", None, "t").unwrap_err().contains("already in your Library"));
}

#[test]
fn undoing_the_add_removes_the_game_and_every_trace() {
    let mut conn = db();
    let pick = Pick { path: "/games/df/df".into(), program: true };
    let appid = register(&conn, "Dwarf Fortress", Some(&pick), "t").unwrap();
    undo::apply(&mut conn, UndoEntry::Import { session_ids: vec![], local_games: vec![appid.clone()] }).unwrap();
    assert!(repo::load_local_games(&conn).unwrap().is_empty());
    assert!(store::load_installed(&conn).unwrap().is_empty());
    assert!(repo::load_exe_paths(&conn).unwrap().is_empty() && repo::load_game_dirs(&conn).unwrap().is_empty());
}

#[test]
fn a_failed_registration_leaves_nothing_behind() {
    let conn = db();
    register(&conn, "Taken", None, "t").unwrap();
    let before = repo::load_local_games(&conn).unwrap().len();
    let result = crate::db::write_msg(&conn, |c| register(c, "Taken", Some(&Pick { path: "/x".into(), program: true }), "t"));
    assert!(result.is_err());
    assert_eq!(repo::load_local_games(&conn).unwrap().len(), before);
    assert!(repo::load_exe_paths(&conn).unwrap().is_empty());
}

fn wishlist(conn: &mut rusqlite::Connection, name: &str) -> String {
    let user = repo::current_user(conn).unwrap();
    let mut prefs = repo::load_prefs(conn, &user).unwrap();
    let appid = crate::commands::add_to_wishlist_cmd(conn, &mut prefs, name, None, "2026-11-28").unwrap();
    repo::save_prefs(conn, &user, &prefs).unwrap();
    appid
}

#[test]
fn a_wishlisted_game_is_adopted_into_the_library_with_its_location_and_undo_puts_it_back_on_the_wishlist() {
    let mut conn = db();
    let wished = wishlist(&mut conn, "Silksong");
    let pick = Pick { path: "/games/silksong/run.sh".into(), program: true };
    let (appid, entry) = add_game(&mut conn, "Silksong", Some(&pick), "t").unwrap();
    assert_eq!(appid, wished);
    let user = repo::current_user(&conn).unwrap();
    assert!(repo::load_prefs(&conn, &user).unwrap().wishlist.is_empty());
    assert_eq!(repo::load_exe_paths(&conn).unwrap().get(&appid).map(String::as_str), Some("/games/silksong/run.sh"));
    assert!(repo::load_local_games(&conn).unwrap().contains_key(&appid), "the row is kept");
    undo::apply(&mut conn, entry).unwrap();
    assert_eq!(repo::load_prefs(&conn, &user).unwrap().wishlist, vec![appid.clone()]);
    assert!(repo::load_local_games(&conn).unwrap().contains_key(&appid), "undo does not delete a game that was already wishlisted");
    assert!(repo::load_exe_paths(&conn).unwrap().is_empty(), "the program the add attached goes");
    assert!(store::load_installed(&conn).unwrap().is_empty(), "and so does its installed mark");
}

#[test]
fn undoing_an_adoption_puts_back_the_location_the_game_had_before() {
    let mut conn = db();
    let wished = wishlist(&mut conn, "Hollow Knight");
    repo::set_exe_path(&conn, &wished, "/old/run").unwrap();
    let pick = Pick { path: "/new/run".into(), program: true };
    let (appid, entry) = add_game(&mut conn, "Hollow Knight", Some(&pick), "t").unwrap();
    assert_eq!(repo::load_exe_paths(&conn).unwrap()[&appid], "/new/run");
    undo::apply(&mut conn, entry).unwrap();
    assert_eq!(repo::load_exe_paths(&conn).unwrap()[&appid], "/old/run");
    assert!(store::load_installed(&conn).unwrap().is_empty());
}

#[test]
fn undoing_an_adoption_leaves_a_location_changed_since_alone() {
    let mut conn = db();
    wishlist(&mut conn, "Celeste");
    let (appid, entry) = add_game(&mut conn, "Celeste", Some(&Pick { path: "/a/run".into(), program: true }), "t").unwrap();
    repo::set_exe_path(&conn, &appid, "/changed/later").unwrap();
    undo::apply(&mut conn, entry).unwrap();
    assert_eq!(repo::load_exe_paths(&conn).unwrap()[&appid], "/changed/later");
}

#[test]
fn a_game_in_the_library_is_still_refused() {
    let mut conn = db();
    add_game(&mut conn, "Hades", None, "t").unwrap();
    assert!(add_game(&mut conn, "Hades", None, "t").err().unwrap().contains("already in your Library"));
}

#[test]
fn the_manual_game_commands_check_the_wipe_flag() {
    assert!(include_str!("../manual_game.rs").contains("wiping.check()?"));
}
