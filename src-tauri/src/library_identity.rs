//! "Same game as…": records which copies are one game in `game_identity`, the table the duplicate
//! merge already writes (`merge.rs`), and takes a copy back out. Grouping itself is
//! `moth_core::copies::group_copies`; the rows to write are planned in `moth_core::same_game`.

use crate::ipc::IpcResult;
use rusqlite::Connection;
use std::collections::{BTreeSet, HashMap};
use tauri::State;

use moth_core::same_game::{self, CandidateGame, IdentityRow, SameGameCandidates};
use moth_core::toasts;

use crate::commands::AppState;
use crate::library::World;
use crate::library_commands::{err, load, name_of, respond, Change};
use crate::undo::{UndoEntry, UndoStore};

/// What a row was before a write, so undo puts it back (`None`: there was no row).
pub type IdentityBefore = Vec<(String, Option<String>, Option<bool>)>;

pub fn snapshot<'a>(conn: &Connection, appids: impl IntoIterator<Item = &'a String>) -> anyhow::Result<IdentityBefore> {
    let current = crate::repo::load_identities(conn)?;
    let flags = crate::set_events::identity_merge_flags(conn)?;
    Ok(appids.into_iter().map(|appid| (appid.clone(), current.get(appid).cloned(), flags.get(appid).copied())).collect())
}

fn capture(conn: &Connection, rows: &[IdentityRow]) -> anyhow::Result<IdentityBefore> {
    snapshot(conn, rows.iter().map(|(appid, _)| appid))
}

fn write(conn: &Connection, rows: &[IdentityRow]) -> anyhow::Result<()> {
    crate::db::write(conn, |tx| {
        for (appid, canonical) in rows {
            let own = (appid == canonical).then_some(false);
            crate::set_events::put_identity_as(tx, appid, Some(canonical), own)?;
        }
        Ok(())
    })
}

/// Puts the rows back to what they were (undo).
pub fn restore(conn: &Connection, before: &IdentityBefore, after: &IdentityBefore) -> anyhow::Result<()> {
    if before.is_empty() {
        return Ok(());
    }
    crate::db::write(conn, |tx| {
        let now = snapshot(tx, before.iter().map(|(appid, ..)| appid))?;
        let mut put_back = 0;
        for (((appid, canonical, merged), (current, written)), was) in before.iter().zip(now.iter().zip(after)).zip(before) {
            if current != written || was == written {
                continue;
            }
            crate::set_events::put_identity_as(tx, appid, canonical.as_deref(), *merged)?;
            put_back += 1;
        }
        if put_back == 0 {
            return Err(crate::undo::NothingToUndo.into());
        }
        Ok(())
    })
}

fn apply(conn: &Connection, rows: &[IdentityRow]) -> Result<UndoEntry, String> {
    let (before, after) = crate::db::write_msg(conn, |tx| {
        let before = capture(tx, rows).map_err(err)?;
        write(tx, rows).map_err(err)?;
        let after = capture(tx, rows).map_err(err)?;
        Ok((before, after))
    })?;
    Ok(UndoEntry::GameIdentity { before, after })
}

fn owned_game<'a>(w: &'a World, appid: &str) -> Result<&'a crate::views::GameCard, String> {
    w.card(appid).filter(|c| c.ownership != "wishlist").ok_or_else(|| format!("no owned game {appid}"))
}

pub fn candidates(w: &World, appid: &str, query: &str) -> Result<SameGameCandidates, String> {
    let name = owned_game(w, appid)?.name.clone();
    let own = w.members(appid);
    let games: Vec<CandidateGame> = w
        .groups
        .iter()
        .filter(|g| g.members.iter().all(|m| !own.contains(m)))
        .filter(|g| g.members.first().and_then(|m| w.card(m)).is_some_and(|c| c.ownership != "wishlist"))
        .filter_map(|g| {
            let primary = w.card(&g.primary)?;
            let mut stores: Vec<String> = Vec::new();
            for m in &g.members {
                let s = moth_core::stores::store_of(m).to_string();
                if !stores.contains(&s) {
                    stores.push(s);
                }
            }
            Some(CandidateGame { appid: g.primary.clone(), name: primary.name.clone(), stores })
        })
        .collect();
    Ok(same_game::candidates(w.lang(), &name, query, &games))
}

pub fn link_plan(w: &World, appid: &str, other: &str, links: &std::collections::HashMap<String, String>) -> Result<Vec<IdentityRow>, String> {
    owned_game(w, appid)?;
    owned_game(w, other)?;
    let (mine, theirs) = (w.members(appid), w.members(other));
    if mine.iter().any(|m| theirs.contains(m)) {
        return Err("those are already one game".to_string());
    }
    Ok(same_game::link_rows(&mine, &theirs, links))
}

pub(crate) fn link_change(state: &AppState, undo: &UndoStore, appid: &str, other: &str) -> Change {
    let (mut conn, w) = load(state)?;
    let links = crate::repo::load_identities(&conn).map_err(err)?;
    let rows = link_plan(&w, appid, other, &links)?;
    let toast = toasts::same_game_linked(w.lang(), &name_of(&w, appid), &name_of(&w, other));
    let entry = apply(&conn, &rows)?;
    respond(state, &mut conn, undo, entry, Some(appid), toast)
}

/// "Add another copy": links two games into one.
#[tauri::command]
pub async fn library_add_copy(app: tauri::AppHandle, appid: String, other: String) -> IpcResult<crate::library_commands::LibraryChange> {
    crate::writer::run(&app, "library_add_copy", move |app| library_add_copy_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, other)).await
}

pub fn library_add_copy_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, other: String) -> Change {
    wiping.check()?;
    link_change(&state, &undo, &appid, &other)
}

/// The games "Add another copy" offers, matching a typed name.
#[tauri::command(async)]
pub fn get_add_copy_candidates(state: State<AppState>, appid: String, query: String) -> IpcResult<SameGameCandidates> {
    let (_, w) = crate::library_commands::load_read(&state)?;
    Ok(candidates(&w, &appid, &query)?)
}

pub fn unlink_plan(w: &World, appid: &str, copy_appid: &str, links: &HashMap<String, String>, merged: &BTreeSet<String>) -> Result<Vec<IdentityRow>, String> {
    owned_game(w, appid)?;
    let members = w.members(appid);
    if !members.iter().any(|m| m == copy_appid) || members.len() < 2 {
        return Err(format!("{copy_appid} is not one of this game's copies"));
    }
    Ok(same_game::unlink_rows(&members, copy_appid, links, merged))
}

pub(crate) fn unlink_change(state: &AppState, undo: &UndoStore, appid: &str, copy_appid: &str) -> Change {
    let (mut conn, w) = load(state)?;
    let merged = crate::set_events::merged_aliases(&conn).map_err(err)?;
    let links = crate::repo::load_identities(&conn).map_err(err)?;
    let rows = unlink_plan(&w, appid, copy_appid, &links, &merged)?;
    let toast = toasts::not_same_game(w.lang(), &name_of(&w, appid), moth_core::stores::store_of(copy_appid));
    let entry = apply(&conn, &rows)?;
    respond(state, &mut conn, undo, entry, Some(appid), toast)
}

/// "Split": needs two or more copies.
#[tauri::command]
pub async fn library_split_copy(app: tauri::AppHandle, appid: String, copy_appid: String) -> IpcResult<crate::library_commands::LibraryChange> {
    crate::writer::run(&app, "library_split_copy", move |app| library_split_copy_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, copy_appid)).await
}

pub fn library_split_copy_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, copy_appid: String) -> Change {
    wiping.check()?;
    unlink_change(&state, &undo, &appid, &copy_appid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library, repo};

    fn scratch(games: &[(&str, &str)]) -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-identity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        for (id, name) in games {
            repo::insert_local_game(&conn, id, name).unwrap();
        }
        (dir, conn)
    }

    fn world(conn: &Connection, dir: &std::path::Path) -> World {
        World::load(conn, dir).unwrap()
    }

    fn copies_of(w: &World, appid: &str) -> Vec<String> {
        w.members(appid)
    }

    #[test]
    fn a_game_with_a_linked_phone_app_gets_a_google_play_segment_and_one_tile_for_its_copies() {
        let (dir, conn) = scratch(&[("local:zenless-zone-zero", "Zenless Zone Zero"), ("local:other", "Other")]);
        conn.execute("INSERT INTO shared_games (appid, name) VALUES ('epic:825cd0b5286c404289d456d47561cc1a', 'Zenless Zone Zero')", []).unwrap();
        let stores_of = |conn: &Connection| {
            let w = world(conn, &dir);
            let view = library::library_view(&w);
            let tile = |id: &str| view.tiles.iter().find(|t| t.appid == id).map(|t| t.stores.clone());
            (view.total, tile("epic:825cd0b5286c404289d456d47561cc1a"), tile("local:other"))
        };
        assert_eq!(stores_of(&conn), (2, Some(vec!["Epic".to_string(), "Local".to_string()]), Some(vec!["Local".to_string()])));
        crate::phone_usage::map_package(&conn, "com.HoYoverse.Nap", "local:zenless-zone-zero").unwrap();
        assert_eq!(stores_of(&conn), (2, Some(vec!["Epic".to_string(), "Local".to_string(), "Google Play".to_string()]), Some(vec!["Local".to_string()])));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn linking_groups_two_differently_named_games_and_undo_splits_them() {
        let (dir, mut conn) = scratch(&[("1", "Hades"), ("gog:7", "Hades (GOG Edition)"), ("xbox:3", "Other game")]);
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "gog:7"), vec!["gog:7"]);
        let rows = link_plan(&w, "gog:7", "1", &Default::default()).unwrap();
        let entry = apply(&conn, &rows).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "gog:7"), vec!["1", "gog:7"]);
        let card = library::card_view(&w, "gog:7").unwrap();
        assert_eq!((card.appid.as_str(), card.same_game.unwrap().copies.len()), ("1", 2));
        assert_eq!(library::library_view(&w).total, 2);

        crate::undo::apply(&mut conn, entry).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "gog:7"), vec!["gog:7"]);
        assert!(repo::load_identities(&conn).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undo_of_a_link_that_was_changed_again_since_says_nothing_to_undo_and_leaves_the_newer_link() {
        let (dir, mut conn) = scratch(&[("1", "Hades"), ("gog:7", "Hades (GOG Edition)"), ("2", "Other")]);
        let w = world(&conn, &dir);
        let rows = link_plan(&w, "gog:7", "1", &Default::default()).unwrap();
        let entry = apply(&conn, &rows).unwrap();
        crate::set_events::put_identity(&conn, "gog:7", Some("2")).unwrap();
        let err = crate::undo::apply(&mut conn, entry).unwrap_err();
        assert!(err.is::<crate::undo::NothingToUndo>());
        assert_eq!(repo::load_identities(&conn).unwrap().get("gog:7").map(String::as_str), Some("2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undo_that_could_only_rewrite_unchanged_rows_says_nothing_to_undo() {
        let (dir, mut conn) = scratch(&[("1", "Hades"), ("gog:7", "Hades (GOG Edition)"), ("epic:9", "Hades (Epic)")]);
        crate::set_events::put_identity(&conn, "gog:7", Some("1")).unwrap();
        let before = vec![("gog:7".to_string(), Some("1".to_string()), Some(false)), ("epic:9".to_string(), None, None)];
        let after = snapshot(&conn, before.iter().map(|(a, ..)| a)).unwrap();
        let mut stale = after.clone();
        stale[1].1 = Some("1".into());
        let entry = UndoEntry::GameIdentity { before, after: stale };
        let err = crate::undo::apply(&mut conn, entry).unwrap_err();
        assert!(err.is::<crate::undo::NothingToUndo>());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn splitting_keeps_the_merge_flag_of_a_merged_alias_that_is_re_pointed_and_undo_puts_it_back() {
        let (dir, mut conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades"), ("local:m", "Hades")]);
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('gog:1', '1')", []).unwrap();
        crate::set_events::put_merged_identity(&conn, "local:m", "1").unwrap();
        crate::set_events::sync_identities(&conn).unwrap();
        let flagged = crate::set_events::merged_aliases(&conn).unwrap();
        assert!(flagged.contains("local:m"));
        let w = world(&conn, &dir);
        let rows = unlink_plan(&w, "1", "gog:1", &repo::load_identities(&conn).unwrap(), &BTreeSet::new()).unwrap();
        assert!(rows.contains(&("local:m".to_string(), "1".to_string())));
        let entry = apply(&conn, &rows).unwrap();
        assert_eq!(crate::set_events::merged_aliases(&conn).unwrap(), flagged);
        assert_eq!(repo::load_identities(&conn).unwrap().get("gog:1").map(String::as_str), Some("gog:1"));
        crate::undo::apply(&mut conn, entry).unwrap();
        assert_eq!(crate::set_events::merged_aliases(&conn).unwrap(), flagged);
        assert_eq!(repo::load_identities(&conn).unwrap().get("gog:1").map(String::as_str), Some("1"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn linking_into_a_group_follows_the_root_its_links_already_name_so_no_loop_forms() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("xbox:3", "Hades Xbox"), ("gog:7", "Zagreus")]);
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('1', 'xbox:3')", []).unwrap();
        let w = world(&conn, &dir);
        let links = repo::load_identities(&conn).unwrap();
        apply(&conn, &link_plan(&w, "gog:7", "1", &links).unwrap()).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "gog:7").len(), 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chain_of_links_groups_as_one_game_and_linking_re_points_a_root_not_owned_here() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("gog:7", "Zagreus"), ("xbox:3", "Other")]);
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('gog:7', '1'), ('1', 'psn:h')", []).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "gog:7").len(), 2);
        let links = repo::load_identities(&conn).unwrap();
        let rows = link_plan(&w, "xbox:3", "1", &links).unwrap();
        assert!(rows.contains(&("xbox:3".to_string(), "psn:h".to_string())) && rows.contains(&("gog:7".to_string(), "psn:h".to_string())));
        apply(&conn, &rows).unwrap();
        assert_eq!(copies_of(&world(&conn, &dir), "xbox:3").len(), 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn splitting_off_a_root_takes_only_that_copy_and_re_points_the_far_copies_but_not_merged_aliases() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades")]);
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('gog:1', '1'), ('psn:h', '1'), ('local:m', '1')", []).unwrap();
        crate::set_events::put_merged_identity(&conn, "local:m", "1").unwrap();
        let w = world(&conn, &dir);
        let merged = crate::set_events::merged_aliases(&conn).unwrap();
        assert!(merged.contains("local:m"));
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('local:old', '1')", []).unwrap();
        crate::set_events::sync_identities(&conn).unwrap();
        let merged = crate::set_events::merged_aliases(&conn).unwrap();
        assert!(merged.contains("local:old") && !merged.contains("psn:h"));
        let links = repo::load_identities(&conn).unwrap();
        let rows = unlink_plan(&w, "1", "1", &links, &merged).unwrap();
        assert!(rows.contains(&("psn:h".to_string(), "gog:1".to_string())));
        assert!(!rows.iter().any(|(a, _)| a == "local:m" || a == "local:old"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn add_another_copy_and_split_are_the_link_and_unlink_a_card_can_reach() {
        let dir = std::env::temp_dir().join(format!("moth-addcopy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let undo = UndoStore::default();
        let conn = state.open().unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "epic:z", "Zagreus").unwrap();
        let added = link_change(&state, &undo, "1", "epic:z").unwrap();
        let sections = &added.card.as_ref().unwrap().details.sections.copies;
        assert_eq!((sections.rows.len(), sections.can_split), (2, true));
        let split = unlink_change(&state, &undo, "1", "epic:z").unwrap();
        assert_eq!(split.card.as_ref().unwrap().details.sections.copies.rows.len(), 1);
        assert!(unlink_change(&state, &undo, "1", "epic:z").is_err(), "one copy has nothing to split");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn linking_a_game_that_already_has_copies_brings_them_all() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades"), ("epic:z", "Zagreus")]);
        let w = world(&conn, &dir);
        apply(&conn, &link_plan(&w, "epic:z", "1", &Default::default()).unwrap()).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "epic:z"), vec!["1", "gog:1", "epic:z"]);
        assert!(link_plan(&w, "epic:z", "1", &Default::default()).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn not_the_same_game_splits_a_name_match_and_undo_rejoins_it() {
        let (dir, mut conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades")]);
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "1").len(), 2);
        let entry = apply(&conn, &unlink_plan(&w, "1", "gog:1", &HashMap::new(), &BTreeSet::new()).unwrap()).unwrap();
        let w = world(&conn, &dir);
        assert_eq!((copies_of(&w, "1"), copies_of(&w, "gog:1")), (vec!["1".to_string()], vec!["gog:1".to_string()]));
        assert_eq!(library::library_view(&w).total, 2);
        crate::undo::apply(&mut conn, entry).unwrap();
        assert_eq!(copies_of(&world(&conn, &dir), "1").len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unlinking_the_canonical_copy_keeps_the_others_together() {
        let (dir, conn) = scratch(&[("1", "A"), ("gog:1", "B"), ("epic:1", "C")]);
        let w = world(&conn, &dir);
        apply(&conn, &link_plan(&w, "gog:1", "1", &Default::default()).unwrap()).unwrap();
        let w = world(&conn, &dir);
        apply(&conn, &link_plan(&w, "epic:1", "1", &Default::default()).unwrap()).unwrap();
        let w = world(&conn, &dir);
        assert_eq!(copies_of(&w, "1").len(), 3);
        apply(&conn, &unlink_plan(&w, "1", "1", &HashMap::new(), &BTreeSet::new()).unwrap()).unwrap();
        let w = world(&conn, &dir);
        assert_eq!((copies_of(&w, "1"), copies_of(&w, "gog:1")), (vec!["1".to_string()], vec!["gog:1".to_string(), "epic:1".to_string()]));
        assert!(unlink_plan(&w, "1", "gog:1", &HashMap::new(), &BTreeSet::new()).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn candidates_exclude_the_games_own_copies_and_the_wishlist() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades"), ("2", "Hades II"), ("3", "Celeste")]);
        let w = world(&conn, &dir);
        let names: Vec<String> = candidates(&w, "1", "hades").unwrap().results.into_iter().map(|r| r.name).collect();
        assert_eq!(names, vec!["Hades II"]);
        assert!(candidates(&w, "nope", "x").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_launcher_sync_still_skips_a_merged_alias_but_not_a_linked_copy() {
        let (dir, conn) = scratch(&[("1", "Hades"), ("gog:1", "Hades GOG")]);
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('local:alias--1', '1'), ('gog:1', '1')", []).unwrap();
        let found = |appid: &str| crate::launchers::DiscoveredGame { appid: appid.into(), name: "x".into(), executable: None, directory: None, installed_via: None };
        repo::sync_discovered_games(&conn, &[found("local:alias--1"), found("gog:1")]).unwrap();
        let known = repo::load_local_games(&conn).unwrap();
        assert!(!known.contains_key("local:alias--1") && known.contains_key("gog:1"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
