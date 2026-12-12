use super::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{NaiveDate, Utc};
use moth_core::nintendo;
use moth_core::psn;
use moth_core::unofficial::{self, Connector};
use rusqlite::{params, Connection};

use crate::console_events;
use crate::repo;
use crate::wiping::Wiping;
use chrono::TimeZone;
use std::sync::Arc;

/// A PlayStation poll another device wrote at `wall_ms`, as a sync would bring it in.
fn their_poll(conn: &Connection, device: &str, wall_ms: i64) {
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
    let id = EventId { device: DeviceId::new(device).unwrap(), seq: 1 };
    let (source, precision) = moth_core::events::sessions::classify(Some("playstation"));
    let fact = Fact::ConsolePoll { account: crate::console_events::PSN_ACCOUNT.into(), at: wall_ms / 1000, unreadable: vec![], removed: vec![], fresh: false };
    let event = Event { id: id.clone(), hlc: Hlc { wall_ms: wall_ms as u64, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(fact), extra: Default::default(), payload_extra: Default::default() };
    crate::session_events::import_at(conn, &[event], wall_ms as u64).unwrap();
}

#[test]
fn the_phone_leaves_a_console_to_a_computer_that_is_on_and_checks_it() {
    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 11, 14, 20, 0, 0).unwrap();
    let row = Row { connected: true, ..Row::default() };
    assert!(phone_due(&conn, Connector::PlayStation, &row, now), "no computer at all");
    their_poll(&conn, "dpc", now.timestamp_millis() - 3_600_000);
    assert_eq!(others_wrote_secs(&conn, Connector::PlayStation, now), Some(3600));
    assert_eq!(computer_seen_secs(&conn, now), Some(3600));
    assert!(!phone_due(&conn, Connector::PlayStation, &row, now), "the computer checked PlayStation an hour ago");
    assert!(phone_due(&conn, Connector::Nintendo, &row, now), "it never checks the Switch");
    assert!(phone_due(&conn, Connector::PlayStation, &row, now + chrono::Duration::hours(7)), "the computer has been quiet for seven hours");
    let checked = Row { last_sync: Some((now - chrono::Duration::hours(1)).to_rfc3339()), ..row };
    assert!(!phone_due(&conn, Connector::Nintendo, &checked, now), "never more often than the normal interval");
}

#[test]
fn the_background_job_has_console_work_only_with_a_connected_connector_that_is_on() {
    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    on(&conn);
    let user = repo::current_user(&conn).unwrap();
    repo::set_settings_toggle(&conn, &user, crate::routines::AUTO_SYNC_KEY, true).unwrap();
    assert!(!background_wanted(&conn));
    save_row(&conn, Connector::Nintendo, &Row { connected: true, account: Some("n1".into()), ..Row::default() }).unwrap();
    assert!(background_wanted(&conn));
    repo::set_settings_toggle(&conn, &user, crate::routines::AUTO_SYNC_KEY, false).unwrap();
    assert!(!background_wanted(&conn));
}

#[test]
fn random_strings_are_url_safe_and_differ() {
    let (a, b) = (random(32), random(32));
    assert_eq!(a.len(), 43);
    assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_ne!(a, b);
}

fn db() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

fn wait_until(mut ready: impl FnMut() -> bool) {
    let from = std::time::Instant::now();
    while !ready() {
        assert!(from.elapsed() < Duration::from_secs(10), "timed out waiting for the stub to be called");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn on(conn: &Connection) {
    let user = repo::current_user(conn).unwrap();
    repo::set_settings_toggle(conn, &user, unofficial::TOGGLE_KEY, true).unwrap();
}

fn full(titles: &[psn::Title]) -> PsnList {
    PsnList { titles: titles.to_vec(), unreadable: vec![], skipped: 0, complete: true, images: vec![] }
}

fn apply(conn: &mut Connection, titles: &[psn::Title], now: chrono::DateTime<Utc>) -> anyhow::Result<u32> {
    apply_psn(conn, "me", &full(titles), None, now)
}

fn title(id: &str, minutes: i64, played: chrono::DateTime<Utc>) -> psn::Title {
    psn::Title { title_id: id.into(), name: format!("Game {id}"), category: "ps5_native_game".into(), minutes, last_played: Some(played) }
}

#[test]
fn an_answer_over_8_mb_is_not_read_and_one_at_the_cap_is() {
    let stub = crate::stub_http::serve_raw(|t| crate::stub_http::Answer::bytes(vec![b' '; crate::bounded::PAGE as usize + usize::from(t.contains("over"))], "application/json"));
    let http = client(false).unwrap();
    assert_eq!(text(http.get(format!("{}/over", stub.base)).send(), "the play history"), Err(Failure::Unreachable));
    assert_eq!(text(http.get(format!("{}/at", stub.base)).send(), "the play history").unwrap().len(), crate::bounded::PAGE as usize);
}

#[test]
fn no_playstation_sync_runs_while_the_account_question_is_open() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|_| (200, "{}".into()));
    crate::choice_psn::ask(&conn, &full(&[title("PPSA1", 60, now())]), None, now()).unwrap();
    let ctx = Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() };
    let waiting = sync_psn(&mut conn, &dir, &ctx);
    assert_eq!(waiting, Err(Failure::Waiting(crate::choice_psn::ASKED.to_string())));
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, ..Default::default() }).unwrap();
    record_at(&conn, Connector::PlayStation, waiting, now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.last_error.as_deref(), row.fail_count), (Some(crate::choice_psn::ASKED), 0));
    assert_eq!(stub.count("/token"), 0, "the saved token is not used for a sign-in that is still a question");
    crate::choice_psn::withdraw(&conn).unwrap();
    assert!(!crate::choice_psn::is_pending(&conn).unwrap());
}

#[test]
fn a_second_sync_of_the_same_connector_answers_at_once_and_play_is_counted_once() {
    let dir = scratch();
    let path = dir.join("moth.sqlite3");
    let mut first = crate::db::open(&path).unwrap();
    let mut second = crate::db::open(&path).unwrap();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut first, &[title("PPSA1", 600, played)], now()).unwrap();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate = release.clone();
    let stub = crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            while !gate.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            (200, r#"{"titles":[{"titleId":"PPSA1","name":"G","category":"ps5_native_game","playDuration":"PT11H12M"}]}"#.into())
        }
    });
    let (base, dir2) = (net(&stub), dir.clone());
    let slow = std::thread::spawn(move || sync_one(&mut first, &dir2, Connector::PlayStation, &Ctx { net: &base, wiping: &Wiping::default(), now: now() }));
    while stub.count("/titles") == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    let t = std::time::Instant::now();
    let again = sync_one(&mut second, &dir, Connector::PlayStation, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
    assert_eq!(again, Err(Failure::Busy(Connector::PlayStation)));
    assert!(t.elapsed() < Duration::from_secs(2), "it did not queue behind the network");
    assert_eq!(stub.count("/titles"), 1, "no second fetch");
    let refused = Failure::SignIn(SIGN_IN_WHY[0].into());
    assert_eq!(refused.connect_sentence(moth_core::i18n::Lang::English, Connector::PlayStation), "Sony didn't accept that token. Sign in on playstation.com and copy a fresh one.");
    assert_eq!(refused.sentence(moth_core::i18n::Lang::English, Connector::PlayStation), "Sign in again to keep refreshing.");
    assert!(!Failure::Unreachable.connect_sentence(moth_core::i18n::Lang::English, Connector::PlayStation).contains("later"));
    assert_eq!(Failure::Busy(Connector::PlayStation).sentence(moth_core::i18n::Lang::English, Connector::PlayStation), "PlayStation is already refreshing.");
    release.store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(slow.join().unwrap(), Ok(1));
    let sessions = repo::load_sessions(&second).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].minutes, Some(72.0));
    record(&second, Connector::PlayStation, again);
    assert_eq!(load_row(&second, Connector::PlayStation).unwrap(), Row::default(), "a refused sync records nothing");
    assert!(sync_one(&mut second, &dir, Connector::PlayStation, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() }).is_ok(), "the claim is released");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_baseline_changed_by_another_writer_between_fetch_and_apply_is_not_counted_twice() {
    let dir = scratch();
    let path = dir.join("moth.sqlite3");
    let mut mine = crate::db::open(&path).unwrap();
    let mut other = crate::db::open(&path).unwrap();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut mine, &[title("PPSA1", 600, played)], now()).unwrap();
    let fetched = [title("PPSA1", 672, played)];
    assert_eq!(apply(&mut other, &fetched, now()).unwrap(), 1);
    assert_eq!(apply(&mut mine, &fetched, now()).unwrap(), 0, "the gain was already taken");
    assert_eq!(repo::load_sessions(&mine).unwrap().len(), 1);

    let day = nintendo::DayPlay { device: "d1".into(), date: NaiveDate::from_ymd_opt(2026, 10, 15).unwrap(), application_id: "ZZZ".into(), title: "Z".into(), minutes: 40, offset_secs: 0 };
    assert_eq!(apply_days(&other, "n1", std::slice::from_ref(&day)).unwrap(), 1);
    assert_eq!(apply_days(&mine, "n1", std::slice::from_ref(&day)).unwrap(), 0);
    assert_eq!(repo::load_sessions(&mine).unwrap().iter().filter(|s| s.source.as_deref() == Some("nintendo")).count(), 1);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn no_games_or_syncs_while_the_switch_is_off_but_the_rows_still_show() {
    let conn = db();
    assert!(!switch_on(&conn), "off by default");
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, ..Default::default() }).unwrap();
    assert!(buckets(&conn).unwrap().is_empty());
    let rows = 3 + usize::from(crate::xbox_live::available());
    assert_eq!(view(&conn).unwrap().rows.len(), rows, "Settings lists every store, switch or not");
    assert!(require_switch(&conn).is_err());
    on(&conn);
    assert_eq!(buckets(&conn).unwrap(), ["playstation:me"]);
    assert_eq!(view(&conn).unwrap().rows.len(), rows, "PlayStation, Nintendo and the EA app, plus Xbox once the build has a client id");
}

#[test]
fn a_connector_turned_off_makes_no_call_and_its_row_says_so() {
    let mut conn = db();
    on(&conn);
    let user = repo::current_user(&conn).unwrap();
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, ..Default::default() }).unwrap();
    repo::set_settings_toggle(&conn, &user, "connector_off_playstation", true).unwrap();
    assert!(repo::connector_off(&conn, "playstation") && !repo::connector_off(&conn, "nintendo") && !repo::connector_off(&conn, "steam"));
    assert!(require_on(&conn, Connector::PlayStation).is_err());
    assert!(require_on(&conn, Connector::Nintendo).is_ok());
    let rows = view(&conn).unwrap().rows;
    let ps = rows.iter().find(|r| r.id == "playstation").unwrap();
    assert!(ps.off && ps.sub == moth_core::settings_view::TURNED_OFF && ps.actions.iter().map(|a| a.kind).collect::<Vec<_>>() == [unofficial::ConnectorAction::TurnOn]);
    let dir = std::env::temp_dir().join(format!("moth-off-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wiping = Wiping::default();
    let ctx = Ctx { net: &Net::live(), wiping: &wiping, now: Utc::now() };
    sync_due(&mut conn, &dir, &ctx);
    assert!(load_row(&conn, Connector::PlayStation).unwrap().last_sync.is_none(), "an off connector is not synced in the background");
    std::fs::remove_dir_all(dir).ok();
}

fn db_deducting_streams() -> Connection {
    let conn = db();
    crate::choice_rules::remember(&conn, moth_core::choices::ChoiceKind::StreamVsPsn, moth_core::choices::ANY, crate::choice_stream::DEDUCT).unwrap();
    conn
}

#[test]
fn without_a_saved_answer_a_stream_is_asked_about_and_the_gain_stays_as_reported() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(30), 30);
    apply(&mut conn, &[title("PPSA1", 672, played)], now + chrono::Duration::hours(1)).unwrap();
    assert_eq!(psn_sessions(&conn), vec![72.0]);
    let question = crate::choice_questions::pending(&conn).unwrap().items.remove(0);
    let answered = crate::choice_questions::answer(&conn, &question.id, crate::choice_stream::DEDUCT, None).unwrap();
    crate::choice_stream::apply(&conn, &answered).unwrap();
    assert_eq!(psn_sessions(&conn), vec![42.0]);
    assert!(crate::choice_questions::pending(&conn).unwrap().items.is_empty());
}

#[test]
fn answering_keep_leaves_the_gain_and_is_not_asked_again() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(30), 30);
    apply(&mut conn, &[title("PPSA1", 672, played)], now + chrono::Duration::hours(1)).unwrap();
    let question = crate::choice_questions::pending(&conn).unwrap().items.remove(0);
    let answered = crate::choice_questions::answer(&conn, &question.id, crate::choice_stream::KEEP, None).unwrap();
    crate::choice_stream::apply(&conn, &answered).unwrap();
    console_events::merge_remote_play(&conn).unwrap();
    assert_eq!(psn_sessions(&conn), vec![72.0]);
    assert!(crate::choice_questions::pending(&conn).unwrap().items.is_empty());
}

fn stream_session(conn: &Connection, start: chrono::DateTime<Utc>, minutes: i64) {
    let (s, e) = (start.to_rfc3339(), (start + chrono::Duration::minutes(minutes)).to_rfc3339());
    repo::append_session(conn, &repo::NewSession { appid: "ps:ppsa1", start: &s, end: &e, minutes: minutes as f64, source: Some("remote_play"), edited: false, kind: repo::KIND_AUTO, device: Some("PS5") }).unwrap();
}

#[test]
fn a_gain_inside_a_remote_play_stream_counts_once() {
    let mut conn = db_deducting_streams();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(72), 72);
    apply(&mut conn, &[title("PPSA1", 672, played)], now + chrono::Duration::hours(1)).unwrap();
    assert!(psn_sessions(&conn).is_empty(), "the stream already holds these 72 minutes");
}

#[test]
fn only_the_minutes_outside_a_remote_play_stream_are_added() {
    let mut conn = db_deducting_streams();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(10), 10);
    apply(&mut conn, &[title("PPSA1", 672, played)], now + chrono::Duration::hours(1)).unwrap();
    assert_eq!(psn_sessions(&conn), vec![62.0]);
}

#[test]
fn a_stream_saved_after_the_gain_takes_its_minutes_off_it_once_across_the_whole_poll_period() {
    let mut conn = db_deducting_streams();
    let first = Utc.with_ymd_and_hms(2026, 10, 15, 9, 0, 0).unwrap();
    let later = Utc.with_ymd_and_hms(2026, 10, 15, 21, 0, 0).unwrap();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 20, 30, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], first).unwrap();
    apply(&mut conn, &[title("PPSA1", 690, played)], later).unwrap();
    assert_eq!(psn_sessions(&conn), vec![90.0]);
    let stream = Utc.with_ymd_and_hms(2026, 10, 15, 13, 0, 0).unwrap();
    crate::remote_play::save(&conn, "ps:ppsa1", moth_core::remote_play::Streamer::PsRemotePlay, stream, stream + chrono::Duration::minutes(60)).unwrap();
    assert_eq!(psn_sessions(&conn), vec![30.0], "the stream was outside the gain's own span but inside the poll period");
    assert_eq!(console_events::merge_remote_play(&conn).unwrap(), 0);
    assert_eq!(psn_sessions(&conn), vec![30.0], "running it again changes nothing");
    crate::remote_play::save(&conn, "ps:ppsa1", moth_core::remote_play::Streamer::PsRemotePlay, played - chrono::Duration::minutes(40), played).unwrap();
    assert!(psn_sessions(&conn).is_empty(), "nothing is left of the gain");
}

#[test]
fn a_stream_from_before_a_poll_that_could_not_read_the_game_still_comes_off() {
    let mut conn = db_deducting_streams();
    let at = |h: u32, m: u32| Utc.with_ymd_and_hms(2026, 10, 15, h, m, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, at(8, 0))], at(9, 0)).unwrap();
    let stream = at(13, 0);
    crate::remote_play::save(&conn, "ps:ppsa1", moth_core::remote_play::Streamer::PsRemotePlay, stream, stream + chrono::Duration::minutes(60)).unwrap();
    let unread = PsnList { titles: vec![], unreadable: vec!["ps:ppsa1".into()], skipped: 0, complete: true, images: vec![] };
    apply_psn(&conn, "me", &unread, None, at(15, 0)).unwrap();
    apply(&mut conn, &[title("PPSA1", 690, at(20, 30))], at(21, 0)).unwrap();
    assert_eq!(psn_sessions(&conn), vec![30.0]);
}

#[test]
fn a_stream_that_ends_after_the_previous_poll_counts_in_full() {
    let mut conn = db_deducting_streams();
    let at = |h: u32, m: u32| Utc.with_ymd_and_hms(2026, 10, 15, h, m, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, at(8, 0))], at(9, 0)).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, at(8, 0))], at(15, 0)).unwrap();
    let stream = at(14, 30);
    crate::remote_play::save(&conn, "ps:ppsa1", moth_core::remote_play::Streamer::PsRemotePlay, stream, stream + chrono::Duration::minutes(60)).unwrap();
    apply(&mut conn, &[title("PPSA1", 690, at(20, 30))], at(21, 0)).unwrap();
    assert_eq!(psn_sessions(&conn), vec![30.0]);
}

#[test]
fn an_edited_gain_is_left_alone() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    apply(&mut conn, &[title("PPSA1", 672, played)], now).unwrap();
    conn.execute("UPDATE sessions SET edited = 1 WHERE source = 'playstation'", []).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(30), 30);
    assert_eq!(console_events::merge_remote_play(&conn).unwrap(), 0);
    assert_eq!(psn_sessions(&conn), vec![72.0]);
}

#[test]
fn a_gain_with_no_stream_is_not_touched() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    apply(&mut conn, &[title("PPSA1", 672, played)], now).unwrap();
    conn.execute("UPDATE sessions SET minutes = 100 WHERE source = 'playstation'", []).unwrap();
    assert_eq!(console_events::merge_remote_play(&conn).unwrap(), 0);
    assert_eq!(psn_sessions(&conn), vec![100.0]);
}

#[test]
fn playstations_first_sync_is_before_moth_and_later_gains_are_ps5_sessions() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    assert_eq!(apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap(), 0);
    assert!(repo::load_sessions(&conn).unwrap().is_empty(), "the first total is hours before Moth");
    assert_eq!(repo::load_owned_games(&conn, "playstation:me").unwrap()["ps:ppsa1"].playtime_minutes, 600);
    assert_eq!(apply(&mut conn, &[title("PPSA1", 672, played)], now).unwrap(), 1);
    let s = &repo::load_sessions(&conn).unwrap()[0];
    assert_eq!((s.appid.as_str(), s.minutes, s.device.as_deref(), s.source.as_deref()), ("ps:ppsa1", Some(72.0), Some("PS5"), Some("playstation")));
    assert_eq!(apply(&mut conn, &[title("PPSA1", 672, played)], now).unwrap(), 0, "nothing new, nothing recorded");
}

#[test]
fn switch_days_become_sessions_and_a_grown_day_is_replaced() {
    let conn = db();
    let day = |minutes| nintendo::DayPlay { device: "d1".into(), date: NaiveDate::from_ymd_opt(2026, 10, 15).unwrap(), application_id: "0100F2C0115B6000".into(), title: "Zelda".into(), minutes, offset_secs: 0 };
    assert_eq!(apply_days(&conn, "n1", &[day(40)]).unwrap(), 1);
    assert_eq!(apply_days(&conn, "n1", &[day(40)]).unwrap(), 0);
    assert_eq!(apply_days(&conn, "n1", &[day(95)]).unwrap(), 1);
    let sessions = repo::load_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1, "replaced, not added");
    assert_eq!((sessions[0].minutes, sessions[0].device.as_deref()), (Some(95.0), Some("Switch")));
    assert_eq!(repo::load_owned_games(&conn, "switch:n1").unwrap()["switch:0100f2c0115b6000"].name, "Zelda");
}

#[test]
fn a_changed_service_stops_syncing_until_an_update_and_disconnect_keeps_the_games() {
    let conn = db();
    on(&conn);
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, ..Default::default() }).unwrap();
    record(&conn, Connector::PlayStation, Err(Failure::Changed("the play history answered 404".into())));
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!(row.broken_in.as_deref(), Some(APP_VERSION));
    assert!(!unofficial::may_sync(row.broken_in.as_deref(), APP_VERSION));
    assert_eq!(view(&conn).unwrap().rows[0].problem.as_deref(), Some("Can't read the game list from PlayStation. Moth needs an update."));
    record(&conn, Connector::PlayStation, Err(Failure::Unreachable));
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().last_error.as_deref(), Some("Couldn't reach Sony; Moth tries again later."));
}

// ---- stubbed services, a scratch data folder and an injected clock ----

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 15, 20, 0, 0).unwrap()
}

fn net(stub: &crate::stub_http::Stub) -> Net {
    let b = &stub.base;
    Net { psn_auth: b.clone(), psn_titles: format!("{b}/titles"), psn_trophy: None, nintendo_accounts: format!("{b}/acc"), nintendo_user: format!("{b}/me"), nintendo_moon: format!("{b}/moon"), xbox: crate::xbox_live::XboxNet::at(b), ea: format!("{b}/graphql") }
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-unofficial-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn psn_stub(minutes: &'static str) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            (200, format!(r#"{{"titles":[{{"titleId":"PPSA1","name":"G","category":"ps5_native_game","playDuration":"{minutes}"}}]}}"#))
        }
    })
}

fn day_json(app: &str, minutes: i64) -> String {
    format!(r#"{{"items":[{{"date":"2026-10-15","timeZoneUtcOffsetSeconds":0,"devicePlayers":[{{"playedApps":[{{"applicationId":"{app}","playingTime":{}}}]}}],"anonymousPlayer":null}}]}}"#, minutes * 60)
}

fn nintendo_stub(devices: &'static [&'static str], daily: impl Fn(&str) -> String + Send + Sync + 'static) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| {
        if t.starts_with("/acc/api/token") {
            (200, r#"{"access_token":"A"}"#.into())
        } else if t.contains("/devices") && t.contains("/users/") {
            (200, format!(r#"{{"items":[{}]}}"#, devices.iter().map(|d| format!(r#"{{"deviceId":"{d}"}}"#)).collect::<Vec<_>>().join(",")))
        } else if let Some(id) = t.split("/devices/").nth(1).and_then(|r| r.split('/').next()) {
            (200, daily(id))
        } else {
            (404, String::new())
        }
    })
}

fn connected(conn: &Connection, c: Connector, account: &str) {
    save_row(conn, c, &Row { account: Some(account.into()), connected: true, ..Default::default() }).unwrap();
}

fn play(device: &str, app: &str, minutes: i64) -> nintendo::DayPlay {
    nintendo::DayPlay { device: device.into(), date: NaiveDate::from_ymd_opt(2026, 10, 15).unwrap(), application_id: app.into(), title: app.into(), minutes, offset_secs: 0 }
}

fn nintendo_minutes(conn: &Connection, app: &str) -> Vec<f64> {
    let mut v: Vec<f64> = repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.appid == format!("switch:{}", app.to_ascii_lowercase())).filter_map(|s| s.minutes).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    v
}

#[test]
fn switch_console_facts_are_logged_after_the_sessions_they_explain() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 20)]).unwrap();
    let last_session: i64 = conn.query_row("SELECT max(seq) FROM event_log WHERE kind = 'session_recorded'", [], |r| r.get(0)).unwrap();
    let first_fact: i64 = conn.query_row("SELECT min(seq) FROM event_log WHERE kind = 'console_snapshot'", [], |r| r.get(0)).unwrap();
    assert!(first_fact > last_session, "facts at {first_fact}, last session at {last_session}");
}

#[test]
fn a_second_game_on_the_same_day_is_replaced_not_duplicated() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 20)]).unwrap();
    let starts: Vec<String> = conn.prepare("SELECT start FROM sessions ORDER BY appid").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(starts, ["2026-10-15T12:00:00+00:00", "2026-10-15T12:00:00+00:00"], "two games may share a start");
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 40)]).unwrap(), 1);
    assert_eq!(nintendo_minutes(&conn, "BBB"), [40.0]);
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 55)]).unwrap(), 1);
    assert_eq!(nintendo_minutes(&conn, "BBB"), [55.0], "again the next sync, still one session");
    assert_eq!(nintendo_minutes(&conn, "AAA"), [30.0]);
}

#[test]
fn a_day_recorded_without_a_stored_start_heals_by_its_window() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 20)]).unwrap();
    conn.execute("UPDATE switch_play SET start = NULL", []).unwrap();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 40)]).unwrap();
    assert_eq!(nintendo_minutes(&conn, "BBB"), [40.0]);
    assert_eq!(nintendo_minutes(&conn, "AAA"), [30.0], "the other game's session is left alone");
    let stored: Option<String> = conn.query_row("SELECT start FROM switch_play WHERE application_id = 'BBB'", [], |r| r.get(0)).unwrap();
    assert!(stored.is_some(), "the start is stored from now on");
}

#[test]
fn a_duplicate_left_by_the_old_bug_is_cleaned_when_the_day_grows_again() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 20)]).unwrap();
    conn.execute("UPDATE switch_play SET start = NULL", []).unwrap();
    repo::append_session(&conn, &repo::NewSession { appid: "switch:bbb", start: "2026-10-15T12:00:00+00:00", end: "2026-10-15T12:40:00+00:00", minutes: 40.0, source: Some("nintendo"), edited: false, kind: repo::KIND_AUTO, device: Some("Switch") }).unwrap();
    assert_eq!(nintendo_minutes(&conn, "BBB").len(), 2);
    apply_days(&conn, "n1", &[play("d1", "BBB", 45)]).unwrap();
    assert_eq!(nintendo_minutes(&conn, "BBB"), [45.0]);
}

#[test]
fn two_consoles_playing_one_game_on_one_day_keep_their_own_hours() {
    let conn = db();
    assert_eq!(apply_days(&conn, "n1", &[play("c1", "ZZZ", 60), play("c2", "ZZZ", 30)]).unwrap(), 2);
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [30.0, 60.0]);
    assert_eq!(apply_days(&conn, "n1", &[play("c1", "ZZZ", 60), play("c2", "ZZZ", 90)]).unwrap(), 1, "only console 2 grew");
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [60.0, 90.0], "console 1's hour is kept, console 2's day replaced once");
    assert_eq!(apply_days(&conn, "n1", &[play("c1", "ZZZ", 75), play("c2", "ZZZ", 90)]).unwrap(), 1);
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [75.0, 90.0]);
    let rows: i64 = conn.query_row("SELECT count(*) FROM switch_play", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 2);
}

#[test]
fn two_consoles_through_a_sync_are_read_per_console() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let stub = nintendo_stub(&["c1", "c2"], |id| day_json("ZZZ", if id == "c1" { 60 } else { 30 }));
    let wiping = Wiping::default();
    let ctx = Ctx { net: &net(&stub), wiping: &wiping, now: now() };
    assert_eq!(sync_nintendo(&mut conn, &dir, &ctx).unwrap(), 2);
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [30.0, 60.0]);
    assert_eq!(sync_nintendo(&mut conn, &dir, &ctx).unwrap(), 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn days_from_before_consoles_were_told_apart_migrate_and_are_adopted() {
    let conn = db();
    conn.execute_batch("CREATE TABLE switch_days (date TEXT NOT NULL, application_id TEXT NOT NULL, minutes INTEGER NOT NULL, PRIMARY KEY (date, application_id)); INSERT INTO switch_days VALUES ('2026-10-15', 'ZZZ', 60);").unwrap();
    repo::append_session(&conn, &repo::NewSession { appid: "switch:zzz", start: "2026-10-15T12:00:00+00:00", end: "2026-10-15T13:00:00+00:00", minutes: 60.0, source: Some("nintendo"), edited: false, kind: repo::KIND_AUTO, device: Some("Switch") }).unwrap();
    crate::schema::migrate_switch_days(&conn).unwrap();
    let (device, start): (String, Option<String>) = conn.query_row("SELECT device, start FROM switch_play", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((device.as_str(), start), (nintendo::UNKNOWN_CONSOLE, None));
    let gone: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'switch_days'", [], |r| r.get(0)).unwrap();
    assert_eq!(gone, 0);
    crate::schema::migrate_switch_days(&conn).unwrap();
    assert_eq!(apply_days(&conn, "n1", &[play("c1", "ZZZ", 60)]).unwrap(), 0, "the old row is console 1's: no repeat session");
    assert_eq!(apply_days(&conn, "n1", &[play("c1", "ZZZ", 80)]).unwrap(), 1);
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [80.0]);
}

#[test]
fn a_failed_save_of_the_token_is_retried_and_never_marks_the_connector_stopped() {
    let dir = scratch();
    let conn = db();
    let mut conn2 = db();
    on(&conn);
    connected(&conn, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let blocker = auth_path(&dir, Connector::PlayStation).with_extension("json.tmp");
    std::fs::create_dir_all(&blocker).unwrap();
    let stub = psn_stub("PT10H");
    let wiping = Wiping::default();
    let ctx = Ctx { net: &net(&stub), wiping: &wiping, now: now() };
    let outcome = sync_psn(&mut conn2, &dir, &ctx);
    assert!(matches!(outcome, Err(Failure::Local(_))), "{outcome:?}");
    record(&conn, Connector::PlayStation, outcome);
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!(row.broken_in, None);
    assert_eq!(row.last_error.as_deref(), Some("Couldn't save Sony play time on this computer; Moth tries again later."));
    assert!(unofficial::may_sync(row.broken_in.as_deref(), APP_VERSION));
    let v = view(&conn).unwrap();
    assert_eq!(v.rows[0].problem.as_deref(), row.last_error.as_deref());
    assert!(v.rows[0].actions.iter().any(|a| a.kind == unofficial::ConnectorAction::Sync), "Sync now stays");
    std::fs::remove_dir(&blocker).unwrap();
    assert_eq!(sync_psn(&mut conn2, &dir, &ctx).unwrap(), 0);
    record(&conn, Connector::PlayStation, Ok(0));
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().last_error, None);
    assert_eq!(read_secret(&dir, Connector::PlayStation).unwrap().token, "R2");
    std::fs::remove_dir_all(dir).ok();
}

fn busy_file_db(dir: &Path) -> (Connection, Connection) {
    let path = dir.join("moth.sqlite3");
    let mut mine = crate::db::open(&path).unwrap();
    mine.busy_timeout(Duration::ZERO).unwrap();
    let holder = crate::db::open(&path).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let _ = &mut mine;
    (mine, holder)
}

#[test]
fn a_busy_database_is_a_local_failure_for_both_connectors() {
    let dir = scratch();
    let (mut mine, holder) = busy_file_db(&dir);
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let (psn, nn) = (psn_stub("PT10H"), nintendo_stub(&["c1"], |_| day_json("ZZZ", 60)));
    let wiping = Wiping::default();
    let p = sync_psn(&mut mine, &dir, &Ctx { net: &net(&psn), wiping: &wiping, now: now() });
    assert!(matches!(p, Err(Failure::Local(_))), "{p:?}");
    let n = sync_nintendo(&mut mine, &dir, &Ctx { net: &net(&nn), wiping: &wiping, now: now() });
    assert!(matches!(n, Err(Failure::Local(_))), "{n:?}");
    let mut fresh = db();
    on(&fresh);
    for (c, f) in [(Connector::PlayStation, p), (Connector::Nintendo, n)] {
        connected(&fresh, c, "x");
        record(&fresh, c, f);
        assert_eq!(load_row(&fresh, c).unwrap().broken_in, None);
    }
    holder.execute_batch("ROLLBACK").unwrap();
    assert_eq!(sync_nintendo(&mut mine, &dir, &Ctx { net: &net(&nn), wiping: &wiping, now: now() }).unwrap(), 1, "the next try works");
    let _ = &mut fresh;
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_changed_reply_is_still_the_services_fault() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|t| if t.starts_with("/token") { (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into()) } else { (200, r#"{"unexpected":true}"#.into()) });
    let wiping = Wiping::default();
    let outcome = sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &wiping, now: now() });
    assert!(matches!(outcome, Err(Failure::Changed(_))), "{outcome:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn automatic_sync_off_means_no_call_to_sony_or_nintendo_but_sync_now_still_works() {
    let dir = scratch();
    let mut conn = db();
    on(&conn);
    connected(&conn, Connector::PlayStation, "me");
    connected(&conn, Connector::Nintendo, "n1");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let user = repo::current_user(&conn).unwrap();
    repo::set_settings_toggle(&conn, &user, crate::routines::AUTO_SYNC_KEY, false).unwrap();
    let stub = crate::stub_http::serve(|t| {
        if t.starts_with("/token") {
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else if t.starts_with("/acc") {
            (200, r#"{"access_token":"A"}"#.into())
        } else if t.contains("/users/") {
            (200, r#"{"items":[]}"#.into())
        } else {
            (200, r#"{"titles":[]}"#.into())
        }
    });
    let wiping = Wiping::default();
    let ctx = Ctx { net: &net(&stub), wiping: &wiping, now: now() };
    sync_due(&mut conn, &dir, &ctx);
    assert!(stub.requests().is_empty(), "{:?}", stub.requests());
    assert!(sync_one(&mut conn, &dir, Connector::PlayStation, &ctx).is_ok(), "Sync now is manual");
    assert!(!stub.requests().is_empty());
    let before = stub.requests().len();
    repo::set_settings_toggle(&conn, &user, crate::routines::AUTO_SYNC_KEY, true).unwrap();
    sync_due(&mut conn, &dir, &ctx);
    assert!(stub.requests().len() > before, "back on, it syncs");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn nothing_syncs_by_itself_while_delete_all_runs() {
    let dir = scratch();
    let mut conn = db();
    on(&conn);
    connected(&conn, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = psn_stub("PT1H");
    let wiping = Wiping::default();
    wiping.begin();
    sync_due(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &wiping, now: now() });
    assert!(stub.requests().is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_wipe_that_starts_mid_sync_leaves_no_auth_file_and_no_rows_behind() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let wiping = Wiping::default();
    let (w, d) = (wiping.clone(), dir.clone());
    let stub = crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            w.begin();
            let _ = std::fs::remove_file(auth_path(&d, Connector::PlayStation));
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            (200, r#"{"titles":[{"titleId":"PPSA1","name":"G","category":"ps5_native_game","playDuration":"PT10H"}]}"#.into())
        }
    });
    let outcome = sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &wiping, now: now() });
    assert_eq!(outcome, Err(Failure::Wiping));
    assert!(!auth_path(&dir, Connector::PlayStation).exists(), "the rotated token isn't written back");
    assert!(!auth_path(&dir, Connector::PlayStation).with_extension("json.tmp").exists());
    assert_eq!(stub.count("/titles"), 0, "no further call");
    let rows: i64 = conn.query_row("SELECT count(*) FROM psn_minutes", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0);
    let save = Connector::PlayStation;
    record(&conn, save, outcome);
    assert_eq!(load_row(&conn, save).unwrap(), Row::default(), "a stopped sync records nothing");

    let w2 = Wiping::default();
    let w3 = w2.clone();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let nn = crate::stub_http::serve(move |t| {
        if t.starts_with("/acc/api/token") {
            w3.begin();
            (200, r#"{"access_token":"A"}"#.into())
        } else {
            (200, r#"{"items":[{"deviceId":"c1"}]}"#.into())
        }
    });
    assert_eq!(sync_nintendo(&mut conn, &dir, &Ctx { net: &net(&nn), wiping: &w2, now: now() }), Err(Failure::Wiping));
    assert_eq!(nn.count("/devices"), 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn delete_all_waits_for_a_sync_in_flight() {
    let hold = std::thread::spawn(|| {
        let _g = running(Connector::PlayStation);
        std::thread::sleep(Duration::from_millis(150));
    });
    std::thread::sleep(Duration::from_millis(30));
    let t = std::time::Instant::now();
    wait_for_running_syncs();
    assert!(t.elapsed() >= Duration::from_millis(60));
    hold.join().unwrap();
}

#[test]
fn a_dead_token_is_not_posted_again_every_half_hour() {
    let dir = scratch();
    let mut conn = db();
    on(&conn);
    connected(&conn, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "DEAD".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|_| (400, String::new()));
    let wiping = Wiping::default();
    let n = net(&stub);
    let at = |mins: i64| Ctx { net: &n, wiping: &wiping, now: now() + chrono::Duration::minutes(mins) };
    sync_due(&mut conn, &dir, &at(0));
    assert_eq!(stub.count("/token"), 1);
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.broken_in), (1, None));
    assert_eq!(row.last_error.as_deref(), Some("Sign in again to keep refreshing."));
    sync_due(&mut conn, &dir, &at(30));
    sync_due(&mut conn, &dir, &at(59));
    assert_eq!(stub.count("/token"), 1, "no retry inside the backoff");
    sync_due(&mut conn, &dir, &at(61));
    assert_eq!(stub.count("/token"), 2, "one retry after it");
    sync_due(&mut conn, &dir, &at(61 + 90));
    assert_eq!(stub.count("/token"), 2, "the wait doubled to 2 hours");
    sync_due(&mut conn, &dir, &at(61 + 121));
    assert_eq!(stub.count("/token"), 3);
    assert!(sync_one(&mut conn, &dir, Connector::PlayStation, &at(61 + 122)).is_err(), "Sync now still tries");
    assert_eq!(stub.count("/token"), 4);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_success_or_a_reconnect_resets_the_backoff() {
    let conn = db();
    connected(&conn, Connector::PlayStation, "me");
    for _ in 0..3 {
        record_at(&conn, Connector::PlayStation, Err(Failure::SignIn("x".into())), now());
    }
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().fail_count, 3);
    record_at(&conn, Connector::PlayStation, Ok(0), now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.last_fail), (0, None));
    record_at(&conn, Connector::PlayStation, Err(Failure::SignIn("x".into())), now());
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, ..Default::default() }).unwrap();
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().fail_count, 0, "connecting writes a fresh row");
}

#[test]
fn the_secret_never_prints_and_lives_in_its_own_file() {
    let dir = std::env::temp_dir().join(format!("moth-unofficial-{}", uuid::Uuid::new_v4()));
    save_secret(&dir, Connector::Nintendo, &Secret { token: "SECRET".into(), user_id: "n1".into() }).unwrap();
    assert_eq!(read_secret(&dir, Connector::Nintendo).unwrap().user_id, "n1");
    assert!(!format!("{:?}", read_secret(&dir, Connector::Nintendo).unwrap()).contains("SECRET"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(auth_path(&dir, Connector::Nintendo)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    std::fs::remove_dir_all(dir).ok();
}

// ---- review findings: partial lists, reconnects, bad reads, answers, disconnect, edits ----

fn psn_rows(conn: &Connection) -> Vec<(String, i64, Option<i64>)> {
    let mut stmt = conn.prepare("SELECT appid, minutes, lower FROM psn_minutes ORDER BY appid").unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn library(conn: &Connection) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = repo::load_owned_games(conn, "playstation:me").unwrap().into_iter().map(|(a, g)| (a, g.playtime_minutes)).collect();
    v.sort();
    v
}

fn psn_sessions(conn: &Connection) -> Vec<f64> {
    repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.source.as_deref() == Some("playstation")).filter_map(|s| s.minutes).collect()
}

fn stored_library(conn: &mut Connection) {
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(conn, &[title("PPSA1", 600, played), title("PPSA2", 120, played), title("PPSA3", 30, played)], now() - chrono::Duration::days(30)).unwrap();
}

#[test]
fn a_list_cut_off_by_the_page_limit_keeps_every_other_game() {
    let dir = scratch();
    let mut conn = db();
    stored_library(&mut conn);
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|t| {
        if t.starts_with("/token") {
            return (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into());
        }
        let offset: u32 = t.split("offset=").nth(1).and_then(|r| r.split('&').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
        (200, format!(r#"{{"titles":[{{"titleId":"T{offset}","name":"Title {offset}","category":"ps5_native_game","playDuration":"PT1H"}},{{"titleId":"PPSA1","name":"G1","category":"ps5_native_game","playDuration":"PT10H5M"}}],"nextOffset":{}}}"#, offset + 200))
    });
    let wiping = Wiping::default();
    sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &wiping, now: now() }).unwrap();
    assert_eq!(stub.count("/titles"), psn::MAX_PAGES as usize, "it stops at the limit");
    let ids: Vec<String> = library(&conn).into_iter().map(|(a, _)| a).collect();
    assert!(ids.contains(&"ps:ppsa2".to_string()) && ids.contains(&"ps:ppsa3".to_string()), "games missing from a partial list stay: {ids:?}");
    assert!(ids.contains(&"ps:t0".to_string()), "what was fetched is added");
    assert_eq!(psn_rows(&conn).iter().find(|r| r.0 == "ps:ppsa2").map(|r| r.1), Some(120), "and their hours");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_empty_answer_changes_nothing_and_a_complete_list_removes_only_what_is_gone() {
    let dir = scratch();
    let mut conn = db();
    stored_library(&mut conn);
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let before = library(&conn);
    let stub = crate::stub_http::serve(|t| if t.starts_with("/token") { (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into()) } else { (200, r#"{"titles":[]}"#.into()) });
    let wiping = Wiping::default();
    assert_eq!(sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &wiping, now: now() }), Ok(0));
    assert_eq!(library(&conn), before, "Sony saying 'no titles' deletes nothing");
    assert_eq!(psn_rows(&conn).len(), 3);

    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    let list = PsnList { titles: vec![title("PPSA1", 600, played), title("PPSA2", 120, played)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    apply_psn(&conn, "me", &list, None, now()).unwrap();
    assert_eq!(library(&conn), [("ps:ppsa1".to_string(), 600), ("ps:ppsa2".to_string(), 120)], "PPSA3 is genuinely gone from a complete list");

    let with_unreadable = PsnList { titles: vec![title("PPSA1", 600, played)], unreadable: vec!["ps:ppsa2".into()], skipped: 0, complete: true, images: vec![] };
    apply_psn(&conn, "me", &with_unreadable, None, now()).unwrap();
    assert_eq!(library(&conn).len(), 2, "a title on the list whose time couldn't be read stays");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_game_removed_from_a_complete_list_starts_over_when_it_reappears() {
    let mut conn = db();
    stored_library(&mut conn);
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played), title("PPSA2", 120, played)], now()).unwrap();
    assert_eq!(psn_rows(&conn).len(), 2, "PPSA3's baseline went with its library entry");
    apply(&mut conn, &[title("PPSA1", 600, played), title("PPSA2", 120, played), title("PPSA3", 500, played)], now()).unwrap();
    assert!(psn_sessions(&conn).is_empty(), "its 500 minutes are hours before Moth, not a session");
}

#[test]
fn a_partial_list_adds_and_updates_but_never_deletes() {
    let mut conn = db();
    stored_library(&mut conn);
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    let partial = PsnList { titles: vec![title("PPSA1", 650, played), title("PPSA9", 10, played)], unreadable: vec![], skipped: 0, complete: false, images: vec![] };
    assert_eq!(apply_psn(&conn, "me", &partial, None, now()).unwrap(), 1);
    let lib = library(&conn);
    assert_eq!(lib.len(), 4);
    assert_eq!(lib.iter().find(|g| g.0 == "ps:ppsa1").map(|g| g.1), Some(650));
}

fn reconnect_state(conn: &mut Connection, identity: &str) {
    stored_library(conn);
    save_row(conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, last_sync: Some((now() - chrono::Duration::days(21)).to_rfc3339()), fail_count: 4, last_fail: Some(now().to_rfc3339()), last_error: Some("Sign in again to keep refreshing.".into()), identity: Some(identity.into()), ..Default::default() }).unwrap();
}

#[test]
fn a_reconnect_to_the_same_account_keeps_its_baselines_and_records_the_gap() {
    let mut conn = db();
    reconnect_state(&mut conn, "acct1");
    let played = now() - chrono::Duration::days(2);
    let list = PsnList { titles: vec![title("PPSA1", 1200, played), title("PPSA2", 120, played), title("PPSA3", 30, played)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    assert_eq!(finish_psn_connect(&conn, &list, Some("acct1".into()), now()), Ok(3));
    assert_eq!(psn_sessions(&conn), [600.0], "the 21 days of play are a session, not 'before Moth'");
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.last_fail, row.last_error, row.identity.as_deref()), (0, None, None, Some("acct1")), "a good first sync ends the backoff");
    assert_eq!(row.last_sync, Some(now().to_rfc3339()));
}

#[test]
fn a_reconnect_with_another_account_starts_fresh() {
    let mut conn = db();
    reconnect_state(&mut conn, "acct1");
    let played = now() - chrono::Duration::days(2);
    let list = PsnList { titles: vec![title("PPSA1", 1200, played), title("PPSA7", 50, played)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    assert_eq!(finish_psn_connect(&conn, &list, Some("acct2".into()), now()), Ok(2));
    assert!(psn_sessions(&conn).is_empty(), "the other person's totals are before Moth");
    assert_eq!(psn_rows(&conn).iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(), [("ps:ppsa1", 1200), ("ps:ppsa7", 50)]);
    assert_eq!(library(&conn).len(), 2, "the first account's games are not mixed in");
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().identity.as_deref(), Some("acct2"));
}

#[test]
fn a_reconnect_whose_account_cant_be_told_is_the_same_account() {
    let mut conn = db();
    reconnect_state(&mut conn, "acct1");
    let day = now() - chrono::Duration::days(1);
    let list = PsnList { titles: vec![title("PPSA1", 640, day), title("PPSA2", 120, day), title("PPSA3", 30, day)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    assert_eq!(finish_psn_connect(&conn, &list, None, now()), Ok(3));
    assert_eq!(psn_sessions(&conn), [40.0]);
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().identity.as_deref(), Some("acct1"), "what was known is kept");
}

#[test]
fn a_connection_from_before_ids_that_shows_few_known_titles_asks_and_changes_nothing_until_answered() {
    let mut conn = db();
    reconnect_state(&mut conn, "ignored");
    conn.execute("UPDATE unofficial_state SET identity = NULL", []).unwrap();
    let day = now() - chrono::Duration::days(1);
    let stranger = PsnList { titles: vec![title("PPSA1", 1200, day), title("OTHER1", 50, day), title("OTHER2", 50, day)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    let before = psn_rows(&conn);
    assert_eq!(finish_psn_connect(&conn, &stranger, Some("acct9".into()), now()), Err(crate::choice_psn::ASKED.to_string()));
    assert_eq!(psn_rows(&conn), before, "nothing was removed or added");
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().identity, None);
    let q = crate::choice_questions::pending(&conn).unwrap().items.remove(0);
    let done = crate::choice_questions::answer(&conn, &q.id, crate::choice_psn::OTHER, None).unwrap();
    crate::choice_psn::apply(&conn, &done).unwrap();
    assert!(psn_sessions(&conn).is_empty(), "a different account's totals are not diffed against the old baselines");
    assert_eq!(psn_rows(&conn).len(), 3);
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().identity.as_deref(), Some("acct9"), "stored from now on");
}

#[test]
fn a_saved_answer_settles_an_unclear_reconnect_without_a_question() {
    let mut conn = db();
    reconnect_state(&mut conn, "ignored");
    conn.execute("UPDATE unofficial_state SET identity = NULL", []).unwrap();
    crate::choice_rules::remember(&conn, moth_core::choices::ChoiceKind::PsnAccount, moth_core::choices::ANY, crate::choice_psn::SAME).unwrap();
    let day = now() - chrono::Duration::days(1);
    let stranger = PsnList { titles: vec![title("PPSA1", 1200, day), title("OTHER1", 50, day)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    assert_eq!(finish_psn_connect(&conn, &stranger, None, now()), Ok(2));
    assert!(crate::choice_questions::pending(&conn).unwrap().items.is_empty());
    assert!(!psn_sessions(&conn).is_empty(), "the gain over the old baseline is a session, so the history was kept");
}

#[test]
fn a_title_that_once_read_badly_is_not_credited_whole_when_it_reads_again() {
    let conn = db();
    let played = now() - chrono::Duration::hours(1);
    let broken = PsnList { titles: vec![], unreadable: vec!["ps:old1".into()], skipped: 0, complete: true, images: vec![] };
    apply_psn(&conn, "me", &broken, Some(now() - chrono::Duration::hours(10)), now()).unwrap();
    assert!(library(&conn).is_empty(), "no library row for a title without a total");
    let fine = full(&[title("OLD1", 5000, played)]);
    apply_psn(&conn, "me", &fine, Some(now() - chrono::Duration::hours(10)), now()).unwrap();
    assert!(psn_sessions(&conn).is_empty());
    assert_eq!(library(&conn), [("ps:old1".to_string(), 5000)]);
}

#[test]
fn three_not_found_answers_in_a_row_mean_the_service_changed_and_a_good_sync_starts_over() {
    let dir = scratch();
    let mut conn = db();
    connected(&conn, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = bad_replies("gone", 404);
    for i in 1..=3 {
        let outcome = sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
        assert!(matches!(outcome, Err(Failure::Gone(_))), "{outcome:?}");
        record_at(&conn, Connector::PlayStation, outcome, now());
        let row = load_row(&conn, Connector::PlayStation).unwrap();
        assert_eq!((row.changed_count, row.broken_in.is_some(), row.fail_count), (i, i == 3, i), "after {i}");
    }
    record_at(&conn, Connector::PlayStation, Ok(0), now());
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().changed_count, 0);
    record_at(&conn, Connector::PlayStation, Err(Failure::Gone("x".into())), now());
    record_at(&conn, Connector::PlayStation, Err(Failure::Unreachable), now());
    record_at(&conn, Connector::PlayStation, Err(Failure::Gone("x".into())), now());
    assert_eq!(load_row(&conn, Connector::PlayStation).unwrap().broken_in, None);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn being_offline_backs_off_but_never_asks_to_sign_in_again() {
    let conn = db();
    connected(&conn, Connector::PlayStation, "me");
    for _ in 0..8 {
        record_at(&conn, Connector::PlayStation, Err(Failure::Unreachable), now());
    }
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.last_fail.is_some()), (8, true));
    assert_eq!(row.last_error.as_deref(), Some("Couldn't reach Sony; Moth tries again later."));
    assert!(!unofficial::may_retry(row.fail_count, Some(3600)));
    assert!(unofficial::may_retry(row.fail_count, Some(24 * 3600)), "never more than a day");
}

#[test]
fn the_account_is_read_from_the_access_token() {
    let claims = b64url(br#"{"account_id":"9988","sub":"x"}"#);
    assert_eq!(psn_identity(&format!("h.{claims}.s")).as_deref(), Some("9988"));
    assert_eq!(psn_identity("not a token"), None);
    assert_eq!(psn_identity("h.!!!.s"), None);
}

fn psn_stub_body(duration: &'static str) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            (200, format!(r#"{{"titles":[{{"titleId":"PPSA1","name":"G","category":"ps5_native_game"{duration}}}]}}"#))
        }
    })
}

#[test]
fn a_garbled_or_missing_duration_does_not_become_a_zero_baseline() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let wiping = Wiping::default();
    let sync = |conn: &mut Connection, duration: &'static str, hours: i64| {
        let stub = psn_stub_body(duration);
        let n = net(&stub);
        let out = sync_psn(conn, &dir, &Ctx { net: &n, wiping: &wiping, now: now() + chrono::Duration::hours(hours) });
        let shown = out.as_ref().map(|n| *n).map_err(|_| ());
        record_at(conn, Connector::PlayStation, out, now() + chrono::Duration::hours(hours));
        shown
    };
    connected(&conn, Connector::PlayStation, "me");
    assert_eq!(sync(&mut conn, r#","playDuration":"PT10H""#, 0), Ok(0));
    assert_eq!(sync(&mut conn, r#","playDuration":"garbage""#, 1), Ok(0));
    assert_eq!(sync(&mut conn, "", 2), Ok(0));
    assert_eq!(psn_rows(&conn), [("ps:ppsa1".to_string(), 600, None)], "the baseline is still 600");
    assert_eq!(sync(&mut conn, r#","playDuration":"PT10H10M""#, 3), Ok(1));
    assert_eq!(psn_sessions(&conn), [10.0], "only the 10 new minutes, not 610");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_lower_total_is_not_taken_until_a_second_sync_agrees_and_never_double_counts() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now()).unwrap();
    apply(&mut conn, &[title("PPSA1", 0, played)], now() + chrono::Duration::minutes(1)).unwrap();
    assert_eq!(psn_rows(&conn), [("ps:ppsa1".to_string(), 600, Some(0))]);
    assert_eq!(library(&conn), [("ps:ppsa1".to_string(), 600)], "the Library keeps showing 600");
    assert_eq!(apply(&mut conn, &[title("PPSA1", 610, played)], now() + chrono::Duration::minutes(2)).unwrap(), 1);
    assert_eq!(psn_sessions(&conn), [10.0]);
    assert_eq!(psn_rows(&conn), [("ps:ppsa1".to_string(), 610, None)]);
}

#[test]
fn a_gain_is_cut_to_the_time_since_the_last_sync() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now()).unwrap();
    let list = full(&[title("PPSA1", 600 + 9000, played)]);
    apply_psn(&conn, "me", &list, Some(now() - chrono::Duration::hours(3)), now()).unwrap();
    assert_eq!(psn_sessions(&conn), [240.0], "3 hours and the slack, not 150 hours");
    assert_eq!(psn_rows(&conn)[0].1, 9600);
}

#[test]
fn a_game_first_played_after_connecting_is_play_with_moth() {
    let conn = db();
    let connected_at = now() - chrono::Duration::hours(30);
    let played = now() - chrono::Duration::hours(5);
    let list = full(&[title("NEWGAME", 95, played), title("OLDGAME", 900, connected_at - chrono::Duration::days(60))]);
    assert_eq!(apply_psn(&conn, "me", &list, Some(connected_at), now()).unwrap(), 1);
    let sessions = repo::load_sessions(&conn).unwrap();
    assert_eq!((sessions[0].appid.as_str(), sessions[0].minutes), ("ps:newgame", Some(95.0)));
    assert_eq!(sessions.len(), 1);
}

fn bad_replies(body: &'static str, status: u16) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| if t.starts_with("/token") { (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into()) } else { (status, body.into()) })
}

#[test]
fn a_captive_portal_a_404_a_500_or_nothing_is_a_bad_day_not_a_changed_service() {
    for (body, status) in [("<html>Welcome to the hotel wifi</html>", 200), ("", 500), ("", 200), ("oops", 502)] {
        let dir = scratch();
        let mut conn = db();
        connected(&conn, Connector::PlayStation, "me");
        save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
        let stub = bad_replies(body, status);
        let outcome = sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
        assert_eq!(outcome, Err(Failure::Unreachable), "{status} {body:?}");
        record_at(&conn, Connector::PlayStation, outcome, now());
        let row = load_row(&conn, Connector::PlayStation).unwrap();
        assert_eq!(row.broken_in, None, "{status}: sync stays allowed");
        assert_eq!((row.fail_count, row.last_error.as_deref()), (1, Some("Couldn't reach Sony; Moth tries again later.")));
        std::fs::remove_dir_all(dir).ok();
    }
}

#[test]
fn a_portal_answering_the_sign_in_step_asks_nobody_to_sign_in_again() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|_| (200, "<html>log in to the wifi</html>".into()));
    let outcome = sync_psn(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
    assert_eq!(outcome, Err(Failure::Unreachable));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn nintendo_bad_days_are_retried_and_only_json_of_a_new_shape_is_a_change() {
    for (body, status, expect) in [("<html>portal</html>", 200, Failure::Unreachable), ("", 503, Failure::Unreachable)] {
        let dir = scratch();
        let mut conn = db();
        save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
        let stub = crate::stub_http::serve(move |t| if t.starts_with("/acc/api/token") { (200, r#"{"access_token":"A"}"#.into()) } else { (status, body.into()) });
        let outcome = sync_nintendo(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
        assert_eq!(outcome, Err(expect), "{status} {body:?}");
        std::fs::remove_dir_all(dir).ok();
    }
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let stub = crate::stub_http::serve(|t| if t.starts_with("/acc/api/token") { (200, r#"{"access_token":"A"}"#.into()) } else { (200, r#"{"consoles":[]}"#.into()) });
    let outcome = sync_nintendo(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
    assert!(matches!(outcome, Err(Failure::Changed(_))), "{outcome:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn nintendo_numbers_from_the_service_are_clamped_through_a_whole_sync() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::Nintendo, &Secret { token: "S".into(), user_id: "n1".into() }).unwrap();
    let stub = nintendo_stub(&["c1"], |_| r#"{"items":[{"date":"2026-10-15","timeZoneUtcOffsetSeconds":3600,"devicePlayers":[{"playedApps":[{"applicationId":"ZZZ","playingTime":9223372036854775807},{"applicationId":"YYY","playingTime":9223372036854775807}]}],"anonymousPlayer":{"playedApps":[{"applicationId":"ZZZ","playingTime":9223372036854775807}]}}]}"#.into());
    let outcome = sync_nintendo(&mut conn, &dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() });
    assert_eq!(outcome, Ok(2));
    assert_eq!(nintendo_minutes(&conn, "ZZZ"), [1440.0], "a day is at most 24 hours");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn disconnect_waits_for_a_sync_in_flight_and_the_token_stays_deleted() {
    let dir = scratch();
    let path = dir.join("moth.sqlite3");
    let mut syncing = crate::db::open(&path).unwrap();
    let disconnecting = crate::db::open(&path).unwrap();
    connected(&disconnecting, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate = release.clone();
    let stub = crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            let from = std::time::Instant::now();
            while !gate.load(std::sync::atomic::Ordering::Acquire) && from.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(5));
            }
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            (200, r#"{"titles":[{"titleId":"PPSA1","name":"G","category":"ps5_native_game","playDuration":"PT1H"}]}"#.into())
        }
    });
    let (base, d1) = (net(&stub), dir.clone());
    let slow = std::thread::spawn(move || sync_one(&mut syncing, &d1, Connector::PlayStation, &Ctx { net: &base, wiping: &Wiping::default(), now: now() }));
    wait_until(|| stub.count("/token") > 0);
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (done, d2) = (finished.clone(), dir.clone());
    let disc = std::thread::spawn(move || {
        disconnect(&disconnecting, &d2, Connector::PlayStation).unwrap();
        done.store(true, std::sync::atomic::Ordering::Release);
        disconnecting
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(!finished.load(std::sync::atomic::Ordering::Acquire), "disconnect waits for the sync");
    release.store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(slow.join().unwrap(), Ok(0));
    let conn = disc.join().unwrap();
    assert!(!auth_path(&dir, Connector::PlayStation).exists(), "the sync's rotated token is deleted, not left behind");
    assert!(!load_row(&conn, Connector::PlayStation).unwrap().connected);
    assert_eq!(repo::load_owned_games(&conn, "playstation:me").unwrap().len(), 1, "the games stay");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_recorded_sync_notes_its_outcome_before_a_waiting_disconnect_runs() {
    let dir = scratch();
    let path = dir.join("moth.sqlite3");
    let mut syncing = crate::db::open(&path).unwrap();
    let disconnecting = crate::db::open(&path).unwrap();
    connected(&disconnecting, Connector::PlayStation, "me");
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate = release.clone();
    let stub = crate::stub_http::serve(move |t| {
        if t.starts_with("/token") {
            let from = std::time::Instant::now();
            while !gate.load(std::sync::atomic::Ordering::Acquire) && from.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(5));
            }
            (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into())
        } else {
            (200, r#"{"titles":[]}"#.into())
        }
    });
    let (base, d1) = (net(&stub), dir.clone());
    let slow = std::thread::spawn(move || sync_one_recorded(&mut syncing, &d1, Connector::PlayStation, &Ctx { net: &base, wiping: &Wiping::default(), now: now() }));
    wait_until(|| stub.count("/token") > 0);
    let d2 = dir.clone();
    let disc = std::thread::spawn(move || {
        disconnect(&disconnecting, &d2, Connector::PlayStation).unwrap();
        disconnecting
    });
    std::thread::sleep(Duration::from_millis(200));
    release.store(true, std::sync::atomic::Ordering::Release);
    slow.join().unwrap().ok();
    let conn = disc.join().unwrap();
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert!(!row.connected, "the disconnect is the last write");
    assert_eq!(row.last_error, None);
    assert!(row.last_sync.is_some(), "the sync's outcome was recorded before the disconnect");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_sync_queued_behind_a_disconnect_records_nothing_on_the_disconnected_row() {
    let dir = scratch();
    let mut conn = db();
    connected(&conn, Connector::PlayStation, "me");
    disconnect(&conn, &dir, Connector::PlayStation).unwrap();
    let outcome = sync_one(&mut conn, &dir, Connector::PlayStation, &Ctx { net: &Net::live(), wiping: &Wiping::default(), now: now() });
    assert!(matches!(outcome, Err(Failure::SignIn(_))));
    record_at(&conn, Connector::PlayStation, outcome, now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.connected, row.fail_count, row.last_error), (false, 0, None));
}

fn nintendo_session_ids(conn: &Connection) -> Vec<(i64, f64, bool)> {
    repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.source.as_deref() == Some("nintendo")).map(|s| (s.id, s.minutes.unwrap_or(0.0), s.edited)).collect()
}

fn switch_minutes(conn: &Connection) -> i64 {
    conn.query_row("SELECT minutes FROM switch_play", [], |r| r.get(0)).unwrap()
}

#[test]
fn a_session_the_person_edited_is_kept_when_its_day_grows() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 40)]).unwrap();
    let (id, ..) = nintendo_session_ids(&conn)[0];
    let row = repo::load_sessions(&conn).unwrap().remove(0);
    repo::update_session_by_id(&conn, id, &row.start, row.end.as_deref().unwrap(), 55.0).unwrap();
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 95)]).unwrap(), 0, "the day is the person's now");
    assert_eq!(nintendo_session_ids(&conn), [(id, 55.0, true)], "their 55 minutes stay, nothing is added");
    assert_eq!(switch_minutes(&conn), 95, "the service's figure is noted so it isn't retried every sync");
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 95)]).unwrap(), 0);
}

#[test]
fn a_session_the_person_moved_or_deleted_is_not_added_again() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 40), play("d1", "BBB", 20)]).unwrap();
    let sessions = repo::load_sessions(&conn).unwrap();
    let a = sessions.iter().find(|s| s.appid == "switch:aaa").unwrap();
    repo::update_session_by_id(&conn, a.id, "2026-10-15T20:00:00+00:00", "2026-10-15T20:40:00+00:00", 40.0).unwrap();
    let b = sessions.iter().find(|s| s.appid == "switch:bbb").unwrap();
    repo::delete_session_by_id(&conn, b.id).unwrap();
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 90), play("d1", "BBB", 50)]).unwrap(), 0);
    let now_sessions = nintendo_session_ids(&conn);
    assert_eq!(now_sessions.len(), 1, "no duplicate of the moved one, no revival of the deleted one: {now_sessions:?}");
    assert_eq!((now_sessions[0].1, now_sessions[0].2), (40.0, true));
}

#[test]
fn a_session_moved_to_another_game_is_not_duplicated() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 40)]).unwrap();
    let (id, ..) = nintendo_session_ids(&conn)[0];
    repo::move_session_by_id(&conn, id, "switch:other").unwrap();
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 70)]).unwrap(), 0);
    assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);
}

#[test]
fn an_edited_legacy_session_without_a_stored_start_is_left_alone() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 40)]).unwrap();
    conn.execute("UPDATE switch_play SET start = NULL", []).unwrap();
    let (id, ..) = nintendo_session_ids(&conn)[0];
    conn.execute("UPDATE sessions SET edited = 1, minutes = 33 WHERE id = ?1", [id]).unwrap();
    assert_eq!(apply_days(&conn, "n1", &[play("d1", "AAA", 80)]).unwrap(), 0);
    assert_eq!(nintendo_session_ids(&conn), [(id, 33.0, true)]);
}

fn psn_sync_with(dir: &Path, conn: &mut Connection, titles: &'static str) -> Result<u32, Failure> {
    let stub = crate::stub_http::serve(move |t| if t.starts_with("/token") { (200, r#"{"access_token":"A","refresh_token":"R2"}"#.into()) } else { (200, titles.into()) });
    sync_psn(conn, dir, &Ctx { net: &net(&stub), wiping: &Wiping::default(), now: now() })
}

fn psn_baselines(conn: &Connection) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = psn_previous(conn).unwrap().into_iter().collect();
    v.sort();
    v
}

#[test]
fn a_known_title_sent_without_a_name_keeps_its_row_and_baseline_on_a_complete_list() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let first = r#"{"titles":[{"titleId":"PPSA1","name":"One","category":"ps5_native_game","playDuration":"PT10H"},{"titleId":"PPSA2","name":"Two","category":"ps5_native_game","playDuration":"PT5H"}]}"#;
    psn_sync_with(&dir, &mut conn, first).unwrap();
    let before = psn_baselines(&conn);
    assert_eq!(before, [("ps:ppsa1".to_string(), 600), ("ps:ppsa2".to_string(), 300)]);
    let second = r#"{"titles":[{"titleId":"PPSA1","name":"One","category":"ps5_native_game","playDuration":"PT10H"},{"titleId":"PPSA2","name":"","category":"ps5_native_game","playDuration":"PT5H"}]}"#;
    psn_sync_with(&dir, &mut conn, second).unwrap();
    assert_eq!(psn_baselines(&conn), before, "the unnamed title kept its baseline");
    let rows = repo::load_owned_games(&conn, &bucket(Connector::PlayStation, "me")).unwrap();
    assert_eq!(rows["ps:ppsa2"].playtime_minutes, 300);
    assert!(repo::load_sessions(&conn).unwrap().is_empty(), "no fake session when the name comes back");
    psn_sync_with(&dir, &mut conn, first).unwrap();
    assert!(repo::load_sessions(&conn).unwrap().is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_list_with_a_row_that_has_no_usable_id_removes_nothing() {
    let dir = scratch();
    let mut conn = db();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let first = r#"{"titles":[{"titleId":"PPSA1","name":"One","category":"ps5_native_game","playDuration":"PT10H"},{"titleId":"PPSA2","name":"Two","category":"ps5_native_game","playDuration":"PT5H"}]}"#;
    psn_sync_with(&dir, &mut conn, first).unwrap();
    let with_junk = r#"{"titles":[{"titleId":"PPSA1","name":"One","category":"ps5_native_game","playDuration":"PT10H"},{"name":"No id","playDuration":"PT1H"}]}"#;
    psn_sync_with(&dir, &mut conn, with_junk).unwrap();
    assert_eq!(psn_baselines(&conn).len(), 2, "PPSA2 may be the row that lost its id");
    assert!(repo::load_owned_games(&conn, &bucket(Connector::PlayStation, "me")).unwrap().contains_key("ps:ppsa2"));
    let clean = r#"{"titles":[{"titleId":"PPSA1","name":"One","category":"ps5_native_game","playDuration":"PT10H"}]}"#;
    psn_sync_with(&dir, &mut conn, clean).unwrap();
    assert_eq!(psn_baselines(&conn).len(), 1, "a clean complete list still removes what is gone");
    std::fs::remove_dir_all(dir).ok();
}

fn nintendo_connect_stub(moon: (u16, &'static str)) -> crate::stub_http::Stub {
    crate::stub_http::serve(move |t| {
        if t.starts_with("/acc/api/session_token") {
            (200, r#"{"session_token":"S"}"#.into())
        } else if t.starts_with("/acc/api/token") {
            (200, r#"{"access_token":"A"}"#.into())
        } else if t.starts_with("/me") {
            (200, r#"{"id":"n1"}"#.into())
        } else {
            (moon.0, moon.1.into())
        }
    })
}

fn connect_nintendo_against(stub: &crate::stub_http::Stub) -> (Result<u32, String>, Connection, PathBuf) {
    let dir = scratch();
    let mut conn = db();
    let login = NintendoLogin::default();
    *login.0.lock().unwrap() = Some(("ST".into(), "VER".into()));
    let link = format!("{}?state=ST&session_token_code=CODE", nintendo::REDIRECT_URI);
    let result = connect_nintendo_via(&net(stub), &mut conn, &dir, &Wiping::default(), &login, &link);
    (result, conn, dir)
}

#[test]
fn a_failed_first_nintendo_sync_is_recorded_so_settings_shows_why() {
    let down = nintendo_connect_stub((503, ""));
    let (result, conn, dir) = connect_nintendo_against(&down);
    assert_eq!(result, Err("Couldn't reach Nintendo; Moth tries again later.".to_string()));
    let row = load_row(&conn, Connector::Nintendo).unwrap();
    assert!(row.connected, "the sign-in was kept");
    assert_eq!(row.last_error.as_deref(), Some("Couldn't reach Nintendo; Moth tries again later."));
    std::fs::remove_dir_all(dir).ok();

    let changed = nintendo_connect_stub((200, r#"{"consoles":[]}"#));
    let (result, conn, dir) = connect_nintendo_against(&changed);
    assert_eq!(result, Err(unofficial::stopped_working(moth_core::i18n::Lang::English, Connector::Nintendo)));
    assert_eq!(load_row(&conn, Connector::Nintendo).unwrap().broken_in.as_deref(), Some(APP_VERSION), "a changed service is marked like any other sync would");
    std::fs::remove_dir_all(dir).ok();

    let fine = nintendo_connect_stub((200, r#"{"items":[]}"#));
    let (result, conn, dir) = connect_nintendo_against(&fine);
    assert_eq!(result, Ok(0));
    let row = load_row(&conn, Connector::Nintendo).unwrap();
    assert!(row.connected && row.last_error.is_none() && row.last_sync.is_some());
    std::fs::remove_dir_all(dir).ok();
}
fn console_log(conn: &Connection, account: &str) -> moth_core::events::EventLog {
    crate::session_events::load_target(conn, &format!("console:{account}")).unwrap()
}

fn table_pairs(conn: &Connection) -> (std::collections::HashMap<String, i64>, std::collections::HashMap<String, i64>) {
    let rows = psn_rows(conn);
    (rows.iter().map(|r| (r.0.clone(), r.1)).collect(), rows.iter().filter_map(|r| r.2.map(|l| (r.0.clone(), l))).collect())
}

#[test]
fn the_console_log_replays_to_the_psn_table_after_a_run_of_syncs() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    let mut at = now();
    for (a, b) in [(600, 100), (672, 100), (672, 100), (300, 100), (300, 100), (700, 90), (700, 120)] {
        at += chrono::Duration::hours(1);
        apply(&mut conn, &[title("PPSA1", a, played), title("PPSA2", b, played)], at).unwrap();
    }
    let state = moth_core::events::console::psn_fold(&console_log(&conn, "me"), "me");
    assert_eq!((state.previous, state.lower), table_pairs(&conn));
}

#[test]
fn a_switch_sync_stores_only_new_or_grown_days_under_the_account() {
    let conn = db();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 20)]).unwrap();
    apply_days(&conn, "n1", &[play("d1", "AAA", 30), play("d1", "BBB", 40)]).unwrap();
    let log = console_log(&conn, "n1");
    let snaps = log.live().into_iter().filter(|e| matches!(e.payload, moth_core::events::Payload::Fact(moth_core::events::Fact::ConsoleSnapshot { .. }))).count();
    assert_eq!(snaps, 3);
    let days = moth_core::events::console::switch_days(&log, "n1");
    assert_eq!(days.len(), 2);
    assert_eq!(days[&("d1".to_string(), NaiveDate::from_ymd_opt(2026, 10, 15).unwrap(), "BBB".to_string())], 40);
    let target: String = conn.query_row("SELECT DISTINCT target FROM event_log WHERE kind = 'console_snapshot'", [], |r| r.get(0)).unwrap();
    assert_eq!(target, "console:n1");
}

#[test]
fn a_different_account_starts_the_psn_history_over() {
    let mut conn = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now()).unwrap();
    console_events::forget_psn(&conn, now().timestamp() + 3600).unwrap();
    conn.execute("DELETE FROM psn_minutes", []).unwrap();
    apply(&mut conn, &[title("PPSA9", 50, played)], now() + chrono::Duration::hours(1)).unwrap();
    let state = moth_core::events::console::psn_fold(&console_log(&conn, "me"), "me");
    assert_eq!(state.previous.keys().collect::<Vec<_>>(), ["ps:ppsa9"]);
    assert_eq!(state.previous, table_pairs(&conn).0);
}

#[test]
fn the_baseline_move_gives_old_tables_their_first_events_and_runs_once() {
    let conn = db();
    conn.execute("INSERT INTO psn_minutes(appid, minutes, lower) VALUES ('ps:a', 600, NULL), ('ps:b', 200, 150), ('ps:c', -1, NULL)", []).unwrap();
    conn.execute("INSERT INTO switch_play(device, date, application_id, minutes) VALUES ('d1', '2026-10-15', 'AAA', 30)", []).unwrap();
    console_events::migrate(&conn).unwrap();
    let state = moth_core::events::console::psn_fold(&console_log(&conn, "me"), "me");
    assert_eq!(state.previous.len(), 3);
    assert_eq!(state.lower.get("ps:b"), Some(&150));
    assert_eq!(moth_core::events::console::switch_days(&console_log(&conn, "unknown"), "unknown").len(), 1);
    let count = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind LIKE 'console_%'", [], |r| r.get(0)).unwrap();
    let first = count(&conn);
    console_events::migrate(&conn).unwrap();
    assert_eq!(count(&conn), first);
}

fn copy_events(from: &Connection, to: &Connection) {
    let mut stmt = from.prepare("SELECT device, seq, wall_ms, counter, kind, target, json FROM event_log WHERE kind LIKE 'console_%'").unwrap();
    let rows: Vec<(String, i64, i64, i64, String, String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).unwrap().map(Result::unwrap).collect();
    for r in rows {
        to.execute("INSERT OR IGNORE INTO event_log(device, seq, wall_ms, counter, kind, target, json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![r.0, r.1, r.2, r.3, r.4, r.5, r.6]).unwrap();
    }
}

fn session_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap()
}

#[test]
fn readings_from_another_device_become_sessions_once_and_removed_ones_stay_gone() {
    let mut a = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    let mut at = now();
    for m in [600, 672, 700] {
        at += chrono::Duration::hours(1);
        apply(&mut a, &[title("PPSA1", m, played)], at).unwrap();
    }
    apply_days(&a, "n1", &[play("d1", "AAA", 30)]).unwrap();
    let made = session_count(&a);
    assert!(made >= 2);

    let b = db();
    copy_events(&a, &b);
    let first = console_events::reconcile(&b).unwrap();
    assert_eq!(first.added as i64, made);
    assert_eq!(session_count(&b), made);
    assert_eq!(console_events::reconcile(&b).unwrap(), console_events::Reconciled::default());

    let id: i64 = b.query_row("SELECT id FROM sessions ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap();
    crate::repo::delete_session_by_id(&b, id).unwrap();
    console_events::migrate(&b).unwrap();
    assert_eq!(session_count(&b), made - 1);
}

#[test]
fn a_device_does_not_duplicate_the_sessions_its_own_syncs_made() {
    let mut a = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut a, &[title("PPSA1", 600, played)], now()).unwrap();
    apply(&mut a, &[title("PPSA1", 672, played)], now() + chrono::Duration::hours(1)).unwrap();
    apply_days(&a, "n1", &[play("d1", "AAA", 30)]).unwrap();
    let before = session_count(&a);
    assert_eq!(console_events::reconcile(&a).unwrap(), console_events::Reconciled::default());
    assert_eq!(session_count(&a), before);
}

#[test]
fn a_switch_day_that_grew_elsewhere_lengthens_its_unedited_session() {
    let a = db();
    apply_days(&a, "n1", &[play("d1", "AAA", 30)]).unwrap();
    let b = db();
    copy_events(&a, &b);
    console_events::reconcile(&b).unwrap();
    apply_days(&a, "n1", &[play("d1", "AAA", 50)]).unwrap();
    let wiped = b.execute("DELETE FROM event_log WHERE kind LIKE 'console_%'", []).unwrap();
    assert!(wiped > 0);
    copy_events(&a, &b);
    let r = console_events::reconcile(&b).unwrap();
    assert_eq!((r.added, r.grown), (0, 1));
    let minutes: f64 = b.query_row("SELECT minutes FROM sessions WHERE source = 'nintendo'", [], |r| r.get(0)).unwrap();
    assert_eq!(minutes, 50.0);
}

#[test]
fn a_poll_another_device_made_moves_this_devices_baseline_so_play_counts_once() {
    let mut a = db();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 19, 0, 0).unwrap();
    apply(&mut a, &[title("PPSA1", 600, played)], now()).unwrap();
    let mut b = db();
    copy_events(&a, &b);
    console_events::reconcile(&b).unwrap();
    assert_eq!(psn_rows(&b), psn_rows(&a));
    assert_eq!(apply(&mut a, &[title("PPSA1", 672, played)], now() + chrono::Duration::hours(1)).unwrap(), 1);
    copy_events(&a, &b);
    console_events::reconcile(&b).unwrap();
    assert_eq!(psn_rows(&b), [("ps:ppsa1".to_string(), 672, None)], "the baseline follows the shared log");
    assert_eq!(apply(&mut b, &[title("PPSA1", 672, played)], now() + chrono::Duration::hours(2)).unwrap(), 0, "the gain was already counted by the other device");
    assert_eq!(psn_sessions(&b), psn_sessions(&a));
    assert_eq!(psn_sessions(&b), [72.0]);
}

#[test]
fn a_playstation_sync_reads_trophies_with_its_own_token_and_a_trophy_failure_never_fails_it() {
    let dir = scratch();
    let mut conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    save_secret(&dir, Connector::PlayStation, &Secret { token: "R1".into(), user_id: "me".into() }).unwrap();
    let stub = crate::stub_http::serve(|t| {
        if t.starts_with("/token") {
            (200, r#"{"access_token":"ACCESS","refresh_token":"R2"}"#.into())
        } else if t.starts_with("/titles") {
            (200, r#"{"titles":[{"titleId":"PPSA01234_00","name":"Elden Ring","category":"ps5_native_game","playDuration":"PT10H"}]}"#.into())
        } else if t.starts_with("/trophy/v1/users/me/titles/trophyTitles?npTitleIds=PPSA01234_00") {
            (200, r#"{"titles":[{"npTitleId":"PPSA01234_00","trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","definedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":0},"earnedTrophies":{"bronze":1,"silver":0,"gold":0,"platinum":0}}]}]}"#.into())
        } else if t.starts_with("/trophy/v1/users/me/trophyTitles") {
            (200, r#"{"trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","definedTrophies":{"bronze":1},"earnedTrophies":{"bronze":1}}],"totalItemCount":1}"#.into())
        } else if t.starts_with("/trophy/v1/users/me/npCommunicationIds/NPWR20188_00/trophyGroups/all/trophies?npServiceName=trophy2") {
            (200, r#"{"trophies":[{"trophyId":0,"earned":true,"earnedDateTime":"2026-10-15T19:00:00Z","trophyType":"bronze","trophyEarnedRate":"64.0"}]}"#.into())
        } else if t.starts_with("/trophy/v1/npCommunicationIds/NPWR20188_00/trophyGroups/all/trophies?npServiceName=trophy2") {
            (200, r#"{"trophies":[{"trophyId":0,"trophyType":"bronze","trophyName":"Shardbearer"}]}"#.into())
        } else {
            (404, "{}".into())
        }
    });
    let mut with_trophies = net(&stub);
    with_trophies.psn_trophy = Some(format!("{}/trophy", stub.base));
    sync_psn(&mut conn, &dir, &Ctx { net: &with_trophies, wiping: &Wiping::default(), now: now() }).unwrap();
    let doc = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
    let list = moth_core::achievements::parse_list(&doc["ps:ppsa01234_00"]);
    assert_eq!(list.iter().map(|a| (a.name.as_deref(), a.unlocked, a.percent)).collect::<Vec<_>>(), [(Some("Shardbearer"), true, Some(64.0))]);
    assert!(stub.heads().iter().filter(|h| h.contains("/trophy/")).all(|h| h.to_lowercase().contains("authorization: bearer access")), "the sync's own access token");
    let down = crate::stub_http::serve(|t| if t.starts_with("/token") { (200, r#"{"access_token":"A","refresh_token":"R3"}"#.into()) } else if t.starts_with("/titles") { (200, r#"{"titles":[]}"#.into()) } else { (500, "{}".into()) });
    let mut broken = net(&down);
    broken.psn_trophy = Some(format!("{}/trophy", down.base));
    assert!(sync_psn(&mut conn, &dir, &Ctx { net: &broken, wiping: &Wiping::default(), now: now() }).is_ok(), "trophies are best effort");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_german_reader_gets_the_connect_refusals_and_waits_in_german() {
    let de = moth_core::i18n::Lang::German;
    let refused = Failure::SignIn(SIGN_IN_WHY[0].into()).connect_sentence(de, Connector::PlayStation);
    assert!(refused.contains("playstation.com") && !refused.contains("didn't accept"), "{refused}");
    let waiting = Failure::Waiting(crate::choice_psn::ASKED.to_string()).sentence(de, Connector::PlayStation);
    assert!(!waiting.contains("Moth can't tell"), "{waiting}");
    assert_ne!(Failure::Wiping.sentence(de, Connector::PlayStation), moth_core::background::Refusal::Wiping.message());
    assert!(!moth_core::nintendo::code_from_link(de, "https://example.com", "st").unwrap_err().contains("That isn't"));
}

#[test]
fn a_gain_merged_with_remote_play_is_not_counted_as_new() {
    let mut conn = db_deducting_streams();
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    apply(&mut conn, &[title("PPSA1", 600, played)], now).unwrap();
    stream_session(&conn, played - chrono::Duration::minutes(72), 72);
    assert_eq!(apply(&mut conn, &[title("PPSA1", 672, played)], now + chrono::Duration::hours(1)).unwrap(), 0, "the stream already holds it");
    stream_session(&conn, now + chrono::Duration::hours(3), 10);
    let later = now + chrono::Duration::hours(5);
    assert_eq!(apply(&mut conn, &[title("PPSA1", 702, later)], now + chrono::Duration::hours(6)).unwrap(), 1, "part of it is left, so it is new");
    assert_eq!(psn_sessions(&conn), vec![20.0]);
}

#[test]
fn a_merge_of_an_older_gain_does_not_take_from_this_pass() {
    let conn = db();
    assert_eq!(psn_gain_the_next_reconcile_merges(&conn), 1);
    let played = Utc.with_ymd_and_hms(2026, 10, 16, 20, 0, 0).unwrap();
    let other = psn::Title { title_id: "PPSA2".into(), name: "Game PPSA2".into(), category: "ps5_native_game".into(), minutes: 100, last_played: Some(played) };
    let first = PsnList { titles: vec![psn::Title { last_played: Some(played - chrono::Duration::hours(2)), ..other.clone() }], unreadable: vec!["ps:ppsa1".into()], skipped: 0, complete: false, images: vec![] };
    let grown = PsnList { titles: vec![psn::Title { minutes: 140, ..other }], ..first.clone() };
    apply_psn(&conn, "me", &first, None, played - chrono::Duration::hours(1)).unwrap();
    assert_eq!(apply_psn(&conn, "me", &grown, None, played + chrono::Duration::hours(1)).unwrap(), 1, "the old gain merged away is not this pass's");
    assert_eq!(psn_session_count(&conn), 1);
}

#[test]
fn a_disconnect_of_one_connector_does_not_wait_for_another_ones_sync() {
    let hold = std::thread::spawn(|| {
        let _g = running(Connector::PlayStation);
        std::thread::sleep(Duration::from_millis(900));
    });
    std::thread::sleep(Duration::from_millis(50));
    let t = std::time::Instant::now();
    drop(running(Connector::Nintendo));
    assert!(t.elapsed() < Duration::from_millis(450), "Nintendo is not behind PlayStation");
    let t = std::time::Instant::now();
    drop(running(Connector::PlayStation));
    assert!(t.elapsed() >= Duration::from_millis(300), "the same connector still waits");
    hold.join().unwrap();
}

#[test]
fn being_offline_or_limited_spaces_out_automatic_tries() {
    let conn = db();
    connected(&conn, Connector::PlayStation, "me");
    record_at(&conn, Connector::PlayStation, Err(Failure::Unreachable), now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.last_fail.is_some(), row.retry_at), (1, true, None));
    assert!(!unofficial::may_retry(row.fail_count, Some(60)), "not again on the next routines pass");
    record_at(&conn, Connector::PlayStation, Err(Failure::Local("disk".into())), now());
    record_at(&conn, Connector::PlayStation, Err(Failure::Limited(7200)), now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!(row.fail_count, 3);
    assert_eq!(row.retry_at.as_deref().and_then(parse_time), Some(now() + chrono::Duration::hours(2)));
    record_at(&conn, Connector::PlayStation, Ok(1), now());
    let row = load_row(&conn, Connector::PlayStation).unwrap();
    assert_eq!((row.fail_count, row.last_fail, row.retry_at), (0, None, None));
}

#[test]
fn a_429_is_limited_for_its_retry_after_and_the_routines_leave_it_alone() {
    let stub = crate::stub_http::serve_posted_raw(|_, _| (crate::stub_http::Answer::status(429), vec![("Retry-After", "120".to_string())]));
    let http = client(false).unwrap();
    assert_eq!(text(http.get(format!("{}/x", stub.base)).send(), "the play history"), Err(Failure::Limited(120)));
    let dir = scratch();
    let mut conn = db();
    on(&conn);
    let user = repo::current_user(&conn).unwrap();
    repo::set_settings_toggle(&conn, &user, crate::routines::AUTO_SYNC_KEY, true).unwrap();
    save_row(&conn, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, retry_at: Some((now() + chrono::Duration::minutes(5)).to_rfc3339()), ..Default::default() }).unwrap();
    assert!(sync_due(&mut conn, &dir, &Ctx { net: &Net::live(), wiping: &Wiping::default(), now: now() }).is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn json_text_checks_without_keeping_a_tree_and_json_value_parses_once() {
    assert_eq!(json_text("{\"a\":1}".into()), Ok("{\"a\":1}".to_string()));
    assert_eq!(json_text("<html>".into()), Err(Failure::Unreachable));
    assert_eq!(json_value("[1]").unwrap(), serde_json::json!([1]));
    assert!(client(true).is_ok() && client(false).is_ok() && FOLLOWING.get().is_some() && NOT_FOLLOWING.get().is_some(), "built once, then shared");
}

#[test]
fn a_refused_sign_in_reads_as_expired_in_any_language_until_a_good_sync() {
    use moth_core::connector_state::ConnectorState;
    let conn = db();
    repo::set_settings_value(&conn, &repo::current_user(&conn).unwrap(), "language", "de").unwrap();
    connected(&conn, Connector::PlayStation, "me");
    let state = |conn: &Connection| view(conn).unwrap().rows.into_iter().find(|r| r.id == "playstation").unwrap().line.state;
    record_at(&conn, Connector::PlayStation, Err(Failure::SignIn(SIGN_IN_WHY[7].into())), now());
    assert_eq!(state(&conn), ConnectorState::LoginExpired);
    record_at(&conn, Connector::PlayStation, Err(Failure::Unreachable), now());
    assert_eq!(state(&conn), ConnectorState::Failed, "a bad day after it is not a sign-in problem");
    record_at(&conn, Connector::PlayStation, Err(Failure::SignIn(SIGN_IN_WHY[7].into())), now());
    record_at(&conn, Connector::PlayStation, Ok(1), Utc::now());
    assert_eq!(state(&conn), ConnectorState::Connected);
}

#[test]
fn a_library_only_read_adds_without_hours_and_removes_only_after_a_whole_list() {
    let conn = db();
    let games = |ids: &[&str]| ids.iter().map(|a| (a.to_string(), format!("Game {a}"))).collect::<Vec<_>>();
    let apply = |ids: &[&str], complete: bool| apply_library_in(&conn, &LibraryRead { connector: Connector::Nintendo, account: "me", games: &games(ids), complete }).unwrap();
    let owned = || repo::load_owned_games(&conn, "switch:me").unwrap();
    assert_eq!(apply(&["a", "b"], false), 2);
    conn.execute("UPDATE owned_games SET playtime_minutes = 90 WHERE appid = 'b'", []).unwrap();
    assert_eq!(apply(&["b", "c"], false), 1);
    assert_eq!(owned().len(), 3, "a partial list removes nothing");
    assert_eq!(apply(&[], true), 0);
    assert_eq!(owned().len(), 3, "an empty list is never the whole library");
    apply(&["b"], true);
    let left = owned();
    assert_eq!((left.len(), left["b"].playtime_minutes), (1, 90), "a whole list removes the rest and keeps the hours it had");
}
