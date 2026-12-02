use std::collections::{HashMap, HashSet};

use serde_json::json;

use super::*;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn steam_items_become_appids_and_nothing_else_does() {
    let body = json!({"response":{"items":[{"appid":570,"priority":1,"date_added":1},{"appid":"220"},{"appid":570},{"appid":"x1"},{"priority":2}]}});
    assert_eq!(parse_steam(&body), s(&["570", "220"]));
    assert!(parse_steam(&json!({"response":{}})).is_empty());
    assert!(parse_steam(&json!({})).is_empty());
}

#[test]
fn steam_names_need_a_successful_answer() {
    let ok = json!({"570":{"success":true,"data":{"name":"  Dota   2 "}}});
    assert_eq!(parse_steam_name(&ok, "570").as_deref(), Some("Dota 2"));
    assert_eq!(parse_steam_name(&json!({"570":{"success":false}}), "570"), None);
    assert_eq!(parse_steam_name(&ok, "571"), None);
}

#[test]
fn gog_ids_are_product_ids_in_the_gog_namespace() {
    let body = json!({"wishlist":{"1207658930":true,"12":true,"x":true,"7":false},"checksum":"c"});
    assert_eq!(parse_gog(&body), Some(s(&["gog:12", "gog:1207658930"])));
    assert_eq!(parse_gog(&json!({"wishlist":[]})), Some(vec![]));
    assert_eq!(parse_gog(&json!({"wishlist":"login"})), None);
    assert_eq!(parse_gog(&json!({})), None);
    assert_eq!(parse_gog_title(&json!({"id":1,"title":"Witcher"})).as_deref(), Some("Witcher"));
}

#[test]
fn epic_elements_map_through_the_offers_items() {
    let body = json!({"data":{"Wishlist":{"wishlistItems":{"elements":[
        {"id":"w1","offerId":"o1","namespace":"n1","offer":{"title":"Game One","items":[{"id":"aaa111","namespace":"n1"}]}},
        {"id":"w2","offerId":"o2","namespace":"n2","offer":{"title":"Bundle","items":[{"id":"base222","namespace":"n2"},{"id":"dlc333","namespace":"n2"}]}},
        {"id":"w3","offerId":"o3","namespace":"n3","offer":{"title":"No items","items":[]}},
        {"id":"w4","offerId":"o4","namespace":"n4"},
        {"id":"w5","offerId":"o5","namespace":"n5","offer":{"title":"Bad","items":[{"id":"../x"}]}},
        {"id":"w6","offerId":"o1","namespace":"n1","offer":{"title":"Game One","items":[{"id":"aaa111"}]}}
    ]}}}});
    let (wishes, unmatched) = parse_epic(&body).unwrap();
    assert_eq!(wishes.iter().map(|w| w.appid.as_str()).collect::<Vec<_>>(), ["epic:aaa111", "epic:base222"]);
    assert_eq!(wishes[1].title.as_deref(), Some("Bundle"));
    assert_eq!(unmatched, 3);
    assert_eq!(epic_elements_in(&body), 6);
}

#[test]
fn epic_errors_and_empty_answers_are_told_apart() {
    assert!(parse_epic(&json!({"errors":[{"message":"x"}]})).is_err());
    assert!(parse_epic(&json!({"data":{"Wishlist":null}})).is_err());
    assert_eq!(parse_epic(&json!({"data":{"Wishlist":{"wishlistItems":{"elements":[]}}}})).unwrap(), (vec![], 0));
}

struct World {
    wishlist: Vec<String>,
    origin: HashMap<String, String>,
    dismissed: Vec<String>,
    owned: HashSet<String>,
}

impl World {
    fn plan(&self, store: Store, remote: Option<&[&str]>) -> Plan {
        let remote = remote.map(s);
        plan(store, remote.as_deref(), &Held { wishlist: &self.wishlist, origin: &self.origin, dismissed: &self.dismissed, owned: &self.owned })
    }
}

fn world() -> World {
    let origin = [("10", "steam"), ("20", "steam"), ("gog:5", "gog")].iter().map(|(a, o)| (a.to_string(), o.to_string())).collect();
    World { wishlist: s(&["10", "20", "30", "gog:5"]), origin, dismissed: vec![], owned: HashSet::new() }
}

#[test]
fn new_ids_are_added_and_known_ones_counted() {
    let w = world();
    let p = w.plan(Store::Steam, Some(&["10", "20", "30", "40"]));
    assert_eq!((p.add.clone(), p.existing), (s(&["40"]), 3));
    assert!(p.remove.is_empty());
}

#[test]
fn owned_games_are_not_added() {
    let mut w = world();
    w.owned.insert("40".into());
    assert!(w.plan(Store::Steam, Some(&["10", "40"])).add.is_empty());
}

#[test]
fn a_hand_added_entry_stays_manual_and_is_never_removed() {
    let w = world();
    let p = w.plan(Store::Steam, Some(&["10"]));
    assert_eq!(p.remove, s(&["20"]), "only the imported one that dropped off");
    assert!(!p.remove.contains(&"30".to_string()));
}

#[test]
fn removal_needs_the_same_store_and_a_non_empty_answer() {
    let w = world();
    assert!(w.plan(Store::Steam, None).remove.is_empty(), "a failed fetch removes nothing");
    assert!(w.plan(Store::Steam, Some(&[])).remove.is_empty(), "an empty answer removes nothing");
    assert!(w.plan(Store::Gog, Some(&["gog:9"])).remove.contains(&"gog:5".to_string()));
    assert!(!w.plan(Store::Gog, Some(&["gog:9"])).remove.contains(&"10".to_string()), "another store's entries are left alone");
    assert_eq!(w.plan(Store::Epic, Some(&["epic:a"])).remove, Vec::<String>::new());
}

#[test]
fn an_imported_entry_the_person_removed_is_remembered_and_not_re_added() {
    let mut w = world();
    w.wishlist.retain(|a| a != "20");
    let p = w.plan(Store::Steam, Some(&["10", "20"]));
    assert!(p.add.is_empty());
    assert_eq!(p.newly_dismissed, s(&["20"]));
    w.origin.remove("20");
    w.dismissed.push("20".into());
    assert!(w.plan(Store::Steam, Some(&["10", "20"])).add.is_empty());
}

#[test]
fn a_dismissed_entry_is_forgotten_once_the_store_stops_listing_it() {
    let mut w = world();
    w.dismissed.push("20".into());
    w.origin.remove("20");
    w.wishlist.retain(|a| a != "20");
    assert_eq!(w.plan(Store::Steam, Some(&["10"])).forgotten, s(&["20"]));
    assert!(w.plan(Store::Steam, Some(&["10", "20"])).forgotten.is_empty());
    assert!(w.plan(Store::Steam, None).forgotten.is_empty());
}

#[test]
fn an_imported_entry_that_is_now_owned_leaves_even_without_an_answer() {
    let mut w = world();
    w.owned.insert("20".into());
    assert_eq!(w.plan(Store::Steam, None).remove, s(&["20"]));
}

#[test]
fn log_lines_carry_counts_only() {
    let p = Plan { add: s(&["1", "2"]), existing: 3, ..Plan::default() };
    assert_eq!(log_line(Store::Gog, 5, &p, 0), "gog wishlist: 5 items (2 new, 3 existing)");
    assert_eq!(log_line(Store::Epic, 5, &p, 2), "epic wishlist: 5 items (2 new, 3 existing), 2 unmatched");
    assert_eq!(skipped_line(Store::Epic, "HTTP 401"), "epic wishlist: no import (HTTP 401)");
}

#[test]
fn labels_and_placeholders() {
    assert_eq!(origin_label("gog"), Some("GOG wishlist"));
    assert_eq!(origin_label("itch"), None);
    assert_eq!(placeholder_name("gog:12"), "GOG 12");
    assert_eq!(placeholder_name("epic:ab"), "Epic ab");
    assert_eq!(placeholder_name("570"), "Steam app 570");
}

#[test]
fn steam_date_added_becomes_a_utc_day_and_a_missing_one_is_left_out() {
    let body = json!({"response":{"items":[{"appid":570,"date_added":1700000000},{"appid":"220","date_added":"1600000000"},{"appid":730},{"appid":10,"date_added":0},{"appid":"x","date_added":5}]}});
    let got = parse_steam_added(&body);
    assert_eq!(got.get("570").map(String::as_str), Some("2023-11-14"));
    assert_eq!(got.get("220").map(String::as_str), Some("2020-09-13"));
    assert_eq!(got.len(), 2);
}

#[test]
fn stamping_dates_entries_without_one_prefers_an_earlier_store_day_and_drops_days_of_removed_games() {
    let mut p = crate::prefs::Prefs { wishlist: s(&["1", "2", "3"]), ..Default::default() };
    p.wishlist_added.insert("1".into(), "2026-05-05".into());
    p.wishlist_added.insert("2".into(), "2026-01-01".into());
    p.wishlist_added.insert("9".into(), "2026-01-01".into());
    let store: HashMap<String, String> = [("1", "2026-02-02"), ("2", "2026-09-09"), ("3", "2025-12-12")].iter().map(|(a, d)| (a.to_string(), d.to_string())).collect();
    assert!(stamp_added(&mut p, &store, "2026-11-28"));
    let day = |a: &str| p.wishlist_added.get(a).map(String::as_str);
    assert_eq!((day("1"), day("2"), day("3"), day("9")), (Some("2026-02-02"), Some("2026-01-01"), Some("2025-12-12"), None));
    p.wishlist.push("4".into());
    assert!(stamp_added(&mut p, &HashMap::new(), "2026-11-28"));
    assert_eq!(p.wishlist_added.get("4").map(String::as_str), Some("2026-11-28"));
    assert!(!stamp_added(&mut p, &HashMap::new(), "2026-12-01"), "a second pass changes nothing");
}
