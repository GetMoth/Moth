use super::*;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use moth_core::events::chunk::{SyncKey, NONCE_LEN};
use moth_core::events::frame::{seal_frame, Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};
use moth_core::events::lan::{fault_of, frame_limit, nonce_from_hex, nonce_to_hex, Fault, MAX_CONNECTIONS, PROTOCOL};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::device_sync::{have_up_to, random_bytes, Report};
use crate::session_events;

#[test]
fn only_a_device_silent_for_over_a_day_is_named() {
    use moth_core::sync_status::Kind;
    let facts = |name: &str, kind: Kind, secs: Option<i64>| moth_core::sync_status::PeerFacts { name: name.into(), kind, last_seen_secs: secs, ..Default::default() };
    let peers = [facts("Phone", Kind::Android, Some(SILENT_AFTER_SECS + 1)), facts("Desktop", Kind::Desktop, Some(SILENT_AFTER_SECS + 1)), facts("Deck", Kind::Deck, Some(3600)), facts("New", Kind::Android, None)];
    assert_eq!(long_silent(&peers), vec!["Phone".to_string(), "Desktop".to_string()]);
}

#[test]
fn note_long_silences_in_skips_when_background_sync_is_off_or_paused() {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    let dir = std::env::temp_dir().join(format!("moth-lan-silence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();

    let conn = crate::db::open(&dir.join("active.sqlite3")).unwrap();
    let old_ms = (chrono::Utc::now().timestamp() - 48 * 3600).max(1) as u64 * 1000;
    crate::sync_peers::tests::theirs(&conn, "dphone", 1, old_ms);
    crate::sync_peers::note_paired(&conn, "dphone", "Mira's phone").unwrap();

    note_long_silences_in(&conn, &logs);
    assert!(crate::problems::recent(&logs).is_empty());

    let paused = crate::db::open(&dir.join("paused.sqlite3")).unwrap();
    crate::sync_peers::tests::theirs(&paused, "dphone", 1, old_ms);
    crate::sync_peers::note_paired(&paused, "dphone", "Mira's phone").unwrap();
    set_peers(&paused, &["127.0.0.1:47210".into()]).unwrap();
    crate::needs_repair::degrade_on_mismatch(&paused, "test", Err(crate::needs_repair::mismatch("paused"))).unwrap();
    note_long_silences_in(&paused, &logs);
    assert!(crate::problems::recent(&logs).is_empty());

    set_peers(&conn, &["127.0.0.1:47210".into()]).unwrap();
    note_long_silences_in(&conn, &logs);
    assert!(crate::problems::recent(&logs).iter().any(|p| p.catalog == Some(LanDeviceUnreachable) && p.detail.as_deref() == Some("Mira's phone") && p.fixed_at.is_none()));

    crate::sync_peers::note_reached(&conn, "dphone", &BTreeMap::new());
    note_long_silences_in(&conn, &logs);
    assert!(crate::problems::recent(&logs).iter().filter(|p| p.catalog == Some(LanDeviceUnreachable)).all(|p| p.fixed_at.is_some()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn forgetting_a_silent_peer_clears_or_updates_the_unreachable_notice() {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    let dir = std::env::temp_dir().join(format!("moth-lan-forget-silence-{}", uuid::Uuid::new_v4().simple()));
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();

    let conn = crate::db::open(&dir.join("db.sqlite3")).unwrap();
    let old_ms = (chrono::Utc::now().timestamp() - 48 * 3600).max(1) as u64 * 1000;
    crate::sync_peers::tests::theirs(&conn, "dphone", 1, old_ms);
    crate::sync_peers::note_paired(&conn, "dphone", "Mira's phone").unwrap();
    crate::sync_peers::note_address(&conn, "dphone", "127.0.0.1:47210").unwrap();
    crate::sync_peers::tests::theirs(&conn, "ddeck", 1, old_ms);
    crate::sync_peers::note_paired(&conn, "ddeck", "Living-room Deck").unwrap();
    crate::sync_peers::note_address(&conn, "ddeck", "127.0.0.1:47211").unwrap();
    set_peers(&conn, &["127.0.0.1:47210".into(), "127.0.0.1:47211".into()]).unwrap();

    note_long_silences_in(&conn, &logs);
    assert!(crate::problems::recent(&logs).iter().any(|p| p.catalog == Some(LanDeviceUnreachable) && p.fixed_at.is_none()));

    // Forget the first peer: the other silent peer remains, so the notice updates to its name.
    crate::sync_peers::forget(&conn, "dphone").unwrap();
    reconcile_silences_in(&conn, &logs);
    assert!(
        crate::problems::recent(&logs)
            .iter()
            .any(|p| p.catalog == Some(LanDeviceUnreachable) && p.detail.as_deref() == Some("Living-room Deck") && p.fixed_at.is_none()),
        "notice should name the remaining silent peer"
    );

    // Forget the last peer: no LAN peers left, so the stale notice is marked fixed.
    crate::sync_peers::forget(&conn, "ddeck").unwrap();
    reconcile_silences_in(&conn, &logs);
    assert!(
        crate::problems::recent(&logs)
            .iter()
            .filter(|p| p.catalog == Some(LanDeviceUnreachable))
            .all(|p| p.fixed_at.is_some()),
        "notice must be marked fixed once the last peer is forgotten"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
use crate::repo::{self, NewSession, KIND_MANUAL};

fn mem() -> Connection {
    crate::db::open(std::path::Path::new(":memory:")).unwrap()
}

fn key(n: u8) -> SyncKey {
    SyncKey::from_bytes([n; 32])
}

fn manual(conn: &Connection, appid: &str, start: &str) {
    repo::append_session(conn, &NewSession { appid, start, end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
}

fn sessions(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap()
}

fn exchange(server: Connection, server_key: SyncKey, client: &Connection, client_key: &SyncKey) -> (Result<Report>, Result<Report>, Connection) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let result = serve(&server, &server_key, stream);
        (result, server)
    });
    let theirs = connect(client, client_key, addr);
    let (mine, server) = handle.join().unwrap();
    (mine, theirs, server)
}

fn recording(conn: &Connection, appid: &str, name: &str) {
    conn.execute("INSERT OR REPLACE INTO local_games (appid, name) VALUES (?1, ?2)", [appid, name]).unwrap();
    crate::live::with_state(conn, |s| {
        s.live = Some(moth_core::live::Live { appid: appid.into(), session_id: "s1".into(), start: chrono::Utc::now(), source: moth_core::live::LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
    })
    .unwrap();
}

#[test]
fn the_device_that_answers_and_the_one_that_calls_each_learn_what_the_other_is_recording() {
    let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::peer_live::clear();
    let (server, client) = (mem(), mem());
    recording(&server, "1145360", "Hades");
    let (mine, theirs, server) = exchange(server, key(1), &client, &key(1));
    mine.unwrap();
    theirs.unwrap();
    let on_client = crate::peer_live::elsewhere(None).expect("the caller hears the server's game");
    assert_eq!((on_client.live.appid.as_str(), on_client.live.name.as_str()), ("1145360", "Hades"));
    crate::peer_live::clear();
    recording(&client, "292030", "The Witcher 3");
    crate::live::with_state(&server, |s| s.live = None).unwrap();
    let (mine, theirs, _server) = exchange(server, key(1), &client, &key(1));
    mine.unwrap();
    theirs.unwrap();
    assert_eq!(crate::peer_live::elsewhere(Some("292030")).map(|e| e.live.appid), None, "the server hears the caller's game, which the caller itself shows as its own");
    assert_eq!(crate::peer_live::elsewhere(None).map(|e| e.live.appid).as_deref(), Some("292030"));
    crate::peer_live::clear();
}

#[test]
fn asking_only_for_the_live_line_hears_the_game_both_ways_and_syncs_nothing() {
    let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::peer_live::clear();
    let (server, client) = (mem(), mem());
    recording(&server, "1145360", "Hades");
    recording(&client, "292030", "The Witcher 3");
    manual(&server, "730", "2026-10-01T20:00:00+02:00");
    manual(&client, "440", "2026-10-02T20:00:00+02:00");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let result = serve(&server, &key(1), stream);
        (result, server)
    });
    ask_live(&client, &key(1), &addr.to_string()).unwrap();
    let (served, server) = handle.join().unwrap();
    assert_eq!(served.unwrap(), Report::default());
    let mut heard: Vec<String> = crate::peer_live::all_heard().into_iter().map(|(_, l, _)| l.appid).collect();
    heard.sort();
    assert_eq!(heard, ["1145360", "292030"], "each side heard the other's game");
    assert!(crate::peer_live::last_heard_age().is_some());
    assert_eq!((sessions(&client), sessions(&server)), (1, 1), "nothing was synced");
    crate::peer_live::clear();
}

#[test]
fn asking_a_device_with_another_key_hears_nothing() {
    let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::peer_live::clear();
    let (server, client) = (mem(), mem());
    recording(&server, "1145360", "Hades");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(&server, &key(2), stream).is_err()
    });
    assert!(ask_live(&client, &key(1), &addr.to_string()).is_err());
    assert!(handle.join().unwrap(), "the server drops a hello it cannot open, so the caller hears nothing");
}

#[test]
fn a_paused_game_is_not_told_to_the_other_device() {
    let conn = mem();
    recording(&conn, "1145360", "Hades");
    crate::live::with_state(&conn, |s| s.live.as_mut().unwrap().paused_at = Some(chrono::Utc::now())).unwrap();
    assert_eq!(crate::peer_live::own(&conn).unwrap(), None);
}

#[test]
fn a_forgotten_device_is_reported_as_fully_held() {
    let conn = mem();
    manual(&conn, "730", "2026-10-01T20:00:00+02:00");
    crate::sync_peers::forget(&conn, "dphone").unwrap();
    let held = held_for_hello(&conn).unwrap();
    assert_eq!((held.get("dphone"), held.get("origin-dphone")), (Some(&u64::MAX), Some(&u64::MAX)));
    let own = session_events::device_id(&conn).unwrap();
    assert_ne!(held.get(own.as_str()), Some(&u64::MAX));
    let theirs = BTreeMap::from([("dphone".to_string(), 5u64)]);
    assert!(moth_core::events::lan::plan_offers(&theirs, &held, "x").is_empty());
}

#[test]
fn events_travel_both_ways_in_one_exchange_and_the_next_changes_nothing() {
    let (a, b) = (mem(), mem());
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    manual(&b, "440", "2026-10-02T20:00:00+02:00");
    let (served, connected, b) = exchange(b, key(1), &a, &key(1));
    served.unwrap();
    connected.unwrap();
    assert_eq!((sessions(&a), sessions(&b)), (2, 2));
    let (served, connected, _) = exchange(b, key(1), &a, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default());
}

#[test]
fn a_peer_with_another_key_gets_nothing_and_changes_nothing() {
    let (a, b) = (mem(), mem());
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    let (served, connected, b) = exchange(b, key(2), &a, &key(1));
    assert!(served.is_err());
    assert!(connected.is_err());
    assert_eq!(sessions(&b), 0);
}

#[test]
fn a_third_device_gets_what_the_first_wrote_through_the_second() {
    let (a, b, c) = (mem(), mem(), mem());
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    let (served, connected, b) = exchange(b, key(1), &a, &key(1));
    served.unwrap();
    connected.unwrap();
    let (served, connected, c) = exchange(c, key(1), &b, &key(1));
    served.unwrap();
    connected.unwrap();
    assert_eq!(sessions(&c), 1, "a never met c");
    let (served, connected, c) = exchange(c, key(1), &a, &key(1));
    served.unwrap();
    connected.unwrap();
    let (served, connected, _) = exchange(c, key(1), &a, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default());
}

#[test]
fn a_peer_that_holds_more_of_this_devices_stream_makes_it_take_a_new_id_and_the_pass_still_succeeds() {
    let a = mem();
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    manual(&a, "730", "2026-10-02T20:00:00+02:00");
    let da = session_events::device_id(&a).unwrap();
    let b = mem();
    let (served, connected, b) = exchange(b, key(1), &a, &key(1));
    served.unwrap();
    connected.unwrap();
    assert!(have_up_to(&b, &da).unwrap() >= 2);
    let restored = mem();
    restored.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [da.as_str()]).unwrap();
    let (served, connected, restored) = exchange(restored, key(1), &b, &key(1));
    served.unwrap();
    connected.unwrap();
    let now = session_events::device_id(&restored).unwrap();
    assert_ne!(now, da, "the copy took a new name");
    let (served, connected, _) = exchange(restored, key(1), &b, &key(1));
    served.unwrap();
    connected.unwrap();
}

#[test]
fn a_device_that_forgot_us_dialling_in_changes_neither_side_and_our_id_stays() {
    let server = mem();
    manual(&server, "730", "2026-10-01T20:00:00+02:00");
    let ds = session_events::device_id(&server).unwrap();
    let client = mem();
    crate::sync_peers::forget(&client, ds.as_str()).unwrap();
    let dc = session_events::device_id(&client).unwrap();
    let (served, connected, server) = exchange(server, key(1), &client, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default(), "the dialler ends quietly, so no problem is recorded");
    assert_eq!(session_events::device_id(&server).unwrap(), ds, "forgetting does not make the other side switch ids");
    assert_eq!(session_events::device_id(&client).unwrap(), dc);
    assert_eq!((sessions(&client), sessions(&server)), (0, 1));
}

#[test]
fn a_device_dialling_one_that_forgot_it_ends_quietly_and_changes_nothing() {
    let server = mem();
    let client = mem();
    manual(&client, "730", "2026-10-01T20:00:00+02:00");
    let dc = session_events::device_id(&client).unwrap();
    crate::sync_peers::forget(&server, dc.as_str()).unwrap();
    let ds = session_events::device_id(&server).unwrap();
    let (served, connected, server) = exchange(server, key(1), &client, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default());
    assert_eq!((sessions(&server), sessions(&client)), (0, 1));
    assert_eq!(session_events::device_id(&server).unwrap(), ds);
    assert_eq!(session_events::device_id(&client).unwrap(), dc);
}

#[test]
fn a_device_dialling_one_it_forgot_ends_quietly_on_both_sides() {
    let server = mem();
    manual(&server, "730", "2026-10-01T20:00:00+02:00");
    let ds = session_events::device_id(&server).unwrap();
    let client = mem();
    let dc = session_events::device_id(&client).unwrap();
    crate::sync_peers::forget(&client, ds.as_str()).unwrap();
    let (served, connected, server) = exchange(server, key(1), &client, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default());
    assert_eq!((sessions(&client), sessions(&server)), (0, 1));
    assert_eq!(session_events::device_id(&server).unwrap(), ds);
    assert_eq!(session_events::device_id(&client).unwrap(), dc);
}

#[test]
fn a_peer_is_not_sent_its_own_stream_and_a_stray_chunk_of_ours_is_skipped_not_fatal() {
    let a = mem();
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    let b = mem();
    manual(&b, "730", "2026-10-03T20:00:00+02:00");
    let (served, connected, b) = exchange(b, key(1), &a, &key(1));
    served.unwrap();
    connected.unwrap();
    let (served, connected, _) = exchange(b, key(1), &a, &key(1));
    assert_eq!(served.unwrap(), Report::default());
    assert_eq!(connected.unwrap(), Report::default());
    let own = session_events::device_id(&a).unwrap();
    let mut report = Report::default();
    let chunk = chunk_for(&a, &key(1), &own, 0).unwrap().unwrap();
    take(&a, &key(1), &own, &chunk.0, chunk.1, &mut report).unwrap();
    assert_eq!(report, Report::default());
}

fn fake_peer(hello: Value) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let challenge = random_bytes::<CHALLENGE_LEN>();
        let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToClient).unwrap();
        wire.put(&challenge).unwrap();
        let (first, _) = wire.receive().unwrap();
        wire.bind(nonce_from_hex(first.get("nonce").and_then(Value::as_str).unwrap()).unwrap());
        wire.send(&hello, &[]).unwrap();
    });
    (addr, handle)
}

#[test]
fn a_peer_that_refuses_is_listed_for_the_person_and_an_absent_one_is_too() {
    let a = mem();
    let (addr, handle) = fake_peer(json!({"device": "dold"}));
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = dead.local_addr().unwrap().to_string();
    drop(dead);
    set_peers(&a, &[addr.clone(), gone.clone()]).unwrap();
    let pass = sync_peers(&a, &key(1), &|| false).unwrap();
    handle.join().unwrap();
    assert_eq!(pass.failures.len(), 2);
    assert_eq!(pass.failures[0].fault, Fault::PeerOlder);
    assert!(pass.failures[0].sentence.contains("Update Moth on that device"), "{}", pass.failures[0].sentence);
    assert_eq!(pass.failures[1].fault, Fault::Unreachable);
    assert!(install_value(&a, &refusal_key(&addr, Fault::PeerOlder)).unwrap().is_some(), "the refusal was recorded and stamped");
    assert!(install_value(&a, &refusal_key(&gone, Fault::Unreachable)).unwrap().is_none(), "an absent peer is not a recorded problem");
}

#[test]
fn a_pass_stops_between_peers_when_asked() {
    let a = mem();
    set_peers(&a, &["127.0.0.1:1".into(), "127.0.0.1:2".into()]).unwrap();
    let pass = sync_peers(&a, &key(1), &|| true).unwrap();
    assert!(pass.failures.is_empty());
}

fn pair_of_listener(server: Connection) -> (SocketAddr, std::thread::JoinHandle<Result<Report>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(&server, &key(1), stream)
    });
    (addr, handle)
}

#[test]
fn a_busy_server_answers_with_its_hello_so_the_dialler_sees_an_unreachable_peer_not_a_code_mismatch() {
    let dir = std::env::temp_dir().join(format!("moth-lan-busy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let server = crate::db::open(&dir.join("server.sqlite3")).unwrap();
    let held = crate::device_sync::take_pass_turn_within(Some(std::path::PathBuf::from(server.path().unwrap())), Duration::from_secs(1)).unwrap();
    let (addr, handle) = pair_of_listener(server);
    let a = mem();
    set_peers(&a, &[addr.to_string()]).unwrap();
    let pass = sync_peers(&a, &key(1), &|| false).unwrap();
    assert!(handle.join().unwrap().is_err());
    drop(held);
    assert_eq!(pass.failures.len(), 1);
    assert_eq!(pass.failures[0].fault, Fault::Unreachable, "{}", pass.failures[0].sentence);
    assert!(install_value(&a, &refusal_key(&addr.to_string(), Fault::NoAnswer)).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn two_installs_sharing_one_device_id_each_learn_it_from_the_other_s_hello() {
    let (a, b) = (mem(), mem());
    for conn in [&a, &b] {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', 'dsame')", []).unwrap();
    }
    let (addr, handle) = pair_of_listener(b);
    let err = connect(&a, &key(1), addr).unwrap_err();
    assert_eq!(fault_of(&format!("{err:#}")), Fault::SameDevice, "{err:#}");
    let served = handle.join().unwrap().unwrap_err();
    assert_eq!(fault_of(&format!("{served:#}")), Fault::SameDevice);
}

#[test]
fn a_peer_that_does_not_say_its_version_is_refused_and_told_to_update() {
    let a = mem();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(&a, &key(1), stream)
    });
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToServer).unwrap();
    wire.send(&json!({"device": "dold"}), &[]).unwrap();
    let err = handle.join().unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("older Moth"), "{err:#}");
}

#[test]
fn a_recorded_conversation_cannot_be_replayed_to_a_new_connection() {
    let a = mem();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(&a, &key(1), stream)
    });
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    let nonce = [9u8; CLIENT_NONCE_LEN];
    let hello = serde_json::to_vec(&json!({"proto": PROTOCOL, "device": "dnew", "nonce": nonce_to_hex(&nonce), "held": {}})).unwrap();
    let mut payload = (hello.len() as u32).to_be_bytes().to_vec();
    payload.extend_from_slice(&hello);
    let other_nonce = [8u8; CLIENT_NONCE_LEN];
    let frame = seal_frame(&key(1), random_bytes::<NONCE_LEN>(), &challenge, &other_nonce, Direction::ToServer, 0, &payload).unwrap();
    stream.write_all(&(frame.len() as u32).to_be_bytes()).unwrap();
    stream.write_all(&frame).unwrap();
    assert!(handle.join().unwrap().is_err(), "a frame sealed for another nonce does not open");
}

#[test]
fn peers_are_saved_one_per_line_and_bad_addresses_refused() {
    let conn = mem();
    set_peers(&conn, &["192.168.1.20".into(), "10.0.0.5:5000".into()]).unwrap();
    assert_eq!(peers(&conn).unwrap(), vec!["192.168.1.20", "10.0.0.5:5000"]);
    assert!(set_peers(&conn, &["not an address".into()]).is_err());
    set_peers(&conn, &[]).unwrap();
    assert!(peers(&conn).unwrap().is_empty());
    assert!(!listening(&conn).unwrap());
    set_listening(&conn, true).unwrap();
    assert!(listening(&conn).unwrap());
}

fn serving(limits: Limits) -> (SocketAddr, std::thread::JoinHandle<Result<Report>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_within(&mem(), &key(1), stream, limits, None, None)
    });
    (addr, handle)
}

fn quick(hello_ms: u64, total_ms: u64) -> Limits {
    Limits { step: TIMEOUT, hello: Duration::from_millis(hello_ms), total: Duration::from_millis(total_ms) }
}

#[test]
fn a_host_that_trickles_bytes_before_authenticating_is_dropped_at_the_hello_deadline() {
    let (addr, handle) = serving(quick(500, 60_000));
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    let begun = Instant::now();
    std::thread::spawn(move || {
        for byte in [0u8, 0, 0, 200, 1, 2, 3, 4, 5, 6] {
            if stream.write_all(&[byte]).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let err = handle.join().unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("took too long"), "{err:#}");
    assert!(begun.elapsed() < Duration::from_secs(3), "{:?}", begun.elapsed());
}

#[test]
fn a_host_that_says_nothing_is_dropped_at_the_hello_deadline() {
    let (addr, handle) = serving(quick(300, 60_000));
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    let begun = Instant::now();
    assert!(handle.join().unwrap().is_err());
    assert!(begun.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_first_frame_that_announces_megabytes_is_refused_before_a_buffer_is_made() {
    let (addr, handle) = serving(Limits::default());
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    stream.write_all(&(16u32 * 1024 * 1024).to_be_bytes()).unwrap();
    let begun = Instant::now();
    let err = handle.join().unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("frame too big"), "{err:#}");
    assert!(begun.elapsed() < Duration::from_secs(2), "refused without waiting for the body");
}

#[test]
fn a_peer_that_proved_the_key_but_then_stalls_is_cut_off_by_the_whole_connection_deadline() {
    let (addr, handle) = serving(quick(5_000, 700));
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut challenge = [0u8; CHALLENGE_LEN];
    stream.read_exact(&mut challenge).unwrap();
    let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToServer).unwrap();
    let nonce = [5u8; CLIENT_NONCE_LEN];
    wire.send(&json!({"proto": PROTOCOL, "device": "dpeer", "nonce": nonce_to_hex(&nonce), "held": {}}), &[]).unwrap();
    wire.bind(nonce);
    let begun = Instant::now();
    let err = handle.join().unwrap().unwrap_err();
    assert!(format!("{err:#}").contains("took too long"), "{err:#}");
    assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
}

#[test]
fn after_the_hello_proved_the_key_a_chunk_sized_frame_is_allowed() {
    assert!(frame_limit(true) > frame_limit(false) * 100);
}

#[test]
fn only_local_sources_get_a_place_and_only_two_at_a_time() {
    let active = Arc::new(AtomicUsize::new(0));
    assert_eq!(admit("8.8.8.8".parse().unwrap(), &active).err(), Some(Refused::Remote));
    assert_eq!(admit("100.64.1.1".parse().unwrap(), &active).err(), Some(Refused::Remote));
    assert_eq!(admit("2001:db8::1".parse().unwrap(), &active).err(), Some(Refused::Remote));
    assert_eq!(active.load(Ordering::SeqCst), 0, "a refused source takes no place");
    let first = admit("192.168.1.9".parse().unwrap(), &active).unwrap();
    let second = admit("127.0.0.1".parse().unwrap(), &active).unwrap();
    assert_eq!(admit("10.0.0.2".parse().unwrap(), &active).err(), Some(Refused::Busy));
    assert_eq!(active.load(Ordering::SeqCst), MAX_CONNECTIONS);
    drop(first);
    let third = admit("10.0.0.2".parse().unwrap(), &active).unwrap();
    drop((second, third));
    assert_eq!(active.load(Ordering::SeqCst), 0);
}

#[test]
fn refusals_are_summarised_once_a_minute_not_one_line_each() {
    let mut refusals = Refusals::default();
    let t0 = Instant::now();
    assert_eq!(refusals.summary(t0, Duration::from_secs(60)), None);
    for _ in 0..500 {
        refusals.note(&Refused::Remote, t0);
    }
    refusals.note(&Refused::Busy, t0);
    assert_eq!(refusals.summary(t0 + Duration::from_secs(10), Duration::from_secs(60)), None);
    assert_eq!(refusals.summary(t0 + Duration::from_secs(61), Duration::from_secs(60)), Some((500, 1)));
    assert_eq!(refusals.summary(t0 + Duration::from_secs(200), Duration::from_secs(60)), None);
}

#[test]
fn a_stream_bigger_than_one_chunk_arrives_whole_in_one_connection() {
    let (a, b) = (mem(), mem());
    let big = "x".repeat(512 * 1024);
    crate::db::write(&a, |tx| {
        for n in 0..30 {
            session_events::emit(tx, moth_core::events::Fact::Set { key: format!("pref:t:big{n}"), value: serde_json::json!(big) }, Some("manual"))?;
        }
        Ok::<_, anyhow::Error>(())
    })
    .unwrap();
    let from = session_events::device_id(&a).unwrap();
    let count = |conn: &Connection| -> i64 { conn.query_row("SELECT count(*) FROM event_log WHERE device = ?1", [from.as_str()], |r| r.get(0)).unwrap() };
    let (served, called, b) = exchange(b, key(1), &a, &key(1));
    served.unwrap();
    assert!(called.unwrap().exported > 0);
    assert_eq!(count(&b), count(&a), "more than one chunk went in the same connection");
}

#[test]
fn a_bad_peer_in_the_list_saves_nothing_not_even_the_peers_before_it() {
    let conn = mem();
    set_peers(&conn, &["192.168.1.20".into()]).unwrap();
    let e = set_peers(&conn, &["10.0.0.9".into(), "not an address".into()]).unwrap_err();
    assert!(format!("{e:#}").contains("not an address"));
    assert_eq!(peers(&conn).unwrap(), vec!["192.168.1.20"]);
    assert!(check_peers(&["a\nb".into()]).is_err());
    assert!(check_peers(&["10.0.0.9".into(), "bad host name".into()]).is_err());
}

#[test]
fn a_bare_ip_takes_the_sync_port_and_ipv6_needs_no_brackets() {
    let port = |t: &str| resolve_all(t).unwrap();
    assert_eq!(port("192.168.1.20"), vec![SocketAddr::new("192.168.1.20".parse().unwrap(), PORT)]);
    assert_eq!(port("fe80::1"), vec![SocketAddr::new("fe80::1".parse().unwrap(), PORT)]);
    assert_eq!(port("[fe80::1]"), vec![SocketAddr::new("fe80::1".parse().unwrap(), PORT)]);
    assert_eq!(port("[fe80::1]:47300"), vec!["[fe80::1]:47300".parse::<SocketAddr>().unwrap()]);
    assert_eq!(port("10.0.0.2:47300"), vec!["10.0.0.2:47300".parse::<SocketAddr>().unwrap()]);
    assert!(check_peers(&["fe80::1".to_string()]).is_ok());
}

#[test]
fn a_peer_name_that_resolves_to_several_addresses_is_tried_on_each() {
    let (a, b) = (mem(), mem());
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(&b, &key(1), stream).unwrap();
        b
    });
    let report = reach(&a, &key(1), &format!("localhost:{port}")).unwrap();
    assert!(report.exported >= 1);
    assert_eq!(sessions(&handle.join().unwrap()), 1);
}

fn listening_on_loopback(name: &str, on_connection: impl FnMut(TcpStream, SocketAddr) + Send + 'static) -> (Listening, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (Listening::start(listener, name, on_connection).unwrap(), addr)
}

#[test]
fn the_wake_address_of_a_listener_on_every_address_is_loopback_on_its_port() {
    let addr = |s: &str| s.parse::<SocketAddr>().unwrap();
    assert_eq!(wake_address(addr("0.0.0.0:47210")), addr("127.0.0.1:47210"));
    assert_eq!(wake_address(addr("[::]:47210")), addr("[::1]:47210"));
    assert_eq!(wake_address(addr("192.168.1.5:9")), addr("192.168.1.5:9"));
}

#[test]
fn a_blocking_listener_takes_a_connection_at_once() {
    let (tx, rx) = std::sync::mpsc::channel();
    let (listening, addr) = listening_on_loopback("lan-test-accept", move |_, from| tx.send(from).unwrap());
    std::thread::sleep(Duration::from_millis(50));
    let asked = Instant::now();
    let _client = TcpStream::connect(addr).unwrap();
    let from = rx.recv_timeout(Duration::from_secs(1)).expect("accepted");
    assert!(asked.elapsed() < Duration::from_millis(500), "took {:?}", asked.elapsed());
    assert!(from.ip().is_loopback());
    assert!(listening.stop().is_none());
}

#[test]
fn stopping_an_idle_listener_returns_at_once_and_frees_the_port() {
    let (listening, addr) = listening_on_loopback("lan-test-stop", |_, _| panic!("the wake connection is not served"));
    std::thread::sleep(Duration::from_millis(50));
    let asked = Instant::now();
    assert!(listening.stop().is_none());
    assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
    TcpListener::bind(addr).expect("the port is free again");
}

#[test]
fn stopping_while_a_connection_is_served_returns_at_once_and_the_connection_goes_on() {
    let (started_tx, started) = std::sync::mpsc::channel();
    let (served_tx, served) = std::sync::mpsc::channel();
    let (listening, addr) = listening_on_loopback("lan-test-busy", move |mut stream, _| {
        let (started_tx, served_tx) = (started_tx.clone(), served_tx.clone());
        std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let mut byte = [0u8; 1];
            stream.read_exact(&mut byte).unwrap();
            served_tx.send(byte[0]).unwrap();
        });
    });
    let mut client = TcpStream::connect(addr).unwrap();
    started.recv_timeout(Duration::from_secs(1)).expect("being served");
    let asked = Instant::now();
    assert!(listening.stop().is_none());
    assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
    client.write_all(&[7]).unwrap();
    assert_eq!(served.recv_timeout(Duration::from_secs(1)), Ok(7));
}

/// A listener whose one connection is served on its own thread until `release` sends, so its stop times out.
fn stuck_listener(name: &str) -> (Listening, SocketAddr, std::sync::mpsc::Sender<()>) {
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (listening, addr) = listening_on_loopback(name, move |_, _| {
        entered_tx.send(()).unwrap();
        held.recv().ok();
    });
    let client = TcpStream::connect(addr).unwrap();
    entered.recv_timeout(Duration::from_secs(1)).expect("being served");
    drop(client);
    (listening, addr, release)
}

#[test]
fn a_re_enable_after_a_timed_out_stop_binds_once_the_old_loop_ends() {
    let (listening, addr, release) = stuck_listener("lan-test-stuck");
    let stuck = listening.stop().expect("the stop times out while the loop is busy");
    assert!(TcpListener::bind(addr).is_err(), "the old loop still holds the port");
    let stopping = Mutex::new(Some(stuck));
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(STOP_WITHIN + Duration::from_millis(300));
        release.send(()).unwrap();
    });
    let asked = Instant::now();
    let listener = bind_freed(addr, &stopping).expect("the port is free once the old loop ends");
    assert!(asked.elapsed() < STOP_WITHIN + BIND_RETRY_WITHIN, "took {:?}", asked.elapsed());
    assert!(stopping.lock().unwrap().is_none(), "nothing is left stopping");
    assert_eq!(listener.local_addr().unwrap(), addr);
    releaser.join().unwrap();
}

#[test]
fn a_loop_still_busy_after_the_retries_is_kept_and_its_port_is_bound_once_it_ends() {
    let (listening, addr, release) = stuck_listener("lan-test-stuck-long");
    let stopping = Mutex::new(listening.stop());
    assert!(stopping.lock().unwrap().is_some());
    let asked = Instant::now();
    assert_eq!(bind_freed(addr, &stopping).map_err(|e| e.kind()).err(), Some(ErrorKind::AddrInUse));
    assert!(asked.elapsed() < STOP_WITHIN + BIND_RETRY_WITHIN + Duration::from_secs(1), "bounded: {:?}", asked.elapsed());
    assert!(stopping.lock().unwrap().is_some(), "kept, so the next re-enable asks it again");
    release.send(()).unwrap();
    bind_freed(addr, &stopping).expect("the old loop ended and freed the port");
    assert!(stopping.lock().unwrap().is_none());
}

#[test]
fn with_nothing_of_ours_stopping_a_port_in_use_fails_at_once() {
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let asked = Instant::now();
    assert!(bind_freed(held.local_addr().unwrap(), &Mutex::new(None)).is_err());
    assert!(asked.elapsed() < Duration::from_millis(500), "no retries: {:?}", asked.elapsed());
}

#[cfg(target_os = "linux")]
#[test]
fn an_idle_listener_does_not_wake() {
    let (listening, _) = listening_on_loopback("lan-test-idle", |_, _| {});
    std::thread::sleep(Duration::from_millis(100));
    let task = std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "lan-test-idle"))
        .expect("the listener thread")
        .path();
    let switches = || std::fs::read_to_string(task.join("status")).unwrap().lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:").map(|v| v.trim().parse::<u64>().unwrap())).unwrap();
    let before = switches();
    std::thread::sleep(Duration::from_secs(1));
    let woke = switches() - before;
    eprintln!("idle listener wakeups in 1 s: {woke}");
    assert!(woke <= 1, "{woke} wakeups in 1 s");
    assert!(listening.stop().is_none());
}
