//! The classification step of a sync: non-games are kept out of the counts, noted once, and
//! never deleted. Local stub server, no real network.

use moth_core::stores::Store;
use moth_core::sync::SyncOutcome;

use super::tests::{owned, steam_answer, sync, world, STEAM_ID};
use super::*;
use crate::stub_http::serve;

fn mixed_library(target: &str) -> (u16, String) {
    if target.contains("GetOwnedGames") {
        let games = r#"{"response":{"games":[{"appid":10,"name":"Hades","playtime_forever":500},{"appid":20,"name":"Hades Soundtrack","playtime_forever":0},{"appid":30,"name":"Wallpaper Engine","playtime_forever":900},{"appid":40,"name":"ARC Raiders Playtest","playtime_forever":60}]}}"#;
        return (200, games.into());
    }
    steam_answer(target)
}

fn hidden_ids(w: &super::tests::World) -> Vec<String> {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let user = repo::current_user(&conn).unwrap();
    let prefs = repo::load_prefs(&conn, &user).unwrap();
    let mut ids: Vec<String> = crate::game_kinds::states(&conn, &prefs, &HashMap::new()).unwrap().into_iter().filter(|(_, s)| s.effective.hidden).map(|(a, _)| a).collect();
    ids.sort();
    ids
}

#[test]
fn a_sync_classifies_the_library_and_says_how_many_it_hid_once() {
    let (w, stub) = (world(), serve(mixed_library));
    let first = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(first.outcome, SyncOutcome::Done);
    assert_eq!(hidden_ids(&w), ["20", "30"]);
    assert_eq!(first.notes.iter().filter(|n| n.starts_with("Hid ")).collect::<Vec<_>>(), ["Hid 2 non-games"]);
    assert_eq!((first.counts.games, first.counts.non_games_hidden), (2, 2), "the headline counts games only");
    assert!(first.toast.starts_with("Steam refreshed: 2 games"), "{}", first.toast);
    assert_eq!(owned(&w), ["10", "20", "30", "40"], "nothing is deleted");

    let again = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(again.counts.non_games_hidden, 0);
    assert!(!again.notes.iter().any(|n| n.starts_with("Hid ")));
    assert_eq!(again.counts.games, 2);
}

#[test]
fn a_cached_steam_type_decides_on_the_next_sync() {
    let (w, stub) = (world(), serve(mixed_library));
    let types = serde_json::json!({"10": {"genres": [], "type": "game"}, "40": {"genres": [], "type": "dlc"}});
    crate::json_io::write_json(&w.data.join("genres.json"), &types).unwrap();
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(hidden_ids(&w), ["20", "30", "40"]);
    assert_eq!(s.counts.non_games_hidden, 3);
}

#[test]
fn a_game_the_person_marked_stays_a_game_through_every_sync() {
    let (w, stub) = (world(), serve(mixed_library));
    sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.kind_choice.insert("30".into(), "game".into());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
    }
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(hidden_ids(&w), ["20"]);
    assert_eq!((s.counts.games, s.counts.non_games_hidden), (3, 0));
    let _ = STEAM_ID;
}
