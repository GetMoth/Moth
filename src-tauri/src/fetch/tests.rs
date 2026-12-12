use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::art_net::HttpFetcher;
use crate::sync_control::Gate;

use super::*;


fn epic_cursor(target: &str) -> Option<String> {
    reqwest::Url::parse(&format!("http://stub{target}")).ok()?.query_pairs().find(|(k, _)| k == "cursor").map(|(_, v)| v.into_owned())
}

fn epic_page(ids: std::ops::Range<usize>, next: Option<&str>, token: Option<&str>) -> String {
    let records: Vec<Value> = ids.map(|i| json!({"catalogItemId": format!("item{i}")})).collect();
    let mut meta = serde_json::Map::new();
    if let Some(n) = next {
        meta.insert("nextCursor".into(), json!(n));
    }
    if let Some(t) = token {
        meta.insert("stateToken".into(), json!(t));
    }
    json!({"records": records, "responseMetadata": meta}).to_string()
}

fn epic_catalog_answer(target: &str) -> String {
    let url = reqwest::Url::parse(&format!("http://stub{target}")).unwrap();
    let map: serde_json::Map<String, Value> = url.query_pairs().filter(|(k, _)| k == "id").map(|(_, v)| (v.to_string(), json!({"title": format!("Title {v}")}))).collect();
    Value::Object(map).to_string()
}

fn epic_stub(pages: impl Fn(Option<String>) -> (u16, String) + Send + Sync + 'static) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |target| {
        if target.starts_with("/catalog/") {
            (200, epic_catalog_answer(target))
        } else {
            pages(epic_cursor(target))
        }
    })
}

fn epic_ep(stub: &crate::stub_http::Stub) -> EpicEndpoints {
    EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() }
}

fn epic_auth() -> Value {
    json!({"access_token": "tok"})
}

#[test]
fn epic_library_follows_every_page_and_looks_titles_up_in_batches_of_forty() {
    let stub = epic_stub(|cursor| match cursor.as_deref() {
        None => (200, epic_page(0..50, Some("c2"), Some("state1"))),
        Some("c2") => (200, epic_page(50..100, Some("c3"), None)),
        Some("c3") => (200, epic_page(95..130, None, None)),
        Some(_) => (404, String::new()),
    });
    let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
    assert_eq!(got.games.len(), 130);
    assert_eq!(got.games["epic:item129"].name, "Title item129");
    assert_eq!(got.state_token.as_deref(), Some("state1"));
    assert_eq!(stub.count("/library/api/public/items"), 3);
    assert_eq!(stub.count("/catalog/api/shared/bulk/items"), 4);
}

#[test]
fn epic_library_records_keep_their_app_names_for_the_play_time_answer() {
    let stub = epic_stub(|_| (200, json!({"records": [{"catalogItemId": "item1", "appName": "Sugar"}, {"catalogItemId": "item2", "appName": ""}, {"catalogItemId": "item3"}, {"appName": "Orphan"}], "responseMetadata": {}}).to_string()));
    let names = fetch_epic_app_names(&epic_ep(&stub), &epic_auth(), &Gate::default()).unwrap();
    assert_eq!(names, HashMap::from([("Sugar".to_string(), "item1".to_string())]));
    assert_eq!(stub.count("/catalog/"), 0, "no title lookups for the names alone");
    let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
    assert_eq!(got.app_names.len(), 1);
}

#[test]
fn epic_library_with_a_failing_second_page_is_an_error_without_a_partial_set() {
    let stub = epic_stub(|cursor| match cursor.as_deref() {
        None => (200, epic_page(0..10, Some("SECRETCURSOR"), None)),
        Some(_) => (500, String::new()),
    });
    let err = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).err().unwrap();
    assert!(!format!("{err:#}").contains("SECRETCURSOR"));
    assert_eq!(stub.count("/catalog/"), 0);
}

#[test]
fn a_failed_catalog_batch_keeps_stored_names_and_the_rest_of_the_reload_still_applies() {
    let stub = crate::stub_http::serve(|target| if target.starts_with("/catalog/") { (500, String::new()) } else { (200, epic_page(0..3, None, Some("tok"))) });
    let known = HashMap::from([("epic:item0".to_string(), "Real Zero".to_string()), ("epic:item1".to_string(), "Real One".to_string())]);
    let got = fetch_epic_library_keeping(&epic_ep(&stub), &epic_auth(), None, &known, &Gate::default()).unwrap();
    assert_eq!(got.games.len(), 3, "ownership is applied");
    assert_eq!((got.games["epic:item0"].name.as_str(), got.games["epic:item1"].name.as_str()), ("Real Zero", "Real One"), "a failed batch never replaces a stored name");
    assert_eq!(got.games["epic:item2"].name, "Epic item2", "only a never-seen id is a placeholder");
    assert_eq!(got.unconfirmed.len(), 3, "so the next sync asks again");
}

#[test]
fn only_the_batch_that_failed_loses_its_titles() {
    let stub = crate::stub_http::serve(|target| {
        if target.starts_with("/catalog/") {
            if target.contains("id=item45") { (500, String::new()) } else { (200, epic_catalog_answer(target)) }
        } else {
            (200, epic_page(0..50, None, None))
        }
    });
    let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
    assert_eq!((got.games["epic:item0"].name.as_str(), got.games["epic:item45"].name.as_str()), ("Title item0", "Epic item45"));
    assert!(!got.unconfirmed.contains("epic:item0") && got.unconfirmed.contains("epic:item45"));
}

#[test]
fn an_id_the_catalog_does_not_name_keeps_its_stored_name() {
    let stub = crate::stub_http::serve(|target| if target.starts_with("/catalog/") { (200, "{}".to_string()) } else { (200, epic_page(0..2, None, None)) });
    let known = HashMap::from([("epic:item0".to_string(), "Real Name".to_string())]);
    let got = fetch_epic_library_keeping(&epic_ep(&stub), &epic_auth(), None, &known, &Gate::default()).unwrap();
    assert_eq!(got.games["epic:item0"].name, "Real Name");
    assert_eq!(got.games["epic:item1"].name, "Epic item1");
}

#[test]
fn epic_install_paths_accept_any_drive_letter_case_and_follow_dosdevices() {
    let dir = std::env::temp_dir().join(format!("moth-epic-drive-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let prefix = dir.join("pfx");
    let games = dir.join("games");
    for p in [prefix.join("drive_c/Program Files/Epic Games/A"), prefix.join("dosdevices"), games.join("X")] {
        std::fs::create_dir_all(p).unwrap();
    }
    let manifest = prefix.join("drive_c/ProgramData/Epic/UnrealEngineLauncher");
    std::fs::create_dir_all(&manifest).unwrap();
    let list = json!({"InstallationList": [
        {"ItemId": "lower", "InstallLocation": "c:\\Program Files\\Epic Games\\A"},
        {"ItemId": "upper", "InstallLocation": "C:\\Program Files\\Epic Games\\A"},
        {"ItemId": "other", "InstallLocation": "D:\\X"},
        {"ItemId": "unmapped", "InstallLocation": "E:\\X"},
        {"ItemId": "nodrive", "InstallLocation": "Games\\X"}
    ]});
    std::fs::write(manifest.join("LauncherInstalled.dat"), list.to_string()).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&games, prefix.join("dosdevices/d:")).unwrap();
    let got = epic_installed_dirs(prefix.to_str());
    let mut ids: Vec<_> = got.keys().cloned().collect();
    ids.sort();
    #[cfg(unix)]
    assert_eq!(ids, ["lower", "other", "upper"]);
    #[cfg(unix)]
    assert_eq!(got["other"], games.join("X"));
    assert_eq!(wine_install_dir(&prefix, "c:\\A\\..\\..\\etc"), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn epic_library_stops_on_a_repeated_cursor() {
    let stub = epic_stub(|_| (200, epic_page(0..5, Some("same"), None)));
    assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err());
    assert_eq!(stub.count("/library/api/public/items"), 2);
}

#[test]
fn epic_library_stops_at_the_page_cap() {
    let stub = epic_stub(|cursor| {
        let n = cursor.map_or(0, |c| c.trim_start_matches('n').parse::<usize>().unwrap());
        (200, epic_page(n..n + 1, Some(&format!("n{}", n + 1)), None))
    });
    assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err());
    assert_eq!(stub.count("/library/api/public/items"), EPIC_MAX_PAGES);
    assert_eq!(stub.count("/catalog/"), 0);
}

fn gog_page(ids: std::ops::Range<usize>, total_pages: i64) -> String {
    let products: Vec<Value> = ids.map(|i| json!({"id": i, "title": format!("G{i}")})).collect();
    json!({"products": products, "totalPages": total_pages}).to_string()
}

#[test]
fn gog_library_follows_its_pages() {
    let stub = crate::stub_http::serve(|t| if t.contains("page=2") { (200, gog_page(3..5, 2)) } else { (200, gog_page(0..3, 2)) });
    let got = gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).unwrap();
    assert_eq!(got.len(), 5);
}

#[test]
fn gog_library_with_an_inflated_page_count_stops_without_paging() {
    let stub = crate::stub_http::serve(|_| (200, gog_page(0..3, 1_000_000)));
    assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
    assert_eq!(stub.count("getFilteredProducts"), 1);
}

#[test]
fn gog_library_stops_on_a_repeated_page() {
    let stub = crate::stub_http::serve(|_| (200, gog_page(0..3, 90)));
    assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
    assert_eq!(stub.count("getFilteredProducts"), 2);
}

#[test]
fn a_gog_page_without_a_readable_page_count_is_an_error_not_a_single_page() {
    for body in [r#"{"products": []}"#, r#"{"products": [], "totalPages": "3"}"#, r#"{"products": [], "totalPages": null}"#] {
        let stub = crate::stub_http::serve(move |_| (200, body.to_string()));
        assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err(), "{body}");
    }
}

#[test]
fn an_empty_gog_page_before_the_last_is_an_error() {
    let stub = crate::stub_http::serve(|t| if t.contains("page=2") { (200, gog_page(3..5, 3)) } else { (200, gog_page(0..0, 3)) });
    assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
}

#[test]
fn gog_achievements_without_a_user_id_skip_quietly_and_ask_nothing() {
    let dir = appdetails_dir("gognouser");
    let stub = crate::stub_http::serve(|_| (200, "{}".to_string()));
    let ids = vec!["gog:1".to_string()];
    for auth in [json!({"access_token": "t"}), json!({"access_token": "t", "user_id": ""}), json!({"access_token": "t", "user_id": null})] {
        assert_eq!(fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &auth, &ids, None, &Gate::default(), &|_| {}).unwrap(), (0, None));
    }
    assert_eq!(stub.requests().len(), 0);
    fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": 9}), &ids, None, &Gate::default(), &|_| {}).unwrap();
    assert!(stub.requests().iter().any(|r| r.contains("/users/9/")), "a numeric user id is used as text");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_token_client_does_not_follow_a_redirect() {
    let stub = crate::stub_http::serve_raw(|target| if target.starts_with("/token") { crate::stub_http::Answer::redirect("/elsewhere") } else { crate::stub_http::Answer::json("{}") });
    let resp = token_client().unwrap().get(format!("{}/token", stub.base)).send().unwrap();
    assert_eq!(resp.status().as_u16(), 302);
    assert_eq!(stub.count("/elsewhere"), 0, "the redirect target is never requested");
}

#[test]
fn a_gog_page_without_products_is_an_error_not_an_empty_library() {
    let stub = crate::stub_http::serve(|_| (200, "{}".to_string()));
    assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
    let empty = crate::stub_http::serve(|_| (200, gog_page(0..0, 1)));
    assert!(gog_library_request(&empty.base, &json!({"access_token": "t"}), &Gate::default()).unwrap().is_empty());
}

#[test]
fn an_epic_answer_without_records_or_metadata_is_an_error() {
    for body in ["{}", r#"{"records": []}"#, r#"{"responseMetadata": {}}"#] {
        let stub = epic_stub(move |_| (200, body.to_string()));
        assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err(), "{body}");
    }
}

#[test]
fn a_library_answer_of_another_shape_is_typed_unreadable_and_nothing_else_is() {
    use crate::store_unreadable::is_unreadable;
    let auth = json!({"access_token": "t"});
    let gog = |answer: fn(&str) -> crate::stub_http::Answer| {
        let stub = crate::stub_http::serve_raw(answer);
        gog_library_request(&stub.base, &auth, &Gate::default()).err().expect("an error")
    };
    assert!(is_unreadable(&gog(|_| crate::stub_http::Answer::json("<html>not a library</html>"))), "a page that is not JSON");
    assert!(is_unreadable(&gog(|_| crate::stub_http::Answer::json(r#"{"items": [], "totalPages": 1}"#))), "a renamed list");
    let moved = gog(|t| if t.starts_with("/account/") { crate::stub_http::Answer::redirect("/login") } else { crate::stub_http::Answer::json("<html>sign in</html>") });
    assert!(!is_unreadable(&moved), "the sign-in page after a redirect is a sign-in problem");
    assert_eq!(moth_core::error_catalog::classify(&moved.to_string(), moth_core::error_catalog::Source::Store), Some(moth_core::error_catalog::CatalogKind::StoreLoginExpired), "{moved}");
    assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::status(401))), "a refused token");
    assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::status(429))), "a rate limit");
    assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::json(r#"{"error": "invalid_token"}"#))), "GOG's own error object");

    let epic = |body: &'static str| {
        let stub = epic_stub(move |_| (200, body.to_string()));
        fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).err().unwrap()
    };
    assert!(is_unreadable(&epic("<html></html>")) && is_unreadable(&epic(r#"{"records": {}, "responseMetadata": {}}"#)));
    let refused = epic(r#"{"errorCode": "errors.com.epicgames.common.authentication.token_verification_failed"}"#);
    assert!(!is_unreadable(&refused), "{refused:#}");
    let dead = fetch_owned_games_from("http://127.0.0.1:1/IPlayerService/GetOwnedGames/v1/", "KEY", "1").unwrap_err();
    assert!(!is_unreadable(&dead), "a network error");
}

#[test]
fn gog_achievements_stop_after_a_run_of_failures() {
    let dir = appdetails_dir("gogrun");
    let stub = crate::stub_http::serve(|_| (500, String::new()));
    let ids: Vec<String> = (0..20).map(|i| format!("gog:{i}")).collect();
    let got = fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": "9"}), &ids, None, &Gate::default(), &|_| {}).unwrap();
    assert_eq!(got.0, 0);
    assert_eq!(stub.requests().len(), crate::steam_stats::MAX_FAILURES_IN_A_ROW as usize);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn gog_achievements_stop_at_the_first_429() {
    let dir = appdetails_dir("gogstop429");
    let stub = crate::stub_http::serve(|_| (429, String::new()));
    let ids: Vec<String> = (0..20).map(|i| format!("gog:{i}")).collect();
    fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": "9"}), &ids, None, &Gate::default(), &|_| {}).unwrap();
    assert_eq!(stub.requests().len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_empty_epic_library_is_an_empty_set() {
    let stub = epic_stub(|_| (200, epic_page(0..0, None, None)));
    let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
    assert!(got.games.is_empty() && got.state_token.is_none());
    assert_eq!(stub.count("/catalog/"), 0);
}

#[test]
fn an_epic_cursor_travels_as_an_encoded_query_value() {
    let odd = "a+b/c=d&e f%";
    let stub = epic_stub(move |cursor| match cursor.as_deref() {
        None => (200, epic_page(0..1, Some(odd), None)),
        Some(c) if c == odd => (200, epic_page(1..2, None, None)),
        Some(_) => (400, String::new()),
    });
    let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
    assert_eq!(got.games.len(), 2);
    let second = stub.requests().into_iter().find(|r| r.contains("cursor=")).unwrap();
    assert!(second.contains("cursor=a%2Bb%2Fc%3Dd%26e") && !second.contains("&e f"));
}

#[test]
fn epic_state_answers_count_only_when_clearly_valid() {
    for (answer, valid) in [
        (json!({"valid": true}), true),
        (json!({"valid": false}), false),
        (json!({"status": "VALID"}), true),
        (json!({"state": "unchanged"}), true),
        (json!({"status": "expired"}), false),
        (json!({"valid": "yes"}), false),
        (json!("valid"), false),
        (json!({}), false),
    ] {
        assert_eq!(epic_state_answer_is_valid(&answer), valid, "{answer}");
    }
}

const KEY: &str = "SECRETKEY0123456789ABCDEF01234567";

/// Answers one request with `reply` (raw HTTP) on a local port; `None` closes the connection unanswered.
fn one_shot_server(reply: Option<&'static str>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/games", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Ok((mut conn, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = conn.read(&mut buf);
            if let Some(reply) = reply {
                let _ = conn.write_all(reply.as_bytes());
            }
        }
    });
    url
}

#[test]
fn a_failed_steam_request_never_puts_the_key_in_its_error() {
    let refused = "http://127.0.0.1:1/games".to_string();
    let dropped = one_shot_server(None);
    let server_error = one_shot_server(Some("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
    let garbage = one_shot_server(Some("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope"));
    for url in [refused, dropped, server_error, garbage] {
        let err = fetch_owned_games_from(&url, KEY, "76561198000000000").unwrap_err();
        let text = format!("{err:#} {err:?}");
        assert!(!text.contains(KEY) && !text.contains("key="), "{text}");
    }
}

#[test]
fn a_public_library_of_no_games_is_empty_and_an_answer_without_a_count_reads_as_private() {
    let body = |json: &str| format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len());
    let empty: &'static str = Box::leak(body("{\"response\":{\"game_count\":0}}").into_boxed_str());
    let hidden: &'static str = Box::leak(body("{\"response\":{}}").into_boxed_str());
    assert!(fetch_owned_games_from(&one_shot_server(Some(empty)), KEY, "76561198000000000").unwrap().is_empty());
    assert_eq!(fetch_owned_games_from(&one_shot_server(Some(hidden)), KEY, "76561198000000000").unwrap_err().to_string(), moth_core::steam_public::PRIVATE_ERROR);
}

#[test]
fn the_gog_login_url_is_the_documented_client_flow() {
    let url = reqwest::Url::parse(&gog_login_url()).unwrap();
    assert_eq!(url.as_str().split('?').next(), Some("https://auth.gog.com/auth"));
    let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], "46899977096215655");
    assert_eq!(q["redirect_uri"], "https://embed.gog.com/on_login_success?origin=client");
    assert_eq!((q["response_type"].as_str(), q["layout"].as_str()), ("code", "galaxy"));
}

fn login_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-login-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn json_refusal(status: u16, body: &'static str) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |_| (status, body.to_string()))
}

fn saved_login(name: &str, file: &str) -> std::path::PathBuf {
    let dir = login_dir(name);
    std::fs::write(dir.join(file), r#"{"refresh_token":"r1","access_token":"a1"}"#).unwrap();
    dir
}

fn refresh_both(dir: &std::path::Path, base: &str) -> [Result<Option<Value>>; 2] {
    let wiping = crate::wiping::Wiping::default();
    [gog_refresh_at(dir, &wiping, &format!("{base}/token")), epic_refresh_at(dir, &wiping, &format!("{base}/token"))]
}

#[test]
fn a_token_rotated_while_a_delete_is_still_cancellable_is_saved() {
    let wiping = crate::wiping::Wiping::default();
    let started = wiping.clone();
    let stub = crate::stub_http::serve(move |_| {
        started.begin();
        (200, r#"{"access_token":"a2","refresh_token":"r2","expires_in":3600}"#.to_string())
    });
    let dir = saved_login("rotated-during-delete", "gog_auth.json");
    let fresh = gog_refresh_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap();
    assert!(fresh.is_some(), "the delete had not passed its point of no return");
    let saved = crate::secrets::load(&dir.join("gog_auth.json")).unwrap().unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("r2"), "the rotated refresh token is kept, so a cancelled delete costs no sign-in");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_a_rejected_refresh_token_reads_as_an_expired_login() {
    for status in [400u16, 401] {
        let stub = json_refusal(status, r#"{"error":"invalid_grant"}"#);
        let dir = saved_login("rejected", "gog_auth.json");
        std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
        for answer in refresh_both(&dir, &stub.base) {
            assert!(answer.unwrap().is_none(), "{status} means sign in again");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_server_error_or_a_rate_limit_is_an_error_that_does_not_say_expired() {
    for status in [429u16, 500, 503, 403] {
        let stub = json_refusal(status, "");
        let dir = saved_login("transient", "gog_auth.json");
        std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
        for answer in refresh_both(&dir, &stub.base) {
            let message = format!("{:#}", answer.unwrap_err());
            assert!(message.contains(&status.to_string()), "{message}");
            assert_eq!(moth_core::error_catalog::classify(&message, moth_core::error_catalog::Source::Store), None, "{message}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn an_unreachable_store_is_an_error_not_an_expired_login() {
    let dir = saved_login("offline", "gog_auth.json");
    std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
    for answer in refresh_both(&dir, "http://127.0.0.1:1") {
        let message = format!("{:#}", answer.unwrap_err());
        assert!(message.contains("couldn't reach"), "{message}");
        assert_eq!(moth_core::error_catalog::classify(&message, moth_core::error_catalog::Source::Store), None);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_good_refresh_saves_the_new_login_and_epic_keeps_only_what_it_needs() {
    let stub = json_refusal(200, r#"{"refresh_token":"r2","access_token":"a2","account_id":"acct","big":"x"}"#);
    let dir = saved_login("good", "gog_auth.json");
    std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
    let [gog, epic] = refresh_both(&dir, &stub.base);
    assert_eq!(gog.unwrap().unwrap()["access_token"], "a2");
    assert_eq!(epic.unwrap().unwrap()["access_token"], "a2", "the caller gets the whole answer");
    let gog_saved: Value = serde_json::from_slice(&crate::secrets::load(&dir.join("gog_auth.json")).unwrap().unwrap()).unwrap();
    let epic_saved: Value = serde_json::from_slice(&crate::secrets::load(&dir.join("epic_auth.json")).unwrap().unwrap()).unwrap();
    assert_eq!(gog_saved["access_token"], "a2");
    assert_eq!((epic_saved["refresh_token"].as_str(), epic_saved.get("access_token"), epic_saved.get("big")), (Some("r2"), None, None));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refresh_that_finishes_after_a_disconnect_does_not_bring_the_login_back() {
    let dir = saved_login("race", "gog_auth.json");
    let (root, data) = (dir.clone(), dir.clone());
    let stub = crate::stub_http::serve(move |_| {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::disconnect::disconnect(crate::disconnect::DisconnectStore::Gog, &crate::wiping::Wiping::default(), &root, &data, &conn).unwrap();
        (200, r#"{"refresh_token":"r2","access_token":"a2"}"#.to_string())
    });
    let error = gog_refresh_at(&dir, &crate::wiping::Wiping::default(), &format!("{}/token", stub.base)).unwrap_err();
    assert!(format!("{error:#}").contains("disconnected"));
    assert!(!crate::secrets::exists(&dir.join("gog_auth.json")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refresh_refused_after_a_disconnect_reports_moved_and_without_one_reports_expired() {
    let wiping = crate::wiping::Wiping::default();
    let dir = saved_login("refused-moved", "gog_auth.json");
    let (root, data) = (dir.clone(), dir.clone());
    let stub = crate::stub_http::serve(move |_| {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::disconnect::disconnect(crate::disconnect::DisconnectStore::Gog, &crate::wiping::Wiping::default(), &root, &data, &conn).unwrap();
        (400, r#"{"error":"invalid_grant"}"#.to_string())
    });
    assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Moved));
    assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Moved), "a missing sign-in is a move, not a failure");
    let _ = std::fs::remove_dir_all(dir);

    let dir = saved_login("refused-still", "gog_auth.json");
    let stub = crate::stub_http::serve(|_| (400, r#"{"error":"invalid_grant"}"#.to_string()));
    assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Expired));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refresh_that_started_before_a_new_sign_in_does_not_overwrite_it() {
    let dir = saved_login("relogin", "gog_auth.json");
    let (login_dir, token) = (dir.clone(), crate::stub_http::serve(|_| (200, r#"{"access_token":"B","refresh_token":"RB"}"#.to_string())));
    let base = token.base.clone();
    let stub = crate::stub_http::serve(move |_| {
        gog_login_at(&base, &login_dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        (200, r#"{"refresh_token":"RA2","access_token":"A2"}"#.to_string())
    });
    let error = gog_refresh_at(&dir, &crate::wiping::Wiping::default(), &format!("{}/token", stub.base)).unwrap_err();
    assert!(format!("{error:#}").contains("disconnected"));
    let saved = read_saved_auth(&dir.join("gog_auth.json")).unwrap();
    assert_eq!(saved["refresh_token"], "RB");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_sign_in_takes_the_code_out_of_the_page_it_was_pasted_from() {
    let dir = login_dir("epic-paste");
    let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
    epic_login_at(&stub.base, &dir, r#"{"redirectUrl":"https://localhost/launcher/authorized?code=abc123","authorizationCode":"abc123","sid":null}"#, &crate::wiping::Wiping::default()).unwrap();
    assert!(stub.heads().iter().any(|h| h.ends_with("code=abc123&token_type=eg1")), "{:?}", stub.heads());
    assert!(epic_login_at(&stub.base, &dir, "not a code!", &crate::wiping::Wiping::default()).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_sign_in_clears_the_saved_state_of_the_old_account() {
    let dir = login_dir("epic-state");
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    conn.execute("INSERT INTO epic_state VALUES ('a', 'tok', '2026-01-01T00:00:00+00:00')", []).unwrap();
    let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
    epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    assert_eq!(conn.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_sign_in_is_saved_even_when_the_old_state_cannot_be_cleared() {
    let dir = login_dir("epic-state-fails");
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    conn.execute("INSERT INTO epic_state VALUES ('a', 'tok', '2026-01-01T00:00:00+00:00')", []).unwrap();
    conn.execute_batch("CREATE TRIGGER keep_epic_state BEFORE DELETE ON epic_state BEGIN SELECT RAISE(ABORT, 'locked'); END;").unwrap();
    let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
    epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    assert_eq!(read_saved_auth(&dir.join("epic_auth.json")).unwrap()["refresh_token"], "RT");
    assert_eq!(conn.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refresh_overtaken_by_a_sign_in_reports_moved_and_a_fresh_one_carries_its_generation() {
    let dir = saved_login("moved", "gog_auth.json");
    let stub = json_refusal(200, r#"{"refresh_token":"r2","access_token":"a2"}"#);
    let wiping = crate::wiping::Wiping::default();
    let before = crate::disconnect::generation(&dir, "gog");
    match gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap() {
        Refresh::Fresh { generation, .. } => assert_eq!(generation, before),
        _ => panic!("expected a fresh sign-in"),
    }
    let (login_dir, token) = (dir.clone(), crate::stub_http::serve(|_| (200, r#"{"access_token":"B","refresh_token":"RB"}"#.to_string())));
    let base = token.base.clone();
    let racing = crate::stub_http::serve(move |_| {
        gog_login_at(&base, &login_dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        (200, r#"{"refresh_token":"RA2","access_token":"A2"}"#.to_string())
    });
    assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", racing.base)).unwrap(), Refresh::Moved));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gog_refusal_shows_its_error_and_description() {
    let stub = json_refusal(400, r#"{"error":"invalid_grant","error_description":"Authorization code has expired"}"#);
    let dir = login_dir("gog-400");
    let err = gog_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err();
    assert_eq!(format!("{err:#}"), "HTTP 400 Bad Request (invalid_grant: Authorization code has expired)");
    assert!(!dir.join("gog_auth.json").exists());
    assert_eq!(stub.count("code=abc123"), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gog_refusal_with_an_html_body_or_a_500_gives_only_the_status() {
    let html = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { status: 400, body: b"<html>Bad request abc123</html>".to_vec(), content_type: "text/html", location: None });
    let dir = login_dir("gog-html");
    assert_eq!(format!("{:#}", gog_login_at(&html.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 400 Bad Request");
    let boom = json_refusal(500, "");
    assert_eq!(format!("{:#}", gog_login_at(&boom.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 500 Internal Server Error");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gog_refusal_that_echoes_the_code_or_the_secret_has_it_removed() {
    let echo = crate::stub_http::serve(|target| {
        let code = target.split("code=").nth(1).and_then(|s| s.split('&').next()).unwrap_or_default();
        (400, format!(r#"{{"error":"invalid_grant","error_description":"no such code {code} for {GOG_CLIENT_SECRET}"}}"#))
    });
    let dir = login_dir("gog-echo");
    let text = format!("{:#}", gog_login_at(&echo.base, &dir, "https://embed.gog.com/on_login_success?origin=client&code=SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
    assert_eq!(text, "HTTP 400 Bad Request (invalid_grant: [removed])");
    let text = format!("{:#}", gog_login_at(&echo.base, &dir, "SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
    assert!(!text.contains("SECRETCODE42") && !text.contains(GOG_CLIENT_SECRET) && !text.contains("127.0.0.1"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_login_that_finishes_during_a_wipe_saves_nothing() {
    let dir = login_dir("wipe");
    let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
    let wiping = crate::wiping::Wiping::default();
    wiping.begin();
    assert!(gog_login_at(&stub.base, &dir, "abc", &wiping).is_err());
    assert!(epic_login_at(&stub.base, &dir, "abc", &wiping).is_err());
    assert!(!dir.join("gog_auth.json").exists() && !dir.join("epic_auth.json").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn gog_and_epic_exchanges_send_the_moth_user_agent() {
    let dir = login_dir("ua");
    let stub = json_refusal(200, r#"{"access_token":"AT"}"#);
    gog_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    let heads = stub.heads();
    assert_eq!(heads.len(), 2);
    let expected = format!("moth/{} (+https://github.com/getmoth/moth)", env!("CARGO_PKG_VERSION"));
    for head in heads {
        assert!(head.to_ascii_lowercase().contains(&format!("user-agent: {expected}")), "{head}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn auth_files_are_owner_only_even_over_a_stale_world_readable_temp() {
    use std::os::unix::fs::PermissionsExt;
    let dir = login_dir("auth-mode");
    let tmp = dir.join("epic_auth.json.tmp");
    std::fs::write(&tmp, "old").unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
    save_auth(&dir.join("epic_auth.json"), &json!({"refresh_token": "RT"})).unwrap();
    assert_eq!(std::fs::metadata(dir.join("epic_auth.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!tmp.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_sign_in_keeps_only_what_fits_windows_credential_manager() {
    let big = "A".repeat(5000);
    let body = format!(r#"{{"access_token":"{big}","refresh_token":"RT","refresh_expires_at":"later","account_id":"acct","id_token":"{big}"}}"#);
    let stub = json_refusal(200, Box::leak(body.into_boxed_str()));
    let dir = login_dir("epic-slim");
    epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    let saved = std::fs::read_to_string(dir.join("epic_auth.json")).unwrap();
    assert!(saved.len() < 2560 && saved.contains("RT") && !saved.contains("access_token"), "{saved}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gog_success_is_saved() {
    let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
    let dir = login_dir("gog-ok");
    gog_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
    assert!(std::fs::read_to_string(dir.join("gog_auth.json")).unwrap().contains("RT"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unreachable_gog_host_is_a_network_error_without_the_address() {
    let dir = login_dir("gog-down");
    let text = format!("{:#}", gog_login_at("http://127.0.0.1:1", &dir, "SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
    assert!(!text.contains("SECRETCODE42") && !text.contains("127.0.0.1"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_refusal_shows_its_reason_and_never_the_code() {
    let stub = crate::stub_http::serve(|_| (400, r#"{"errorCode":"x","error":"invalid_grant","errorMessage":"Sorry the authorization code abc123 was not found"}"#.to_string()));
    let dir = login_dir("epic-400");
    let text = format!("{:#}", epic_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err());
    assert_eq!(text, "HTTP 400 Bad Request (invalid_grant: [removed])");
    let html = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { status: 403, body: b"<html></html>".to_vec(), content_type: "text/html", location: None });
    assert_eq!(format!("{:#}", epic_login_at(&html.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 403 Forbidden");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_epic_refusal_with_a_plain_reason_is_shown() {
    let stub = json_refusal(400, r#"{"error":"invalid_grant","error_description":"Authorization code has expired"}"#);
    let dir = login_dir("epic-plain");
    assert_eq!(format!("{:#}", epic_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 400 Bad Request (invalid_grant: Authorization code has expired)");
    assert!(stub.heads()[0].starts_with("POST /account/api/oauth/token"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_gog_client_credentials_have_the_shape_gog_issues() {
    assert_eq!(GOG_CLIENT_ID.len(), 17);
    assert!(GOG_CLIENT_ID.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(GOG_CLIENT_SECRET.len(), 64);
    assert!(GOG_CLIENT_SECRET.bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn scrub_drops_the_url_with_its_secrets() {
    let err = reqwest::blocking::Client::new().get("http://127.0.0.1:1/token").query(&[("refresh_token", "RT-SECRET-123")]).send().unwrap_err();
    assert!(err.to_string().contains("RT-SECRET-123"), "premise: reqwest shows the URL");
    assert!(!format!("{:#}", scrub(err)).contains("RT-SECRET-123"));
}

fn make_epic_prefix(dir: &Path, install_location: &str, item_id: &str) -> PathBuf {
    let manifest_dir = dir.join("drive_c").join("ProgramData").join("Epic").join("UnrealEngineLauncher");
    std::fs::create_dir_all(&manifest_dir).unwrap();
    let manifest = serde_json::json!({"InstallationList": [{"InstallLocation": install_location, "ItemId": item_id}]});
    std::fs::write(manifest_dir.join("LauncherInstalled.dat"), manifest.to_string()).unwrap();
    dir.to_path_buf()
}

#[test]
fn epic_installed_dirs_matches_real_manifest_shape() {
    let dir = std::env::temp_dir().join(format!("moth-fetch-epic-{}", std::process::id()));
    let install_location = r"C:\Program Files\Epic Games\ZenlessZoneZero";
    make_epic_prefix(&dir, install_location, "825cd0b5286c404289d456d47561cc1a");
    // The install folder itself has to actually exist for the entry to count.
    std::fs::create_dir_all(dir.join("drive_c").join("Program Files").join("Epic Games").join("ZenlessZoneZero")).unwrap();

    let dirs = epic_installed_dirs(Some(dir.to_str().unwrap()));
    std::fs::remove_dir_all(&dir).ok();

    let install_dir = dirs.get("825cd0b5286c404289d456d47561cc1a").expect("item id present");
    assert_eq!(install_dir, &dir.join("drive_c").join("Program Files").join("Epic Games").join("ZenlessZoneZero"));
}

#[test]
fn epic_installed_dirs_skips_entries_whose_folder_is_gone() {
    let dir = std::env::temp_dir().join(format!("moth-fetch-epic-missing-{}", std::process::id()));
    make_epic_prefix(&dir, r"C:\Program Files\Epic Games\Ghost", "ghost-id");
    // Deliberately not creating the install folder.

    let dirs = epic_installed_dirs(Some(dir.to_str().unwrap()));
    std::fs::remove_dir_all(&dir).ok();
    assert!(dirs.is_empty());
}

#[test]
fn epic_installed_dirs_no_prefix_returns_empty() {
    assert!(epic_installed_dirs(None).is_empty());
}

#[test]
fn epic_installed_ids_none_means_unknown_not_nothing_installed() {
    assert_eq!(epic_installed_ids(None), None);
    assert_eq!(epic_installed_ids(Some("/nonexistent/prefix")), None);
}





#[test]
fn parse_genres_reads_descriptions_and_defaults_to_empty() {
    let data = serde_json::json!({"genres": [{"id": "1", "description": "Action"}, {"id": "23", "description": "Indie"}]});
    assert_eq!(parse_genres(&data), vec!["Action".to_string(), "Indie".to_string()]);
    assert!(parse_genres(&serde_json::json!({})).is_empty());
}

#[test]
fn needs_genre_fetch_skips_non_steam_appids_and_stops_once_cached() {
    let mut store = serde_json::Map::new();
    assert!(!needs_genre_fetch("gog:123", &store));
    assert!(needs_genre_fetch("782330", &store));
    store.insert("782330".to_string(), serde_json::json!({"genres": [], "fetched_at": "2026-10-14"}));
    assert!(!needs_genre_fetch("782330", &store));
}

#[test]
fn extract_release_date_reads_date_and_coming_soon() {
    let data = serde_json::json!({"release_date": {"coming_soon": false, "date": "Sep 25, 2026"}});
    assert_eq!(extract_release_date(&data), Some(("Sep 25, 2026".to_string(), false)));
}

#[test]
fn extract_release_date_none_when_field_missing() {
    assert_eq!(extract_release_date(&serde_json::json!({})), None);
}

#[test]
fn extract_release_date_keeps_placeholder_text_and_coming_soon_true() {
    // Caching the raw text (even unparseable) is needed for needs_release_date_fetch's gate and honest display -- only the gate decides retryability.
    assert_eq!(extract_release_date(&serde_json::json!({"release_date": {"coming_soon": true, "date": "Coming soon"}})), Some(("Coming soon".to_string(), true)));
    assert_eq!(extract_release_date(&serde_json::json!({"release_date": {"coming_soon": true, "date": ""}})), Some(("".to_string(), true)));
}

#[test]
fn resolve_appdetails_entry_matches_by_data_steam_appid_not_envelope_key() {
    // Reproduced live against the real Steam API: requesting 570 returns an envelope keyed 2120612, body's data.steam_appid is still 570.
    let payload = serde_json::json!({"2120612": {"success": true, "data": {"steam_appid": 570, "genres": [{"description": "Action"}]}}});
    let entry = resolve_appdetails_entry(&payload, "570").expect("should resolve despite the mismatched envelope key");
    assert_eq!(entry["steam_appid"], 570);
}

#[test]
fn resolve_appdetails_entry_none_when_unsuccessful() {
    let payload = serde_json::json!({"570": {"success": false}});
    assert_eq!(resolve_appdetails_entry(&payload, "570"), None);
}

#[test]
fn resolve_appdetails_entry_none_when_success_absent() {
    assert_eq!(resolve_appdetails_entry(&serde_json::json!({"570": {}}), "570"), None);
}

#[test]
fn resolve_appdetails_entry_none_for_ambiguous_multi_entry_payload() {
    let payload = serde_json::json!({
        "1": {"success": true, "data": {"steam_appid": 111}},
        "2": {"success": true, "data": {"steam_appid": 222}},
    });
    assert_eq!(resolve_appdetails_entry(&payload, "570"), None);
}

#[test]
fn apply_appdetails_result_err_writes_nothing_and_does_not_count_as_checked() {
    // The critical bug: an unresolved/unsuccessful lookup used to be silently treated as "success, no genres" and cached as such.
    let mut store = serde_json::Map::new();
    let mut release_dates = serde_json::Map::new();
    let ok = apply_appdetails_result(Err(anyhow!("no matching entry")), "2026-09-25", "570", "Dota 2", &mut store, &mut release_dates);
    assert!(!ok, "an unresolved lookup must not count as checked");
    assert!(!store.contains_key("570"), "must not write an empty genre list for an appid that was never actually looked up successfully");
    assert!(!release_dates.contains_key("570"));
}

#[test]
fn a_wishlisted_steam_dlc_keeps_its_base_game_with_its_release() {
    let (mut store, mut release_dates) = (serde_json::Map::new(), serde_json::Map::new());
    let data = serde_json::json!({"type": "dlc", "release_date": {"coming_soon": true, "date": "Coming soon"}, "fullgame": {"appid": "292030", "name": "The Witcher 3: Wild Hunt"}});
    assert!(apply_appdetails_result(Ok(data), "2026-11-19", "5006530", "Songs of the Past", &mut store, &mut release_dates));
    assert_eq!(release_dates["5006530"]["base"], serde_json::json!({"appid": "292030", "name": "The Witcher 3: Wild Hunt"}));
    assert_eq!(release_dates["5006530"]["dlc"], true);
}

#[test]
fn apply_appdetails_result_ok_with_no_genres_field_still_caches_the_real_success() {
    // Distinguish "Steam says this app genuinely has no genres" (cache it) from "we failed to read the response" (never cache it).
    let mut store = serde_json::Map::new();
    let mut release_dates = serde_json::Map::new();
    let ok = apply_appdetails_result(Ok(serde_json::json!({})), "2026-09-25", "570", "Dota 2", &mut store, &mut release_dates);
    assert!(ok);
    assert_eq!(store["570"]["genres"], serde_json::json!([]));
}

#[test]
fn appdetails_keeps_steams_type_and_old_entries_without_one_are_asked_again_once_a_day() {
    let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
    assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "DLC", "genres": [{"description": "Action"}]})), "2026-10-14", "7", "X", &mut store, &mut dates));
    assert_eq!(store["7"]["type"], "dlc");
    assert!(apply_appdetails_result(Ok(serde_json::json!({})), "2026-10-14", "8", "Y", &mut store, &mut dates));
    assert_eq!(store["8"]["type"], "unknown", "a success with no type is settled, not asked for again");
    store.insert("9".into(), serde_json::json!({"genres": ["RPG"], "fetched_at": "2026-09-01"}));
    assert!(needs_type_fetch("9", &store, "2026-10-14"));
    assert!(!needs_type_fetch("7", &store, "2026-10-14") && !needs_type_fetch("gog:1", &store, "2026-10-14") && !needs_type_fetch("404", &store, "2026-10-14"));
    assert!(!apply_appdetails_result(Err(anyhow!("HTTP 502")), "2026-10-14", "9", "Z", &mut store, &mut dates));
    assert!(!needs_type_fetch("9", &store, "2026-10-14"), "a failed ask waits until tomorrow");
    assert!(needs_type_fetch("9", &store, "2026-10-15"));
    assert_eq!(store["9"]["genres"], serde_json::json!(["RPG"]), "the old genres are untouched");
}

#[test]
fn a_refresh_whose_answer_leaves_a_field_out_keeps_what_was_there() {
    let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
    let full = serde_json::json!({"type": "game", "genres": [{"description": "Action"}], "categories": [{"id": 2}], "platforms": {"windows": true}});
    assert!(apply_appdetails_result(Ok(full), "2026-10-15", "7", "X", &mut store, &mut dates));
    assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "game"})), "2026-10-16", "7", "X", &mut store, &mut dates));
    assert_eq!((&store["7"]["genres"], &store["7"]["categories"], &store["7"]["platforms"]), (&serde_json::json!(["Action"]), &serde_json::json!([2]), &serde_json::json!(["windows"])));
    assert_eq!(store["7"]["fetched_at"], "2026-10-16");
    assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "game", "genres": []})), "2026-10-17", "7", "X", &mut store, &mut dates));
    assert_eq!(store["7"]["genres"], serde_json::json!([]), "an answer that says no genres is believed");
}

#[test]
fn appdetails_keeps_categories_and_platforms_and_entries_without_them_are_asked_again() {
    let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
    let data = serde_json::json!({"type": "game", "categories": [{"id": 2, "description": "Single-player"}, {"id": 38, "description": "Online Co-op"}, {"description": "no id"}], "platforms": {"windows": true, "mac": false, "linux": true}});
    assert!(apply_appdetails_result(Ok(data), "2026-10-15", "7", "X", &mut store, &mut dates));
    assert_eq!((&store["7"]["categories"], &store["7"]["platforms"]), (&serde_json::json!([2, 38]), &serde_json::json!(["linux", "windows"])), "keys in JSON order; the Library orders them");
    assert!(!needs_type_fetch("7", &store, "2026-10-15"));
    store.insert("8".into(), serde_json::json!({"genres": [], "type": "game", "fetched_at": "2026-10-01"}));
    assert!(needs_type_fetch("8", &store, "2026-10-15"), "cached before categories were kept");
}

fn appdetails_games(ids: &[(&str, i64)]) -> HashMap<String, crate::repo::OwnedGame> {
    ids.iter().map(|(id, minutes)| (id.to_string(), crate::repo::OwnedGame { name: format!("Game {id}"), playtime_minutes: *minutes, installed: None })).collect()
}

fn appdetails_ok(id: &str) -> (u16, String) {
    (200, json!({ id: {"success": true, "data": {"steam_appid": id.parse::<u64>().unwrap(), "type": "game", "release_date": {"coming_soon": false, "date": "Sep 25, 2020"}}}}).to_string())
}

fn at(day: &str, hour: u32) -> chrono::DateTime<chrono::Local> {
    use chrono::TimeZone;
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
    chrono::Local.from_local_datetime(&d.and_hms_opt(hour, 0, 0).unwrap()).unwrap()
}

fn appdetails_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-appdetails-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_appdetails(stub: &crate::stub_http::Stub, dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, now: chrono::DateTime<chrono::Local>) -> AppdetailsSummary {
    fetch_appdetails_cache_at(&stub.base, Duration::ZERO, now, dir, games, limit, &Gate::default()).unwrap()
}

fn appid_of(target: &str) -> String {
    target.split("appids=").nth(1).unwrap().split('&').next().unwrap().to_string()
}

#[test]
fn a_failed_appdetails_lookup_waits_one_two_four_then_seven_days_and_success_clears_it() {
    let dir = appdetails_dir("backoff");
    let games = appdetails_games(&[("10", 5)]);
    let healthy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = healthy.clone();
    let stub = crate::stub_http::serve(move |t| if flag.load(std::sync::atomic::Ordering::SeqCst) { appdetails_ok(&appid_of(t)) } else { (500, String::new()) });
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9)).failed, 1);
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 18)).failed, 0, "same day: not asked again");
    assert_eq!(stub.count("appids=10"), 1);
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-02", 9)).failed, 1);
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-03", 9)).failed, 0, "second failure waits two days");
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-04", 9)).failed, 1);
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-07", 9)).failed, 0, "third failure waits four days");
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-08", 9)).failed, 1);
    let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
    assert_eq!(failures["apps"]["10"]["retry_on"], "2026-10-15", "capped at seven days");
    healthy.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-15", 9)).checked, 1);
    let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
    assert!(failures["apps"].get("10").is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_permanently_failing_app_does_not_starve_the_others_under_a_limit() {
    let dir = appdetails_dir("rotate");
    let games = appdetails_games(&[("10", 900), ("20", 5)]);
    let stub = crate::stub_http::serve(|t| if appid_of(t) == "10" { (404, String::new()) } else { appdetails_ok(&appid_of(t)) });
    assert_eq!(run_appdetails(&stub, &dir, &games, Some(1), at("2026-10-01", 9)).failed, 1);
    assert_eq!(run_appdetails(&stub, &dir, &games, Some(1), at("2026-10-01", 10)).checked, 1);
    assert_eq!((stub.count("appids=10"), stub.count("appids=20")), (1, 1));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_appdetails_answer_is_read_at_most_one_byte_past_its_cap() {
    use std::io::Read;
    let cap = APPDETAILS_MAX_BYTES;
    assert_eq!(appdetails_body(std::io::repeat(b'a').take(cap), "10").unwrap().len() as u64, cap);
    let over = appdetails_body(std::io::repeat(b'a').take(cap + 1), "10").unwrap_err().to_string();
    assert_eq!(over, "Steam's answer for 10 is larger than 2 MB");
    assert!(appdetails_body(std::io::repeat(b'a'), "10").is_err(), "no length given: still stops one byte past the cap");
}

#[test]
fn an_oversize_appdetails_answer_is_an_error_and_stores_nothing() {
    let dir = appdetails_dir("oversize");
    let games = appdetails_games(&[("10", 5)]);
    let padding = "x".repeat(APPDETAILS_MAX_BYTES as usize);
    let body = json!({"10": {"success": true, "data": {"steam_appid": 10, "type": "game", "genres": [{"description": "Action"}], "release_date": {"coming_soon": false, "date": "Sep 25, 2020"}, "about_the_game": padding}}}).to_string();
    let stub = crate::stub_http::serve(move |_| (200, body.clone()));
    let err = fetch_appdetails(&reqwest::blocking::Client::new(), &stub.base, "10").unwrap_err().to_string();
    assert_eq!(err, "Steam's answer for 10 is larger than 2 MB");
    let got = run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
    assert_eq!((got.checked, got.failed), (0, 1));
    for file in ["genres.json", "release_dates.json"] {
        let map: Value = crate::json_io::read_json(&dir.join(file)).unwrap();
        assert!(map.get("10").is_none(), "{file} untouched");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_429_ends_the_batch_and_pauses_later_runs_until_retry_after_passes() {
    let dir = appdetails_dir("limited");
    let games = appdetails_games(&[("10", 9), ("20", 8), ("30", 7)]);
    let limited = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let flag = limited.clone();
    let stub = crate::stub_http::serve(move |t| if flag.load(std::sync::atomic::Ordering::SeqCst) { (429, String::new()) } else { appdetails_ok(&appid_of(t)) });
    let got = run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
    assert_eq!((got.checked, got.failed), (0, 0), "a 429 is not the app's failure");
    assert_eq!(stub.requests().len(), 1, "the loop stopped after the first 429");
    limited.store(false, std::sync::atomic::Ordering::SeqCst);
    run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
    assert_eq!(stub.requests().len(), 1, "inside the pause nothing is asked");
    assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 11)).checked, 3);
    let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
    assert!(failures.get("paused_until").is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn retry_after_is_read_in_seconds_and_bounded() {
    let mut h = reqwest::header::HeaderMap::new();
    assert_eq!(retry_after_secs(&h), DEFAULT_PAUSE_SECS);
    h.insert(reqwest::header::RETRY_AFTER, "120".parse().unwrap());
    assert_eq!(retry_after_secs(&h), 120);
    h.insert(reqwest::header::RETRY_AFTER, "999999999".parse().unwrap());
    assert_eq!(retry_after_secs(&h), MAX_PAUSE_SECS);
    h.insert(reqwest::header::RETRY_AFTER, "soon".parse().unwrap());
    assert_eq!(retry_after_secs(&h), DEFAULT_PAUSE_SECS);
}

fn gog_run(stub: &crate::stub_http::Stub, dir: &Path) -> usize {
    fetch_gog_achievements_at(&stub.base, Duration::ZERO, dir, &json!({"access_token": "t", "user_id": "9"}), &["gog:1".to_string()], None, &Gate::default(), &|_| {}).unwrap().0
}

fn gog_seed(dir: &Path) {
    let history = json!([{"at": "2026-09-01", "unlocked": 3}]);
    crate::json_io::write_json(&dir.join("achievements.json"), &json!({"gog:1": {"unlocked": 3, "total": 10, "fetched_at": "2026-09-01", "history": history}})).unwrap();
}

#[test]
fn a_failed_gog_achievements_answer_keeps_the_cached_entry_and_its_history() {
    for status in [429, 500, 401] {
        let dir = appdetails_dir(&format!("gog{status}"));
        gog_seed(&dir);
        let stub = crate::stub_http::serve(move |_| (status, String::new()));
        assert_eq!(gog_run(&stub, &dir), 0);
        let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
        assert_eq!(doc["gog:1"]["total"], 10, "{status}");
        assert_eq!(doc["gog:1"]["fetched_at"], "2026-09-01", "{status}: not marked fetched today");
        assert_eq!(doc["gog:1"]["history"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn an_empty_gog_list_keeps_old_counts_once_and_a_second_agreeing_answer_clears_them() {
    let dir = appdetails_dir("gogempty");
    gog_seed(&dir);
    let stub = crate::stub_http::serve(|_| (200, r#"{"items": []}"#.to_string()));
    gog_run(&stub, &dir);
    let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    assert_eq!((doc["gog:1"]["total"].clone(), doc["gog:1"]["none_seen"].clone()), (json!(10), json!(1)));
    gog_run(&stub, &dir);
    let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    assert!(doc["gog:1"]["total"].is_null());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_valid_gog_list_replaces_the_entry_and_extends_the_history() {
    let dir = appdetails_dir("gogok");
    gog_seed(&dir);
    let stub = crate::stub_http::serve(|_| (200, r#"{"items": [{"date_unlocked": "x"}, {"date_unlocked": null}]}"#.to_string()));
    assert_eq!(gog_run(&stub, &dir), 1);
    let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    assert_eq!((doc["gog:1"]["unlocked"].clone(), doc["gog:1"]["total"].clone(), doc["gog:1"]["history"].as_array().unwrap().len()), (json!(1), json!(2), 2));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_gog_404_for_a_game_never_seen_with_achievements_settles_it_for_the_day() {
    let dir = appdetails_dir("gog404");
    let stub = crate::stub_http::serve(|_| (404, String::new()));
    assert_eq!(gog_run(&stub, &dir), 1);
    let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    assert!(doc["gog:1"]["total"].is_null() && doc["gog:1"]["fetched_at"].is_string());
    std::fs::remove_dir_all(&dir).ok();
}

const TODAY: &str = "2026-11-07";

#[test]
fn an_upcoming_date_is_asked_again_once_a_day_and_not_twice_on_the_same_day() {
    let mut dates = serde_json::Map::new();
    dates.insert("1".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": "2026-11-06"}));
    assert!(needs_release_date_fetch("1", &dates, TODAY));
    dates.insert("1".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": TODAY}));
    assert!(!needs_release_date_fetch("1", &dates, TODAY));
    dates.insert("2".to_string(), serde_json::json!({"date": "Q1 2027", "coming_soon": true, "fetched_at": TODAY}));
    assert!(!needs_release_date_fetch("2", &dates, TODAY), "an unparseable date is also asked once a day");
}

#[test]
fn needs_release_date_fetch_ignores_non_steam_appids() {
    assert!(!needs_release_date_fetch("gog:123", &serde_json::Map::new(), TODAY));
    assert!(!needs_release_date_fetch("local:foo", &serde_json::Map::new(), TODAY));
}

#[test]
fn needs_release_date_fetch_true_when_nothing_cached_yet() {
    assert!(needs_release_date_fetch("1145350", &serde_json::Map::new(), TODAY));
}

#[test]
fn needs_release_date_fetch_false_once_a_real_date_is_cached() {
    let mut dates = serde_json::Map::new();
    dates.insert("1145350".to_string(), serde_json::json!({"date": "Sep 25, 2026", "coming_soon": false, "fetched_at": "2026-09-25"}));
    assert!(!needs_release_date_fetch("1145350", &dates, TODAY));
}

#[test]
fn needs_release_date_fetch_true_when_still_coming_soon_with_placeholder_text() {
    // The bug this fix targets: "Q1 2026"/"TBD" used to be cached as if resolved and never retried again.
    let mut dates = serde_json::Map::new();
    dates.insert("1145350".to_string(), serde_json::json!({"date": "Q1 2026", "coming_soon": true, "fetched_at": "2026-09-25"}));
    assert!(needs_release_date_fetch("1145350", &dates, TODAY));
}

#[test]
fn needs_release_date_fetch_true_when_date_parses_but_coming_soon_is_still_true() {
    let mut dates = serde_json::Map::new();
    dates.insert("1145350".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": "2026-09-25"}));
    assert!(needs_release_date_fetch("1145350", &dates, TODAY));
}





#[test]
fn needs_epic_image_lookup_true_when_not_cached() {
    assert!(needs_epic_image_lookup("abc", &serde_json::Map::new()));
}

#[test]
fn needs_epic_image_lookup_true_when_cached_null() {
    // The exact regression this exists for: EPIC_IMAGE_TYPES used to
    // match nothing real, so every lookup cached null -- and a
    // key-presence-only check would treat that as done forever.
    let mut cache = serde_json::Map::new();
    cache.insert("abc".to_string(), Value::Null);
    assert!(needs_epic_image_lookup("abc", &cache));
}

#[test]
fn needs_epic_image_lookup_false_once_a_url_is_cached() {
    let mut cache = serde_json::Map::new();
    cache.insert("abc".to_string(), serde_json::json!("https://cdn1.epicgames.com/x.jpg"));
    assert!(!needs_epic_image_lookup("abc", &cache));
}

#[test]
fn fetch_catalog_images_prefers_tall_box_over_wide_box() {
    // Real catalog shape, from a live probe against the actual API: two
    // entries, each carrying DieselGameBox (wide) and DieselGameBoxTall
    // (portrait, the one we want as a cover).
    let images: HashMap<String, String> = HashMap::from([
        ("DieselGameBox".to_string(), "https://example.com/wide.jpg".to_string()),
        ("DieselGameBoxTall".to_string(), "https://example.com/tall.jpg".to_string()),
    ]);
    let url = EPIC_IMAGE_TYPES.iter().find_map(|t| images.get(*t).cloned());
    assert_eq!(url, Some("https://example.com/tall.jpg".to_string()));
}

#[test]
fn achieved_treats_integer_one_and_bool_true_as_achieved() {
    assert!(achieved(&serde_json::json!({"achieved": 1})));
    assert!(achieved(&serde_json::json!({"achieved": true})));
    assert!(!achieved(&serde_json::json!({"achieved": 0})));
    assert!(!achieved(&serde_json::json!({"achieved": false})));
    assert!(!achieved(&serde_json::json!({})));
}

#[test]
fn push_history_entry_replaces_same_day_entry_not_duplicates() {
    let existing = vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 6})];
    let history = push_history_entry(&existing, "2026-08-24", 7);
    assert_eq!(history, vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 7})]);
}

#[test]
fn push_history_entry_appends_new_day() {
    let existing = vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5})];
    let history = push_history_entry(&existing, "2026-08-24", 6);
    assert_eq!(history, vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 6})]);
}

fn epic_owned(n: usize) -> HashMap<String, crate::repo::OwnedGame> {
    (0..n).map(|i| (format!("epic:item{i:03}"), crate::repo::OwnedGame { name: format!("Game {i}"), playtime_minutes: 0, installed: None })).collect()
}

fn epic_art_stub() -> crate::stub_http::Stub {
    let base = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
    let seen = base.clone();
    let stub = crate::stub_http::serve_raw(move |target| {
        if let Some(name) = target.strip_prefix("/img/") {
            return if name.contains("broken") { crate::stub_http::Answer::status(500) } else { crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)) };
        }
        let url = reqwest::Url::parse(&format!("http://stub{target}")).unwrap();
        let host = seen.get().cloned().unwrap_or_default();
        let map: serde_json::Map<String, Value> = url
            .query_pairs()
            .filter(|(k, _)| k == "id")
            .map(|(_, v)| {
                let images = if v.contains("noimage") { json!([]) } else { json!([{"type": "DieselGameBoxTall", "url": format!("{host}/img/{v}")}]) };
                (v.to_string(), json!({"keyImages": images}))
            })
            .collect();
        crate::stub_http::Answer::json(&Value::Object(map).to_string())
    });
    base.set(stub.base.clone()).unwrap();
    stub
}

fn art_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("art")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

fn steam_game(id: &str) -> HashMap<String, crate::repo::OwnedGame> {
    HashMap::from([(id.to_string(), crate::repo::OwnedGame { name: "S".into(), playtime_minutes: 1, installed: None })])
}

fn run_steam_art(stub: &crate::stub_http::Stub, dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>) -> ArtSummary {
    fetch_art_from(&HttpFetcher::for_stub(&stub.base), &stub.base, dir, games, None, &Gate::default(), &|_| {}).unwrap()
}

#[test]
fn an_html_page_served_as_steam_art_is_refused_and_never_becomes_a_portrait() {
    let dir = epic_art_dir("html");
    let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { content_type: "text/html", ..crate::stub_http::Answer::image(b"<html>Sign in to the wifi</html>".to_vec()) });
    run_steam_art(&stub, &dir, &steam_game("10"));
    assert!(art_files(&dir).iter().all(|n| !n.ends_with("_portrait.jpg") && !n.ends_with("_cover.jpg")), "{:?}", art_files(&dir));
    let sniffed = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(b"<html>Not a picture at all, served as an image type, long enough to pass any size gate".repeat(20)));
    run_steam_art(&sniffed, &dir, &steam_game("10"));
    assert!(art_files(&dir).iter().all(|n| !n.ends_with("_cover.jpg") && !n.ends_with("_portrait.jpg")), "magic bytes are checked");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn valid_steam_art_is_saved_atomically_as_the_store_cover() {
    let dir = epic_art_dir("valid");
    let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
    let got = run_steam_art(&stub, &dir, &steam_game("10"));
    assert_eq!((got.checked, got.fully_cached), (1, 1));
    assert!(art_files(&dir).contains(&"10_cover.jpg".to_string()) && !art_files(&dir).iter().any(|n| n.ends_with(".part") || n.ends_with("_portrait.jpg")), "{:?}", art_files(&dir));
    let again = run_steam_art(&stub, &dir, &steam_game("10"));
    assert_eq!(again.checked, 0, "settled art is not asked for again");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_corrupt_existing_file_is_replaced_and_a_wrong_origin_is_never_requested() {
    let dir = epic_art_dir("corrupt");
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::write(dir.join("art/10_portrait.jpg"), b"<html>error page</html>").unwrap();
    let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
    run_steam_art(&stub, &dir, &steam_game("10"));
    assert!(art_files(&dir).contains(&"10_cover.jpg".to_string()) && !art_files(&dir).contains(&"10_portrait.jpg".to_string()), "{:?}", art_files(&dir));
    let off_list = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
    let elsewhere = epic_art_dir("offlist");
    fetch_art_from(&HttpFetcher::new(), &off_list.base, &elsewhere, &steam_game("11"), None, &Gate::default(), &|_| {}).unwrap();
    assert!(off_list.requests().is_empty(), "an address off the allow-list is never requested");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&elsewhere).ok();
}

#[test]
fn a_failed_write_leaves_no_picture_behind() {
    let dir = epic_art_dir("truncated");
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::create_dir(dir.join("art/10_cover.jpg.part")).unwrap();
    let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
    let got = run_steam_art(&stub, &dir, &steam_game("10"));
    assert_eq!(got.fully_cached, 0);
    assert!(!dir.join("art/10_cover.jpg").exists(), "the target is only ever renamed into place");
    std::fs::remove_dir_all(&dir).ok();
}

fn epic_art_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-fetch-epic-art-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_epic_art(dir: &Path, stub: &crate::stub_http::Stub, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>) -> usize {
    let endpoints = EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() };
    fetch_epic_art_with((&HttpFetcher::for_stub(&stub.base), &endpoints), dir, Some(&epic_auth()), games, limit, &Gate::default(), &|_| {}).unwrap()
}

fn portrait_count(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("art")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with("_cover.jpg")).count()
}

#[test]
fn epic_art_without_a_limit_handles_every_pending_item_in_one_run() {
    let dir = epic_art_dir("all");
    let stub = epic_art_stub();
    assert_eq!(run_epic_art(&dir, &stub, &epic_owned(130), None), 130);
    assert_eq!(portrait_count(&dir), 130);
    assert_eq!(stub.count("/catalog/"), 4);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_explicit_epic_art_limit_still_limits_the_run() {
    let dir = epic_art_dir("limit");
    let stub = epic_art_stub();
    assert_eq!(run_epic_art(&dir, &stub, &epic_owned(110), Some(20)), 20);
    assert_eq!(portrait_count(&dir), 20);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn one_failed_epic_download_does_not_stop_the_rest() {
    let dir = epic_art_dir("failed");
    let stub = epic_art_stub();
    let mut games = epic_owned(5);
    games.insert("epic:broken1".into(), crate::repo::OwnedGame { name: "B".into(), playtime_minutes: 0, installed: None });
    assert_eq!(run_epic_art(&dir, &stub, &games, None), 5);
    assert_eq!(portrait_count(&dir), 5);
    assert!(!dir.join("art/epic_broken1_cover.jpg").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_epic_item_without_an_image_gets_a_miss_marker_and_a_failed_lookup_gets_nothing() {
    let dir = epic_art_dir("noimage");
    let stub = epic_art_stub();
    let mut games = epic_owned(1);
    games.insert("epic:noimage1".into(), crate::repo::OwnedGame { name: "N".into(), playtime_minutes: 0, installed: None });
    run_epic_art(&dir, &stub, &games, None);
    assert!(dir.join("art/epic_noimage1_cover.miss").exists() && !dir.join("art/epic_noimage1_cover.jpg").exists());
    let down = crate::stub_http::serve(|_| (500, String::new()));
    let dir2 = epic_art_dir("catalog-down");
    run_epic_art(&dir2, &down, &epic_owned(3), None);
    assert_eq!(portrait_count(&dir2), 0);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&dir2).ok();
}

#[test]
fn a_catalog_image_lookup_that_is_refused_finds_nothing_and_raises_no_error() {
    let stub = crate::stub_http::serve(|_| (503, String::new()));
    let found = fetch_catalog_images(&http_client(), &stub.base, "token", &["a".to_string()]).unwrap();
    assert!(found.is_empty());
}

#[test]
fn steam_art_the_server_does_not_have_is_marked_and_a_server_error_is_asked_again() {
    let dir = epic_art_dir("steam-miss");
    let missing = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::status(404));
    let got = run_steam_art(&missing, &dir, &steam_game("10"));
    assert_eq!((got.checked, got.fully_cached), (1, 1));
    assert!(dir.join("art/10_cover.miss").exists(), "{:?}", art_files(&dir));
    assert_eq!(run_steam_art(&missing, &dir, &steam_game("10")).checked, 0, "a fresh miss is not asked again");

    let retry = epic_art_dir("steam-retry");
    let down = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::status(500));
    let got = run_steam_art(&down, &retry, &steam_game("10"));
    assert_eq!((got.checked, got.fully_cached), (1, 0));
    assert!(!retry.join("art/10_cover.miss").exists(), "a server error leaves no marker");
    assert_eq!(run_steam_art(&down, &retry, &steam_game("10")).checked, 1, "asked again next run");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&retry).ok();
}

#[test]
fn unsettled_epic_ids_skips_settled_ones_and_honours_the_limit() {
    let dir = epic_art_dir("unsettled");
    let art = dir.join("art");
    std::fs::create_dir_all(&art).unwrap();
    std::fs::write(art.join("epic_a_cover.jpg"), moth_core::art_image::samples::jpeg(600, 900)).unwrap();
    let ids = || vec!["a".to_string(), "b".to_string(), "c".to_string()];
    assert_eq!(unsettled_epic_ids(ids(), &art, None), vec!["b".to_string(), "c".to_string()]);
    assert_eq!(unsettled_epic_ids(ids(), &art, Some(1)), vec!["b".to_string()]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_epic_manifest_that_is_not_json_means_installs_are_unknown() {
    let dir = epic_art_dir("badmanifest");
    let manifest = dir.join("drive_c/ProgramData/Epic/UnrealEngineLauncher");
    std::fs::create_dir_all(&manifest).unwrap();
    std::fs::write(manifest.join("LauncherInstalled.dat"), b"{ not json").unwrap();
    let prefix = dir.to_str().unwrap();
    assert!(epic_installed_dirs_read(Some(prefix)).is_none());
    assert!(epic_installed_ids(Some(prefix)).is_none());
    std::fs::remove_dir_all(&dir).ok();
}
