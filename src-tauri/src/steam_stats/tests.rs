use std::cell::RefCell;

use chrono::TimeZone;

use super::*;
use crate::stub_http::{serve, Stub};

const KEY: &str = "KEYSECRET0123456789ABCDEF012345";

fn tmp(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth_stats_{label}_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn game(minutes: i64) -> OwnedGame {
    OwnedGame { name: "g".into(), playtime_minutes: minutes, installed: None }
}

/// 10 and 40 have achievements, 20 is a private profile, 30 has no stats, gog:9 is not Steam.
fn games() -> HashMap<String, OwnedGame> {
    [("10", 500), ("20", 400), ("30", 300), ("40", 200), ("gog:9", 900)].into_iter().map(|(a, m)| (a.to_string(), game(m))).collect()
}

fn id_in(target: &str) -> String {
    target.split(['?', '&']).find_map(|p| p.strip_prefix("appid=").or_else(|| p.strip_prefix("gameid="))).unwrap_or_default().to_string()
}

fn steam() -> Stub {
    serve(|target| {
        let appid = id_in(target);
        if target.contains("GetPlayerAchievements") {
            return match appid.as_str() {
                "10" => (200, r#"{"playerstats":{"success":true,"achievements":[{"apiname":"A","achieved":1},{"apiname":"B","achieved":0},{"apiname":"C","achieved":1}]}}"#.into()),
                "40" => (200, r#"{"playerstats":{"achievements":[{"apiname":"X","achieved":0}]}}"#.into()),
                "20" => (403, r#"{"playerstats":{"error":"Profile is not public","success":false}}"#.into()),
                _ => (400, r#"{"playerstats":{"error":"Requested app has no stats","success":false}}"#.into()),
            };
        }
        match appid.as_str() {
            "10" => (200, r#"{"achievementpercentages":{"achievements":[{"name":"A","percent":61.5},{"name":"B","percent":"12.25"},{"name":"C","percent":2.5}]}}"#.into()),
            "40" => (200, r#"{"achievementpercentages":{"achievements":[{"name":"X","percent":33.0}]}}"#.into()),
            _ => (500, "{}".into()),
        }
    })
}

fn net(stub: &Stub) -> SteamNet {
    SteamNet { base: stub.base.clone(), community: stub.base.clone(), delay: Duration::ZERO, timeout: Duration::from_secs(5) }
}

fn day(offset: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 14).unwrap() + chrono::Duration::days(offset)
}

fn run_at(stub: &Stub, dir: &Path, gate: &Gate, today: NaiveDate, on_progress: &dyn Fn(SyncProgress)) -> StatsOutcome {
    let net = net(stub);
    let run = StatsRun { net: &net, key: KEY, steam_id: "7656", gate, progress: on_progress, today, limit: None, verified: false };
    fetch_steam_stats(&run, dir, &games()).unwrap()
}

fn stored(dir: &Path) -> Value {
    crate::json_io::read_json(&dir.join("achievements.json")).unwrap()
}

#[test]
fn rarity_is_stored_per_achievement_and_the_bands_follow() {
    let (stub, dir) = (steam(), tmp("rarity"));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert_eq!((out.checked, out.private, out.none, out.rarity_filled), (2, 1, 1, 2));
    let list = parse_list(&stored(&dir)["10"]);
    assert_eq!(list.iter().map(|a| (a.id.as_str(), a.unlocked, a.percent)).collect::<Vec<_>>(), vec![("A", true, Some(61.5)), ("B", false, Some(12.25)), ("C", true, Some(2.5))]);
    let summary = moth_core::achievements::summarize(&moth_core::achievements::from_stored(&list));
    assert_eq!((summary.rarest_unlocked_percent, summary.bands.iter().map(|b| b.total).collect::<Vec<_>>()), (Some(2.5), vec![1, 0, 1, 1]));
    assert_eq!(stored(&dir)["10"]["percent_fetched_at"], "2026-10-14");
    assert_eq!(stub.count("gog"), 0, "only Steam games are asked about");
}

#[test]
fn private_and_no_schema_games_are_recorded_and_skipped() {
    let (stub, dir) = (steam(), tmp("private"));
    run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    let doc = stored(&dir);
    assert_eq!((doc["20"]["status"].as_str(), doc["30"]["status"].as_str()), (Some("private"), Some("none")));
    assert!(doc["20"]["total"].is_null() && parse_list(&doc["20"]).is_empty());
    assert_eq!(stub.count("gameid=20") + stub.count("gameid=30"), 0, "no percentages are asked for games without achievements");
}

#[test]
fn global_percentages_are_cached_for_thirty_days_and_no_stats_games_are_not_reasked() {
    let (stub, dir) = (steam(), tmp("cache"));
    run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    let (players, globals) = (stub.count("GetPlayerAchievements"), stub.count("GetGlobalAchievementPercentages"));
    assert_eq!((players, globals), (4, 2));

    run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert_eq!((stub.count("GetPlayerAchievements"), stub.count("GetGlobalAchievementPercentages")), (4, 2), "same day: everything is cached");

    run_at(&stub, &dir, &Gate::default(), day(1), &|_| {});
    assert_eq!(stub.count("GetPlayerAchievements"), 4 + 3, "next day: unlocks refresh (10, 40) and the private profile is retried; the no-stats game is not");
    assert_eq!(stub.count("GetGlobalAchievementPercentages"), 2, "percentages are still fresh");

    run_at(&stub, &dir, &Gate::default(), day(31), &|_| {});
    assert_eq!(stub.count("GetGlobalAchievementPercentages"), 4, "after 30 days they are fetched again");
    assert_eq!(stub.count("gameid=10"), 2);
}

#[test]
fn a_refresh_keeps_history_and_fetched_percentages() {
    let (stub, dir) = (steam(), tmp("history"));
    run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    run_at(&stub, &dir, &Gate::default(), day(1), &|_| {});
    let doc = stored(&dir);
    assert_eq!(doc["10"]["history"].as_array().map(Vec::len), Some(2));
    assert_eq!(parse_list(&doc["10"])[0].percent, Some(61.5));
}

#[test]
fn cancel_mid_way_keeps_partial_progress_and_the_next_run_resumes() {
    let (stub, dir) = (steam(), tmp("cancel"));
    let gate = Gate::default();
    let seen = RefCell::new(0);
    let out = run_at(&stub, &dir, &gate, day(0), &|p| {
        if p.phase == SyncPhase::Achievements {
            *seen.borrow_mut() += 1;
            if *seen.borrow() == 2 {
                gate.cancel();
            }
        }
    });
    assert_eq!(out.stop, Some(Stop::Cancelled));
    let partial = stored(&dir);
    assert!(partial.get("10").is_some() && partial.get("20").is_some() && partial.get("40").is_none(), "the games done before Cancel are saved");
    assert_eq!(stub.count("GetGlobalAchievementPercentages"), 0, "the rarity pass never started");

    let before = stub.count("GetPlayerAchievements");
    let resumed = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert_eq!(resumed.stop, None);
    assert_eq!(stub.count("GetPlayerAchievements") - before, 2, "only the two games not yet fetched are asked about");
    assert_eq!(stored(&dir)["40"]["percent_fetched_at"], "2026-10-14");
}

#[test]
fn a_wipe_stops_before_any_request_and_writes_nothing() {
    let (stub, dir) = (steam(), tmp("wipe"));
    let wiping = crate::wiping::Wiping::default();
    wiping.begin();
    let gate = SyncControl::default().gate(&wiping);
    let out = run_at(&stub, &dir, &gate, day(0), &|_| {});
    assert_eq!(out.stop, Some(Stop::Wiping));
    assert!(stub.requests().is_empty() && !dir.join("achievements.json").exists());
}

#[test]
fn a_wipe_mid_pass_stops_without_saving() {
    let (stub, dir) = (steam(), tmp("wipe_mid"));
    let wiping = crate::wiping::Wiping::default();
    let gate = SyncControl::default().gate(&wiping);
    let out = run_at(&stub, &dir, &gate, day(0), &|p| {
        if p.done == 1 {
            wiping.begin();
        }
    });
    assert_eq!(out.stop, Some(Stop::Wiping));
    assert!(!dir.join("achievements.json").exists());
}

#[test]
fn an_unreachable_steam_ends_the_pass_with_an_error_that_never_holds_the_key() {
    let dir = tmp("down");
    let down = SteamNet { base: "http://127.0.0.1:1".into(), community: "http://127.0.0.1:1".into(), delay: Duration::ZERO, timeout: Duration::from_secs(2) };
    let many: HashMap<String, OwnedGame> = (1..=9).map(|i| (i.to_string(), game(i))).collect();
    let run = StatsRun { net: &down, key: KEY, steam_id: "7656", gate: &Gate::default(), progress: &|_| {}, today: day(0), limit: None, verified: false };
    let out = fetch_steam_stats(&run, &dir, &many).unwrap();
    assert_eq!((out.failed, out.checked), (MAX_FAILURES_IN_A_ROW, 0));
    let text = format!("{:?} {:?}", out.error(), out.aborted);
    assert!(out.aborted.is_some() && !text.contains(KEY) && !text.contains("key="), "{text}");
}

#[test]
fn old_count_only_entries_still_read_and_are_upgraded_on_the_next_fetch() {
    let (stub, dir) = (steam(), tmp("old"));
    std::fs::write(dir.join("achievements.json"), r#"{"10":{"unlocked":1,"total":3,"fetched_at":"2026-10-14","history":[{"at":"2026-10-01","unlocked":1}]},"99":{"unlocked":null,"total":null,"fetched_at":"2026-01-01"}}"#).unwrap();
    let old = stored(&dir);
    assert!(parse_list(&old["10"]).is_empty());
    assert!(crate::library::achievement_list(&old["10"]).is_empty());
    run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    let doc = stored(&dir);
    assert_eq!(parse_list(&doc["10"]).len(), 3, "an old entry fetched today still gets its list");
    assert_eq!(doc["10"]["history"].as_array().map(Vec::len), Some(2));
    assert!(doc.get("99").is_some(), "entries for games not in this run are left alone");
}

#[test]
fn games_are_asked_about_in_playtime_order_and_progress_counts_them() {
    let (stub, dir) = (steam(), tmp("order"));
    let events = RefCell::new(vec![]);
    run_at(&stub, &dir, &Gate::default(), day(0), &|p| events.borrow_mut().push(p.text));
    let asked: Vec<String> = stub.requests().iter().filter(|r| r.contains("GetPlayer")).map(|r| id_in(r)).collect();
    assert_eq!(asked, ["10", "20", "30", "40"]);
    assert_eq!(events.borrow().iter().map(String::as_str).collect::<Vec<_>>(), ["Achievements 1 of 4", "Achievements 2 of 4", "Achievements 3 of 4", "Achievements 4 of 4", "Rarity 1 of 2", "Rarity 2 of 2", "Achievements 1 of 2", "Achievements 2 of 2"]);
}

#[test]
fn bad_percentage_bodies_are_failures_not_data() {
    assert!(parse_percents(&json!({"nope": 1})).is_empty());
    assert_eq!(parse_percents(&json!({"achievementpercentages":{"achievements":[{"name":"A","percent":"x"},{"name":"B","percent":1.5}]}})).len(), 1);
}

/// Steam as `steam()` answers until `mode` names something else for the player calls.
fn steam_in_mode(mode: std::sync::Arc<std::sync::Mutex<&'static str>>) -> Stub {
    serve(move |target| {
        let appid = id_in(target);
        let mode = *mode.lock().unwrap();
        if target.contains("GetPlayerAchievements") {
            return match (mode, appid.as_str()) {
                ("html", _) => (200, "<html>Sign in to the hotel wifi</html>".into()),
                ("html400", _) => (400, "<html>Bad gateway page</html>".into()),
                ("json_without_stats", _) => (200, "{}".into()),
                ("delisted", _) => (400, r#"{"playerstats":{"error":"Requested app has no stats","success":false}}"#.into()),
                ("server", _) => (503, String::new()),
                (_, "10") => (200, r#"{"playerstats":{"success":true,"achievements":[{"apiname":"A","achieved":1},{"apiname":"B","achieved":0},{"apiname":"C","achieved":1}]}}"#.into()),
                _ => (400, r#"{"playerstats":{"error":"Requested app has no stats","success":false}}"#.into()),
            };
        }
        match (mode, appid.as_str()) {
            ("empty_percentages", _) => (200, r#"{"achievementpercentages":{"achievements":[]}}"#.into()),
            ("partial_percentages", "10") => (200, r#"{"achievementpercentages":{"achievements":[{"name":"A","percent":70.0}]}}"#.into()),
            (_, "10") => (200, r#"{"achievementpercentages":{"achievements":[{"name":"A","percent":61.5},{"name":"B","percent":"12.25"},{"name":"C","percent":2.5}]}}"#.into()),
            _ => (500, "{}".into()),
        }
    })
}

fn only_game_10() -> HashMap<String, OwnedGame> {
    [("10".to_string(), game(500))].into()
}

fn run_with(stub: &Stub, dir: &Path, today: NaiveDate) -> StatsOutcome {
    let net = net(stub);
    let run = StatsRun { net: &net, key: KEY, steam_id: "7656", gate: &Gate::default(), progress: &|_| {}, today, limit: None, verified: false };
    fetch_steam_stats(&run, dir, &only_game_10()).unwrap()
}

#[test]
fn an_unreadable_or_failed_answer_never_overwrites_stored_achievements() {
    for mode in ["html", "html400", "json_without_stats", "server"] {
        let mode_cell = std::sync::Arc::new(std::sync::Mutex::new("normal"));
        let stub = steam_in_mode(mode_cell.clone());
        let dir = tmp("keep");
        run_with(&stub, &dir, day(0));
        assert_eq!(stored(&dir)["10"]["total"], 3);
        *mode_cell.lock().unwrap() = mode;
        let out = run_with(&stub, &dir, day(1));
        let entry = &stored(&dir)["10"];
        assert_eq!((entry["unlocked"].clone(), entry["total"].clone()), (json!(2), json!(3)), "{mode}: the 3 achievements stay");
        assert_eq!(entry["fetched_at"], "2026-10-14", "{mode}: still stale, so it is asked again");
        assert_eq!(parse_list(entry).len(), 3);
        assert_eq!((out.none, out.failed), (0, 1), "{mode}");
        *mode_cell.lock().unwrap() = "normal";
        run_with(&stub, &dir, day(2));
        assert_eq!(stored(&dir)["10"]["fetched_at"], "2026-10-16", "{mode}: and it is asked again next time");
    }
}

#[test]
fn a_game_without_stored_data_that_gets_an_unreadable_answer_stores_nothing_fresh() {
    let mode = std::sync::Arc::new(std::sync::Mutex::new("html"));
    let stub = steam_in_mode(mode.clone());
    let dir = tmp("html_first");
    let out = run_with(&stub, &dir, day(0));
    assert_eq!((out.none, out.failed), (0, 1));
    assert!(stored(&dir).get("10").is_none(), "no 'none for 30 days' entry from a captive portal");
}

#[test]
fn an_answer_over_8_mb_is_a_failure_that_keeps_stored_achievements() {
    let dir = tmp("over_cap");
    run_with(&steam_in_mode(std::sync::Arc::new(std::sync::Mutex::new("normal"))), &dir, day(0));
    let huge = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(vec![b' '; crate::bounded::PAGE as usize + 1], "application/json"));
    let out = run_with(&huge, &dir, day(1));
    assert_eq!((out.none, out.failed), (0, 1));
    let entry = &stored(&dir)["10"];
    assert_eq!((entry["unlocked"].clone(), entry["total"].clone(), entry["fetched_at"].clone()), (json!(2), json!(3), json!("2026-10-14")));
}

#[test]
fn a_none_answer_replaces_stored_achievements_only_when_confirmed_twice() {
    let mode = std::sync::Arc::new(std::sync::Mutex::new("normal"));
    let stub = steam_in_mode(mode.clone());
    let dir = tmp("delisted");
    run_with(&stub, &dir, day(0));
    *mode.lock().unwrap() = "delisted";
    run_with(&stub, &dir, day(1));
    let entry = stored(&dir)["10"].clone();
    assert_eq!((entry["total"].clone(), entry["none_seen"].clone(), entry["fetched_at"].clone()), (json!(3), json!(1), json!("2026-10-14")), "once is not enough, and it is asked again");
    run_with(&stub, &dir, day(2));
    let entry = stored(&dir)["10"].clone();
    assert!(entry["total"].is_null() && entry["status"] == "none", "{entry}");
    assert_eq!(entry["fetched_at"], "2026-10-16");
}

#[test]
fn a_good_answer_between_two_none_answers_clears_the_first_one() {
    let mode = std::sync::Arc::new(std::sync::Mutex::new("normal"));
    let stub = steam_in_mode(mode.clone());
    let dir = tmp("flap");
    run_with(&stub, &dir, day(0));
    *mode.lock().unwrap() = "delisted";
    run_with(&stub, &dir, day(1));
    *mode.lock().unwrap() = "normal";
    run_with(&stub, &dir, day(2));
    assert!(stored(&dir)["10"].get("none_seen").is_none());
    *mode.lock().unwrap() = "delisted";
    run_with(&stub, &dir, day(3));
    assert_eq!(stored(&dir)["10"]["total"], 3, "the count started again");
}

#[test]
fn an_empty_or_partial_percentage_answer_does_not_erase_stored_rarity() {
    let mode = std::sync::Arc::new(std::sync::Mutex::new("normal"));
    let stub = steam_in_mode(mode.clone());
    let dir = tmp("rarity_keep");
    run_with(&stub, &dir, day(0));
    *mode.lock().unwrap() = "empty_percentages";
    let out = run_with(&stub, &dir, day(31));
    let entry = &stored(&dir)["10"];
    assert_eq!(parse_list(entry).iter().map(|a| a.percent).collect::<Vec<_>>(), [Some(61.5), Some(12.25), Some(2.5)]);
    assert_eq!((entry["percent_fetched_at"].clone(), out.rarity_filled, out.rarity_failed), (json!("2026-10-14"), 0, 1), "left stale so it is asked again");
    *mode.lock().unwrap() = "partial_percentages";
    run_with(&stub, &dir, day(32));
    let after = parse_list(&stored(&dir)["10"]).iter().map(|a| a.percent).collect::<Vec<_>>();
    assert_eq!(after, [Some(70.0), Some(12.25), Some(2.5)], "only what was answered changes");
}

fn forbidden_page() -> (u16, String) {
    (403, "<html><head><title>Forbidden</title></head><body><h1>Forbidden</h1>Access is denied. Retrying will not help. Please verify your <pre>key=</pre> parameter.</body></html>".into())
}

#[test]
fn a_rejected_key_ends_the_pass_after_a_few_refusals_and_marks_no_game_private() {
    let (dir, stub) = (tmp("badkey"), serve(|_| forbidden_page()));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert_eq!(out.aborted.as_deref(), Some("Steam didn't accept this key. Copy the whole key and paste it again."));
    assert_eq!((out.private, out.checked, out.none), (0, 0, 0));
    assert_eq!(stub.count("GetPlayerAchievements"), KEY_REFUSALS, "a few refused requests are enough");
    assert!(!dir.join("achievements.json").exists(), "nothing was recorded as private");
    assert!(!format!("{out:?}").contains(KEY));
}

#[test]
fn a_private_profile_still_reads_as_private_when_every_game_says_so() {
    let (dir, stub) = (tmp("allprivate"), serve(|_| (403, r#"{"playerstats":{"error":"Profile is not public","success":false}}"#.into())));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert!(out.aborted.is_none());
    assert_eq!((out.private, out.failed), (4, 0));
}

#[test]
fn a_bare_refusal_after_answers_have_come_in_is_that_one_game_being_private() {
    let (dir, stub) = (tmp("onebare"), serve(|t| if id_in(t) == "20" { forbidden_page() } else if t.contains("GetPlayerAchievements") { (200, r#"{"playerstats":{"achievements":[{"apiname":"A","achieved":1}]}}"#.into()) } else { (500, "{}".into()) }));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert!(out.aborted.is_none());
    assert_eq!((out.checked, out.private), (3, 1));
    assert_eq!(stored(&dir)["20"]["status"], "private");
}

#[test]
fn bare_refusals_before_the_first_answer_are_private_games_once_something_answers() {
    let (dir, stub) = (tmp("lateanswer"), serve(|t| if matches!(id_in(t).as_str(), "10" | "20") { forbidden_page() } else if t.contains("GetPlayerAchievements") { (200, r#"{"playerstats":{"achievements":[{"apiname":"A","achieved":1}]}}"#.into()) } else { (500, "{}".into()) }));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert!(out.aborted.is_none());
    assert_eq!((out.checked, out.private), (2, 2));
    assert_eq!((stored(&dir)["10"]["status"].as_str(), stored(&dir)["20"]["status"].as_str()), (Some("private"), Some("private")));
}

#[test]
fn a_bare_refusal_with_a_key_the_sync_already_verified_is_that_game_being_private() {
    let (dir, stub) = (tmp("verified"), serve(|_| forbidden_page()));
    let net = net(&stub);
    let run = StatsRun { net: &net, key: KEY, steam_id: "7656", gate: &Gate::default(), progress: &|_| {}, today: day(0), limit: None, verified: true };
    let out = fetch_steam_stats(&run, &dir, &only_game_10()).unwrap();
    assert!(out.aborted.is_none(), "{:?}", out.aborted);
    assert_eq!((out.private, out.failed), (1, 0));
    assert_eq!(stored(&dir)["10"]["status"], "private");
}

#[test]
fn a_single_refused_game_with_no_answers_reads_as_a_rejected_key_not_a_private_game() {
    let (dir, stub) = (tmp("onerefused"), serve(|_| forbidden_page()));
    let net = net(&stub);
    let run = StatsRun { net: &net, key: KEY, steam_id: "7656", gate: &Gate::default(), progress: &|_| {}, today: day(0), limit: None, verified: false };
    let out = fetch_steam_stats(&run, &dir, &only_game_10()).unwrap();
    assert_eq!(out.aborted.as_deref(), Some("Steam didn't accept this key. Copy the whole key and paste it again."));
    assert_eq!((out.private, out.checked, out.none), (0, 0, 0));
    assert!(!dir.join("achievements.json").exists(), "the game stays unsettled and is asked again next pass");
}

#[test]
fn refusals_followed_only_by_failures_never_settle_the_held_games_as_private() {
    let (dir, stub) = (tmp("refusedthenfailed"), serve(|t| if matches!(id_in(t).as_str(), "10" | "20") { forbidden_page() } else { (500, "{}".into()) }));
    let out = run_at(&stub, &dir, &Gate::default(), day(0), &|_| {});
    assert_eq!((out.private, out.checked, out.none), (0, 0, 0));
    assert!(out.aborted.is_some());
    assert!(!dir.join("achievements.json").exists() || stored(&dir).as_object().unwrap().is_empty());
}

const T_A: i64 = 1790856000;
const T_C: i64 = 1791633600;
const T_D: i64 = 1789905600;

/// Game 10 with four achievements, three unlocked at known times; its schema answers per `mode`.
fn named(mode: std::sync::Arc<std::sync::Mutex<&'static str>>) -> Stub {
    serve(move |target| {
        let mode = *mode.lock().unwrap();
        if target.contains("GetPlayerAchievements") {
            let body = format!(
                r#"{{"playerstats":{{"achievements":[{{"apiname":"A","achieved":1,"unlocktime":{T_A}}},{{"apiname":"B","achieved":0,"unlocktime":0}},{{"apiname":"C","achieved":1,"unlocktime":{T_C}}},{{"apiname":"D","achieved":1,"unlocktime":{T_D}}}]}}}}"#
            );
            let body = if mode == "no_times" { body.replace("\"unlocktime\"", "\"x\"") } else { body };
            return (200, body);
        }
        if target.contains("GetSchemaForGame") {
            return match mode {
                "down" => (503, String::new()),
                "empty" => (200, r#"{"game":{"gameName":"x"}}"#.into()),
                "partial" => (200, r#"{"game":{"availableGameStats":{"achievements":[{"name":"A","displayName":"Renamed","description":""}]}}}"#.into()),
                _ => (200, r#"{"game":{"availableGameStats":{"achievements":[{"name":"A","displayName":"First Blood","description":"Win once"},{"name":"B","displayName":"Hidden","description":""},{"name":"C","displayName":"Third","description":"Win thrice"},{"name":"D","displayName":"Second","description":"Win twice"}]}}}"#.into()),
            };
        }
        (200, r#"{"achievementpercentages":{"achievements":[{"name":"A","percent":61.5},{"name":"B","percent":12.0},{"name":"C","percent":2.5},{"name":"D","percent":9.0}]}}"#.into())
    })
}

fn mode(m: &'static str) -> std::sync::Arc<std::sync::Mutex<&'static str>> {
    std::sync::Arc::new(std::sync::Mutex::new(m))
}

fn on(t: i64) -> Option<NaiveDate> {
    chrono::Local.timestamp_opt(t, 0).single().map(|d| d.date_naive())
}

#[test]
fn names_and_unlock_dates_are_stored_beside_the_percentages() {
    let (stub, dir) = (named(mode("ok")), tmp("names"));
    let out = run_with(&stub, &dir, day(0));
    assert_eq!((out.names_filled, out.names_failed), (1, 0));
    let list = parse_list(&stored(&dir)["10"]);
    assert_eq!(
        list.iter().map(|a| (a.name.as_deref(), a.unlocked_on, a.percent)).collect::<Vec<_>>(),
        vec![(Some("First Blood"), on(T_A), Some(61.5)), (Some("Hidden"), None, Some(12.0)), (Some("Third"), on(T_C), Some(2.5)), (Some("Second"), on(T_D), Some(9.0))]
    );
    assert_eq!(stored(&dir)["10"]["names_fetched_at"], "2026-10-14");
    assert_eq!(stored(&dir)["10"]["list"][0]["description"], "Win once");
    assert!(stored(&dir)["10"]["list"][1]["description"].is_null(), "an empty description is not data");
}

#[test]
fn names_are_cached_for_a_long_time_and_asked_again_after_it() {
    let (stub, dir) = (named(mode("ok")), tmp("names_ttl"));
    run_with(&stub, &dir, day(0));
    let asked = || stub.requests().iter().filter(|r| r.contains("GetSchemaForGame")).count();
    assert_eq!(asked(), 1);
    run_with(&stub, &dir, day(30));
    run_with(&stub, &dir, day(89));
    assert_eq!(asked(), 1, "daily player refreshes keep the cached names");
    assert!(parse_list(&stored(&dir)["10"]).iter().all(|a| a.name.is_some()));
    run_with(&stub, &dir, day(90));
    assert_eq!(asked(), 2);
}

#[test]
fn a_failed_or_partial_schema_keeps_the_old_names() {
    let m = mode("ok");
    let stub = named(m.clone());
    let dir = tmp("names_keep");
    run_with(&stub, &dir, day(0));
    for bad in ["down", "empty"] {
        *m.lock().unwrap() = bad;
        let out = run_with(&stub, &dir, day(90));
        let entry = &stored(&dir)["10"];
        assert_eq!((out.names_filled, out.names_failed), (0, 1), "{bad}");
        assert_eq!(entry["names_fetched_at"], "2026-10-14", "{bad}: left stale so it is asked again");
        assert_eq!(parse_list(entry).iter().map(|a| a.name.clone().unwrap()).collect::<Vec<_>>(), ["First Blood", "Hidden", "Third", "Second"], "{bad}");
    }
    *m.lock().unwrap() = "partial";
    run_with(&stub, &dir, day(91));
    let names: Vec<_> = parse_list(&stored(&dir)["10"]).iter().map(|a| a.name.clone().unwrap()).collect();
    assert_eq!(names, ["Renamed", "Hidden", "Third", "Second"], "only what the schema names changes");
}

#[test]
fn a_schema_failure_on_a_first_fetch_leaves_the_names_empty_but_the_rest_whole() {
    let (stub, dir) = (named(mode("down")), tmp("names_none"));
    run_with(&stub, &dir, day(0));
    let list = parse_list(&stored(&dir)["10"]);
    assert_eq!((list.len(), list.iter().filter(|a| a.name.is_some()).count(), list[0].percent), (4, 0, Some(61.5)));
    assert_eq!(list[0].unlocked_on, on(T_A), "dates do not wait for names");
    assert!(stored(&dir)["10"]["names_fetched_at"].is_null());
}

#[test]
fn an_old_cache_without_names_reads_and_fills_in_on_the_next_refresh() {
    let (stub, dir) = (named(mode("ok")), tmp("names_old"));
    std::fs::write(
        dir.join("achievements.json"),
        r#"{"10":{"unlocked":3,"total":4,"fetched_at":"2026-10-01","percent_fetched_at":"2026-10-01","list":[{"id":"A","unlocked":true,"percent":61.5},{"id":"B","unlocked":false,"percent":12.0}]}}"#,
    )
    .unwrap();
    let old = parse_list(&stored(&dir)["10"]);
    assert_eq!((old.len(), old[0].name.clone(), old[0].unlocked_on), (2, None, None));
    assert_eq!(crate::library::achievement_list(&stored(&dir)["10"])[0].name, None);
    run_with(&stub, &dir, day(0));
    let list = parse_list(&stored(&dir)["10"]);
    assert_eq!((list.len(), list[0].name.as_deref(), list[0].unlocked_on), (4, Some("First Blood"), on(T_A)));
}

#[test]
fn an_unlock_without_a_time_keeps_the_date_it_had() {
    let m = mode("ok");
    let stub = named(m.clone());
    let dir = tmp("names_dates");
    run_with(&stub, &dir, day(0));
    *m.lock().unwrap() = "no_times";
    run_with(&stub, &dir, day(1));
    let list = parse_list(&stored(&dir)["10"]);
    assert_eq!(list.iter().map(|a| a.unlocked_on).collect::<Vec<_>>(), [on(T_A), None, on(T_C), on(T_D)]);
}

#[test]
fn the_card_gets_the_three_newest_unlocks_with_names_and_dates() {
    let (stub, dir) = (named(mode("ok")), tmp("names_card"));
    run_with(&stub, &dir, day(0));
    let list = crate::library::achievement_list(&stored(&dir)["10"]);
    let mut dated: Vec<_> = list.iter().filter(|a| a.unlocked).collect();
    dated.sort_by_key(|a| std::cmp::Reverse(a.unlocked_on));
    assert_eq!(dated.iter().map(|a| a.name.as_deref().unwrap()).collect::<Vec<_>>(), ["Third", "First Blood", "Second"]);
}
