use std::cell::RefCell;

use super::*;

const BASE: &str = "https://trophy.test";

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-console-ach-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn doc(dir: &Path) -> Map<String, Value> {
    load(dir).unwrap()
}

const QUICK: Pace = Pace { cap: 15, between: Duration::ZERO };

const LINKS: &str = r#"{"titles":[
    {"npTitleId":"PPSA01234_00","trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","definedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":1},"earnedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":0}}]},
    {"npTitleId":"CUSA00001_00","trophyTitles":[]}
]}"#;
const SETS: &str = r#"{"trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","definedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":1},"earnedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":0}}],"totalItemCount":1}"#;
const DEFS: &str = r#"{"trophies":[{"trophyId":0,"trophyType":"platinum","trophyName":"All of it"},{"trophyId":1,"trophyType":"bronze","trophyName":"First step","trophyDetail":"Start"}]}"#;
const EARNED: &str = r#"{"trophies":[{"trophyId":0,"earned":false,"trophyEarnedRate":"2.5"},{"trophyId":1,"earned":true,"earnedDateTime":"2026-11-12T20:00:00Z","trophyEarnedRate":"80.1"}]}"#;

/// Sony's trophy service as `psn-api` documents it, answering from fixtures and noting each call.
fn sony(calls: &RefCell<Vec<String>>) -> impl Fn(&str, &[(&str, &str)]) -> Result<String, Miss> + '_ {
    move |url, query| {
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        calls.borrow_mut().push(format!("{}?{}", url.trim_start_matches(BASE), q.join("&")));
        if url.ends_with("/users/me/titles/trophyTitles") {
            return Ok(LINKS.into());
        }
        if url.ends_with("/users/me/trophyTitles") {
            return Ok(SETS.into());
        }
        if url.contains("/users/me/npCommunicationIds/") {
            return Ok(EARNED.into());
        }
        if url.contains("/npCommunicationIds/") {
            return Ok(DEFS.into());
        }
        Err(Miss::Failed)
    }
}

#[test]
fn playstation_titles_are_linked_once_and_their_trophies_land_in_the_shared_shape() {
    let dir = scratch("psn");
    let calls = RefCell::new(vec![]);
    let get = sony(&calls);
    let ids = vec!["PPSA01234_00".to_string(), "CUSA00001_00".to_string()];
    let out = psn(&get, BASE, &dir, &ids, "2026-11-14", QUICK, &|| false).unwrap();
    assert_eq!((out.linked, out.written, out.failed), (1, 1, 0));
    let d = doc(&dir);
    let e = &d["ps:ppsa01234_00"];
    assert_eq!((e["unlocked"].as_u64(), e["total"].as_u64(), e["source"].as_str()), (Some(1), Some(2), Some("playstation")));
    assert_eq!(e["psn_set"]["service"], "trophy2");
    let list = moth_core::achievements::parse_list(e);
    assert_eq!((list[1].name.as_deref(), list[1].unlocked, list[1].percent), (Some("First step"), true, Some(80.1)));
    assert_eq!(d["ps:cusa00001_00"]["psn_set_checked"], "2026-11-14", "no trophy set: not asked again for a while");
    let log = calls.borrow().clone();
    assert!(log.iter().any(|c| c == "/v1/users/me/titles/trophyTitles?npTitleIds=PPSA01234_00,CUSA00001_00"), "{log:?}");
    assert!(log.iter().any(|c| c == "/v1/npCommunicationIds/NPWR20188_00/trophyGroups/all/trophies?npServiceName=trophy2"), "{log:?}");
    assert!(log.iter().any(|c| c == "/v1/users/me/npCommunicationIds/NPWR20188_00/trophyGroups/all/trophies?npServiceName=trophy2"), "{log:?}");
    calls.borrow_mut().clear();
    let again = psn(&get, BASE, &dir, &ids, "2026-11-15", QUICK, &|| false).unwrap();
    assert_eq!((again.linked, again.written), (0, 0), "same counts: nothing fetched again");
    assert!(calls.borrow().iter().all(|c| c.starts_with("/v1/users/me/trophyTitles")), "only the account's counts: {:?}", calls.borrow());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_rate_limit_stops_the_pass_and_failures_in_a_row_end_it_without_losing_what_was_stored() {
    let dir = scratch("psn-stop");
    let limited = |url: &str, _: &[(&str, &str)]| if url.ends_with("titles/trophyTitles") { Ok(LINKS.to_string()) } else if url.ends_with("/users/me/trophyTitles") { Ok(SETS.to_string()) } else { Err(Miss::RateLimited) };
    let out = psn(&limited, BASE, &dir, &["PPSA01234_00".to_string()], "2026-11-14", QUICK, &|| false).unwrap();
    assert_eq!((out.written, out.stopped), (0, Some("rate limited")));
    assert!(doc(&dir)["ps:ppsa01234_00"].get("list").is_none(), "linked, but no list yet: asked next time");
    let titles: Vec<XboxTitle> = (0..6).map(|i| xbox::parse_titles(&json!({"titles": [{"titleId": format!("{i}"), "name": "G", "type": "Game", "achievement": {"currentAchievements": 1, "totalAchievements": 4}}]})).unwrap().titles.remove(0)).collect();
    let tries = RefCell::new(0);
    let failing = |_: &str, _: Option<&str>| {
        *tries.borrow_mut() += 1;
        Err(Miss::Failed)
    };
    let out = xbox(&failing, &dir, &titles, "2026-11-14", QUICK, &|| false).unwrap();
    assert_eq!((out.failed, out.stopped, *tries.borrow()), (3, Some("failures in a row"), 3));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn xbox_lists_follow_their_pages_and_a_wipe_writes_nothing() {
    let dir = scratch("xbox");
    let body = json!({"titles": [
        {"titleId": "219630713", "name": "Halo 5", "type": "Game", "achievement": {"currentAchievements": 1, "totalAchievements": 0, "totalGamerscore": 1000}},
        {"titleId": "327370029", "name": "Netflix", "type": "App"}
    ]});
    let titles = xbox::parse_titles(&body).unwrap().titles;
    let pages = RefCell::new(vec![]);
    let page = |title: &str, next: Option<&str>| {
        pages.borrow_mut().push(format!("{title}:{}", next.unwrap_or("-")));
        Ok(match next {
            None => json!({"achievements": [{"id": "1", "name": "A", "progressState": "Achieved", "progression": {"timeUnlocked": "2026-11-01T10:00:00Z"}, "rarity": {"currentPercentage": 40.0}}], "pagingInfo": {"continuationToken": "1"}}),
            Some(_) => json!({"achievements": [{"id": "2", "name": "B", "progressState": "NotStarted"}], "pagingInfo": {"continuationToken": null}}),
        })
    };
    assert_eq!(xbox(&page, &dir, &titles, "2026-11-14", QUICK, &|| true).unwrap().written, 0);
    assert!(!dir.join("achievements.json").exists(), "a wipe began: nothing written");
    let out = xbox(&page, &dir, &titles, "2026-11-14", QUICK, &|| false).unwrap();
    assert_eq!(out.written, 1);
    assert_eq!(pages.borrow().as_slice(), ["219630713:-", "219630713:1"], "the app is never asked");
    let e = &doc(&dir)["xbox:219630713"];
    assert_eq!((e["unlocked"].as_u64(), e["total"].as_u64(), e["list"][0]["percent"].as_f64()), (Some(1), Some(2), Some(40.0)));
    assert_eq!(miss_of(429), Miss::RateLimited);
    assert_eq!(miss_of(401), Miss::SignIn);
    assert_eq!(miss_of(404), Miss::Failed);
    std::fs::remove_dir_all(dir).ok();
}
