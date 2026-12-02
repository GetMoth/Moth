use super::*;
use crate::repo;
use crate::stub_http::{serve, serve_raw, Answer, Stub};
use moth_core::year_view::{YearQuery, YearWindow};
use serde_json::json;

fn epic_auth() -> Value {
    json!({"access_token": "EPICTOKEN", "account_id": "acct1"})
}

fn gog_auth() -> Value {
    json!({"access_token": "GOGTOKEN", "user_id": "777"})
}

fn app_names() -> HashMap<String, String> {
    [("Sugar", "item1"), ("SugarAlt", "item1"), ("Other", "item2")].map(|(a, b)| (a.to_string(), b.to_string())).into()
}

fn epic_ep(stub: &Stub) -> EpicEndpoints {
    EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() }
}

fn gog_ep(stub: &Stub) -> GogEndpoints {
    GogEndpoints { gameplay: stub.base.clone(), pace: Duration::ZERO }
}

fn epic_answering(body: Value) -> Stub {
    serve(move |_| (200, body.to_string()))
}

#[test]
fn epic_array_maps_appnames_to_catalog_items_in_minutes() {
    let stub = epic_answering(json!([{"accountId": "acct1", "artifactId": "Sugar", "totalTime": 7200}, {"accountId": "acct1", "artifactId": "Other", "totalTime": 90}]));
    let p = epic(&epic_ep(&stub), &epic_auth(), &app_names()).unwrap();
    assert_eq!(p.minutes, HashMap::from([("epic:item1".to_string(), 120), ("epic:item2".to_string(), 2)]));
    assert_eq!(stub.requests(), ["/library/api/public/playtime/account/acct1/all"]);
    let head = stub.heads().remove(0).to_lowercase();
    assert!(head.contains("authorization: bearer epictoken"));
    assert!(stub.requests().iter().all(|r| !r.contains("EPICTOKEN") && !r.contains('?')));
}

#[test]
fn epic_drops_unmapped_artifacts_and_takes_the_longest_of_duplicates() {
    let stub = epic_answering(json!([
        {"accountId": "acct1", "artifactId": "Fortnite", "totalTime": 100000},
        {"accountId": "acct1", "artifactId": "Sugar", "totalTime": 600},
        {"accountId": "acct1", "artifactId": "SugarAlt", "totalTime": 1800},
    ]));
    let p = epic(&epic_ep(&stub), &epic_auth(), &app_names()).unwrap();
    assert_eq!(p.minutes, HashMap::from([("epic:item1".to_string(), 30)]));
    assert_eq!((p.report.received, p.report.dropped, p.report.collisions), (3, 1, 1));
}

#[test]
fn epic_ignores_rows_of_another_account_and_bad_totals() {
    let stub = epic_answering(json!([
        {"accountId": "someone-else", "artifactId": "Sugar", "totalTime": 6000},
        {"accountId": "acct1", "artifactId": "Other", "totalTime": -60},
        {"accountId": "acct1", "artifactId": "Other", "totalTime": 61.5},
    ]));
    let p = epic(&epic_ep(&stub), &epic_auth(), &app_names()).unwrap();
    assert!(p.minutes.is_empty());
    assert_eq!(p.report.dropped, 3);
}

#[test]
fn epic_401_and_non_array_bodies_are_no_baseline() {
    let denied = serve(|_| (401, "{}".into()));
    assert_eq!(epic(&epic_ep(&denied), &epic_auth(), &app_names()).unwrap_err(), "HTTP 401");
    let object = epic_answering(json!({"error": "x"}));
    assert!(epic(&epic_ep(&object), &epic_auth(), &app_names()).is_err());
    let nothing = serve_raw(|_| Answer { content_type: "text/plain", ..Answer::json("not json") });
    assert!(epic(&epic_ep(&nothing), &epic_auth(), &app_names()).is_err());
}

#[test]
fn epic_without_an_account_id_makes_no_call() {
    let stub = epic_answering(json!([]));
    assert!(epic(&epic_ep(&stub), &json!({"access_token": "t"}), &app_names()).is_err());
    assert!(stub.requests().is_empty());
}

fn owned() -> HashSet<String> {
    ["gog:10", "gog:20", "gog:30"].map(String::from).into()
}

#[test]
fn gog_bulk_list_gives_minutes_for_owned_games() {
    let stub = serve(|_| (200, json!({"total_sum": 400, "game_time": [{"game_id": "10", "time_sum": 300}, {"game_id": "20", "time_sum": 100}, {"game_id": "99", "time_sum": 9}, {"game_id": "x1", "time_sum": 9}]}).to_string()));
    let p = gog(&gog_ep(&stub), &gog_auth(), &owned(), &Gate::default()).unwrap();
    assert_eq!(p.minutes, HashMap::from([("gog:10".to_string(), 300), ("gog:20".to_string(), 100)]));
    assert_eq!(stub.requests(), ["/users/777/sessions"]);
    assert!(stub.heads()[0].to_lowercase().contains("authorization: bearer gogtoken"));
}

#[test]
fn gog_empty_game_time_is_a_success_with_nothing() {
    let stub = serve(|_| (200, json!({"total_sum": 0, "game_time": []}).to_string()));
    assert!(gog(&gog_ep(&stub), &gog_auth(), &owned(), &Gate::default()).unwrap().minutes.is_empty());
}

#[test]
fn gog_404_falls_back_to_one_call_per_game() {
    let stub = serve(|target| match target {
        "/users/777/sessions" => (404, String::new()),
        "/games/10/users/777/sessions" => (200, json!({"time_sum": 45}).to_string()),
        "/games/20/users/777/sessions" => (404, String::new()),
        _ => (200, json!({"time_sum": 0}).to_string()),
    });
    let p = gog(&gog_ep(&stub), &gog_auth(), &owned(), &Gate::default()).unwrap();
    assert_eq!(p.minutes, HashMap::from([("gog:10".to_string(), 45)]));
    assert_eq!(stub.requests().len(), 4);
}

#[test]
fn gog_403_is_no_baseline_and_the_fallback_stops_at_the_first_refusal() {
    let denied = serve(|_| (403, String::new()));
    assert_eq!(gog(&gog_ep(&denied), &gog_auth(), &owned(), &Gate::default()).unwrap_err(), "HTTP 403");
    let stub = serve(|target| if target == "/users/777/sessions" { (404, String::new()) } else { (403, String::new()) });
    assert!(gog(&gog_ep(&stub), &gog_auth(), &owned(), &Gate::default()).is_err());
    assert_eq!(stub.requests().len(), 2, "the bulk call, then one refused game");
}

fn game(name: &str, minutes: i64) -> OwnedGame {
    OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None }
}

fn logs() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("moth-playtime-{}", uuid::Uuid::new_v4()))
}

#[test]
fn settling_writes_minutes_and_zero_for_unlisted_new_games_of_that_store_only() {
    let mut games: HashMap<String, OwnedGame> = [("gog:10", game("A", 0)), ("gog:20", game("B", 0)), ("epic:z", game("Z", 5))].map(|(a, g)| (a.to_string(), g)).into();
    let dir = logs();
    let played = Ok(Playtime { minutes: HashMap::from([("gog:10".to_string(), 300)]), report: Default::default() });
    settle(Store::Gog, played, &mut games, &HashMap::new(), &dir);
    assert_eq!((games["gog:10"].playtime_minutes, games["gog:20"].playtime_minutes, games["epic:z"].playtime_minutes), (300, 0, 5));
    let log = std::fs::read_to_string(dir.join(LOG_NAME)).unwrap();
    assert!(log.contains("gog playtime: 0 rows received") && log.contains("GOG unit assumed minutes") && !log.contains("gog:10"));
}

#[test]
fn a_failed_call_keeps_the_last_known_minutes_and_logs_a_reason() {
    let mut games: HashMap<String, OwnedGame> = [("epic:a", game("A", 0)), ("epic:new", game("N", 0))].map(|(a, g)| (a.to_string(), g)).into();
    let previous: HashMap<String, OwnedGame> = [("epic:a".to_string(), game("A", 600))].into();
    let dir = logs();
    settle(Store::Epic, Err("HTTP 401".into()), &mut games, &previous, &dir);
    assert_eq!((games["epic:a"].playtime_minutes, games["epic:new"].playtime_minutes), (600, 0));
    assert!(std::fs::read_to_string(dir.join(LOG_NAME)).unwrap().contains("no baseline (HTTP 401)"));
}

fn previous_minutes() -> HashMap<String, OwnedGame> {
    [("gog:10", game("A", 300)), ("gog:20", game("B", 90)), ("gog:30", game("C", 0)), ("epic:z", game("Z", 77))].map(|(a, g)| (a.to_string(), g)).into()
}

fn current_games() -> HashMap<String, OwnedGame> {
    [("gog:10", game("A", 0)), ("gog:20", game("B", 0)), ("gog:30", game("C", 0)), ("gog:40", game("D", 0)), ("epic:z", game("Z", 77))].map(|(a, g)| (a.to_string(), g)).into()
}

fn minutes_of(games: &HashMap<String, OwnedGame>) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = games.iter().map(|(a, g)| (a.clone(), g.playtime_minutes)).collect();
    v.sort();
    v
}

#[test]
fn an_empty_answer_is_no_information_and_every_game_keeps_its_minutes() {
    let mut games = current_games();
    let empty = Ok(Playtime::default());
    settle(Store::Gog, empty, &mut games, &previous_minutes(), &logs());
    assert_eq!((games["gog:10"].playtime_minutes, games["gog:20"].playtime_minutes, games["gog:30"].playtime_minutes, games["gog:40"].playtime_minutes), (300, 90, 0, 0));
    assert_eq!(games["epic:z"].playtime_minutes, 77, "another store is untouched");
    let mut first_ever = current_games();
    settle(Store::Gog, Ok(Playtime::default()), &mut first_ever, &HashMap::new(), &logs());
    assert!(minutes_of(&first_ever).iter().filter(|(a, _)| a.starts_with("gog:")).all(|(_, m)| *m == 0), "the first ever empty answer is simply nothing");
}

#[test]
fn a_partial_answer_never_zeroes_the_games_it_lacks_and_a_reported_value_replaces() {
    let mut games = current_games();
    let dir = logs();
    let partial = Ok(Playtime { minutes: HashMap::from([("gog:10".to_string(), 280), ("gog:40".to_string(), 12)]), report: Default::default() });
    settle(Store::Gog, partial, &mut games, &previous_minutes(), &dir);
    assert_eq!(games["gog:10"].playtime_minutes, 280, "a game present in the answer takes the reported value, even lower");
    assert_eq!(games["gog:20"].playtime_minutes, 90, "missing from the answer: kept");
    assert_eq!(games["gog:40"].playtime_minutes, 12, "a new game takes what is reported");
    let higher = Ok(Playtime { minutes: HashMap::from([("gog:10".to_string(), 320)]), report: Default::default() });
    settle(Store::Gog, higher, &mut games, &previous_minutes(), &dir);
    assert_eq!(games["gog:10"].playtime_minutes, 320);
    assert!(std::fs::read_to_string(dir.join(LOG_NAME)).unwrap().contains("1 lowered"));
}

#[test]
fn a_skipped_404_in_the_per_game_fallback_keeps_that_games_minutes() {
    let stub = serve(|target| match target {
        "/users/777/sessions" => (404, String::new()),
        "/games/10/users/777/sessions" => (200, json!({"time_sum": 45}).to_string()),
        _ => (404, String::new()),
    });
    let played = gog(&gog_ep(&stub), &gog_auth(), &owned(), &Gate::default());
    let mut games = current_games();
    settle(Store::Gog, played, &mut games, &previous_minutes(), &logs());
    assert_eq!((games["gog:10"].playtime_minutes, games["gog:20"].playtime_minutes), (45, 90), "gog:10 was reported (45, lower), gog:20 answered 404 and kept its minutes");
}

#[test]
fn an_epic_empty_list_keeps_the_stored_minutes_but_reports_no_game_as_read() {
    let (dir, conn) = scratch();
    let mut games: HashMap<String, OwnedGame> = [("epic:item1", game("E", 0))].map(|(a, g)| (a.to_string(), g)).into();
    let previous: HashMap<String, OwnedGame> = [("epic:item1".to_string(), game("E", 3000))].into();
    let stub = epic_answering(json!([]));
    let read = settle(Store::Epic, epic(&epic_ep(&stub), &epic_auth(), &app_names()), &mut games, &previous, &logs());
    assert_eq!(games["epic:item1"].playtime_minutes, 3000, "the saved row keeps the last known figure, not a step down to 0");
    assert!(read.is_empty(), "no minutes were read, so no snapshot may list the game");
    let per_game: HashMap<String, i64> = games.iter().filter(|(a, _)| read.contains(*a)).map(|(a, g)| (a.clone(), g.playtime_minutes)).collect();
    repo::record_snapshot(&conn, "acct", "2026-10-16", &per_game).unwrap();
    assert!(repo::load_snapshots(&conn, "acct").unwrap().is_empty());
    std::fs::remove_dir_all(dir).ok();
}

fn scratch() -> (std::path::PathBuf, rusqlite::Connection) {
    let dir = std::env::temp_dir().join(format!("moth-playtime-db-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    (dir, conn)
}

fn snapshot(conn: &rusqlite::Connection, at: &str, games: &[(&str, i64)]) {
    conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, ?2)", rusqlite::params![at, games.iter().map(|g| g.1).sum::<i64>()]).unwrap();
    for (appid, minutes) in games {
        conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, ?2, ?3)", rusqlite::params![at, appid, minutes]).unwrap();
    }
}

/// The code under test reads the wall clock in many places, so a run that straddles midnight is repeated on the new day.
fn on_one_calendar_day(body: fn()) {
    for _ in 0..3 {
        let day = chrono::Local::now().date_naive();
        let outcome = std::panic::catch_unwind(body);
        if chrono::Local::now().date_naive() == day {
            if let Err(panic) = outcome {
                std::panic::resume_unwind(panic);
            }
            return;
        }
    }
    panic!("the date changed during three runs in a row");
}

#[test]
fn a_synced_gog_and_epic_total_is_the_lifetime_not_doubled_with_recorded_sessions() {
    on_one_calendar_day(synced_gog_and_epic_total_body);
}

fn synced_gog_and_epic_total_body() {
    let (dir, conn) = scratch();
    let uuid = repo::current_user(&conn).unwrap();
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
    let today = chrono::Local::now().date_naive();
    snapshot(&conn, &(today - chrono::Duration::days(6)).to_string(), &[("gog:10", 0), ("epic:item1", 0)]);

    let mut games: HashMap<String, OwnedGame> = [("gog:10", game("Gog Game", 0)), ("epic:item1", game("Epic Game", 0))].map(|(a, g)| (a.to_string(), g)).into();
    settle(Store::Gog, Ok(Playtime { minutes: HashMap::from([("gog:10".to_string(), 6000)]), report: Default::default() }), &mut games, &HashMap::new(), &logs());
    settle(Store::Epic, Ok(Playtime { minutes: HashMap::from([("epic:item1".to_string(), 3000)]), report: Default::default() }), &mut games, &HashMap::new(), &logs());
    repo::replace_owned_games(&conn, "acct", &games).unwrap();
    let per_game: HashMap<String, i64> = games.iter().map(|(a, g)| (a.clone(), g.playtime_minutes)).collect();
    repo::record_snapshot(&conn, "acct", &today.to_string(), &per_game).unwrap();

    let start = today.and_hms_opt(0, 1, 0).and_then(|t| t.and_local_timezone(chrono::Local).earliest()).unwrap().min(chrono::Local::now()).to_rfc3339();
    for appid in ["gog:10", "epic:item1"] {
        let new = repo::NewSession { appid, start: &start, end: &start, minutes: 120.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None };
        repo::append_session(&conn, &new).unwrap();
    }

    let world = crate::library::World::load(&conn, &dir).unwrap();
    let input = crate::year::input(&conn, &world, YearQuery { window: YearWindow::All, ..Default::default() }).unwrap();
    let lifetime = |appid: &str| input.games.iter().find(|g| g.appid == appid).map(|g| g.lifetime_hours);
    assert_eq!((lifetime("gog:10"), lifetime("epic:item1")), (Some(100.0), Some(50.0)), "the store total wins; the 2 recorded hours are inside it");

    let all = crate::year::build_view(&conn, &dir, YearQuery { window: YearWindow::All, ..Default::default() }).unwrap();
    assert!(all.card.range_label.starts_with("Whole library · 146h before Moth + 4h since"), "{}", all.card.range_label);

    for window in [YearWindow::Year, YearWindow::Month] {
        let v = crate::year::build_view(&conn, &dir, YearQuery { window, ..Default::default() }).unwrap();
        assert_eq!(v.card.hours_label, "4h", "{window:?} counts only recorded time");
        assert!(!v.card.range_label.contains("before Moth"));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_first_total_after_a_zero_snapshot_is_a_baseline_and_later_growth_is_untracked_play() {
    let (dir, conn) = scratch();
    let uuid = repo::current_user(&conn).unwrap();
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
    let today = chrono::Local::now().date_naive();
    let day = |n: i64| (today - chrono::Duration::days(n)).to_string();
    snapshot(&conn, &day(6), &[("gog:10", 0)]);
    snapshot(&conn, &day(3), &[("gog:10", 6000)]);
    assert!(crate::placement::Loaded::load(&conn).unwrap().pending().is_empty(), "100 h of history is not play since the last sync");
    snapshot(&conn, &day(0), &[("gog:10", 6090)]);
    let pending = crate::placement::Loaded::load(&conn).unwrap().pending();
    assert_eq!((pending.len(), pending[0].minutes), (1, 90.0));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn absurd_epic_and_gog_totals_keep_the_last_known_minutes_through_a_sync() {
    let epic_stub = epic_answering(json!([
        {"accountId": "acct1", "artifactId": "Sugar", "totalTime": i64::MAX},
        {"accountId": "acct1", "artifactId": "Other", "totalTime": 1_700_000_000_000i64},
    ]));
    let played = epic(&epic_ep(&epic_stub), &epic_auth(), &app_names());
    let mut games: HashMap<String, OwnedGame> = [("epic:item1", game("S", 0)), ("epic:item2", game("O", 0))].map(|(a, g)| (a.to_string(), g)).into();
    let previous: HashMap<String, OwnedGame> = [("epic:item1".to_string(), game("S", 600)), ("epic:item2".to_string(), game("O", 90))].into();
    let dir = logs();
    settle(Store::Epic, played, &mut games, &previous, &dir);
    assert_eq!(minutes_of(&games), [("epic:item1".to_string(), 600), ("epic:item2".to_string(), 90)]);
    let log = std::fs::read_to_string(dir.join(LOG_NAME)).unwrap();
    assert!(log.contains("2 dropped") && !log.contains("9223372036854775807"));

    let gog_stub = serve(|_| (200, json!({"game_time": [{"game_id": "10", "time_sum": i64::MAX}, {"game_id": "20", "time_sum": 100}]}).to_string()));
    let played = gog(&gog_ep(&gog_stub), &gog_auth(), &owned(), &Gate::default());
    let mut games = current_games();
    settle(Store::Gog, played, &mut games, &previous_minutes(), &logs());
    assert_eq!((games["gog:10"].playtime_minutes, games["gog:20"].playtime_minutes), (300, 100));
}

#[test]
fn a_play_time_answer_over_64_mb_is_refused_with_the_cap_named() {
    let stub = serve_raw(|_| Answer::bytes(vec![b' '; crate::bounded::LIBRARY as usize + 1], "application/json"));
    let err = epic(&epic_ep(&stub), &epic_auth(), &app_names()).unwrap_err();
    assert!(err.contains("larger than 64 MB"), "{err}");
}
