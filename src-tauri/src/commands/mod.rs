use crate::ipc::IpcResult;
use std::path::PathBuf;

use rusqlite::Connection;
use tauri::State;


use crate::{repo, views};


mod play;
mod saved_views;
mod store;
mod tonight;
mod wishlist;

#[cfg(test)]
mod hot_paths_tests;

pub use play::*;
pub use saved_views::*;
pub use store::*;
pub use tonight::*;
pub use wishlist::*;

pub struct AppState {
    pub data_dir: PathBuf,
    pub repo_root: PathBuf,
}

impl AppState {
    pub(crate) fn db_path(&self) -> PathBuf {
        self.data_dir.join("moth.sqlite3")
    }

    pub(crate) fn open(&self) -> Result<Connection, String> {
        crate::db::open(&self.db_path()).map_err(|e| e.to_string())
    }

    pub(crate) fn open_read(&self) -> Result<Connection, String> {
        let conn = self.open()?;
        conn.pragma_update(None, "query_only", true).map_err(|e| e.to_string())?;
        Ok(conn)
    }
}

/// The ASCII letters and digits of the name joined by dashes. A name whose slug would not be its own
/// (letters outside ASCII, `+`/`#`-style symbols that tell titles apart, nothing left at all) also
/// gets a short hash of the whole NFC lower-case name: the same name always gives the same slug,
/// different names differ. See `moth_core::emulation::slug_capped`.
pub(crate) fn slugify(name: &str) -> String {
    moth_core::emulation::slug_capped(name, usize::MAX)
}

/// The slug local games had before symbol-only differences ('C++' and 'C#') were told apart: only
/// names with non-ASCII letters were hashed. Rows minted with it keep their ids.
pub(crate) fn legacy_slugify(name: &str) -> String {
    moth_core::emulation::legacy_slug(name, usize::MAX, true)
}

/// The `local:` appid for a name: the id an earlier Moth gave a game of exactly this name if there is
/// one, else the collision-safe slug.
pub(crate) fn local_appid_for(conn: &Connection, name: &str) -> rusqlite::Result<String> {
    let current = format!("local:{}", slugify(name));
    let legacy = format!("local:{}", legacy_slugify(name));
    if legacy != current {
        let old: Option<String> = conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [&legacy], |r| r.get(0)).ok();
        if old.is_some_and(|n| moth_core::emulation::name_key(&n) == moth_core::emulation::name_key(name)) {
            return Ok(legacy);
        }
    }
    Ok(current)
}

pub(crate) fn refuse_merged_alias(conn: &Connection, name: &str) -> Result<(), String> {
    let appid = local_appid_for(conn, name).map_err(|e| e.to_string())?;
    if crate::set_events::hidden_aliases(conn).map_err(|e| e.to_string())?.contains(&appid) {
        return Err(moth_core::i18n::tr_with(repo::language(conn), "{} is already in your Library.", &[name]));
    }
    Ok(())
}

pub(crate) fn resolve_or_create_appid(conn: &Connection, name: &str, appid: Option<&str>) -> Result<String, String> {
    if let Some(appid) = appid {
        if !appid.is_empty() {
            return Ok(appid.to_string());
        }
    }
    let appid = local_appid_for(conn, name).map_err(|e| e.to_string())?;
    repo::insert_local_game(conn, &appid, name).map_err(|e| e.to_string())?;
    Ok(appid)
}

/// Read-only views run off the main thread (`async`), so building them never stalls the window
/// (Phase 12f). Commands that change data queue on the writer, one at a time.
#[tauri::command(async)]
pub fn get_watch_status(state: State<AppState>) -> IpcResult<views::LiveStatus> {
    let conn = state.open_read()?;
    Ok(views::live_status(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

pub(crate) fn current_os() -> moth_core::launch::Os {
    if cfg!(windows) {
        moth_core::launch::Os::Windows
    } else if cfg!(target_os = "macos") {
        moth_core::launch::Os::Mac
    } else {
        moth_core::launch::Os::Linux
    }
}

pub(crate) fn ensure_game_known(conn: &Connection, appid: &str) -> Result<(), String> {
    if repo::game_known(conn, appid).map_err(|e| e.to_string())? {
        Ok(())
    } else {
        Err(format!("no game {appid} in the library"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::*;

    #[test]
    fn the_read_views_work_on_a_connection_that_cannot_write() {
        let dir = std::env::temp_dir().join(format!("moth-readonly-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Alpha')", []).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let ro = state.open_read().unwrap();
        assert!(ro.execute("DELETE FROM local_games", []).is_err(), "the connection must refuse writes");
        let world = crate::library::World::load(&ro, &dir).unwrap();
        crate::library::library_view(&world);
        crate::arrivals::build_view(&ro).unwrap();
        crate::phone_games::build_view(&ro).unwrap();
        crate::public_page::build_view(&ro, &dir).unwrap();
        crate::tonight::build_view(&ro, &dir).unwrap();
        crate::year::build_view(&ro, &dir, Default::default()).unwrap();
        crate::emulators::view(&ro).unwrap();
        crate::placement::Loaded::load(&ro).unwrap().view();
        crate::rewind::month_list(&ro, &dir).unwrap();
        crate::rewind::nudge_list(&ro, &dir).unwrap();
        crate::coming_back::build(&ro, &dir, "local:a", chrono::Utc::now(), chrono::Local).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_profile_and_prefs_rows_exist_after_open_and_reading_adds_none() {
        let conn = mem_conn();
        let count = |t: &str| conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        let (profiles, prefs) = (count("profiles"), count("prefs"));
        assert!(profiles >= 1 && prefs >= 1);
        conn.pragma_update(None, "query_only", true).unwrap();
        repo::load_profile(&conn).unwrap();
        assert_eq!((count("profiles"), count("prefs")), (profiles, prefs));
    }

    #[test]
    fn ascii_names_keep_their_plain_slug() {
        assert_eq!(slugify("Half-Life 2"), "half-life-2");
        assert_eq!(slugify("Half Life 2"), "half-life-2");
        assert!(slugify("  !!  ").starts_with("game-"), "nothing left of it: told apart by a hash");
        assert_eq!(legacy_slugify("  !!  "), "game");
    }

    #[test]
    fn a_name_spelled_with_combining_marks_keeps_the_id_it_was_given_before() {
        let nfd = "Poke\u{301}mon Go";
        let original = "poke-mon-go".to_string();
        assert_eq!(legacy_slugify(nfd), original);
        let conn = mem_conn();
        repo::insert_local_game(&conn, &format!("local:{original}"), nfd).unwrap();
        assert_eq!(resolve_or_create_appid(&conn, nfd, None).unwrap(), format!("local:{original}"));
        assert_eq!(crate::repo::load_local_games(&conn).unwrap().len(), 1);
    }

    #[test]
    fn names_that_differ_only_in_symbols_are_two_games_and_old_ids_are_kept() {
        assert_ne!(slugify("C++"), slugify("C#"));
        let conn = mem_conn();
        let first = resolve_or_create_appid(&conn, "C#", None).unwrap();
        let second = resolve_or_create_appid(&conn, "C++", None).unwrap();
        assert_ne!(first, second);
        assert_eq!(resolve_or_create_appid(&conn, "C++", None).unwrap(), second, "idempotent");
        assert_eq!(crate::repo::load_local_games(&conn).unwrap().len(), 2);

        let old = mem_conn();
        repo::insert_local_game(&old, "local:c", "C#").unwrap();
        assert_eq!(resolve_or_create_appid(&old, "c#", None).unwrap(), "local:c", "a game minted before keeps its id");
        let plus = resolve_or_create_appid(&old, "C++", None).unwrap();
        assert_ne!(plus, "local:c", "another name does not take over the old id");
        repo::insert_local_game(&old, "local:half-life-2", "Half-Life 2").unwrap();
        assert_eq!(resolve_or_create_appid(&old, "Half-Life 2", None).unwrap(), "local:half-life-2");
    }

    #[test]
    fn non_ascii_names_get_distinct_stable_slugs() {
        let (a, b) = (slugify("原神"), slugify("崩壊"));
        assert_ne!(a, b);
        assert!(a.starts_with("game-") && a.len() == "game-".len() + 8);
        assert_eq!(a, slugify("原神"), "the same name gives the same slug");
        assert_eq!(a, slugify(" 原神 "));
        assert!(slugify("Pokémon").starts_with("pok-mon-") && slugify("Pokémon") != slugify("Pokémon Go"));
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }

    #[test]
    fn two_cjk_games_are_two_library_entries() {
        let conn = mem_conn();
        let first = resolve_or_create_appid(&conn, "原神", None).unwrap();
        let second = resolve_or_create_appid(&conn, "崩壊", None).unwrap();
        assert_ne!(first, second);
        assert_eq!(resolve_or_create_appid(&conn, "原神", None).unwrap(), first);
        assert_eq!(crate::repo::load_local_games(&conn).unwrap().len(), 2);
    }
}


#[cfg(test)]
pub(super) mod test_support {
    use super::*;

    pub(super) fn mem_conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    pub(super) fn known_steam_game(conn: &Connection, detectable: bool) -> &'static str {
        repo::insert_local_game(conn, "570", "Dota 2").unwrap();
        if detectable {
            conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('570', '/x/dota')", []).unwrap();
        }
        "570"
    }
}
