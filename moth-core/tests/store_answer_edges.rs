//! Store answers cut short or with a field of the wrong type (robustness pass 2, 2026-11-25). For each
//! parser of a store answer: its valid answer reads, the same answer cut in half reads as nothing usable
//! (an error or `None`, never a shorter list taken as the whole), and a key field of the wrong type is
//! refused or leaves only that row out. The valid answers are the recorded fixtures in `testdata/` where
//! there is one (see `store_answers.rs`), else the parser's own unit-test sample.
//!
//! A parser that takes decoded JSON (`&Value`) never sees a cut-off answer: the reader's JSON decoding
//! fails first (`bounded::json` in src-tauri), and that is what its "cut" case checks.

use std::collections::{HashMap, HashSet};

use moth_core::unofficial::ParseError;
use serde_json::Value;

/// The first half of `text`, cut on a character boundary.
fn half(text: &str) -> &str {
    let mut end = text.len() / 2;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `text` with the first `from` replaced; the fixture must hold `from`.
fn swap(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the sample holds {from}");
    text.replacen(from, to, 1)
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).expect("the sample is JSON")
}

fn cut_is_not_json(text: &str) {
    assert!(serde_json::from_str::<Value>(half(text)).is_err(), "a cut-off answer is not decoded");
}

// ---- Steam, GOG, Epic, itch.io libraries (`store_answer`) ----

#[test]
fn steam_owned_games_valid_cut_and_mistyped() {
    use moth_core::store_answer::{steam_owned_games, SteamOwned};
    let f = include_str!("../testdata/steam_owned_games.json");
    assert!(matches!(steam_owned_games(f), Ok(SteamOwned::Games(g)) if !g.is_empty()));
    assert!(steam_owned_games(half(f)).is_err());
    assert!(steam_owned_games(&swap(f, r#""appid":620"#, r#""appid":"620""#)).is_err());
}

#[test]
fn gog_library_page_valid_cut_and_mistyped() {
    use moth_core::store_answer::gog_library_page;
    let f = include_str!("../testdata/gog_library_page.json");
    assert!(!gog_library_page(f, 1).unwrap().products.is_empty());
    assert!(gog_library_page(half(f), 1).is_err());
    assert!(gog_library_page(&swap(f, r#""totalPages":1"#, r#""totalPages":"1""#), 1).is_err());
}

#[test]
fn epic_library_page_valid_cut_and_mistyped() {
    use moth_core::store_answer::epic_library_page;
    let f = include_str!("../testdata/epic_library_page.json");
    assert!(epic_library_page(f).is_ok());
    assert!(epic_library_page(half(f)).is_err());
    assert!(epic_library_page(&swap(f, r#""catalogItemId":"4fe75bbc5a674f4f9b356b5c90567da5""#, r#""catalogItemId":7"#)).is_err());
}

#[test]
fn itch_owned_keys_valid_cut_and_mistyped() {
    let f = include_str!("../testdata/itch_owned_keys.json");
    assert!(!moth_core::store_answer::itch_owned_keys(&value(f)).unwrap().games.is_empty());
    assert!(moth_core::itch::parse_owned_keys(&value(f)).is_some());
    cut_is_not_json(f);
    let mistyped = value(&swap(f, r#""owned_keys":"#, r#""owned_keys":7,"was":"#));
    assert!(moth_core::store_answer::itch_owned_keys(&mistyped).is_err());
    assert!(moth_core::itch::parse_owned_keys(&mistyped).is_none());
}

#[test]
fn itch_profile_valid_cut_and_mistyped() {
    let f = include_str!("../testdata/itch_profile.json");
    assert!(moth_core::itch::parse_profile(&value(f)).is_some());
    cut_is_not_json(f);
    assert!(moth_core::itch::parse_profile(&value(&swap(f, r#""id": 1000001"#, r#""id": {"n": 1000001}"#))).is_none());
}

// ---- Steam's public profile (XML) and QR sign-in (protobuf) ----

#[test]
fn steam_public_profile_valid_cut_and_mistyped() {
    use moth_core::steam_public::parse_profile_xml;
    let f = include_str!("../testdata/steam_profile.xml");
    assert!(parse_profile_xml(f).is_ok());
    assert!(parse_profile_xml(&f[..f.find("<steamID64>").unwrap() + 15]).is_err(), "cut inside the id");
    assert!(parse_profile_xml(&swap(f, "<steamID64>76561190000000001</steamID64>", "<steamID64>golden</steamID64>")).is_err());
}

#[test]
fn steam_public_games_list_cut_short_is_never_a_complete_list() {
    use moth_core::steam_public::{parse_games, Games};
    let f = include_str!("../testdata/steam_games.xml");
    let Games::List(whole) = parse_games(200, false, f) else { panic!("a list") };
    assert!(whole.complete && whole.games.len() == 3);
    match parse_games(200, false, half(f)) {
        Games::List(list) => assert!(!list.complete, "a cut-off list is marked incomplete"),
        other => assert_ne!(other, Games::Private, "a cut-off list is not a private profile"),
    }
    let mistyped = swap(f, "<appID>1000010</appID>", "<appID>ten</appID>");
    let Games::List(list) = parse_games(200, false, &mistyped) else { panic!("a list") };
    assert!(list.games.iter().all(|g| g.appid != 1_000_010) && !list.complete, "the unreadable row is left out and the list is not whole");
}

#[test]
fn steam_qr_begin_valid_cut_and_mistyped() {
    use moth_core::steam_qr::{parse_begin, ERESULT_OK};
    let body = include_bytes!("../testdata/steam_qr_begin.bin");
    assert!(parse_begin(Some(ERESULT_OK), body).is_some());
    assert_eq!(parse_begin(Some(ERESULT_OK), &body[..body.len() / 2]), None);
    let mut mistyped = body.to_vec();
    assert_eq!(mistyped[0], 0x08, "field 1 (client_id) is a varint");
    mistyped[0] = 0x0d;
    assert_eq!(parse_begin(Some(ERESULT_OK), &mistyped), None, "client_id sent as a fixed32");
}

// ---- Xbox ----

#[test]
fn xbox_live_sign_in_answers_valid_cut_and_mistyped() {
    use moth_core::xbox_live::{parse_ms_tokens, parse_user_token, parse_xsts};
    let ms = include_str!("../testdata/xbox_live_ms_tokens.json");
    assert!(parse_ms_tokens(ms).is_some());
    assert!(parse_ms_tokens(half(ms)).is_none());
    assert!(parse_ms_tokens(&swap(ms, r#""access_token": "EwFixtureAccessTokenNotARealMicrosoftToken0000000000""#, r#""access_token": 7"#)).is_none());
    let user = include_str!("../testdata/xbox_live_user_token.json");
    assert!(parse_user_token(user).is_some());
    assert!(parse_user_token(half(user)).is_none());
    assert!(parse_user_token(&swap(user, r#""Token": "fixture.user-token.not-real""#, r#""Token": 7"#)).is_none());
    let xsts = include_str!("../testdata/xbox_live_xsts.json");
    assert!(parse_xsts(xsts).is_some());
    assert!(parse_xsts(half(xsts)).is_none());
    assert!(parse_xsts(&swap(xsts, r#""xid": "2535400000000001""#, r#""xid": ["2535400000000001"]"#)).is_none());
}

#[test]
fn xbox_answers_valid_cut_and_mistyped() {
    use moth_core::xbox::{parse_account, parse_minutes_batch, parse_title_achievements, parse_titles};
    let profile = include_str!("../testdata/xbox_profile.json");
    assert!(parse_account(&value(profile)).is_some());
    cut_is_not_json(profile);
    assert_eq!(parse_account(&value(&swap(profile, r#""value": "GoldenFixture""#, r#""value": 7"#))).unwrap().gamertag, "2535400000000001", "a mistyped gamertag falls back to the xuid");
    assert!(parse_account(&value(&swap(profile, r#""id": "2535400000000001""#, r#""id": ["2535400000000001"]"#))).is_none());

    let titles = include_str!("../testdata/xbox_titlehub.json");
    assert!(!parse_titles(&value(titles)).unwrap().titles.is_empty());
    cut_is_not_json(titles);
    assert!(parse_titles(&value(&swap(titles, r#""titles":"#, r#""titles":7,"was":"#))).is_none());

    let minutes = include_str!("../testdata/xbox_minutes_batch.json");
    assert_eq!(parse_minutes_batch(&value(minutes)).unwrap().len(), 2);
    cut_is_not_json(minutes);
    let fewer = parse_minutes_batch(&value(&swap(minutes, r#""value": "754""#, r#""value": {"n": 754}"#)));
    assert!(fewer.is_none_or(|m| !m.contains_key("1000000001")), "the mistyped title is left out");

    let achievements = include_str!("../testdata/xbox_title_achievements.json");
    assert!(!parse_title_achievements(&value(achievements)).unwrap().0.is_empty());
    cut_is_not_json(achievements);
    assert!(parse_title_achievements(&value(&swap(achievements, r#""achievements":"#, r#""achievements":7,"was":"#))).is_none());
}

#[test]
fn game_pass_lists_valid_cut_and_mistyped() {
    use moth_core::game_pass::{parse_list, parse_products};
    let list = include_str!("../testdata/game_pass_sigl.json");
    let ids = parse_list(list).unwrap();
    assert!(ids.contains(&"9P4KMR76PLLQ".to_string()));
    assert!(parse_list(half(list)).is_err());
    let fewer = parse_list(&swap(list, r#"{ "id": "9P4KMR76PLLQ" }"#, r#"{ "id": ["9P4KMR76PLLQ"] }"#)).unwrap();
    assert!(!fewer.contains(&"9P4KMR76PLLQ".to_string()) && fewer.len() == ids.len() - 1);

    let products = include_str!("../testdata/game_pass_products.json");
    assert!(!parse_products(products).unwrap().is_empty());
    assert!(parse_products(half(products)).is_err());
    assert!(parse_products(&swap(products, r#""Products": ["#, r#""Products": 7, "was": ["#)).is_err());
}

// ---- PlayStation ----

#[test]
fn psn_tokens_and_titles_valid_cut_and_mistyped() {
    use moth_core::psn::{parse_titles, parse_tokens};
    let tokens = include_str!("../testdata/psn_tokens.json");
    assert!(parse_tokens(tokens).is_some());
    assert!(parse_tokens(half(tokens)).is_none());
    assert!(parse_tokens(&swap(tokens, r#""access_token": "fixture-psn-access-token-not-real""#, r#""access_token": 7"#)).is_none());
    let titles = include_str!("../testdata/psn_played_titles.json");
    assert!(!parse_titles(titles).unwrap().titles.is_empty());
    assert_eq!(parse_titles(half(titles)).err(), Some(ParseError::NotJson), "a cut answer is a bad day");
    assert!(matches!(parse_titles(&swap(titles, r#""titles": ["#, r#""titles": 7, "was": ["#)), Err(ParseError::Shape(_))), "a reshaped answer is a changed store");
}

const PSN_LINKS: &str = r#"{"titles":[
    {"npTitleId":"PPSA01234_00","trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","definedTrophies":{"bronze":30,"silver":7,"gold":4,"platinum":1},"earnedTrophies":{"bronze":12,"silver":2,"gold":1,"platinum":0}}]},
    {"npTitleId":"CUSA00001_00","trophyTitles":[]}
]}"#;
const PSN_SETS: &str = r#"{"trophyTitles":[{"npServiceName":"trophy","npCommunicationId":"NPWR10000_00","definedTrophies":{"bronze":10},"earnedTrophies":{"bronze":10}}],"totalItemCount":1,"nextOffset":800}"#;
const PSN_DEFINITIONS: &str = r#"{"trophies":[{"trophyId":0,"trophyType":"platinum","trophyName":"Elden Lord"},{"trophyId":1,"trophyType":"bronze","trophyName":"Shardbearer"}]}"#;
const PSN_EARNED: &str = r#"{"trophies":[{"trophyId":1,"earned":true,"earnedDateTime":"2026-11-10T21:00:00Z","trophyEarnedRate":"51.2"}]}"#;

#[test]
fn psn_trophy_answers_valid_cut_and_mistyped() {
    use moth_core::psn_trophies::{parse_links, parse_sets, parse_trophies};
    assert_eq!(parse_links(PSN_LINKS).unwrap().len(), 2);
    assert!(parse_links(half(PSN_LINKS)).is_err());
    assert_eq!(parse_links(&swap(PSN_LINKS, r#""npTitleId":"CUSA00001_00""#, r#""npTitleId":7"#)).unwrap().len(), 1, "the mistyped row is left out");
    assert_eq!(parse_sets(PSN_SETS).unwrap().0.len(), 1);
    assert!(parse_sets(half(PSN_SETS)).is_err());
    assert!(parse_sets(&swap(PSN_SETS, r#""trophyTitles":["#, r#""trophyTitles":7,"was":["#)).is_err());
    assert_eq!(parse_trophies(PSN_DEFINITIONS, PSN_EARNED).unwrap().len(), 2);
    assert!(parse_trophies(PSN_DEFINITIONS, half(PSN_EARNED)).is_err());
    assert!(parse_trophies(&swap(PSN_DEFINITIONS, r#""trophies":["#, r#""trophies":7,"was":["#), PSN_EARNED).is_err());
}

// ---- Nintendo ----

#[test]
fn nintendo_answers_valid_cut_and_mistyped() {
    use moth_core::nintendo::{parse_access_token, parse_daily, parse_devices, parse_session_token, parse_user_id};
    let answers = value(include_str!("../testdata/nintendo_tokens.json"));
    for (key, parse) in [("session_token", parse_session_token as fn(&str) -> Option<String>), ("access_token", parse_access_token), ("user", parse_user_id)] {
        let answer = answers[key].to_string();
        assert!(parse(&answer).is_some(), "{key}");
        assert!(parse(half(&answer)).is_none(), "{key} cut");
        let mut mistyped = answers[key].clone();
        let field = mistyped.as_object().unwrap().keys().find(|k| matches!(k.as_str(), "session_token" | "access_token" | "id")).cloned().expect("the answer's key field");
        mistyped[&field] = Value::from(7);
        assert!(parse(&mistyped.to_string()).is_none(), "{key} with {field} as a number");
    }
    let devices = include_str!("../testdata/nintendo_devices.json");
    assert_eq!(parse_devices(devices).unwrap().len(), 2);
    assert_eq!(parse_devices(half(devices)).err(), Some(ParseError::NotJson));
    assert!(parse_devices(&swap(devices, r#""deviceId": "FIXTURE0000000001""#, r#""deviceId": 1"#)).is_ok_and(|d| d.len() == 1), "the mistyped console is left out");
    let daily = include_str!("../testdata/nintendo_daily_summaries.json");
    assert!(!parse_daily("FIXTURE0000000001", daily).unwrap().is_empty());
    assert_eq!(parse_daily("FIXTURE0000000001", half(daily)).err(), Some(ParseError::NotJson));
    assert!(matches!(parse_daily("FIXTURE0000000001", &swap(daily, r#""items": ["#, r#""items": 7, "was": ["#)), Err(ParseError::Shape(_))));
}

// ---- EA app ----

#[test]
fn ea_answers_valid_cut_and_mistyped() {
    use moth_core::ea::{parse_identity, parse_owned, parse_playtimes};
    let identity = include_str!("../testdata/ea_identity.json");
    assert!(parse_identity(identity).is_ok());
    assert!(parse_identity(half(identity)).is_err());
    let pd_mistyped = swap(identity, r#""pd":"1000123456789""#, r#""pd":["1000123456789"]"#);
    assert_eq!(parse_identity(&pd_mistyped).unwrap().id, "1000987654321", "a mistyped pd falls back to psd");
    assert!(parse_identity(&swap(&pd_mistyped, r#""psd":"1000987654321""#, r#""psd":{"n":1}"#)).is_err());
    let owned = include_str!("../testdata/ea_owned_page1.json");
    assert!(parse_owned(owned).is_ok());
    assert!(parse_owned(half(owned)).is_err());
    assert!(parse_owned(&swap(owned, r#""items":"#, r#""items":7,"was":"#)).is_err());
    let played = include_str!("../testdata/ea_playtimes.json");
    assert!(parse_playtimes(played).is_ok());
    assert!(parse_playtimes(half(played)).is_err());
    assert!(parse_playtimes(&swap(played, r#""items":"#, r#""items":7,"was":"#)).is_err());
}

// ---- Store play time (Epic, GOG) ----

#[test]
fn store_playtime_answers_valid_cut_and_mistyped() {
    use moth_core::store_playtime::{epic_playtime, gog_playtime};
    let names: HashMap<String, String> = [("GoldenFixtureApp".to_string(), "cat0001".to_string())].into();
    let account = "fixtureaccount00000000000000001";
    let epic = include_str!("../testdata/epic_playtime.json");
    assert!(epic_playtime(&value(epic), account, &names).unwrap().minutes.contains_key("epic:cat0001"));
    cut_is_not_json(epic);
    let mistyped = epic_playtime(&value(&swap(epic, r#""totalTime": 5430"#, r#""totalTime": "5430""#)), account, &names);
    assert!(mistyped.is_err() || !mistyped.unwrap().minutes.contains_key("epic:cat0001"), "the mistyped total is left out");

    let owned: HashSet<String> = ["gog:1000000001".to_string()].into();
    let gog = include_str!("../testdata/gog_playtime.json");
    assert!(gog_playtime(&value(gog), &owned).unwrap().minutes.contains_key("gog:1000000001"));
    cut_is_not_json(gog);
    assert!(gog_playtime(&value(&swap(gog, r#""game_time": ["#, r#""game_time": 7, "was": ["#)), &owned).is_err());
}

// ---- Wishlists (Steam, GOG, Epic) ----

#[test]
fn wishlist_answers_valid_cut_and_mistyped() {
    use moth_core::wishlist_import::{parse_epic, parse_gog, parse_steam};
    let steam = r#"{"response":{"items":[{"appid":620,"priority":1},{"appid":413150,"priority":2}]}}"#;
    assert_eq!(parse_steam(&value(steam)), ["620", "413150"]);
    cut_is_not_json(steam);
    assert_eq!(parse_steam(&value(&swap(steam, r#""appid":620"#, r#""appid":[620]"#))), ["413150"], "the mistyped row is left out");

    let gog = r#"{"wishlist":{"1207664663":true,"1453375253":true}}"#;
    assert_eq!(parse_gog(&value(gog)).unwrap().len(), 2);
    cut_is_not_json(gog);
    assert_eq!(parse_gog(&value(r#"{"wishlist":"1207664663"}"#)), None);

    let epic = r#"{"data":{"Wishlist":{"wishlistItems":{"elements":[{"offerId":"o1","offer":{"title":"Fixture","items":[{"id":"cat0001"}]}}]}}}}"#;
    assert_eq!(parse_epic(&value(epic)).unwrap().0.len(), 1);
    cut_is_not_json(epic);
    let (wishes, unmatched) = parse_epic(&value(&swap(epic, r#""items":[{"id":"cat0001"}]"#, r#""items":[{"id":7}]"#))).unwrap();
    assert_eq!((wishes.len(), unmatched), (0, 1), "the mistyped element is counted, not taken");
}

// ---- Game lengths and details (IGDB, GamesDB) ----

#[test]
fn igdb_answers_valid_cut_and_mistyped() {
    use moth_core::igdb::{parse_search, parse_steam, parse_times, parse_token};
    let token = r#"{"access_token":"abc123","expires_in":5011271,"token_type":"bearer"}"#;
    assert!(parse_token(token).is_some());
    assert!(parse_token(half(token)).is_none());
    assert!(parse_token(&swap(token, r#""access_token":"abc123""#, r#""access_token":7"#)).is_none());
    let steam = r#"[{"id":9,"game":113112}]"#;
    assert_eq!(parse_steam(steam), Some(113112));
    assert_eq!(parse_steam(half(steam)), None);
    assert_eq!(parse_steam(&swap(steam, r#""game":113112"#, r#""game":"113112x""#)), None);
    let search = r#"[{"id":2,"name":"Hades"},{"id":3,"name":"Hades Star"}]"#;
    assert_eq!(parse_search(search, "Hades"), Some(2));
    assert_eq!(parse_search(half(search), "Hades"), None);
    assert_eq!(parse_search(&swap(search, r#""id":2"#, r#""id":"two""#), "Hades"), None);
    let times = r#"[{"id":1,"game_id":1234,"hastily":36000,"normally":54000,"completely":90000,"count":12}]"#;
    assert!(parse_times(times, 1234).is_some());
    assert_eq!(parse_times(half(times), 1234), None);
    assert_eq!(parse_times(&swap(times, r#""game_id":1234"#, r#""game_id":"1234x""#), 1234), None);
}

#[test]
fn gamesdb_details_valid_cut_and_mistyped() {
    use moth_core::game_tags::parse_gamesdb;
    let body = r#"{"game":{"genres":[{"name":{"en-US":"Indie"}}],"themes":[{"name":{"*":"Science fiction"}}]}}"#;
    assert_eq!(parse_gamesdb(body).unwrap().genres, ["Indie"]);
    assert_eq!(parse_gamesdb(half(body)), None);
    let mistyped = parse_gamesdb(&swap(body, r#""genres":[{"name":{"en-US":"Indie"}}]"#, r#""genres":"Indie""#));
    assert!(mistyped.is_none_or(|t| t.genres.is_empty()), "a genre list of another type gives no genres");
}

// ---- Cover sources (SteamGridDB, Lutris) and the umu database ----

#[test]
fn cover_source_answers_valid_cut_and_mistyped() {
    use moth_core::art_hosts::is_allowed_art_url;
    use moth_core::art_sources::{parse_lutris_results, parse_sgdb_games, parse_sgdb_grids, LUTRIS_ORIGIN};
    let games = r#"{"success":true,"data":[{"id":5254,"name":"Hades","types":["steam"],"verified":true},{"id":9,"name":"Hades II"}]}"#;
    assert_eq!(parse_sgdb_games(games).unwrap().len(), 2);
    assert_eq!(parse_sgdb_games(half(games)), None);
    assert_eq!(parse_sgdb_games(&swap(games, r#""id":9"#, r#""id":"9""#)).unwrap().len(), 1, "the mistyped game is left out");
    let grids = r#"{"success":true,"data":[{"id":1,"score":2,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/a.png"},{"id":2,"score":9,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/b.png"}]}"#;
    assert_eq!(parse_sgdb_grids(grids, &is_allowed_art_url).unwrap().len(), 2);
    assert_eq!(parse_sgdb_grids(half(grids), &is_allowed_art_url), None);
    assert_eq!(parse_sgdb_grids(&swap(grids, r#""url":"https://cdn2.steamgriddb.com/grid/b.png""#, r#""url":7"#), &is_allowed_art_url).unwrap().len(), 1);
    let lutris = r#"{"count":1,"results":[{"id":1,"name":"Hades","slug":"hades","coverart":"https://lutris.net/media/games/coverart/hades.jpg"},{"id":2,"name":"Hades II","slug":"hades-ii"}]}"#;
    assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, lutris, &is_allowed_art_url).unwrap().len(), 2);
    assert!(parse_lutris_results(LUTRIS_ORIGIN, half(lutris), &is_allowed_art_url).is_none());
    assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, &swap(lutris, r#""slug":"hades-ii""#, r#""slug":7"#), &is_allowed_art_url).unwrap().len(), 1);
}

#[test]
fn umu_lookup_valid_cut_and_mistyped() {
    use moth_core::proton::parse_lookup;
    let body = r#"[{"title":"Borderlands 3","umu_id":"umu-397540"}]"#;
    assert_eq!(parse_lookup(body).as_deref(), Some("umu-397540"));
    assert_eq!(parse_lookup(half(body)), None);
    assert_eq!(parse_lookup(&swap(body, r#""umu_id":"umu-397540""#, r#""umu_id":397540"#)), None);
}
