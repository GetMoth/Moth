//! The itch.io and Xbox steps of a sync, against a local stub server (no real network).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use moth_core::stores::Store;
use moth_core::sync::{SyncOutcome, SyncProgress};

use super::tests::{owned, steam_answer, sync, sync_state, world, World, STEAM_ID};
use super::*;
use crate::stub_http::{serve, Stub};

const ITCH_KEY: &str = "ITCHSECRET0123456789abcdefghijklmnop";
const XBOX_KEY: &str = "xblsecret-0123456789-abcdefghijklmnop";

fn connect(w: &World, store: &str, key: &str, user: &str) {
    std::fs::write(w.data.join(format!("{store}_auth.json")), format!(r#"{{"api_key":"{key}","user_id":"{user}","username":"name-{user}"}}"#)).unwrap();
}

fn page(n: usize) -> String {
    match n {
        1 => r#"{"owned_keys":[{"game":{"id":1,"title":"Celeste Classic"}},{"game":{"id":2,"title":"Dust"}},{"game_id":9}]}"#.into(),
        2 => r#"{"owned_keys":[{"game":{"id":3,"title":"Night in the Woods"}},{"game":{"id":1,"title":"Celeste Classic"}}]}"#.into(),
        _ => r#"{"owned_keys":[]}"#.into(),
    }
}

const XBOX_TITLES: &str = r#"{"titles":[
  {"titleId":"1001","name":"Halo Infinite","minutesPlayed":600,"achievement":{"currentAchievements":12,"totalAchievements":50}},
  {"titleId":"1002","name":"Forza","achievement":{"currentAchievements":3,"totalAchievements":10}},
  {"titleId":"1003"},
  {"titleId":"1004","name":"Sparse"}
]}"#;

fn page_of(target: &str) -> usize {
    target.split("page=").nth(1).and_then(|p| p.parse().ok()).unwrap_or(0)
}

/// Steam, itch.io and OpenXBL behind one address, told apart by path.
fn everything() -> Stub {
    serve(|t| {
        if t.starts_with("/profile/owned-keys") {
            (200, page(page_of(t)))
        } else if t == "/achievements" {
            (200, XBOX_TITLES.into())
        } else {
            steam_answer(t)
        }
    })
}

fn rows(w: &World, bucket: &str) -> Vec<(String, i64)> {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let mut out: Vec<(String, i64)> = repo::load_owned_games(&conn, bucket).unwrap().into_iter().map(|(a, g)| (a, g.playtime_minutes)).collect();
    out.sort();
    out
}

#[test]
fn an_itch_sync_reads_every_page_once_per_game_and_sends_the_key_only_in_a_header() {
    let (w, stub) = (world(), everything());
    connect(&w, "itch", ITCH_KEY, "4242");
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!((s.counts.games, s.counts.games_added), (3, 3));
    assert_eq!(s.toast, "itch.io refreshed: 3 games, 3 new");
    assert_eq!(rows(&w, "itch:4242"), [("itch:1".to_string(), 0), ("itch:2".to_string(), 0), ("itch:3".to_string(), 0)]);
    assert_eq!(stub.requests(), ["/profile/owned-keys?page=1", "/profile/owned-keys?page=2", "/profile/owned-keys?page=3"]);
    assert!(stub.heads().iter().all(|h| h.to_lowercase().contains(&format!("authorization: bearer {}", ITCH_KEY.to_lowercase()))));
    assert!(stub.requests().iter().all(|r| !r.contains(ITCH_KEY)));
    let state = &sync_state(&w)["itch"];
    assert!(state.last_sync_at.is_some() && state.last_error.is_none());
    assert!(owned(&w).is_empty(), "nothing lands in the Steam bucket");
}

#[test]
fn a_server_that_ignores_the_page_number_stops_after_a_few_repeats_and_only_adds() {
    let (w, stub) = (world(), serve(|_| (200, page(1))));
    connect(&w, "itch", ITCH_KEY, "4242");
    save_rows(&w, "itch:4242", &[("itch:99", "Kept", 0)]);
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(stub.requests().len(), 1 + moth_core::itch::STALL_PAGES as usize);
    assert_eq!(s.counts.games, 3, "the two read plus the saved one: a cut-short read removes nothing");
    assert_eq!(rows(&w, "itch:4242").len(), 3);
}

#[test]
fn a_server_repeating_a_page_of_unreadable_keys_also_stops_after_a_few_repeats() {
    let (w, stub) = (world(), serve(|_| (200, r#"{"owned_keys":[{"game_id":9}]}"#.into())));
    connect(&w, "itch", ITCH_KEY, "4242");
    sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(stub.requests().len(), 1 + moth_core::itch::STALL_PAGES as usize);
}

fn save_rows(w: &World, bucket: &str, games: &[(&str, &str, i64)]) {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let map: HashMap<String, OwnedGame> = games.iter().map(|(a, n, m)| (a.to_string(), OwnedGame { name: n.to_string(), playtime_minutes: *m, installed: None })).collect();
    repo::replace_owned_games(&conn, bucket, &map).unwrap();
}

fn snapshots(w: &World, bucket: &str) -> usize {
    repo::load_snapshots(&crate::db::open(&w.data.join("moth.sqlite3")).unwrap(), bucket).unwrap().len()
}

#[test]
fn a_repeated_page_does_not_end_the_read_and_the_later_games_are_kept() {
    let pages = |n: usize| match n {
        1 => r#"{"owned_keys":[{"game":{"id":1,"title":"A"}},{"game":{"id":2,"title":"B"}}]}"#,
        2 => r#"{"owned_keys":[{"game":{"id":1,"title":"A"}},{"game":{"id":2,"title":"B"}}]}"#,
        3 => r#"{"owned_keys":[{"game":{"id":3,"title":"C"}}]}"#,
        _ => r#"{"owned_keys":[]}"#,
    };
    let (w, stub) = (world(), serve(move |t| (200, pages(page_of(t)).into())));
    connect(&w, "itch", ITCH_KEY, "4242");
    save_rows(&w, "itch:4242", &[("itch:99", "Gone", 0), ("itch:3", "C", 0)]);
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!(rows(&w, "itch:4242").iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["itch:1", "itch:2", "itch:3"], "a whole read replaces, so the gone game is removed");
    assert_eq!(stub.requests().len(), 4);
}

#[test]
fn a_read_that_hits_the_page_cap_only_adds() {
    let (w, stub) = (world(), serve(|t| (200, format!(r#"{{"owned_keys":[{{"game":{{"id":{0},"title":"G{0}"}}}}]}}"#, page_of(t)))));
    connect(&w, "itch", ITCH_KEY, "4242");
    save_rows(&w, "itch:4242", &[("itch:99999", "Beyond the cap", 0)]);
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(stub.requests().len(), moth_core::itch::MAX_PAGES as usize);
    assert_eq!(s.counts.games as usize, moth_core::itch::MAX_PAGES as usize + 1);
    assert!(rows(&w, "itch:4242").iter().any(|(a, _)| a == "itch:99999"));
}

#[test]
fn an_empty_or_unrecognised_itch_answer_never_wipes_a_saved_library_or_stores_a_snapshot() {
    for body in [r#"{"owned_keys":[]}"#, "{}", r#"{"errors":["something"]}"#, r#"{"owned_keys":null}"#] {
        let (w, stub) = (world(), serve(move |_| (200, body.into())));
        connect(&w, "itch", ITCH_KEY, "4242");
        save_rows(&w, "itch:4242", &[("itch:1", "A", 0), ("itch:2", "B", 0)]);
        let err = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap_err();
        assert!(err.contains("itch.io"), "{body}: {err}");
        assert_eq!(rows(&w, "itch:4242").len(), 2, "{body}");
        assert_eq!(snapshots(&w, "itch:4242"), 0, "{body}");
        let state = &sync_state(&w)["itch"];
        assert_eq!(state.last_error.as_deref(), Some(err.as_str()), "{body}");
    }
}

#[test]
fn an_account_with_no_saved_games_and_an_empty_itch_library_is_simply_empty() {
    let (w, stub) = (world(), serve(|_| (200, r#"{"owned_keys":[]}"#.into())));
    connect(&w, "itch", ITCH_KEY, "4242");
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!((s.outcome, s.counts.games), (SyncOutcome::Done, 0));
}

#[test]
fn a_later_itch_page_of_another_shape_keeps_what_was_read_and_removes_nothing() {
    let (w, stub) = (world(), serve(|t| if page_of(t) == 1 { (200, page(1)) } else { (200, r#"{"errors":["slow down"]}"#.into()) }));
    connect(&w, "itch", ITCH_KEY, "4242");
    save_rows(&w, "itch:4242", &[("itch:3", "Night in the Woods", 0)]);
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!(rows(&w, "itch:4242").iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["itch:1", "itch:2", "itch:3"]);
}

#[test]
fn an_itch_key_whose_title_is_unreadable_this_time_keeps_its_saved_row() {
    let (w, stub) = (world(), serve(|t| if page_of(t) == 1 { (200, r#"{"owned_keys":[{"game":{"id":1,"title":"A"}},{"game":{"id":2,"title":" "}}]}"#.into()) } else { (200, r#"{"owned_keys":[]}"#.into()) }));
    connect(&w, "itch", ITCH_KEY, "4242");
    save_rows(&w, "itch:4242", &[("itch:1", "A", 0), ("itch:2", "B", 0), ("itch:3", "C", 0)]);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!(rows(&w, "itch:4242").iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["itch:1", "itch:2"]);
}

#[test]
fn an_unrecognised_openxbl_answer_is_a_failure_that_keeps_the_library_hours_and_snapshot() {
    for body in ["{}", r#"{"error":"Unauthorized","code":401}"#, r#"{"titles":"none"}"#, "[]"] {
        let (w, stub) = (world(), serve(move |_| (200, body.into())));
        connect(&w, "xbox", XBOX_KEY, "2533");
        save_rows(&w, "xbox:2533", &[("xbox:1001", "Halo Infinite", 600)]);
        let result = sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {});
        if body == "[]" {
            assert!(result.is_err(), "an empty list over saved games is not believed");
        } else {
            assert!(result.unwrap_err().contains("OpenXBL"), "{body}");
        }
        assert_eq!(rows(&w, "xbox:2533"), [("xbox:1001".to_string(), 600)], "{body}");
        assert_eq!(snapshots(&w, "xbox:2533"), 0, "{body}");
        assert!(!w.data.join("achievements.json").exists(), "{body}");
    }
}

fn xbox_answering(body: &'static str) -> Stub {
    serve(move |_| (200, body.into()))
}

#[test]
fn xbox_minutes_that_are_missing_keep_the_last_sync_and_the_snapshot_marks_them_unmeasured() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    let first = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":600},{"titleId":"1002","name":"Forza","minutesPlayed":120}]}"#);
    sync(&w, &first.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        conn.execute_batch("DELETE FROM library_snapshot_games; DELETE FROM library_snapshots;").unwrap();
    }
    let second = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo"},{"titleId":"1002","name":"Forza","minutesPlayed":-4},{"titleId":"1003","name":"New"}]}"#);
    let s = sync(&w, &second.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    assert_eq!(rows(&w, "xbox:2533"), [("xbox:1001".to_string(), 600), ("xbox:1002".to_string(), 120), ("xbox:1003".to_string(), 0)]);
    assert_eq!(s.counts.total_hours, 12.0);
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let last = repo::load_snapshots(&conn, "xbox:2533").unwrap().pop().unwrap();
    assert_eq!(last.games, [("xbox:1001".to_string(), 600), ("xbox:1002".to_string(), 120), ("xbox:1003".to_string(), 0)].into(), "every title the library holds is listed with the minutes Moth has");
    for id in ["xbox:1001", "xbox:1002", "xbox:1003"] {
        let read = last.read(id);
        assert!(!read.measured && read.at.is_some(), "{id}: listed, but this read carried no minutes for it");
    }
}

#[test]
fn an_xbox_title_is_a_measured_zero_only_from_an_explicit_zero_and_never_when_it_had_minutes_saved() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    save_rows(&w, "xbox:2533", &[("xbox:1001", "Halo", 600), ("xbox:1002", "Forza", 120)]);
    let stub = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":650},{"titleId":"1002","name":"Forza","minutesPlayed":0},{"titleId":"1003","name":"Silent"},{"titleId":"1004","name":"New","minutesPlayed":0}]}"#);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let last = repo::load_snapshots(&conn, "xbox:2533").unwrap().pop().unwrap();
    let ids = ["xbox:1001", "xbox:1002", "xbox:1003", "xbox:1004"];
    let measured: Vec<(&str, bool)> = ids.into_iter().map(|id| (id, last.read(id).measured)).collect();
    assert_eq!(measured, [("xbox:1001", true), ("xbox:1002", false), ("xbox:1003", false), ("xbox:1004", true)]);
    assert_eq!(rows(&w, "xbox:2533")[1], ("xbox:1002".to_string(), 120), "an explicit 0 never lowers saved minutes");
}

#[test]
fn an_xbox_title_with_a_recorded_session_and_an_explicit_zero_stays_unmeasured() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let row = repo::SessionRow { id: 0, appid: "xbox:1002".into(), start: "2026-08-01T19:00:00+00:00".into(), end: Some("2026-08-01T20:00:00+00:00".into()), minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
    }
    let stub = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":650},{"titleId":"1002","name":"Forza","minutesPlayed":0},{"titleId":"1003","name":"New","minutesPlayed":0}]}"#);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let last = repo::load_snapshots(&conn, "xbox:2533").unwrap().pop().unwrap();
    let measured: Vec<(&str, bool)> = ["xbox:1001", "xbox:1002", "xbox:1003"].into_iter().map(|id| (id, last.read(id).measured)).collect();
    assert_eq!(measured, [("xbox:1001", true), ("xbox:1002", false), ("xbox:1003", true)]);
}

#[test]
fn a_reported_xbox_value_replaces_even_when_lower_and_one_absurd_source_does_not_hide_a_good_one() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    save_rows(&w, "xbox:2533", &[("xbox:1001", "Halo", 600), ("xbox:1002", "Forza", 120)]);
    let stub = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":300},{"titleId":"1002","name":"Forza","minutesPlayed":99999999999,"stats":[{"name":"MinutesPlayed","value":"150"}]}]}"#);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    assert_eq!(rows(&w, "xbox:2533"), [("xbox:1001".to_string(), 300), ("xbox:1002".to_string(), 150)]);
}

#[test]
fn an_xbox_title_sent_without_a_name_keeps_its_saved_row_and_hours() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    save_rows(&w, "xbox:2533", &[("xbox:1001", "Halo", 600), ("xbox:1002", "Forza", 120)]);
    let stub = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":610},{"titleId":"1002","name":""}]}"#);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    assert_eq!(rows(&w, "xbox:2533"), [("xbox:1001".to_string(), 610), ("xbox:1002".to_string(), 120)]);
}

#[test]
fn an_xbox_answer_with_skipped_titles_may_be_cut_short_so_it_removes_nothing() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    save_rows(&w, "xbox:2533", &[("xbox:1001", "Halo", 600), ("xbox:1002", "Forza", 120), ("xbox:1003", "Gears", 30)]);
    let stub = xbox_answering(r#"{"titles":[{"titleId":"1001","name":"Halo","minutesPlayed":610},{"name":"No id"}]}"#);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    let ids: Vec<String> = rows(&w, "xbox:2533").into_iter().map(|r| r.0).collect();
    assert_eq!(ids, ["xbox:1001", "xbox:1002", "xbox:1003"], "a row with no id means the list may be incomplete");
}


#[test]
fn a_rejected_itch_key_fails_with_a_fixed_sentence_keeps_the_rows_and_marks_the_chip() {
    let (w, stub) = (world(), everything());
    connect(&w, "itch", ITCH_KEY, "4242");
    sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap();
    let rejected = serve(|_| (401, format!(r#"{{"errors":["bad key {ITCH_KEY}"]}}"#)));
    let err = sync(&w, &rejected.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap_err();
    assert_eq!(err, "itch.io didn't accept this key. Copy the whole key and paste it again.");
    assert_eq!(rows(&w, "itch:4242").len(), 3, "the library survives a failed sync");
    let state = &sync_state(&w)["itch"];
    assert_eq!(state.last_error.as_deref(), Some(err.as_str()));
    assert!(state.last_sync_at.is_some());
    assert!(!format!("{state:?}").contains(ITCH_KEY) && rejected.requests().iter().all(|r| !r.contains(ITCH_KEY)));
}

#[test]
fn an_xbox_sync_keeps_minutes_only_where_openxbl_gave_them_and_writes_achievement_counts() {
    let (w, stub) = (world(), everything());
    connect(&w, "xbox", XBOX_KEY, "2533");
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    assert_eq!((s.outcome, s.counts.games, s.counts.achievements_checked), (SyncOutcome::Done, 3, 2));
    assert_eq!(rows(&w, "xbox:2533"), [("xbox:1001".to_string(), 600), ("xbox:1002".to_string(), 0), ("xbox:1004".to_string(), 0)]);
    assert_eq!(s.counts.total_hours, 10.0);
    assert!(stub.heads().iter().all(|h| h.to_lowercase().contains(&format!("x-authorization: {}", XBOX_KEY.to_lowercase()))));
    assert_eq!(stub.requests(), ["/achievements", "/achievements/player/2533/1001", "/achievements/player/2533/1002"], "the library, then the lists of the titles that earn achievements; the key is never in an address");
    let doc = crate::json_io::read_json(&w.data.join("achievements.json")).unwrap();
    assert_eq!((doc["xbox:1001"]["unlocked"].as_i64(), doc["xbox:1001"]["total"].as_i64()), (Some(12), Some(50)));
    assert_eq!(doc["xbox:1001"]["list"], serde_json::json!([]));
    assert!(doc["xbox:1001"]["fetched_at"].is_string() && doc["xbox:1001"]["history"][0]["unlocked"] == 12);
    assert!(doc.get("xbox:1004").is_none(), "a title without counts has no entry");
    let checked = |appid: &str, minutes: i64| moth_core::recon::is_checked(appid, minutes);
    assert!(checked("xbox:1001", 600) && !checked("xbox:1002", 0), "only a copy with minutes joins the store-hours check");
}

#[test]
fn an_xbox_titles_list_comes_from_openxbl_once_and_a_count_refresh_keeps_it() {
    let (w, stub) = (world(), serve(|t| match t {
        "/achievements" => (200, XBOX_TITLES.into()),
        "/achievements/player/2533/1001" => (200, r#"{"content":{"achievements":[{"id":"1","name":"Finish the Fight","progressState":"Achieved","progression":{"timeUnlocked":"2026-11-01T10:00:00Z"},"rarity":{"currentPercentage":12.5}},{"id":"2","name":"Legendary","progressState":"NotStarted","rarity":{"currentPercentage":1.5}}],"pagingInfo":{"continuationToken":null}},"code":200}"#.into()),
        _ => (429, "{}".into()),
    }));
    connect(&w, "xbox", XBOX_KEY, "2533");
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    let doc = crate::json_io::read_json(&w.data.join("achievements.json")).unwrap();
    let list = moth_core::achievements::parse_list(&doc["xbox:1001"]);
    assert_eq!(list.iter().map(|a| (a.id.as_str(), a.unlocked, a.percent)).collect::<Vec<_>>(), [("1", true, Some(12.5)), ("2", false, Some(1.5))]);
    assert_eq!(stub.count("/achievements/player/2533/1002"), 1, "429 on the next title ends the pass");
    sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap();
    let again = crate::json_io::read_json(&w.data.join("achievements.json")).unwrap();
    assert_eq!(moth_core::achievements::parse_list(&again["xbox:1001"]).len(), 2, "the count refresh keeps the list");
    assert_eq!(stub.count("/achievements/player/2533/1001"), 1, "asked once a day");
}

#[test]
fn a_rejected_openxbl_key_is_a_fixed_sentence() {
    let (w, stub) = (world(), serve(|_| (401, "{}".into())));
    connect(&w, "xbox", XBOX_KEY, "2533");
    let err = sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap_err();
    assert_eq!(err, "OpenXBL didn't accept this key. Copy the whole key and paste it again.");
    assert!(rows(&w, "xbox:2533").is_empty() && !w.data.join("achievements.json").exists());
}

#[test]
fn a_key_store_that_is_not_connected_is_refused_and_a_full_sync_never_calls_it() {
    let (w, stub) = (world(), everything());
    assert_eq!(sync(&w, &stub.base, &Gate::default(), Some(Store::Itch), &|_| {}).unwrap_err(), "itch.io isn't connected yet.");
    assert_eq!(sync(&w, &stub.base, &Gate::default(), Some(Store::Xbox), &|_| {}).unwrap_err(), "Xbox isn't connected yet.");
    let s = sync(&w, &stub.base, &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert!(stub.requests().iter().all(|r| !r.starts_with("/profile") && r != "/achievements"), "{:?}", stub.requests());
    assert!(!sync_state(&w).contains_key("itch") && !sync_state(&w).contains_key("xbox"));
}

#[test]
fn a_full_sync_reads_steam_and_each_connected_key_store_and_replaces_only_its_own_rows() {
    let (w, stub) = (world(), everything());
    connect(&w, "itch", ITCH_KEY, "4242");
    connect(&w, "xbox", XBOX_KEY, "2533");
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let stale: HashMap<String, OwnedGame> = [("itch:99".to_string(), OwnedGame { name: "Gone".into(), playtime_minutes: 0, installed: None })].into();
    repo::replace_owned_games(&conn, "itch:4242", &stale).unwrap();
    let keep: HashMap<String, OwnedGame> = [("xbox:5".to_string(), OwnedGame { name: "Elsewhere".into(), playtime_minutes: 7, installed: None })].into();
    repo::replace_owned_games(&conn, "xbox:other-account", &keep).unwrap();
    drop(conn);

    let s = sync(&w, &stub.base, &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!(rows(&w, "itch:4242").len(), 3, "the stale itch row was replaced");
    assert_eq!(rows(&w, "xbox:2533").len(), 3);
    assert_eq!(rows(&w, "xbox:other-account"), [("xbox:5".to_string(), 7)], "another account's rows are not touched");
    assert!(owned(&w).contains(&"10".to_string()) && rows(&w, STEAM_ID).iter().all(|(a, _)| !a.starts_with("itch")));
    let state = sync_state(&w);
    assert!(["steam", "itch", "xbox"].iter().all(|id| state[*id].last_sync_at.is_some()));
}

#[test]
fn a_failing_key_store_does_not_stop_the_others_in_a_full_sync() {
    let w = world();
    let stub = serve(|t| if t == "/achievements" { (500, "{}".into()) } else if t.starts_with("/profile/owned-keys") { (200, page(page_of(t))) } else { steam_answer(t) });
    connect(&w, "itch", ITCH_KEY, "4242");
    connect(&w, "xbox", XBOX_KEY, "2533");
    let s = sync(&w, &stub.base, &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(s.failures, ["Xbox: OpenXBL is having trouble right now. Try again later."]);
    assert_eq!(rows(&w, "itch:4242").len(), 3);
    assert_eq!(sync_state(&w)["xbox"].last_error.as_deref(), Some("OpenXBL is having trouble right now. Try again later."));
}

#[test]
fn cancel_between_itch_pages_keeps_the_old_rows_and_the_next_sync_starts_over() {
    let w = world();
    let control = SyncControl::default();
    let gate = control.gate(&Wiping::default());
    let guard = control.begin("itch").unwrap();
    let stopper = control.clone();
    let stub = serve(move |t| {
        if page_of(t) == 2 {
            stopper.cancel();
        }
        (200, page(page_of(t)))
    });
    connect(&w, "itch", ITCH_KEY, "4242");
    let s = sync(&w, &stub.base, &gate, Some(Store::Itch), &|_: SyncProgress| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Cancelled);
    assert!(rows(&w, "itch:4242").is_empty(), "a partial read is never saved");
    assert!(!sync_state(&w).contains_key("itch"));
    drop(guard);
    let again = sync(&w, &stub.base, &control.gate(&Wiping::default()), Some(Store::Itch), &|_| {}).unwrap();
    assert_eq!((again.outcome, again.counts.games), (SyncOutcome::Done, 3));
}

#[test]
fn a_wipe_during_or_before_a_key_sync_writes_nothing() {
    let w = world();
    connect(&w, "xbox", XBOX_KEY, "2533");
    let wiping = Wiping::default();
    let control = SyncControl::default();
    let gate = control.gate(&wiping);
    wiping.begin();
    let stub = everything();
    assert!(sync(&w, &stub.base, &gate, Some(Store::Xbox), &|_| {}).unwrap_err().contains("deleting its data"));
    assert!(stub.requests().is_empty() && !w.data.join("achievements.json").exists());

    let (w, flag) = (world(), Arc::new(AtomicBool::new(false)));
    connect(&w, "itch", ITCH_KEY, "4242");
    let wiping = Wiping::default();
    let during = wiping.clone();
    let seen = flag.clone();
    let stub = serve(move |t| {
        if page_of(t) == 2 {
            during.begin();
            seen.store(true, Ordering::SeqCst);
        }
        (200, page(page_of(t)))
    });
    let err = sync(&w, &stub.base, &control.gate(&wiping), Some(Store::Itch), &|_| {}).unwrap_err();
    assert!(flag.load(Ordering::SeqCst) && err.contains("deleting its data"));
    assert!(rows(&w, "itch:4242").is_empty() && !sync_state(&w).contains_key("itch"));
}
