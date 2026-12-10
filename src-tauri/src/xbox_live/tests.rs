use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use chrono::TimeZone;

use super::*;
use crate::unofficial_connectors::Net;

const XUID: &str = "2533274800000000";

fn scratch() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-xboxlive-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 14, 12, 0, 0).unwrap()
}

/// Microsoft's token endpoint and Xbox Live's services, answering the shapes Game Radar, Playnite and
/// xbox-webapi-python read. `minutes` is Sea of Thieves' lifetime total; `xsts` replaces the XSTS answer.
fn xbox_stub(minutes: Arc<AtomicI64>, xsts: Option<(u16, &'static str)>) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            return (200, r#"{"token_type":"bearer","expires_in":3600,"scope":"XboxLive.signin offline_access","access_token":"MSA","refresh_token":"MSR2"}"#.into());
        }
        if t.starts_with("/user/") || t == "/user" {
            return (200, r#"{"IssueInstant":"2026-11-14T12:00:00Z","NotAfter":"2026-11-28T12:00:00Z","Token":"UT","DisplayClaims":{"xui":[{"uhs":"UHS"}]}}"#.into());
        }
        if t.starts_with("/xsts") {
            if let Some((status, body)) = xsts {
                return (status, body.into());
            }
            return (200, format!(r#"{{"NotAfter":"2026-11-15T04:00:00Z","Token":"XT","DisplayClaims":{{"xui":[{{"gtg":"MothTag","xid":"{XUID}","uhs":"UHS","agg":"Adult"}}]}}}}"#));
        }
        if t.starts_with(&format!("/titlehub/users/xuid({XUID})/titles/titlehistory/decoration/achievement,detail")) {
            return (200, r#"{"xuid":"2533274800000000","titles":[
                {"titleId":"1717113201","name":"Sea of Thieves","type":"Game","devices":["XboxSeries","PC"],
                 "achievement":{"currentAchievements":1,"totalAchievements":0,"currentGamerscore":10,"totalGamerscore":5000,"progressPercentage":1.0},
                 "titleHistory":{"lastTimePlayed":"2026-11-14T13:30:00.0000000Z"}},
                {"titleId":"327370029","name":"Netflix","type":"App","devices":["XboxSeries"],"titleHistory":{"lastTimePlayed":"2026-11-14T10:00:00Z"}}
            ]}"#
            .into());
        }
        if t.starts_with("/userstats/batch") {
            let m = minutes.load(Ordering::SeqCst);
            return (200, format!(r#"{{"statlistscollection":[{{"arrangebyfield":"xuid","arrangebyfieldid":"{XUID}","stats":[{{"xuid":"{XUID}","titleid":"1717113201","name":"MinutesPlayed","type":"Integer","value":"{m}"}}]}}]}}"#));
        }
        if t.starts_with(&format!("/achievements/users/xuid({XUID})/achievements?titleId=1717113201")) {
            return (200, r#"{"achievements":[
                {"id":"1","name":"Pirate Legend","progressState":"Achieved","progression":{"timeUnlocked":"2026-11-10T20:00:00Z"},"rarity":{"currentCategory":"Rare","currentPercentage":4.2}},
                {"id":"2","name":"Kraken","progressState":"NotStarted","rarity":{"currentPercentage":30.0}}
            ],"pagingInfo":{"continuationToken":null,"totalRecords":2}}"#
                .into());
        }
        (404, "{}".into())
    })
}

fn net(stub: &crate::stub_http::Stub) -> Net {
    let b = stub.base.clone();
    Net { psn_auth: b.clone(), psn_titles: format!("{b}/titles"), psn_trophy: None, nintendo_accounts: format!("{b}/acc"), nintendo_user: format!("{b}/me"), nintendo_moon: format!("{b}/moon"), xbox: XboxNet::at(&b), ea: format!("{b}/graphql") }
}

#[test]
fn a_first_sign_in_is_hours_before_moth_and_a_later_gain_becomes_one_xbox_session() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let minutes = Arc::new(AtomicI64::new(600));
    let stub = xbox_stub(minutes.clone(), None);
    let n = net(&stub);
    let games = connect_with(&mut conn, &dir, &Wiping::default(), &n.xbox, "cid", "MSR1", t0()).unwrap_or_else(|e| panic!("{e}: {:?}", stub.requests()));
    assert_eq!(games, 1, "the app is not a game");
    assert!(repo::load_sessions(&conn).unwrap().is_empty(), "the first sighting is hours before Moth");
    let owned = repo::load_owned_games(&conn, &format!("xboxlive:{XUID}")).unwrap();
    assert_eq!((owned.len(), owned["xbox:1717113201"].playtime_minutes), (1, 600));
    let row = load_row(&conn, Connector::XboxLive).unwrap();
    assert!(row.connected && row.identity.as_deref() == Some(XUID) && row.account.as_deref() == Some(XUID));
    let secret = read_secret(&dir, Connector::XboxLive).unwrap();
    assert_eq!((secret.token.as_str(), secret.user_id.as_str()), ("MSR2", XUID), "the rotated refresh token is kept");

    minutes.store(690, Ordering::SeqCst);
    let later = t0() + chrono::Duration::hours(2);
    let added = sync_with(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later }, "cid").unwrap();
    assert_eq!(added, 1);
    let sessions = repo::load_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    let s = &sessions[0];
    assert_eq!((s.appid.as_str(), s.minutes, s.source.as_deref(), s.device.as_deref()), ("xbox:1717113201", Some(90.0), Some("xbox"), Some("Xbox")));
    assert!(s.end.as_deref().is_some_and(|e| e.starts_with("2026-11-14T13:30:00")), "it ends when the game was last played: {:?}", s.end);
    assert_eq!(repo::load_owned_games(&conn, &format!("xboxlive:{XUID}")).unwrap()["xbox:1717113201"].playtime_minutes, 690);
    assert_eq!(sync_with(&mut conn, &dir, &Ctx { net: &n, wiping: &Wiping::default(), now: later + chrono::Duration::hours(1) }, "cid").unwrap(), 0, "no gain, no session");
    assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);

    let heads = stub.heads().join("\n").to_lowercase();
    assert!(heads.contains("grant_type=refresh_token") && heads.contains("client_id=cid"), "the renewal uses the built-in client id");
    assert!(heads.contains("\"rpsticket\":\"d=msa\""), "the Microsoft token travels as an RPS ticket");
    assert!(heads.contains("authorization: xbl3.0 x=uhs;xt"), "Xbox Live gets the XSTS header");
    assert!(heads.contains("x-xbl-contract-version: 2") && heads.contains("\"name\":\"minutesplayed\""));
    let doc = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    let e = &doc["xbox:1717113201"];
    assert_eq!((e["unlocked"].as_u64(), e["total"].as_u64(), e["list"][0]["percent"].as_f64()), (Some(1), Some(2), Some(4.2)), "{e}");
    assert_eq!(stub.count("/achievements/"), 1, "the list is fetched once while the counts stay");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_account_without_an_xbox_profile_is_told_why_and_nothing_is_kept() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let stub = xbox_stub(Arc::new(AtomicI64::new(5)), Some((401, r#"{"Identity":"0","XErr":2148916233,"Message":"","Redirect":"https://start.ui.xboxlive.com/CreateAccount"}"#)));
    let err = connect_with(&mut conn, &dir, &Wiping::default(), &net(&stub).xbox, "cid", "MSR1", t0()).unwrap_err();
    assert!(err.contains("no Xbox profile"), "{err}");
    assert!(read_secret(&dir, Connector::XboxLive).is_err() && !load_row(&conn, Connector::XboxLive).unwrap().connected);
    assert_eq!(stub.count("/titlehub"), 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_refused_renewal_is_a_sign_in_problem_and_a_changed_answer_is_a_change() {
    let refused = crate::stub_http::serve(|t| if t.starts_with("/token") { (400, r#"{"error":"invalid_grant","error_description":"AADSTS70000"}"#.into()) } else { (500, "{}".into()) });
    let got = ms_token(&XboxNet::at(&refused.base), &live::refresh_form("cid", "old"));
    assert!(matches!(got, Err(Failure::SignIn(_))), "{got:?}");
    let odd = crate::stub_http::serve(|t| if t.starts_with("/token") { (200, r#"{"token_type":"bearer"}"#.into()) } else { (200, r#"{"titles":"no"}"#.into()) });
    assert!(matches!(ms_token(&XboxNet::at(&odd.base), &live::refresh_form("cid", "old")), Err(Failure::Changed(_))));
    let busy = crate::stub_http::serve(|_| (503, "down".into()));
    assert_eq!(ms_token(&XboxNet::at(&busy.base), &live::refresh_form("cid", "old")).unwrap_err(), Failure::Unreachable);
}

#[test]
fn a_token_answer_over_64_kb_is_not_read_and_signs_nothing_in() {
    let huge = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(vec![b' '; crate::bounded::SIGN_IN as usize + 1], "application/json"));
    assert_eq!(ms_token(&XboxNet::at(&huge.base), &live::refresh_form("cid", "old")).unwrap_err(), Failure::Unreachable);
}

#[test]
fn the_shipped_client_id_is_a_guid_and_a_blank_file_offers_nothing() {
    assert_eq!(live::client_id("  \n"), None);
    let id = client_id().expect("xbox_client_id.txt holds the registered app's id");
    let parts: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(parts, [8, 4, 4, 4, 12], "{id}");
    assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
    assert!(available());
}

#[test]
fn a_title_history_over_8_mb_is_read_whole_under_the_library_cap() {
    let mut body = format!(r#"{{"xuid":"{XUID}","titles":[{{"titleId":"1717113201","name":"Sea of Thieves","type":"Game","devices":["PC"]}}],"pad":""#).into_bytes();
    body.resize(crate::bounded::PAGE as usize + 1, b'x');
    body.extend_from_slice(br#""}"#);
    let stub = crate::stub_http::serve_raw(move |_| crate::stub_http::Answer::bytes(body.clone(), "application/json"));
    let xsts = Xsts { token: "XT".into(), uhs: "UHS".into(), xuid: XUID.into(), gamertag: None, not_after: None };
    let list = titles(&XboxNet::at(&stub.base), &xsts).unwrap();
    assert_eq!(list.titles.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Sea of Thieves"]);
}

fn xbox_read(games: &[(&str, i64, DateTime<Utc>)]) -> XboxRead {
    let titles: Vec<XboxTitle> = games
        .iter()
        .map(|(id, _, at)| XboxTitle { title_id: id.to_string(), name: format!("Game {id}"), minutes: None, achievements: None, last_played: Some(*at), is_game: true, has_achievements: false, other_store: false, unlocked_count: 0 })
        .collect();
    let minutes: HashMap<String, i64> = games.iter().map(|(id, m, _)| (id.to_string(), *m)).collect();
    let (lifetime, unreadable) = core_xbox::lifetime_titles(&titles, &minutes);
    XboxRead { titles, lifetime, unreadable, complete: true, images: vec![] }
}

fn memory() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

fn xbox_sessions(conn: &Connection) -> usize {
    repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.source.as_deref() == Some("xbox")).count()
}

#[test]
fn an_xbox_gain_counts_even_when_the_same_pass_merges_an_older_playstation_gain() {
    let conn = memory();
    assert_eq!(crate::unofficial_connectors::psn_gain_the_next_reconcile_merges(&conn), 1);
    let t = t0();
    assert_eq!(apply(&conn, XUID, None, &xbox_read(&[("1717506444", 600, t - chrono::Duration::hours(30))]), None, t).unwrap(), 0);
    let added = apply(&conn, XUID, None, &xbox_read(&[("1717506444", 660, t + chrono::Duration::hours(2))]), Some(t), t + chrono::Duration::hours(3)).unwrap();
    assert_eq!(added, 1, "the merge took a PlayStation session, not this one");
    assert_eq!(crate::unofficial_connectors::psn_session_count(&conn), 0);
    assert_eq!(xbox_sessions(&conn), 1);
}

#[test]
fn another_xbox_account_empties_the_old_accounts_bucket() {
    let conn = memory();
    let t = t0();
    apply(&conn, "111", None, &xbox_read(&[("1717506444", 600, t)]), None, t).unwrap();
    let old = crate::unofficial_connectors::bucket(Connector::XboxLive, "111");
    assert_eq!(repo::owned_appids(&conn, &old).unwrap().len(), 1);
    apply(&conn, "222", Some("111"), &xbox_read(&[("219630713", 60, t)]), None, t).unwrap();
    assert!(repo::owned_appids(&conn, &old).unwrap().is_empty());
    assert_eq!(repo::owned_appids(&conn, &crate::unofficial_connectors::bucket(Connector::XboxLive, "222")).unwrap().len(), 1);
    let shared: i64 = conn.query_row("SELECT count(*) FROM shared_games WHERE appid = ?1", [moth_core::stores::Store::Xbox.appid("1717506444")], |r| r.get(0)).unwrap();
    assert_eq!(shared, 0, "the old account's games leave the synced list");
}
