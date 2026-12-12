//! Answers over the read caps (`bounded`): each is refused with a sentence that names the cap, and
//! nothing is saved from it.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::stub_http::{serve_raw, Answer};

fn padded_json(cap: u64) -> Vec<u8> {
    let mut body = br#"{"pad":""#.to_vec();
    body.resize(cap as usize + 1 - 2, b'x');
    body.extend_from_slice(br#""}"#);
    body
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-cap-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_steam_library_answer_over_64_mb_is_refused_and_one_under_it_is_read() {
    let stub = serve_raw(|target| {
        if target.contains("steamid=big") {
            Answer::bytes(vec![b' '; bounded::LIBRARY as usize + 1], "application/json")
        } else {
            Answer::json(r#"{"response":{"game_count":1,"games":[{"appid":10,"name":"Ten","playtime_forever":5}]}}"#)
        }
    });
    let url = format!("{}/IPlayerService/GetOwnedGames/v1/", stub.base);
    let err = fetch_owned_games_from(&url, "KEY", "big").unwrap_err();
    assert!(format!("{err:#}").contains("larger than 64 MB"), "{err:#}");
    assert_eq!(bounded::reason_in(moth_core::i18n::Lang::French, &err), bounded::Refused::TooLarge(bounded::LIBRARY).sentence(moth_core::i18n::Lang::French), "the sync failure is put in the person's language");
    assert_eq!(fetch_owned_games_from(&url, "KEY", "small").unwrap().len(), 1);
}

#[test]
fn a_sign_in_answer_over_64_kb_saves_nothing() {
    let stub = serve_raw(|_| Answer::bytes(padded_json(bounded::SIGN_IN), "application/json"));
    let dir = temp_dir("gog-login");
    let err = gog_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap_err();
    assert!(format!("{err:#}").contains("larger than 64 KB"), "{err:#}");
    assert!(!dir.join("gog_auth.json").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_refresh_answer_over_64_kb_keeps_the_saved_sign_in() {
    let stub = serve_raw(|_| Answer::bytes(padded_json(bounded::SIGN_IN), "application/json"));
    let dir = temp_dir("refresh");
    let saved = r#"{"refresh_token":"r1","access_token":"a1"}"#;
    std::fs::write(dir.join("gog_auth.json"), saved).unwrap();
    let err = gog_refresh_at(&dir, &crate::wiping::Wiping::default(), &format!("{}/token", stub.base)).unwrap_err();
    assert!(format!("{err:#}").contains("larger than 64 KB"), "{err:#}");
    assert_eq!(std::fs::read_to_string(dir.join("gog_auth.json")).unwrap(), saved);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_epic_catalog_batch_over_8_mb_keeps_the_stored_names() {
    let stub = serve_raw(|target| {
        if target.starts_with("/catalog/") {
            Answer::bytes(padded_json(bounded::PAGE), "application/json")
        } else {
            Answer::json(r#"{"records":[{"catalogItemId":"item0"}],"responseMetadata":{}}"#)
        }
    });
    let ep = EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() };
    let known = HashMap::from([("epic:item0".to_string(), "Real Zero".to_string())]);
    let got = fetch_epic_library_keeping(&ep, &json!({"access_token": "tok"}), None, &known, &crate::sync_control::Gate::default()).unwrap();
    assert_eq!(got.games["epic:item0"].name, "Real Zero");
    assert!(got.unconfirmed.contains("epic:item0"), "asked again next time");
}

#[test]
fn a_player_summary_over_2_mb_changes_no_profile() {
    let stub = serve_raw(|_| Answer::bytes(padded_json(bounded::ANSWER), "application/json"));
    let conn = crate::repo::test_support::mem_conn();
    let err = fetch_profile(&conn, &stub.base, "KEY", "76561190000000001").unwrap_err();
    assert!(format!("{err:#}").contains("larger than 2 MB"), "{err:#}");
    assert_eq!(crate::repo::load_profile(&conn).unwrap().display_name, None);
}

#[test]
fn an_epic_state_answer_over_2_mb_reads_as_changed() {
    let stub = serve_raw(|_| Answer::bytes(padded_json(bounded::ANSWER), "application/json"));
    let ep = EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() };
    assert!(!epic_state_token_valid(&ep, &json!({"access_token": "tok"}), "state1"));
}
