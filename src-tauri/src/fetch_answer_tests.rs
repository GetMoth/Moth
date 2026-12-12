//! Steam's `appdetails` answer (register item C12): a hand-built recorded answer in Steam's shape,
//! read the way `fetch/appdetails.rs` reads it for genres, features, platforms, DLC and the release date. The
//! fixture lives with the other store answers in `moth-core/testdata/`; every id and name in it is
//! made up.

use serde_json::Value;

use super::*;

const APPDETAILS: &str = include_str!("../../moth-core/testdata/steam_appdetails.json");

#[test]
fn steam_appdetails_reads_genres_features_platforms_dlc_and_the_release_date() {
    let payload: Value = serde_json::from_str(APPDETAILS).unwrap();
    let data = resolve_appdetails_entry(&payload, "1000010").expect("a successful entry for the asked appid");
    assert_eq!(data.get("name").and_then(Value::as_str), Some("Golden Fixture: The Game"));
    assert_eq!(parse_genres(&data), ["Action", "Indie"]);
    assert_eq!(parse_categories(&data), [2, 22, 62]);
    let mut platforms = parse_platforms(&data);
    platforms.sort();
    assert_eq!(platforms, ["linux", "windows"], "mac is false");
    assert_eq!(parse_dlc(&data), ["1000011", "1000012"]);
    assert_eq!(extract_release_date(&data), Some(("14 Mar, 2024".to_string(), false)));
}

#[test]
fn a_failed_appdetails_entry_resolves_to_nothing() {
    let mut payload: Value = serde_json::from_str(APPDETAILS).unwrap();
    payload["1000010"]["success"] = Value::Bool(false);
    assert_eq!(resolve_appdetails_entry(&payload, "1000010"), None);
}

#[test]
fn a_cut_off_appdetails_answer_is_not_json_and_a_mistyped_one_resolves_to_nothing_or_no_genres() {
    let cut = &APPDETAILS[..APPDETAILS.len() / 2];
    assert!(serde_json::from_str::<Value>(cut).is_err(), "fetch_appdetails refuses it before any field is read");
    let mut payload: Value = serde_json::from_str(APPDETAILS).unwrap();
    payload["1000010"]["success"] = Value::from("true");
    assert_eq!(resolve_appdetails_entry(&payload, "1000010"), None, "success as text is not a success");
    let mut payload: Value = serde_json::from_str(APPDETAILS).unwrap();
    payload["1000010"]["data"]["genres"] = Value::from("Action");
    let data = resolve_appdetails_entry(&payload, "1000010").unwrap();
    assert!(parse_genres(&data).is_empty(), "a genre list of another type gives no genres");
    assert_eq!(parse_dlc(&data), ["1000011", "1000012"], "the rest still reads");
}
