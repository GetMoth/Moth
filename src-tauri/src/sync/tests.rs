use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::stub_http::{serve, serve_raw, Answer, Stub};

pub(super) const KEY: &str = "KEYSECRET0123456789ABCDEF012345";
pub(super) const STEAM_ID: &str = "76561190000000000";

pub(super) struct World {
    pub(super) repo: PathBuf,
    pub(super) data: PathBuf,
}

pub(super) fn world() -> World {
    let root = std::env::temp_dir().join(format!("moth_sync_{}", uuid::Uuid::new_v4()));
    let (repo, data) = (root.join("repo"), root.join("data"));
    std::fs::create_dir_all(&data).unwrap();
    let config = serde_json::json!({"steam_id": STEAM_ID, "lookup_limit_per_run": 0, "achievements_limit_per_run": 100});
    std::fs::create_dir_all(repo.join("files")).unwrap();
    crate::json_io::write_json(&crate::paths::config_path(&repo), &config).unwrap();
    crate::secrets::save(&crate::steam_setup::key_path(&data), KEY.as_bytes()).unwrap();
    World { repo, data }
}

fn id_in(target: &str) -> String {
    target.split(['?', '&']).find_map(|p| p.strip_prefix("appid=").or_else(|| p.strip_prefix("gameid="))).unwrap_or_default().to_string()
}

/// Owns 10 (achievements), 20 (private profile) and 30 (no stats).
pub(super) fn steam() -> Stub {
    serve(steam_answer)
}

pub(super) fn steam_answer(target: &str) -> (u16, String) {
    if target.contains("GetOwnedGames") {
        return (200, r#"{"response":{"games":[{"appid":10,"name":"Ten","playtime_forever":500},{"appid":20,"name":"Twenty","playtime_forever":400},{"appid":30,"name":"Thirty","playtime_forever":300}]}}"#.into());
    }
    if target.contains("GetPlayerSummaries") {
        return (200, r#"{"response":{"players":[]}}"#.into());
    }
    let appid = id_in(target);
    if target.contains("GetPlayerAchievements") {
        return match appid.as_str() {
            "10" => (200, r#"{"playerstats":{"achievements":[{"apiname":"A","achieved":1},{"apiname":"B","achieved":0}]}}"#.into()),
            "20" => (403, "{}".into()),
            _ => (400, r#"{"playerstats":{"error":"Requested app has no stats","success":false}}"#.into()),
        };
    }
    (200, r#"{"achievementpercentages":{"achievements":[{"name":"A","percent":4.0},{"name":"B","percent":40.0}]}}"#.into())
}

fn net(base: &str) -> SteamNet {
    SteamNet { base: base.into(), community: base.into(), delay: Duration::ZERO, timeout: Duration::from_secs(5) }
}

/// A sync as this build runs it: a Steam linked without a key is read from its public profile only while `STEAM_PROFILE_SHIPPED`
/// is on (off since 2026-12-05).
pub(super) fn sync(w: &World, base: &str, gate: &Gate, scope: Option<Store>, on: &dyn Fn(SyncProgress)) -> Result<SyncSummary, String> {
    sync_with(w, base, gate, scope, on, moth_core::steam_openid::STEAM_PROFILE_SHIPPED)
}

/// A sync with the profile route forced on, whatever the build says.
fn sync_keyless(w: &World, base: &str, gate: &Gate, scope: Option<Store>, on: &dyn Fn(SyncProgress)) -> Result<SyncSummary, String> {
    sync_with(w, base, gate, scope, on, true)
}

fn sync_with(w: &World, base: &str, gate: &Gate, scope: Option<Store>, on: &dyn Fn(SyncProgress), keyless_steam: bool) -> Result<SyncSummary, String> {
    let net = net(base);
    let connectors = crate::key_http::ConnectorNet { itch: base.into(), xbox: base.into(), timeout: Duration::from_secs(5) };
    run(&SyncEnv { repo_root: &w.repo, data_dir: &w.data, net: &net, connectors: &connectors, gate, keyless_steam, read_this_pc: false }, scope, on)
}

pub(super) fn owned(w: &World) -> Vec<String> {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let mut ids: Vec<String> = repo::load_owned_games(&conn, STEAM_ID).unwrap().into_keys().collect();
    ids.sort();
    ids
}

pub(super) fn sync_state(w: &World) -> HashMap<String, crate::sync_state::StoreSync> {
    crate::sync_state::load(&crate::db::open(&w.data.join("moth.sqlite3")).unwrap()).unwrap()
}

#[test]
fn a_steam_sync_stores_games_and_rarity_and_reports_progress_in_order() {
    let (w, stub) = (world(), steam());
    let events = RefCell::new(vec![]);
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|p| events.borrow_mut().push((p.phase, p.text, p.done, p.store))).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!((s.counts.games, s.counts.games_added, s.counts.rarity_filled, s.counts.achievements_private, s.counts.achievements_none), (3, 3, 1, 1, 1));
    assert_eq!(s.notes, vec!["1 game has private achievements"]);
    assert_eq!(s.toast, "Steam refreshed: 3 games, 3 new · rarity for 1 game");
    assert_eq!(owned(&w), ["10", "20", "30"]);
    let phases: Vec<SyncPhase> = events.borrow().iter().map(|(p, ..)| *p).collect();
    assert_eq!(phases, [SyncPhase::Library, SyncPhase::Library, SyncPhase::Achievements, SyncPhase::Achievements, SyncPhase::Achievements, SyncPhase::Rarity, SyncPhase::Achievements]);
    assert_eq!((events.borrow()[1].2, events.borrow()[1].3.as_str()), (3, "steam"), "the games read are told once the store answered");
    assert_eq!(events.borrow().last().map(|e| e.1.as_str()), Some("Achievements 1 of 1"));
    let doc = crate::json_io::read_json(&w.data.join("achievements.json")).unwrap();
    assert_eq!(crate::steam_stats::parse_list(&doc["10"])[0].percent, Some(4.0));
    let state = &sync_state(&w)["steam"];
    assert!(state.last_sync_at.is_some() && state.last_error.is_none());
}

#[test]
fn a_per_store_sync_touches_only_its_store() {
    let (w, stub) = (world(), steam());
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let kept: HashMap<String, OwnedGame> = [("gog:1".to_string(), OwnedGame { name: "Kept".into(), playtime_minutes: 0, installed: None })].into();
    repo::replace_owned_games(&{ conn }, STEAM_ID, &kept).unwrap();

    sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(owned(&w), ["10", "20", "30", "gog:1"], "the GOG row survives a Steam sync");

    let before = stub.requests().len();
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Gog), &|_| {}).unwrap();
    assert_eq!((s.outcome, stub.requests().len()), (SyncOutcome::Done, before), "a GOG sync (not connected) makes no Steam call");
    assert_eq!(owned(&w), ["10", "20", "30", "gog:1"]);
    assert!(!sync_state(&w).contains_key("gog"), "a store that was not read records nothing");
}

#[test]
fn a_local_sync_needs_no_network_and_records_itself() {
    let (w, stub) = (world(), steam());
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Local), &|_| {}).unwrap();
    assert_eq!((s.outcome, stub.requests().len()), (SyncOutcome::Done, 0));
    assert!(sync_state(&w)["local"].last_sync_at.is_some());
}

#[test]
fn cancel_keeps_what_was_fetched_and_the_next_sync_resumes() {
    let (w, stub) = (world(), steam());
    let control = SyncControl::default();
    let gate = control.gate(&Wiping::default());
    let _guard = control.begin("steam").unwrap();
    let s = sync(&w, &stub.base, &gate, Some(Store::Steam), &|p| {
        if p.phase == SyncPhase::Achievements && p.done == 1 {
            control.cancel();
        }
    })
    .unwrap();
    assert_eq!(s.outcome, SyncOutcome::Cancelled);
    assert!(s.toast.starts_with("Refresh stopped."));
    assert_eq!(owned(&w), ["10", "20", "30"], "the library was already saved");
    assert!(!sync_state(&w).contains_key("steam"), "a stopped sync is not recorded as a sync");
    let doc = crate::json_io::read_json(&w.data.join("achievements.json")).unwrap();
    assert!(doc.get("10").is_some() && doc.get("20").is_none());

    drop(_guard);
    let before = stub.count("GetPlayerAchievements");
    let again = sync(&w, &stub.base, &control.gate(&Wiping::default()), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(again.outcome, SyncOutcome::Done);
    assert_eq!(stub.count("GetPlayerAchievements") - before, 2, "only the games not yet fetched");
    assert_eq!(again.counts.rarity_filled, 1);
}

#[test]
fn a_second_sync_is_refused_while_one_runs() {
    let control = SyncControl::default();
    let first = control.begin("all").unwrap();
    assert!(control.begin("steam").is_none());
    let refused = already_running(Lang::English, "steam");
    assert_eq!((refused.outcome, refused.toast.as_str()), (SyncOutcome::AlreadyRunning, "A refresh is already running."));
    drop(first);
    assert!(control.begin("steam").is_some());
}

#[test]
fn a_wipe_refuses_the_sync_and_nothing_is_asked_or_written() {
    let (w, stub) = (world(), steam());
    let wiping = Wiping::default();
    wiping.begin();
    let err = sync(&w, &stub.base, &SyncControl::default().gate(&wiping), None, &|_| {}).unwrap_err();
    assert!(err.contains("deleting its data"), "{err}");
    assert!(stub.requests().is_empty() && !w.data.join("moth.sqlite3").exists());
}

#[test]
fn a_down_steam_gives_a_key_free_error_and_marks_the_chip() {
    let w = world();
    let err = sync(&w, "http://127.0.0.1:1", &Gate::default(), Some(Store::Steam), &|_| {}).unwrap_err();
    assert!(!err.contains(KEY) && !err.contains("key="), "{err}");
    let state = &sync_state(&w)["steam"];
    let stored = state.last_error.clone().unwrap();
    assert!(!stored.contains(KEY) && !stored.contains("key="), "{stored}");
    assert!(state.last_sync_at.is_none());
}

#[test]
fn a_full_sync_with_steam_down_finishes_with_a_failure_line() {
    let w = world();
    let s = sync(&w, "http://127.0.0.1:1", &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!(s.failures.len(), 1);
    assert!(s.failures[0].starts_with("Steam: ") && !s.failures[0].contains(KEY), "{:?}", s.failures);
    assert!(s.toast.ends_with("1 failed"));
}

#[test]
fn only_known_stores_can_be_synced() {
    let scope = |id: &str| serde_json::from_value::<SyncScope>(serde_json::json!(id)).map(SyncScope::store);
    assert_eq!(scope("all").unwrap(), None);
    assert_eq!(scope("hoyoverse").unwrap(), Some(Store::Local));
    assert_eq!(scope("epic").unwrap(), Some(Store::Epic));
    assert_eq!((scope("xbox").unwrap(), scope("itch").unwrap()), (Some(Store::Xbox), Some(Store::Itch)));
    for refused in ["playstation", "battlenet", "../x", ""] {
        assert!(scope(refused).is_err(), "{refused}");
    }
}

#[test]
fn steam_without_keys_is_a_plain_message() {
    let w = world();
    crate::json_io::write_json(&crate::paths::config_path(&w.repo), &serde_json::json!({})).unwrap();
    assert_eq!(sync(&w, "http://127.0.0.1:1", &Gate::default(), Some(Store::Steam), &|_| {}).unwrap_err(), "Steam isn't connected yet.");
}

#[test]
fn the_steam_lookup_limit_throttles_steam_art_but_not_epic_art() {
    let w = world();
    let write = |config: serde_json::Value| crate::json_io::write_json(&crate::paths::config_path(&w.repo), &config).unwrap();
    write(serde_json::json!({"lookup_limit_per_run": 60}));
    let c = read_config(&w.repo, &w.data, &crate::db::open(&w.data.join("moth.sqlite3")).unwrap()).unwrap();
    assert_eq!((c.art, c.epic_art), (Some(60), None));
    write(serde_json::json!({"lookup_limit_per_run": 60, "art_limit_per_run": 20}));
    let c = read_config(&w.repo, &w.data, &crate::db::open(&w.data.join("moth.sqlite3")).unwrap()).unwrap();
    assert_eq!((c.art, c.epic_art), (Some(20), Some(20)));
}

#[test]
fn a_gog_or_epic_only_user_syncs_under_their_own_bucket_and_steam_says_what_is_missing() {
    let account = |id, scope, cloud, key| library_account(id, scope, cloud, key);
    assert_eq!(account(None, Some(Store::Gog), true, false), Ok(Some(repo::CLOUD_BUCKET.to_string())));
    assert_eq!(account(None, Some(Store::Epic), true, false), Ok(Some(repo::CLOUD_BUCKET.to_string())));
    assert_eq!(account(None, None, true, false), Ok(Some(repo::CLOUD_BUCKET.to_string())));
    assert_eq!(account(Some("7656"), Some(Store::Gog), true, false), Ok(Some("7656".to_string())));
    assert_eq!(account(None, None, false, true), Ok(None), "a key store alone skips the Steam bucket");
    assert_eq!(account(None, Some(Store::Steam), false, false).unwrap_err(), "Steam isn't connected yet.");
    assert!(account(None, None, false, false).unwrap_err().contains("Nothing is connected"));
}

#[test]
fn a_single_gog_or_epic_sync_that_is_not_connected_is_a_plain_message() {
    let w = world();
    crate::json_io::write_json(&crate::paths::config_path(&w.repo), &serde_json::json!({})).unwrap();
    assert_eq!(sync(&w, "http://127.0.0.1:1", &Gate::default(), Some(Store::Gog), &|_| {}).unwrap_err(), "GOG isn't connected yet.");
    assert_eq!(sync(&w, "http://127.0.0.1:1", &Gate::default(), Some(Store::Epic), &|_| {}).unwrap_err(), "Epic isn't connected yet.");
}

#[test]
fn the_cloud_bucket_is_shown_without_steam_and_moves_under_the_steam_id_once_linked() {
    let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
    let game = OwnedGame { name: "G".into(), playtime_minutes: 5, installed: None };
    let conn = conn;
    repo::replace_owned_games(&conn, repo::CLOUD_BUCKET, &[("gog:1".to_string(), game.clone())].into()).unwrap();
    assert!(repo::shown_buckets(&conn, None).unwrap().contains(&repo::CLOUD_BUCKET.to_string()));
    repo::adopt_cloud_bucket(&conn, STEAM_ID).unwrap();
    assert!(repo::load_owned_games(&conn, repo::CLOUD_BUCKET).unwrap().is_empty());
    assert_eq!(repo::load_owned_games(&conn, STEAM_ID).unwrap().len(), 1);
    assert_eq!(repo::shown_buckets(&conn, Some(STEAM_ID)).unwrap(), vec![STEAM_ID.to_string()]);
}

fn keyless(w: &World) {
    crate::secrets::remove(&crate::steam_setup::key_path(&w.data)).unwrap();
    std::fs::write(crate::steam_setup::profile_marker(&w.data), format!("{STEAM_ID}\nMira")).unwrap();
}

const PUBLIC_ID: &str = "76561190000000000";

#[test]
fn a_steam_connected_without_a_key_reads_its_library_from_the_public_profile() {
    let w = world();
    keyless(&w);
    let body = "<gamesList><games><game><appID>10</appID><name>Ten</name><hoursOnRecord>2</hoursOnRecord></game><game><appID>20</appID><name>Twenty</name></game></games></gamesList>";
    let stub = serve(move |t| if t.starts_with(&format!("/profiles/{PUBLIC_ID}/games/")) { (200, body.to_string()) } else { (500, String::new()) });
    let s = sync_keyless(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(s.counts.games, 2);
    assert_eq!(owned(&w), ["10", "20"]);
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    assert_eq!(repo::load_owned_games(&conn, STEAM_ID).unwrap()["10"].playtime_minutes, 120);
    assert!(stub.requests().iter().all(|r| !r.contains("key=") && !r.contains("IPlayerService")), "no key and no Web API call");
}

#[test]
fn with_the_profile_route_off_a_steam_linked_without_a_key_is_not_read() {
    let w = world();
    keyless(&w);
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let kept: HashMap<String, OwnedGame> = [("10".to_string(), OwnedGame { name: "Kept".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, STEAM_ID, &kept).unwrap();
    }
    let stub = serve(|_| (200, "<gamesList><games><game><appID>20</appID><name>Twenty</name></game></games></gamesList>".to_string()));
    assert_eq!(sync_with(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}, false).unwrap_err(), "Steam isn't connected yet.");
    let _ = sync_with(&w, &stub.base, &Gate::default(), None, &|_| {}, false);
    assert!(stub.requests().iter().all(|r| !r.contains("/profiles/") && !r.contains("/id/")), "the public profile is not read: {:?}", stub.requests());
    assert_eq!(owned(&w), ["10"], "the games stay");
    assert!(sync_state(&w).get("steam").is_none_or(|s| s.last_error.is_none() && s.last_sync_at.is_none()), "nothing is recorded for a Steam that was not read");
    let linked = crate::settings::connections(&w.repo, &w.data);
    assert!(!linked.steam && linked.steam_needs_key, "this build reads a Steam linked by profile as needing a key");
    crate::secrets::save(&crate::steam_setup::key_path(&w.data), KEY.as_bytes()).unwrap();
    let with_key = crate::settings::connections(&w.repo, &w.data);
    assert!(with_key.steam && !with_key.steam_needs_key, "saving the key connects it again");
}

#[test]
fn a_private_public_profile_records_the_private_error_and_keeps_the_library() {
    let w = world();
    keyless(&w);
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let kept: HashMap<String, OwnedGame> = [("10".to_string(), OwnedGame { name: "Kept".into(), playtime_minutes: 0, installed: None })].into();
    repo::replace_owned_games(&conn, STEAM_ID, &kept).unwrap();
    let stub = serve_raw(|_| Answer { status: 302, body: vec![], content_type: "text/html", location: Some("/login/home".into()) });
    let _ = sync_keyless(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {});
    assert_eq!(owned(&w), ["10"]);
    assert_eq!(sync_state(&w)["steam"].last_error.as_deref(), Some(moth_core::steam_public::PRIVATE_ERROR));
}

#[test]
fn a_library_read_that_was_overtaken_by_an_unlink_writes_nothing() {
    let w = world();
    let db = w.data.join("moth.sqlite3");
    {
        let conn = crate::db::open(&db).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', ?2)", rusqlite::params![uuid, STEAM_ID]).unwrap();
    }
    let unlink_at = db.clone();
    let stub = serve(move |target| {
        if target.contains("GetOwnedGames") {
            crate::db::open(&unlink_at).unwrap().execute("DELETE FROM linked_accounts WHERE platform = 'steam'", []).unwrap();
        }
        steam_answer(target)
    });
    let control = SyncControl::default();
    let gate = control.gate(&Wiping::default());
    let _guard = control.begin("steam").unwrap();
    assert!(sync(&w, &stub.base, &gate, Some(Store::Steam), &|_| {}).unwrap_err().contains("changed during the refresh"));
    assert!(owned(&w).is_empty(), "the read belonged to the account that was unlinked while it ran");
}

fn seed_snapshot(w: &World, day: &str, games: &[(&str, i64)]) {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    repo::record_snapshot(&conn, STEAM_ID, day, &games.iter().map(|(a, m)| (a.to_string(), *m)).collect()).unwrap();
}

fn snapshots(w: &World) -> Vec<moth_core::domain::Snapshot> {
    repo::load_snapshots(&crate::db::open(&w.data.join("moth.sqlite3")).unwrap(), STEAM_ID).unwrap()
}

#[test]
fn a_library_read_that_failed_leaves_no_snapshot_and_a_private_profile_none_either() {
    let w = world();
    let _ = sync(&w, "http://127.0.0.1:1", &Gate::default(), None, &|_| {});
    assert!(snapshots(&w).is_empty(), "Steam was down: nothing was read, so nothing is recorded");

    seed_snapshot(&w, "2026-01-01", &[("10", 400)]);
    let _ = sync(&w, "http://127.0.0.1:1", &Gate::default(), None, &|_| {});
    assert_eq!(snapshots(&w).len(), 1, "a second failed read adds no copy of the old minutes");

    keyless(&w);
    let stub = serve_raw(|_| Answer { status: 302, body: vec![], content_type: "text/html", location: Some("/login/home".into()) });
    let _ = sync_keyless(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {});
    assert_eq!(snapshots(&w).len(), 1, "a private profile is not a read either");
}

#[test]
fn a_snapshot_lists_only_the_stores_that_were_read_and_the_planner_pairs_each_game_with_its_last_listing() {
    let w = world();
    let stub = steam();
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let kept: HashMap<String, OwnedGame> = [("gog:1".to_string(), OwnedGame { name: "Kept".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, STEAM_ID, &kept).unwrap();
    }
    seed_snapshot(&w, "2026-01-01", &[("10", 400), ("gog:1", 60)]);
    sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();

    let all = snapshots(&w);
    assert_eq!(all.len(), 2);
    let mut today: Vec<_> = all[1].games.keys().cloned().collect();
    today.sort();
    assert_eq!(today, ["10", "20", "30"], "GOG was not read, so today's snapshot does not repeat its saved minutes");
    assert_eq!(all[0].games.get("gog:1"), Some(&60));

    let offers = moth_core::planner::span_openings(&all, &[]);
    assert!(offers.iter().all(|o| o.appid != "gog:1"), "no span for a game nobody listed twice");
    let ten = offers.iter().find(|o| o.appid == "10").unwrap();
    assert_eq!((ten.span_start.as_str(), ten.untracked_minutes), ("2026-01-01", 100.0));
}

#[test]
fn a_public_profile_snapshot_lists_every_game_it_names_but_measures_none_without_hours() {
    let w = world();
    keyless(&w);
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let saved: HashMap<String, OwnedGame> = [("10".to_string(), OwnedGame { name: "Ten".into(), playtime_minutes: 500, installed: None }), ("20".to_string(), OwnedGame { name: "Twenty".into(), playtime_minutes: 0, installed: None })].into();
        repo::replace_owned_games(&conn, STEAM_ID, &saved).unwrap();
    }
    let body = "<gamesList><games><game><appID>10</appID><name>Ten</name></game><game><appID>20</appID><name>Twenty</name></game><game><appID>30</appID><name>Thirty</name></game></games></gamesList>";
    let stub = serve(move |t| if t.starts_with(&format!("/profiles/{PUBLIC_ID}/games/")) { (200, body.to_string()) } else { (500, String::new()) });
    sync_keyless(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    let mut listed: Vec<_> = snapshots(&w)[0].games.keys().cloned().collect();
    listed.sort();
    assert_eq!(listed, ["10", "20", "30"], "every game the answer names is listed");
    let snap = &snapshots(&w)[0];
    let measured: Vec<_> = ["10", "20", "30"].iter().map(|id| snap.read(id).measured).collect();
    assert_eq!(measured, [false, false, false], "a public answer without hours cannot tell 0 from hidden, so none of the three was measured");
}

#[test]
fn a_cut_short_public_list_does_not_list_the_saved_games_it_never_reached() {
    let w = world();
    keyless(&w);
    {
        let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
        let saved: HashMap<String, OwnedGame> = [("10".to_string(), OwnedGame { name: "Ten".into(), playtime_minutes: 0, installed: None }), ("20".to_string(), OwnedGame { name: "Twenty".into(), playtime_minutes: 0, installed: None })].into();
        repo::replace_owned_games(&conn, STEAM_ID, &saved).unwrap();
    }
    let body = "<gamesList><games><game><appID>10</appID><name>Ten</name><hoursOnRecord>1</hoursOnRecord></game>";
    let stub = serve(move |t| if t.starts_with(&format!("/profiles/{PUBLIC_ID}/games/")) { (200, body.to_string()) } else { (500, String::new()) });
    sync_keyless(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    let listed: Vec<_> = snapshots(&w)[0].games.keys().cloned().collect();
    assert_eq!(listed, ["10"], "game 20 sat past the cut and was never sent");
}

#[test]
fn an_unreadable_answer_skips_auto_sync_until_update_or_manual_retry() {
    use crate::store_unreadable::{mark, marked_in, marked_now};
    let w = world();
    let broken = serve(|target| if target.contains("GetOwnedGames") { (200, "<html>not a game list</html>".into()) } else { steam_answer(target) });
    let asked = |s: &Stub| s.requests().iter().filter(|r| r.contains("GetOwnedGames")).count();
    let err = sync(&w, &broken.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap_err();
    assert!(marked_now(&w.data, "steam"), "an UnreadableAnswer marks the store: {err}");
    let before = asked(&broken);
    let _ = sync(&w, &broken.base, &Gate::default(), None, &|_| {});
    assert_eq!(asked(&broken), before, "a full sync makes no call to a marked store in the same version");

    let good = steam();
    sync(&w, &good.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert!(asked(&good) > 0, "an explicit single-store Try again retries in the same version");
    assert!(!marked_now(&w.data, "steam"), "a good manual retry clears the mark");
    assert_eq!(sync_state(&w)["steam"].last_error, None);

    mark(&w.data, "steam", "0.0.1").unwrap();
    let good2 = steam();
    sync(&w, &good2.base, &Gate::default(), None, &|_| {}).unwrap();
    assert!(asked(&good2) > 0, "a mark from another version is ignored even in full sync");
    assert!(!marked_in(&w.data, "steam", "0.0.1") && !marked_now(&w.data, "steam"), "a good sync clears it");
}

#[test]
fn a_key_that_sees_no_games_still_takes_hours_and_new_games_from_steams_files() {
    let (w, stub) = (world(), serve(|_| (200, r#"{"response":{}}"#.into())));
    let mut conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let saved: HashMap<String, OwnedGame> = [
        ("10".to_string(), OwnedGame { name: "Ten".into(), playtime_minutes: 500, installed: None }),
        ("40".to_string(), OwnedGame { name: "Only the key saw it".into(), playtime_minutes: 5, installed: None }),
    ]
    .into();
    repo::replace_owned_games(&conn, STEAM_ID, &saved).unwrap();
    let local = [(10, "Ten", 700), (20, "Twenty", 30)].map(|(appid, name, minutes)| moth_core::installed::steam_local::LocalGame { appid, name: name.into(), minutes, last_played: None });
    let net = net(&stub.base);
    let connectors = crate::key_http::ConnectorNet { itch: stub.base.clone(), xbox: stub.base.clone(), timeout: Duration::from_secs(5) };
    let env = LibraryEnv { repo_root: &w.repo, data_dir: &w.data, net: &net, connectors: &connectors, steam: Some((KEY, STEAM_ID)), steam_public: None, steam_local: &local, steam_local_partial: false, heroic: &Default::default(), retry_unreadable: false, gate: &Gate::default() };
    let update = update_library(&mut conn, &env, STEAM_ID, Some(Store::Steam), None).unwrap();
    assert_eq!(update.failures.len(), 1, "the key's trouble is still reported");
    let rows = repo::load_owned_games(&conn, STEAM_ID).unwrap();
    assert_eq!((rows["10"].playtime_minutes, rows["20"].playtime_minutes, rows["40"].playtime_minutes), (700, 30, 5));
}

#[test]
fn a_shared_pcs_partial_read_keeps_the_games_already_saved() {
    let w = world();
    let mut conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    let saved: HashMap<String, OwnedGame> = [
        ("10".to_string(), OwnedGame { name: "Ten".into(), playtime_minutes: 500, installed: None }),
        ("40".to_string(), OwnedGame { name: "Queued, never played here".into(), playtime_minutes: 0, installed: None }),
    ]
    .into();
    repo::replace_owned_games(&conn, STEAM_ID, &saved).unwrap();
    let local = [(10, "Ten", 100), (20, "Twenty", 30)].map(|(appid, name, minutes)| moth_core::installed::steam_local::LocalGame { appid, name: name.into(), minutes, last_played: None });
    let net = net("http://127.0.0.1:9");
    let connectors = crate::key_http::ConnectorNet { itch: String::new(), xbox: String::new(), timeout: Duration::from_secs(5) };
    let env = LibraryEnv { repo_root: &w.repo, data_dir: &w.data, net: &net, connectors: &connectors, steam: None, steam_public: None, steam_local: &local, steam_local_partial: true, heroic: &Default::default(), retry_unreadable: false, gate: &Gate::default() };
    update_library(&mut conn, &env, STEAM_ID, Some(Store::Steam), None).unwrap();
    let rows = repo::load_owned_games(&conn, STEAM_ID).unwrap();
    assert_eq!((rows["10"].playtime_minutes, rows["20"].playtime_minutes, rows["40"].playtime_minutes), (500, 30, 0));
}

fn appinfo_v28(rows: &[(u32, &str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(0x0756_4428u32.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    for (id, kind, name) in rows {
        let mut data = vec![0u8; 60];
        data.extend(b"\0appinfo\0\0common\0");
        data.extend(format!("\u{1}type\0{kind}\0\u{1}name\0{name}\0").as_bytes());
        data.extend([8, 8, 8]);
        out.extend(id.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
    }
    out.extend(0u32.to_le_bytes());
    out
}

fn pc_env(home: &Path) -> crate::installed_scan::Env {
    crate::installed_scan::Env {
        paths: moth_core::installed::locations::PathEnv {
            os: moth_core::launch::Os::Linux,
            home: Some(home.to_string_lossy().into_owned()),
            vars: std::collections::BTreeMap::new(),
        },
        registry: Box::new(crate::installed_scan::NoRegistry),
        epic_wine_prefix: None,
        folders: vec![],
        launchers: Default::default(),
    }
}

fn sync_with_pc(w: &World, home: &Path, scope: Option<Store>) -> Result<SyncSummary, String> {
    let net = net("http://127.0.0.1:1");
    let connectors = crate::key_http::ConnectorNet { itch: "http://127.0.0.1:1".into(), xbox: "http://127.0.0.1:1".into(), timeout: Duration::from_secs(5) };
    let gate = Gate::default();
    let env = SyncEnv { repo_root: &w.repo, data_dir: &w.data, net: &net, connectors: &connectors, gate: &gate, keyless_steam: false, read_this_pc: false };
    run_with_pc(&env, Some(pc_env(home)), scope, &|_| {})
}

#[test]
fn a_single_store_refresh_uses_local_files_without_a_key_or_sign_in() {
    let local_steam_id = "76561198000000001";
    let home = std::env::temp_dir().join(format!("moth_sync_local_{}", uuid::Uuid::new_v4()));

    let steam_root = home.join(".local/share/Steam");
    std::fs::create_dir_all(steam_root.join("steamapps")).unwrap();
    std::fs::create_dir_all(steam_root.join("config")).unwrap();
    std::fs::write(steam_root.join("config/loginusers.vdf"), format!("\"users\" {{ \"{local_steam_id}\" {{ \"AccountName\" \"login\" \"PersonaName\" \"Mira\" \"Timestamp\" \"5\" }} }}")).unwrap();
    let cfg = steam_root.join("userdata/39734273/config");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join("localconfig.vdf"), r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "10" { "Playtime" "90" } } } } } }"#).unwrap();
    std::fs::create_dir_all(steam_root.join("appcache/librarycache/10")).unwrap();
    std::fs::write(steam_root.join("appcache/appinfo.vdf"), appinfo_v28(&[(10, "game", "Hades")])).unwrap();

    let w_steam = world();
    crate::secrets::remove(&crate::steam_setup::key_path(&w_steam.data)).unwrap();
    crate::json_io::write_json(&crate::paths::config_path(&w_steam.repo), &serde_json::json!({"lookup_limit_per_run": 0, "art_limit_per_run": 0})).unwrap();
    {
        let conn = crate::db::open(&w_steam.data.join("moth.sqlite3")).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', ?2)", rusqlite::params![uuid, local_steam_id]).unwrap();
    }
    let s = sync_with_pc(&w_steam, &home, Some(Store::Steam)).unwrap();
    assert_eq!((s.outcome, s.counts.games), (SyncOutcome::Done, 1));
    let conn = crate::db::open(&w_steam.data.join("moth.sqlite3")).unwrap();
    let rows = repo::load_owned_games(&conn, local_steam_id).unwrap();
    assert_eq!((rows["10"].name.as_str(), rows["10"].playtime_minutes), ("Hades", 90));
    assert!(sync_state(&w_steam)["steam"].last_sync_at.is_some());

    let heroic = home.join(".config/heroic/store_cache");
    std::fs::create_dir_all(&heroic).unwrap();
    std::fs::write(heroic.join("gog_library.json"), r#"{"games":[{"app_name":"11","title":"Witcher"}]}"#).unwrap();

    let w_cloud = world();
    crate::secrets::remove(&crate::steam_setup::key_path(&w_cloud.data)).unwrap();
    crate::json_io::write_json(&crate::paths::config_path(&w_cloud.repo), &serde_json::json!({"lookup_limit_per_run": 0, "art_limit_per_run": 0})).unwrap();

    assert_eq!(sync_with_pc(&w_cloud, &home, Some(Store::Epic)).unwrap_err(), "Epic isn't connected yet.");

    let g = sync_with_pc(&w_cloud, &home, Some(Store::Gog)).unwrap();
    assert_eq!((g.outcome, g.counts.games), (SyncOutcome::Done, 1));
    let conn = crate::db::open(&w_cloud.data.join("moth.sqlite3")).unwrap();
    assert_eq!(repo::load_owned_games(&conn, repo::CLOUD_BUCKET).unwrap()["gog:11"].name, "Witcher");
    assert!(sync_state(&w_cloud)["gog"].last_sync_at.is_some());

    std::fs::write(heroic.join("legendary_library.json"), r#"{"library":[{"app_name":"zz","title":"Fortnite"}]}"#).unwrap();
    let e = sync_with_pc(&w_cloud, &home, Some(Store::Epic)).unwrap();
    assert_eq!((e.outcome, e.counts.games), (SyncOutcome::Done, 1));
    let conn = crate::db::open(&w_cloud.data.join("moth.sqlite3")).unwrap();
    assert_eq!(repo::load_owned_games(&conn, repo::CLOUD_BUCKET).unwrap()["epic:zz"].name, "Fortnite");
    assert!(sync_state(&w_cloud)["epic"].last_sync_at.is_some());

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_disconnected_local_refresh_still_saves_and_a_turned_off_steam_says_so_without_a_key() {
    let home = std::env::temp_dir().join(format!("moth_sync_local_review_{}", uuid::Uuid::new_v4()));
    let heroic = home.join(".config/heroic/store_cache");
    std::fs::create_dir_all(&heroic).unwrap();
    std::fs::write(heroic.join("gog_library.json"), r#"{"games":[{"app_name":"11","title":"Witcher"}]}"#).unwrap();

    let w = world();
    crate::secrets::remove(&crate::steam_setup::key_path(&w.data)).unwrap();
    crate::json_io::write_json(&crate::paths::config_path(&w.repo), &serde_json::json!({"lookup_limit_per_run": 0, "art_limit_per_run": 0})).unwrap();

    crate::disconnect::bump_generation(&w.data, "gog");
    let g = sync_with_pc(&w, &home, Some(Store::Gog)).unwrap();
    assert_eq!((g.outcome, g.counts.games), (SyncOutcome::Done, 1));
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    assert_eq!(repo::load_owned_games(&conn, repo::CLOUD_BUCKET).unwrap()["gog:11"].name, "Witcher");

    let err = crate::updates::with_remote_off(&["steam"], || sync_with_pc(&w, &home, Some(Store::Steam))).unwrap_err();
    assert_eq!(err, moth_core::unofficial::turned_off_message(Lang::English, "Steam"));

    let _ = std::fs::remove_dir_all(&home);
}
