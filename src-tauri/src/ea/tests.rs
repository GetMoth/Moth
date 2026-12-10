use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Duration, TimeZone};

use super::*;
use crate::unofficial_connectors::Net;

const TOKEN: &str = "QVQxOjIuMDozLjA6NjA6bWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFk";
const PD: &str = "1000123456789";

fn scratch() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-ea-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 14, 12, 0, 0).unwrap()
}

fn page_line() -> String {
    format!("{{\"access_token\":\"{TOKEN}\",\"token_type\":\"Bearer\",\"expires_in\":\"14399\"}}")
}

/// What the stub answers: the library pages by cursor, and the play time by slug (seconds, last played).
struct Ea {
    pages: Vec<&'static str>,
    played: Vec<(&'static str, i64, &'static str)>,
}

fn owned(games: &[(&str, &str)], next: Option<&str>) -> String {
    let items: Vec<String> = games.iter().map(|(slug, name)| format!(r#"{{"originOfferId":"Origin.OFR.50.{slug}","product":{{"name":"{name}","gameSlug":"{slug}","baseItem":{{"gameType":"BASE_GAME","title":"{name}"}}}}}}"#)).collect();
    let next = next.map_or("null".to_string(), |n| format!("\"{n}\""));
    format!(r#"{{"data":{{"me":{{"ownedGameProducts":{{"next":{next},"items":[{}]}}}}}}}}"#, items.join(","))
}

/// EA's GraphQL endpoint, answering the shapes Lutris, Maxima and Game Radar read. `seconds` is
/// Titanfall 2's lifetime total.
fn ea_stub(seconds: Arc<AtomicI64>, state: Arc<Mutex<Ea>>) -> crate::stub_http::Stub {
    crate::stub_http::serve_posted(move |target, head| {
        if !target.starts_with("/graphql") {
            return (404, "{}".into());
        }
        let ea = state.lock().unwrap();
        if head.contains("MothPlayer") {
            return (200, format!(r#"{{"data":{{"me":{{"player":{{"pd":"{PD}","psd":"1000987654321","displayName":"MothPlayer"}}}}}}}}"#));
        }
        if head.contains("MothOwnedGames") {
            let page = if head.contains("\"next\":\"p2\"") { 1 } else { 0 };
            return (200, ea.pages.get(page).copied().unwrap_or(r#"{"data":{"me":{"ownedGameProducts":{"next":null,"items":[]}}}}"#).to_string());
        }
        if head.contains("MothPlayTimes") {
            let mut items = vec![format!(r#"{{"gameSlug":"titanfall-2","lastSessionEndDate":"2026-11-14T13:30:00.000Z","totalPlayTimeSeconds":{}}}"#, seconds.load(Ordering::SeqCst))];
            for (slug, secs, last) in &ea.played {
                items.push(format!(r#"{{"gameSlug":"{slug}","lastSessionEndDate":"{last}","totalPlayTimeSeconds":{secs}}}"#));
            }
            return (200, format!(r#"{{"data":{{"me":{{"recentGames":{{"items":[{}]}}}}}}}}"#, items.join(",")));
        }
        (400, r#"{"errors":[{"message":"unknown operation"}]}"#.into())
    })
}

fn one_page() -> Arc<Mutex<Ea>> {
    let page: &'static str = Box::leak(owned(&[("titanfall-2", "Titanfall® 2"), ("dead-space", "Dead Space")], None).into_boxed_str());
    Arc::new(Mutex::new(Ea { pages: vec![page], played: vec![] }))
}

fn net(stub: &crate::stub_http::Stub) -> Net {
    let b = stub.base.clone();
    Net { psn_auth: b.clone(), psn_titles: format!("{b}/titles"), psn_trophy: None, nintendo_accounts: format!("{b}/acc"), nintendo_user: format!("{b}/me"), nintendo_moon: format!("{b}/moon"), xbox: crate::xbox_live::XboxNet::at(&b), ea: format!("{b}/graphql") }
}

fn ea_sessions(conn: &Connection) -> Vec<crate::repo::SessionRow> {
    repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.source.as_deref() == Some("ea")).collect()
}

#[test]
fn a_first_connect_is_hours_before_moth_and_a_later_gain_becomes_one_pc_session() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let seconds = Arc::new(AtomicI64::new(600 * 60));
    let stub = ea_stub(seconds.clone(), one_page());
    let n = net(&stub);
    let games = connect(&mut conn, &dir, &Wiping::default(), &n.ea, &page_line(), t0()).unwrap_or_else(|e| panic!("{e}: {:?}", stub.requests()));
    assert_eq!(games, 2);
    assert!(ea_sessions(&conn).is_empty(), "the first sighting is hours before Moth");
    let owned = repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap();
    assert_eq!((owned.len(), owned["ea:titanfall-2"].playtime_minutes, owned["ea:dead-space"].playtime_minutes), (2, 600, 0), "a game EA doesn't list as played is unplayed");
    assert_eq!(owned["ea:titanfall-2"].name, "Titanfall® 2");
    let row = load_row(&conn, Connector::Ea).unwrap();
    assert!(row.connected && row.identity.as_deref() == Some(PD) && row.account.as_deref() == Some(PD));
    let secret = read_secret(&dir).unwrap();
    assert_eq!((secret.token.as_str(), secret.user_id.as_str(), secret.expires_at), (TOKEN, PD, Some(t0().timestamp() + 14399)));
    assert!(!format!("{secret:?}").contains(TOKEN));

    seconds.store(645 * 60, Ordering::SeqCst);
    let later = t0() + Duration::hours(2);
    let added = sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later }).unwrap();
    assert_eq!(added, 1);
    let sessions = ea_sessions(&conn);
    assert_eq!(sessions.len(), 1);
    let s = &sessions[0];
    assert_eq!((s.appid.as_str(), s.minutes, s.device.as_deref()), ("ea:titanfall-2", Some(45.0), Some("PC")));
    assert!(s.end.as_deref().is_some_and(|e| e.starts_with("2026-11-14T13:30:00")), "it ends when the game was last played: {:?}", s.end);
    assert_eq!(repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap()["ea:titanfall-2"].playtime_minutes, 645);
    assert_eq!(sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later + Duration::hours(1) }).unwrap(), 0, "no gain, no session");
    assert_eq!(ea_sessions(&conn).len(), 1);

    let heads = stub.heads().join("\n");
    assert!(heads.to_lowercase().contains(&format!("authorization: bearer {}", TOKEN.to_lowercase())), "the token travels as a bearer token");
    assert!(stub.requests().iter().all(|r| r.starts_with("/graphql")), "only EA's GraphQL endpoint is called");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_token_past_its_end_is_not_sent_and_asks_for_a_new_one() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let stub = ea_stub(Arc::new(AtomicI64::new(60)), one_page());
    let n = net(&stub);
    connect(&mut conn, &dir, &Wiping::default(), &n.ea, &page_line(), t0()).unwrap();
    let calls = stub.requests().len();
    let got = sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: t0() + Duration::hours(4) });
    assert!(matches!(got, Err(Failure::SignIn(_))), "{got:?}");
    assert_eq!(stub.requests().len(), calls, "nothing is sent to EA");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_signed_out_page_is_refused_before_anything_is_sent_or_kept() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let stub = ea_stub(Arc::new(AtomicI64::new(60)), one_page());
    let err = connect(&mut conn, &dir, &Wiping::default(), &net(&stub).ea, r#"{"error_code":"login_required","error":"login_required","error_number":"102100"}"#, t0()).unwrap_err();
    assert!(err.contains("signed out"), "{err}");
    assert!(stub.requests().is_empty() && read_secret(&dir).is_err() && !load_row(&conn, Connector::Ea).unwrap().connected);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_refused_token_says_to_copy_a_fresh_one_and_keeps_nothing() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let refused = crate::stub_http::serve(|_| (401, String::new()));
    let err = connect(&mut conn, &dir, &Wiping::default(), &format!("{}/graphql", refused.base), &page_line(), t0()).unwrap_err();
    assert!(err.contains("copy a fresh one"), "{err}");
    assert!(read_secret(&dir).is_err() && !load_row(&conn, Connector::Ea).unwrap().connected);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn each_answer_maps_to_its_kind_of_failure() {
    let answer = |status: u16, body: &'static str| {
        let stub = crate::stub_http::serve(move |_| (status, body.into()));
        let got = read_account(&format!("{}/graphql", stub.base), TOKEN, &|| Ok(()));
        got.map(|_| ()).unwrap_err()
    };
    assert!(matches!(answer(401, ""), Failure::SignIn(_)));
    assert!(matches!(answer(403, ""), Failure::SignIn(_)));
    assert!(matches!(answer(200, r#"{"errors":[{"message":"Unauthorized","extensions":{"code":"UNAUTHENTICATED"}}],"data":null}"#), Failure::SignIn(_)));
    assert!(matches!(answer(200, r#"{"errors":[{"message":"Cannot query field \"player\" on type \"User\"."}]}"#), Failure::Gone(_)), "counted: three in a row are a change");
    assert!(matches!(answer(400, r#"{"errors":[{"message":"bad"}]}"#), Failure::Gone(_)));
    assert!(matches!(answer(200, r#"{"data":{"me":{"somethingElse":1}}}"#), Failure::Changed(_)), "a new shape is a change");
    assert_eq!(answer(200, "<html>maintenance</html>"), Failure::Unreachable);
    assert_eq!(answer(503, ""), Failure::Unreachable);
    assert_eq!(answer(429, ""), Failure::Limited(3600));
}

#[test]
fn every_library_page_is_read_and_a_removed_game_goes_only_after_a_whole_list() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let first: &'static str = Box::leak(owned(&[("titanfall-2", "Titanfall® 2"), ("dead-space", "Dead Space")], Some("p2")).into_boxed_str());
    let second: &'static str = Box::leak(owned(&[("anthem", "Anthem")], None).into_boxed_str());
    let state = Arc::new(Mutex::new(Ea { pages: vec![first, second], played: vec![("anthem", 7200, "2026-11-01T20:00:00.000Z")] }));
    let stub = ea_stub(Arc::new(AtomicI64::new(60)), state.clone());
    let n = net(&stub);
    assert_eq!(connect(&mut conn, &dir, &Wiping::default(), &n.ea, &page_line(), t0()).unwrap(), 3, "both pages");
    assert_eq!(repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap()["ea:anthem"].playtime_minutes, 120);

    let cut: &'static str = owned(&[("titanfall-2", "Titanfall® 2")], None).replace("]}}}}", r#",{"originOfferId":"x","product":null}]}}}}"#).leak();
    state.lock().unwrap().pages = vec![cut];
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: t0() + Duration::hours(1) }).unwrap();
    assert_eq!(repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap().len(), 3, "a row that couldn't be read: nothing is removed");

    let whole: &'static str = Box::leak(owned(&[("titanfall-2", "Titanfall® 2")], None).into_boxed_str());
    state.lock().unwrap().pages = vec![whole];
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: t0() + Duration::hours(2) }).unwrap();
    let left = repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap();
    assert_eq!(left.keys().collect::<Vec<_>>(), ["ea:titanfall-2"]);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_first_play_after_connecting_is_a_session_and_a_game_that_falls_off_the_list_keeps_its_hours() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let state = one_page();
    let stub = ea_stub(Arc::new(AtomicI64::new(600 * 60)), state.clone());
    let n = net(&stub);
    connect(&mut conn, &dir, &Wiping::default(), &n.ea, &page_line(), t0()).unwrap();
    // All within the token's four hours: connect at 12:00, refresh at 13:00, 13:20, 13:40 and 14:00.
    state.lock().unwrap().played = vec![("dead-space", 40 * 60, "2026-11-14T12:50:00.000Z")];
    let later = t0() + Duration::hours(1);
    assert_eq!(sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later }).unwrap(), 1);
    let s = ea_sessions(&conn);
    assert_eq!((s[0].appid.as_str(), s[0].minutes), ("ea:dead-space", Some(40.0)), "unplayed at connect, so the first 40 minutes are play with Moth");

    state.lock().unwrap().played = vec![];
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later + Duration::minutes(20) }).unwrap();
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later + Duration::minutes(40) }).unwrap();
    assert_eq!(repo::load_owned_games(&conn, &format!("ea:{PD}")).unwrap()["ea:dead-space"].playtime_minutes, 40, "off EA's recent list is not zero");
    state.lock().unwrap().played = vec![("dead-space", 55 * 60, "2026-11-14T13:55:00.000Z")];
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later + Duration::hours(1) }).unwrap();
    let minutes: Vec<f64> = ea_sessions(&conn).iter().filter_map(|s| s.minutes).collect();
    assert_eq!(minutes, [40.0, 15.0], "only the 15 minutes since, never the whole total again");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_full_play_time_page_is_not_trusted_to_lower_anything() {
    let mut played = vec![];
    for i in 0..ea::PLAYTIME_PAGE {
        let slug: &'static str = Box::leak(format!("g-{i}").into_boxed_str());
        played.push((slug, 60, "2026-11-01T20:00:00.000Z"));
    }
    let state = one_page();
    state.lock().unwrap().played = played;
    let stub = ea_stub(Arc::new(AtomicI64::new(60)), state);
    let read = read_account(&format!("{}/graphql", stub.base), TOKEN, &|| Ok(())).unwrap();
    assert!(read.played.is_empty() && read.unasked.len() == 2, "the batch was cut: its totals aren't read");
}

#[test]
fn delete_all_stops_a_read_between_calls() {
    let stub = ea_stub(Arc::new(AtomicI64::new(60)), one_page());
    let got = read_account(&format!("{}/graphql", stub.base), TOKEN, &|| Err(Failure::Wiping));
    assert_eq!(got.map(|_| ()).unwrap_err(), Failure::Wiping);
    assert_eq!(stub.count("/graphql"), 1, "only the account was asked");
}

#[test]
fn another_device_folds_the_same_gain_from_the_log() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let seconds = Arc::new(AtomicI64::new(600 * 60));
    let stub = ea_stub(seconds.clone(), one_page());
    let n = net(&stub);
    connect(&mut conn, &dir, &Wiping::default(), &n.ea, &page_line(), t0()).unwrap();
    seconds.store(630 * 60, Ordering::SeqCst);
    sync(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: t0() + Duration::hours(2) }).unwrap();
    let account = ea_account(PD);
    let state = psn_fold(&crate::session_events::load_target(&conn, &format!("console:{account}")).unwrap(), &account);
    assert_eq!(state.previous.get("ea:titanfall-2"), Some(&630));
    let derived = moth_core::events::derive::ea_derived(&state, &account);
    assert_eq!((derived.len(), derived[0].minutes, derived[0].source), (1, 30.0, "ea"));
    crate::console_events::reconcile(&conn).unwrap();
    assert_eq!(ea_sessions(&conn).len(), 1, "this device's own poll is not added twice");
    std::fs::remove_dir_all(dir).ok();
}

fn ea_read(id: &str, games: &[(&str, i64, DateTime<Utc>)]) -> EaRead {
    EaRead {
        player: Player { id: id.into(), name: None },
        games: games.iter().map(|(slug, _, _)| EaGame { slug: slug.to_string(), name: format!("Game {slug}"), offer_id: None }).collect(),
        played: games.iter().map(|(slug, m, at)| (slug.to_string(), Played { slug: slug.to_string(), minutes: Some(*m), last_played: Some(*at) })).collect(),
        unasked: HashSet::new(),
        complete: true,
    }
}

fn memory() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

#[test]
fn an_ea_gain_counts_even_when_the_same_pass_merges_an_older_playstation_gain() {
    let conn = memory();
    assert_eq!(crate::unofficial_connectors::psn_gain_the_next_reconcile_merges(&conn), 1);
    let t = t0();
    assert_eq!(apply(&conn, PD, None, &ea_read(PD, &[("fifa", 600, t - Duration::hours(30))]), None, t).unwrap(), 0);
    let added = apply(&conn, PD, None, &ea_read(PD, &[("fifa", 660, t + Duration::hours(2))]), Some(t), t + Duration::hours(3)).unwrap();
    assert_eq!(added, 1, "the merge took a PlayStation session, not this one");
    assert_eq!(crate::unofficial_connectors::psn_session_count(&conn), 0, "the PlayStation gain was merged away in that pass");
    assert_eq!(ea_sessions(&conn).len(), 1);
}

#[test]
fn another_ea_account_empties_the_old_accounts_bucket() {
    let conn = memory();
    let t = t0();
    apply(&conn, "A1", None, &ea_read("A1", &[("fifa", 600, t)]), None, t).unwrap();
    let old = crate::unofficial_connectors::bucket(Connector::Ea, "A1");
    assert_eq!(repo::owned_appids(&conn, &old).unwrap().len(), 1);
    apply(&conn, "B2", Some("A1"), &ea_read("B2", &[("sims", 60, t)]), None, t).unwrap();
    assert!(repo::owned_appids(&conn, &old).unwrap().is_empty());
    assert_eq!(repo::owned_appids(&conn, &crate::unofficial_connectors::bucket(Connector::Ea, "B2")).unwrap(), vec!["ea:sims".to_string()]);
    let shared: i64 = conn.query_row("SELECT count(*) FROM shared_games WHERE appid = 'ea:fifa'", [], |r| r.get(0)).unwrap();
    assert_eq!(shared, 0, "the old account's games leave the synced list");
}
