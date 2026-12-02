use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::stub_http::{serve, serve_raw, Answer, Stub};

const KEY: &str = "KEYSECRET0123456789ABCDEF012345";
const STEAM_ID: &str = "76561190000000000";
const TOKEN: &str = "TOKENSECRET-abcdef0123456789";

fn ep(stub: &Stub) -> Endpoints {
    Endpoints {
        steam_api: stub.base.clone(),
        steam_store: stub.base.clone(),
        gog_wishlist: format!("{}/user/wishlist.json", stub.base),
        gog_products: stub.base.clone(),
        epic_graphql: format!("{}/graphql", stub.base),
        pace: Duration::ZERO,
    }
}

fn auth() -> Value {
    json!({"access_token": TOKEN, "user_id": "1"})
}

fn mem() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

fn logs() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("moth_wish_{}", uuid::Uuid::new_v4()))
}

fn prefs(conn: &Connection) -> crate::prefs::Prefs {
    crate::repo::load_prefs(conn, &crate::repo::current_user(conn).unwrap()).unwrap()
}

fn save(conn: &mut Connection, edit: impl FnOnce(&mut crate::prefs::Prefs)) {
    let uuid = crate::repo::current_user(conn).unwrap();
    let mut p = crate::repo::load_prefs(conn, &uuid).unwrap();
    edit(&mut p);
    crate::repo::save_prefs(conn, &uuid, &p).unwrap();
}

fn fetched(ids: &[&str]) -> Result<Fetched, String> {
    Ok(Fetched { ids: ids.iter().map(|s| s.to_string()).collect(), ..Fetched::default() })
}

fn no_names(_: &[String]) -> HashMap<String, String> {
    HashMap::new()
}

fn log_text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(crate::store_playtime::LOG_NAME)).unwrap_or_default()
}

#[test]
fn steam_reads_the_items_and_sends_the_key_only_as_a_query_parameter() {
    let stub = serve(|_| (200, r#"{"response":{"items":[{"appid":570,"priority":1,"date_added":1700000000},{"appid":220,"priority":2,"date_added":1700000001}]}}"#.into()));
    let got = steam(&ep(&stub), KEY, STEAM_ID).unwrap();
    assert_eq!(got.ids, ["570", "220"]);
    assert!(stub.requests()[0].starts_with("/IWishlistService/GetWishlist/v1/?"));
    assert!(stub.requests()[0].contains(&format!("steamid={STEAM_ID}")));
}

#[test]
fn steam_private_or_empty_answers_are_an_empty_list_and_a_refusal_is_an_error_without_the_key() {
    let empty = serve(|_| (200, r#"{"response":{}}"#.into()));
    assert!(steam(&ep(&empty), KEY, STEAM_ID).unwrap().ids.is_empty());
    let refused = serve(|_| (403, "{}".into()));
    let err = steam(&ep(&refused), KEY, STEAM_ID).unwrap_err();
    assert_eq!(err, "HTTP 403");
    let down = Endpoints { steam_api: "http://127.0.0.1:1".into(), ..ep(&empty) };
    let err = steam(&down, KEY, STEAM_ID).unwrap_err();
    assert!(!err.contains(KEY) && !err.contains(STEAM_ID) && !err.contains("127.0.0.1"), "{err}");
}

#[test]
fn gog_reads_product_ids_with_the_bearer_in_the_header() {
    let stub = serve(|_| (200, r#"{"wishlist":{"1207658930":true,"1423049311":true},"checksum":"abc"}"#.into()));
    let got = gog(&ep(&stub), &auth()).unwrap();
    assert_eq!(got.ids, ["gog:1207658930", "gog:1423049311"]);
    assert!(stub.requests()[0].starts_with("/user/wishlist.json") && !stub.requests()[0].contains(TOKEN));
    assert!(stub.heads()[0].contains(&format!("Bearer {TOKEN}")) || stub.heads()[0].to_lowercase().contains(&format!("bearer {}", TOKEN.to_lowercase())));
}

#[test]
fn gog_html_redirects_and_refusals_mean_the_bearer_was_not_accepted() {
    let redirect = serve_raw(|_| Answer::redirect("/login"));
    assert!(gog(&ep(&redirect), &auth()).unwrap_err().contains("bearer not accepted"));
    assert_eq!(redirect.count("/login"), 0, "the redirect is not followed");
    let html = serve_raw(|_| Answer::bytes(b"<html>log in</html>".to_vec(), "text/html"));
    assert!(gog(&ep(&html), &auth()).unwrap_err().contains("bearer not accepted"));
    let refused = serve(|_| (401, "{}".into()));
    assert_eq!(gog(&ep(&refused), &auth()).unwrap_err(), "HTTP 401");
    let odd = serve(|_| (200, r#"{"hello":1}"#.into()));
    assert!(gog(&ep(&odd), &auth()).is_err());
}

fn element(id: &str, title: &str, items: &[&str]) -> Value {
    let items: Vec<Value> = items.iter().map(|i| json!({"id": i, "namespace": "ns"})).collect();
    json!({"id": id, "order": 0, "created": "x", "offerId": format!("offer-{id}"), "updated": "x", "namespace": "ns", "offer": {"title": title, "keyImages": [], "items": items}})
}

fn epic_page(elements: Vec<Value>) -> String {
    json!({"data": {"Wishlist": {"wishlistItems": {"elements": elements}}}}).to_string()
}

#[test]
fn epic_maps_elements_through_the_offers_items_including_multi_item_offers() {
    let body = epic_page(vec![element("w1", "Game One", &["aaa111"]), element("w2", "Deluxe Bundle", &["base222", "dlc333"]), element("w3", "Orphan", &[])]);
    let stub = serve(move |_| (200, body.clone()));
    let got = epic(&ep(&stub), &auth()).unwrap();
    assert_eq!(got.ids, ["epic:aaa111", "epic:base222"]);
    assert_eq!(got.names["epic:base222"], "Deluxe Bundle");
    assert_eq!(got.unmatched, 1);
    let head = &stub.heads()[0];
    assert!(head.starts_with("POST /graphql"), "{head}");
    assert!(head.contains("getWishlist") && head.contains("\"start\":0") && head.contains("\"count\":100"));
    assert!(!stub.requests()[0].contains(TOKEN));
}

#[test]
fn epic_follows_full_pages_and_stops_at_a_short_one() {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let stub = serve(move |_| {
        let page = seen.fetch_add(1, Ordering::SeqCst);
        let n = if page == 0 { 100 } else { 3 };
        (200, epic_page((0..n).map(|i| element(&format!("w{page}-{i}"), "T", &[&format!("item{page}x{i}")])).collect()))
    });
    let got = epic(&ep(&stub), &auth()).unwrap();
    assert_eq!((got.ids.len(), calls.load(Ordering::SeqCst)), (103, 2));
    assert!(stub.heads()[1].contains("\"start\":100"));
}

#[test]
fn epic_refusals_and_graphql_errors_are_errors() {
    for status in [401, 403, 500] {
        let stub = serve(move |_| (status, "{}".into()));
        assert_eq!(epic(&ep(&stub), &auth()).unwrap_err(), format!("HTTP {status}"));
    }
    let errors = serve(|_| (200, r#"{"errors":[{"message":"nope"}],"data":null}"#.into()));
    assert!(epic(&ep(&errors), &auth()).is_err());
}

#[test]
fn names_come_from_appdetails_and_the_gog_product_api_and_a_miss_is_just_missing() {
    let stub = serve(|t| {
        if t.starts_with("/api/appdetails") && t.contains("appids=570") {
            (200, r#"{"570":{"success":true,"data":{"name":"Dota 2"}}}"#.into())
        } else if t.starts_with("/api/appdetails") {
            (200, r#"{"1":{"success":false}}"#.into())
        } else if t == "/products/12" {
            (200, r#"{"id":12,"title":"Witcher"}"#.into())
        } else {
            (404, "{}".into())
        }
    });
    let gate = Gate::default();
    let steam_ids = vec!["570".to_string(), "1".to_string()];
    let got = titles(&ep(&stub), Store::Steam, &steam_ids, &gate);
    assert_eq!(got.len(), 1);
    assert_eq!(got["570"], "Dota 2");
    assert!(stub.requests().iter().any(|r| r.contains("filters=basic")));
    let gog_ids = vec!["gog:12".to_string(), "gog:13".to_string(), "gog:../x".to_string()];
    let got = titles(&ep(&stub), Store::Gog, &gog_ids, &gate);
    assert_eq!(got["gog:12"], "Witcher");
    assert_eq!(got.len(), 1);
    assert!(!stub.requests().iter().any(|r| r.contains("..")));
}

#[test]
fn new_ids_are_added_with_their_origin_and_a_name_a_row_and_a_log_line() {
    let mut conn = mem();
    let dir = logs();
    let names = |ids: &[String]| ids.iter().filter(|i| *i == "570").map(|i| (i.clone(), "Dota 2".to_string())).collect::<HashMap<_, _>>();
    let got = settle(&mut conn, Store::Steam, fetched(&["570", "220"]), &HashSet::new(), &names, &dir, "2026-11-28").unwrap();
    assert_eq!((got.listed, got.added), (2, 2));
    let p = prefs(&conn);
    assert_eq!(p.wishlist.len(), 2);
    assert_eq!(p.wishlist_origin["570"], "steam");
    let games = crate::repo::load_local_games(&conn).unwrap();
    assert_eq!((games["570"].as_str(), games["220"].as_str()), ("Dota 2", "Steam app 220"));
    assert!(log_text(&dir).contains("steam wishlist: 2 items (2 new, 0 existing)"));

    let again = settle(&mut conn, Store::Steam, fetched(&["570", "220"]), &HashSet::new(), &|ids| ids.iter().map(|i| (i.clone(), "Team Fortress".to_string())).collect(), &dir, "2026-11-28").unwrap();
    assert_eq!(again.added, 0);
    let games = crate::repo::load_local_games(&conn).unwrap();
    assert_eq!((games["570"].as_str(), games["220"].as_str()), ("Dota 2", "Team Fortress"), "a placeholder is retried, a real name is kept");
    assert!(log_text(&dir).contains("(0 new, 2 existing)"));
}

#[test]
fn an_import_dates_new_entries_with_the_stores_day_or_today_and_a_removed_game_loses_its_day() {
    let mut conn = mem();
    let dir = logs();
    let f = Fetched { ids: vec!["570".into(), "220".into()], added: [("570".to_string(), "2024-02-03".to_string())].into(), ..Fetched::default() };
    settle(&mut conn, Store::Steam, Ok(f), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    let p = prefs(&conn);
    assert_eq!((p.wishlist_added["570"].as_str(), p.wishlist_added["220"].as_str()), ("2024-02-03", "2026-11-28"));
    settle(&mut conn, Store::Steam, fetched(&["570", "220"]), &HashSet::new(), &no_names, &dir, "2026-12-05").unwrap();
    assert_eq!(prefs(&conn).wishlist_added["220"], "2026-11-28", "a later sync keeps the first day");
    settle(&mut conn, Store::Steam, fetched(&["570"]), &HashSet::new(), &no_names, &dir, "2026-12-06").unwrap();
    let p = prefs(&conn);
    assert!(p.wishlist_added.contains_key("570") && !p.wishlist_added.contains_key("220"));
    let rows: i64 = conn.query_row("SELECT count(*) FROM prefs_wishlist_added WHERE appid = '220'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn owned_games_are_skipped_and_a_manual_entry_stays_manual() {
    let mut conn = mem();
    save(&mut conn, |p| p.wishlist = vec!["gog:7".into()]);
    let owned: HashSet<String> = ["gog:8".to_string()].into();
    settle(&mut conn, Store::Gog, fetched(&["gog:7", "gog:8", "gog:9"]), &owned, &no_names, &logs(), "2026-11-28").unwrap();
    let p = prefs(&conn);
    assert!(!p.wishlist.contains(&"gog:8".to_string()));
    assert!(p.wishlist.contains(&"gog:9".to_string()) && p.wishlist.contains(&"gog:7".to_string()));
    assert_eq!(p.wishlist_origin.keys().collect::<Vec<_>>(), ["gog:9"], "the hand-added one has no origin");
    assert_eq!(crate::repo::load_local_games(&conn).unwrap()["gog:9"], "GOG 9");
    settle(&mut conn, Store::Gog, fetched(&["gog:9"]), &owned, &no_names, &logs(), "2026-11-28").unwrap();
    assert!(prefs(&conn).wishlist.contains(&"gog:7".to_string()), "a manual entry is never removed");
}

#[test]
fn only_a_same_store_import_missing_from_a_non_empty_answer_is_removed() {
    let mut conn = mem();
    let dir = logs();
    settle(&mut conn, Store::Steam, fetched(&["1", "2"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    settle(&mut conn, Store::Gog, fetched(&["gog:5"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    save(&mut conn, |p| p.wishlist.push("local:mine".into()));

    settle(&mut conn, Store::Steam, Err("HTTP 500".into()), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    settle(&mut conn, Store::Steam, fetched(&[]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    assert_eq!(prefs(&conn).wishlist.len(), 4, "a failed or empty answer removes nothing");
    let text = log_text(&dir);
    assert!(text.contains("steam wishlist: no import (HTTP 500)") && text.contains("steam wishlist: no import (empty answer)"));

    settle(&mut conn, Store::Steam, fetched(&["1"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    let p = prefs(&conn);
    assert!(p.wishlist.contains(&"1".to_string()) && !p.wishlist.contains(&"2".to_string()));
    assert!(p.wishlist.contains(&"gog:5".to_string()) && p.wishlist.contains(&"local:mine".to_string()));
    assert!(!crate::repo::load_local_games(&conn).unwrap().contains_key("2"), "the name row of a removed import goes with it");
    assert!(!p.wishlist_origin.contains_key("2"));
}

#[test]
fn a_game_removed_by_hand_is_not_brought_back_until_the_store_stops_listing_it() {
    let mut conn = mem();
    let dir = logs();
    settle(&mut conn, Store::Steam, fetched(&["1", "2"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    save(&mut conn, |p| p.wishlist.retain(|a| a != "2"));
    settle(&mut conn, Store::Steam, fetched(&["1", "2"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    let p = prefs(&conn);
    assert!(!p.wishlist.contains(&"2".to_string()) && p.dismissed_wishlist_import == ["2"]);
    assert!(!p.wishlist_origin.contains_key("2"));
    settle(&mut conn, Store::Steam, fetched(&["1", "2"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    assert!(!prefs(&conn).wishlist.contains(&"2".to_string()));
    settle(&mut conn, Store::Steam, fetched(&["1"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    assert!(prefs(&conn).dismissed_wishlist_import.is_empty());
    settle(&mut conn, Store::Steam, fetched(&["1", "2"]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    assert!(prefs(&conn).wishlist.contains(&"2".to_string()), "wishing for it again imports it again");
}

#[test]
fn an_imported_game_that_is_now_owned_leaves_the_wishlist() {
    let mut conn = mem();
    settle(&mut conn, Store::Epic, fetched(&["epic:aa"]), &HashSet::new(), &no_names, &logs(), "2026-11-28").unwrap();
    let owned: HashSet<String> = ["epic:aa".to_string()].into();
    settle(&mut conn, Store::Epic, Err("HTTP 401".into()), &owned, &no_names, &logs(), "2026-11-28").unwrap();
    assert!(prefs(&conn).wishlist.is_empty());
}

#[test]
fn epic_titles_are_stored_and_the_unmatched_count_is_logged() {
    let mut conn = mem();
    let dir = logs();
    let f = Fetched { ids: vec!["epic:aa".into()], names: [("epic:aa".to_string(), "Game One".to_string())].into(), unmatched: 2, ..Fetched::default() };
    settle(&mut conn, Store::Epic, Ok(f), &HashSet::new(), &|_| panic!("Epic titles come with the answer"), &dir, "2026-11-28").unwrap();
    assert_eq!(crate::repo::load_local_games(&conn).unwrap()["epic:aa"], "Game One");
    assert!(log_text(&dir).contains("epic wishlist: 1 items (1 new, 0 existing), 2 unmatched"));
}

#[test]
fn import_all_logs_each_store_reads_nothing_it_is_not_connected_to_and_leaks_no_secret() {
    let stub = serve(|t| {
        if t.starts_with("/IWishlistService") {
            (403, "{}".into())
        } else if t.starts_with("/user/wishlist.json") {
            (200, r#"{"wishlist":{"77":true}}"#.into())
        } else if t == "/products/77" {
            (200, r#"{"title":"Seventy-Seven"}"#.into())
        } else {
            (401, "{}".into())
        }
    });
    let mut conn = mem();
    let dir = logs();
    let auths: HashMap<Store, Value> = [(Store::Gog, auth()), (Store::Epic, auth())].into();
    let connected = Connected { steam: Some((KEY, STEAM_ID)), steam_id: Some(STEAM_ID), auths: &auths };
    import_all(&mut conn, &ep(&stub), &[Store::Steam, Store::Gog, Store::Epic], &connected, &Gate::default(), &dir, "2026-11-28");
    let text = log_text(&dir);
    assert!(text.contains("steam wishlist: no import (HTTP 403)") && text.contains("gog wishlist: 1 items (1 new, 0 existing)") && text.contains("epic wishlist: no import (HTTP 401)"), "{text}");
    assert!(!text.contains(KEY) && !text.contains(STEAM_ID) && !text.contains(TOKEN));
    assert_eq!(crate::repo::load_local_games(&conn).unwrap()["gog:77"], "Seventy-Seven");

    let before = stub.requests().len();
    let none: HashMap<Store, Value> = HashMap::new();
    import_all(&mut conn, &ep(&stub), &[Store::Steam, Store::Gog, Store::Epic], &Connected { steam: None, steam_id: None, auths: &none }, &Gate::default(), &dir, "2026-11-28");
    assert_eq!(stub.requests().len(), before, "a store that is not connected is not asked");
}

#[test]
fn a_paused_or_keyless_steam_still_counts_its_bucket_as_owned() {
    let stub = serve(|t| if t.starts_with("/user/wishlist.json") { (200, r#"{"wishlist":{"77":true,"78":true}}"#.into()) } else { (200, r#"{"title":"T"}"#.into()) });
    let mut conn = mem();
    let dir = logs();
    let owned: HashMap<String, crate::repo::OwnedGame> = [("gog:77".to_string(), crate::repo::OwnedGame { name: "Seventy-Seven".into(), playtime_minutes: 0, installed: None })].into();
    crate::repo::replace_owned_games(&conn, STEAM_ID, &owned).unwrap();
    let auths: HashMap<Store, Value> = [(Store::Gog, auth())].into();
    let connected = Connected { steam: None, steam_id: Some(STEAM_ID), auths: &auths };
    import_all(&mut conn, &ep(&stub), &[Store::Gog], &connected, &Gate::default(), &dir, "2026-11-28");
    let wishlist = prefs(&conn).wishlist;
    assert!(!wishlist.iter().any(|a| a == "gog:77"), "already owned under the SteamID");
    assert!(wishlist.iter().any(|a| a == "gog:78"));
}

#[test]
fn edits_made_during_the_title_lookups_survive_the_wishlist_write() {
    let dir = logs();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.db");
    let mut conn = crate::db::open(&path).unwrap();
    let lookup = |ids: &[String]| {
        let mut other = crate::db::open(&path).unwrap();
        save(&mut other, |p| {
            p.selected = vec!["7".into()];
            p.hidden = vec!["9".into()];
        });
        ids.iter().map(|i| (i.clone(), "Named".to_string())).collect()
    };
    let got = settle(&mut conn, Store::Steam, fetched(&["570"]), &HashSet::new(), &lookup, &dir, "2026-11-28").unwrap();
    assert_eq!(got.added, 1);
    let p = prefs(&conn);
    assert_eq!(p.selected, vec!["7".to_string()]);
    assert_eq!(p.hidden, vec!["9".to_string()]);
    assert_eq!(p.wishlist, vec!["570".to_string()]);
}

#[test]
fn a_failed_fetch_and_an_unchanged_answer_do_not_rewrite_the_preferences() {
    let mut conn = mem();
    save(&mut conn, |p| p.selected = vec!["7".into()]);
    conn.execute_batch("CREATE TRIGGER no_rewrite BEFORE DELETE ON prefs_queue BEGIN SELECT RAISE(ABORT, 'rewritten'); END;").unwrap();
    let dir = logs();
    settle(&mut conn, Store::Steam, Err("boom".into()), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    settle(&mut conn, Store::Steam, fetched(&[]), &HashSet::new(), &no_names, &dir, "2026-11-28").unwrap();
    assert_eq!(prefs(&conn).selected, vec!["7".to_string()]);
}

#[test]
fn a_wishlist_over_64_mb_is_refused_with_the_cap_named_and_a_title_lookup_over_2_mb_finds_nothing() {
    let stub = serve_raw(|t| {
        let len = if t.contains("appdetails") { crate::bounded::ANSWER } else { crate::bounded::LIBRARY } as usize + 1;
        Answer::bytes(vec![b' '; len], "application/json")
    });
    let err = steam(&ep(&stub), KEY, STEAM_ID).unwrap_err();
    assert!(err.contains("larger than 64 MB"), "{err}");
    assert!(lookup(reqwest::blocking::Client::new().get(format!("{}/api/appdetails", stub.base))).is_none());
}
