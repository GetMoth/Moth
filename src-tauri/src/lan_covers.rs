use std::collections::BTreeSet;
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use moth_core::events::chunk::SyncKey;
use moth_core::events::frame::{Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};
use moth_core::events::lan::{nonce_from_hex, nonce_to_hex, HELLO_WITHIN};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::cover_files::ArtIndex;
use crate::cover_sync::{self, MAX_FILES_PER_PASS, MAX_PASS_BYTES, MAX_WANT};
use crate::lan_sync::{Limits, Wire};

pub const OP: &str = "covers";
const PROTO: u64 = 1;
const STEP: Duration = Duration::from_secs(15);
const WITHIN: Duration = Duration::from_secs(45);
/// How long the sending side starts new pictures for one request, well inside the asking side's `WITHIN`.
const SEND_WITHIN: Duration = Duration::from_secs(30);

pub fn is_request(first: &Value) -> bool {
    first.get("op").and_then(Value::as_str) == Some(OP)
}

fn keys_of(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).take(MAX_WANT).collect()).unwrap_or_default()
}

/// The sending side. The first frame was sealed under the sync key, so only a paired device gets here.
pub(crate) fn answer(conn: &Connection, wire: &mut Wire, first: &Value, art: Option<&Path>) -> Result<()> {
    answer_within(conn, wire, first, art, SEND_WITHIN)
}

/// `answer`, starting new pictures only for `within`: "ready" goes first, then each cover as soon as it is
/// re-encoded, then "end" with the keys found missing.
fn answer_within(conn: &Connection, wire: &mut Wire, first: &Value, art: Option<&Path>, within: Duration) -> Result<()> {
    let nonce = first.get("nonce").and_then(Value::as_str).and_then(nonce_from_hex).context("the other device sent no nonce")?;
    wire.bind(nonce);
    let device = first.get("device").and_then(Value::as_str).unwrap_or_default();
    let (Some(art), false) = (art, device.is_empty() || crate::sync_peers::is_forgotten(conn, device)) else {
        return wire.send(&json!({"op": "end", "missing": []}), &[]);
    };
    wire.send(&json!({"op": "ready"}), &[])?;
    let until = Instant::now() + within;
    let mut sent = 0;
    let missing = cover_sync::answer_each(art, &keys_of(first.get("want")), &|| Instant::now() < until, &mut |file| {
        sent += 1;
        wire.send(&json!({"op": "cover", "key": file.key, "kind": file.kind.suffix()}), &file.bytes)
    })?;
    log::info!("covers sent files={sent} missing={}", missing.len());
    wire.send(&json!({"op": "end", "missing": missing}), &[])
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fetched {
    pub stored: usize,
    pub refused: usize,
}

/// The asking side: one connection, one request for `want`, the files stored as they arrive.
pub fn fetch(conn: &Connection, key: &SyncKey, addr: std::net::SocketAddr, art_dir: &Path, want: &[String]) -> Result<Fetched> {
    let own = crate::session_events::device_id(conn)?;
    let stream = TcpStream::connect_timeout(&addr, STEP)?;
    let mut wire = Wire::within(stream, key, [0u8; CHALLENGE_LEN], Direction::ToServer, Limits { step: STEP, hello: HELLO_WITHIN, total: WITHIN })?;
    let mut challenge = [0u8; CHALLENGE_LEN];
    wire.fill(&mut challenge)?;
    wire.challenge = challenge;
    let nonce = crate::device_sync::random_bytes::<CLIENT_NONCE_LEN>();
    let want: Vec<&String> = want.iter().take(MAX_WANT).collect();
    wire.send(&json!({"op": OP, "proto": PROTO, "device": own.as_str(), "nonce": nonce_to_hex(&nonce), "want": want}), &[])?;
    wire.bind(nonce);
    let mut asked: BTreeSet<String> = want.into_iter().cloned().collect();
    let index = ArtIndex::scan(art_dir);
    let (mut done, mut frames, mut bytes) = (Fetched::default(), 0, 0);
    loop {
        let (header, blob) = wire.receive()?;
        match header.get("op").and_then(Value::as_str) {
            Some("ready") => {}
            Some("cover") => {
                frames += 1;
                bytes += blob.len();
                ensure!(frames <= MAX_FILES_PER_PASS && bytes <= MAX_PASS_BYTES, "the other device sent more covers than asked for");
                let (name, kind) = (header.get("key").and_then(Value::as_str).unwrap_or_default(), header.get("kind").and_then(Value::as_str).unwrap_or_default());
                match cover_sync::receive(art_dir, &index, &asked, name, kind, &blob) {
                    Ok(_) => {
                        asked.remove(name);
                        done.stored += 1;
                    }
                    Err(why) => {
                        log::info!("cover refused reason={why:?}");
                        done.refused += 1;
                    }
                }
            }
            Some("end") => {
                let missing: Vec<String> = keys_of(header.get("missing")).into_iter().filter(|k| asked.contains(k)).collect();
                cover_sync::remember_missing(&missing);
                return Ok(done);
            }
            _ => anyhow::bail!("the other device sent something unexpected"),
        }
    }
}

/// Asks each saved peer, in turn, for the covers this device lacks. Never an error: a peer that is off,
/// refuses or sends junk is only logged, and the event sync it follows is already done.
pub fn fetch_from_peers(conn: &Connection, key: &SyncKey, art_dir: &Path, stop: &dyn Fn() -> bool) -> usize {
    let Ok(appids) = crate::covers::known_appids(conn) else { return 0 };
    let Ok(peers) = crate::lan_sync::peers(conn) else { return 0 };
    let mut total = 0;
    for entry in peers {
        let want = cover_sync::wanted(art_dir, &appids);
        if want.is_empty() || stop() {
            break;
        }
        let Ok(addrs) = crate::lan_sync::resolve_all(&entry) else { continue };
        for addr in addrs {
            match fetch(conn, key, addr, art_dir, &want) {
                Ok(done) => {
                    log::info!("covers received stored={} refused={}", done.stored, done.refused);
                    total += done.stored;
                    break;
                }
                Err(e) => log::info!("covers not fetched reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
            }
        }
    }
    total
}

/// Only a phone asks: the PC has the SteamGridDB key and the fetchers, so it never needs a phone's covers.
pub const ASKS_FOR_COVERS: bool = cfg!(target_os = "android");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cover_sync::tests::picture;
    use std::net::TcpListener;

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-lan-covers-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }

    fn pc(art: std::path::PathBuf, server: Connection, server_key: SyncKey) -> (std::net::SocketAddr, std::thread::JoinHandle<Result<crate::device_sync::Report>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            crate::lan_sync::serve_in(&server, &server_key, stream, &art)
        });
        (addr, handle)
    }

    fn want(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn a_phone_receives_the_covers_it_asked_for_and_loses_the_icons_they_replace() {
        let (pc_art, phone_art) = (scratch("pc"), scratch("phone"));
        std::fs::write(pc_art.join("local_a_sgdb.png"), picture(900, 1350, false)).unwrap();
        std::fs::write(pc_art.join("epic_b_portrait.jpg"), picture(600, 900, true)).unwrap();
        std::fs::write(pc_art.join("local_c_custom.png"), picture(600, 900, false)).unwrap();
        std::fs::write(pc_art.join("secret.txt"), "not art").unwrap();
        std::fs::write(phone_art.join("local_a_icon.png"), picture(100, 150, false)).unwrap();
        let (addr, handle) = pc(pc_art.clone(), mem(), key(1));
        let done = fetch(&mem(), &key(1), addr, &phone_art, &want(&["local_a", "epic_b", "local_c", "local_none"])).unwrap();
        handle.join().unwrap().unwrap();
        assert_eq!(done, Fetched { stored: 3, refused: 0 });
        assert_eq!(names(&phone_art), ["epic_b_portrait.jpg", "local_a_sgdb.jpg", "local_c_portrait.jpg"]);
        let index = ArtIndex::scan(&phone_art);
        assert_eq!(moth_core::covers::resolve(&index.kinds("local_a")), Some(moth_core::covers::ArtKind::SteamGridDb));
        assert!(std::fs::read_dir(&phone_art).unwrap().flatten().all(|e| e.metadata().unwrap().len() <= cover_sync::MAX_FILE_BYTES as u64));
        assert!(cover_sync::wanted_with(&phone_art, &want(&["local:none"]), &|_| false) == ["local_none"], "a key the PC lacked is asked again only after the back-off");
        assert!(cover_sync::wanted(&phone_art, &want(&["local:none"])).is_empty());
    }

    #[test]
    fn covers_the_pc_had_no_time_for_are_not_called_missing_so_the_next_pass_asks_again() {
        let (pc_art, phone_art) = (scratch("budget-pc"), scratch("budget-phone"));
        std::fs::write(pc_art.join("local_budget_a_portrait.jpg"), picture(300, 450, true)).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let challenge = crate::device_sync::random_bytes::<CHALLENGE_LEN>();
            let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToClient).unwrap();
            wire.put(&challenge).unwrap();
            let (first, _) = wire.receive_hello(HELLO_WITHIN).unwrap();
            answer_within(&mem(), &mut wire, &first, Some(&pc_art), Duration::ZERO)
        });
        let asked = want(&["local_budget_a", "local_budget_none"]);
        assert_eq!(fetch(&mem(), &key(1), addr, &phone_art, &asked).unwrap(), Fetched::default());
        handle.join().unwrap().unwrap();
        assert!(names(&phone_art).is_empty());
        assert_eq!(cover_sync::wanted(&phone_art, &want(&["local:budget_a", "local:budget_none"])), asked, "neither key was reported missing, so neither waits out the back-off");
    }

    #[test]
    fn a_device_with_another_key_gets_nothing_and_stores_nothing() {
        let (pc_art, phone_art) = (scratch("wrongkey-pc"), scratch("wrongkey-phone"));
        std::fs::write(pc_art.join("local_a_portrait.jpg"), picture(300, 450, true)).unwrap();
        let (addr, handle) = pc(pc_art, mem(), key(1));
        assert!(fetch(&mem(), &key(2), addr, &phone_art, &want(&["local_a"])).is_err());
        assert!(handle.join().unwrap().is_err(), "a frame that does not open drops the connection without a reply");
        assert!(names(&phone_art).is_empty());
    }

    #[test]
    fn a_forgotten_device_is_answered_with_nothing() {
        let (pc_art, phone_art) = (scratch("forgot-pc"), scratch("forgot-phone"));
        std::fs::write(pc_art.join("local_a_portrait.jpg"), picture(300, 450, true)).unwrap();
        let server = mem();
        let phone = mem();
        let phone_id = crate::session_events::device_id(&phone).unwrap();
        crate::sync_peers::forget(&server, phone_id.as_str()).unwrap();
        let (addr, handle) = pc(pc_art, server, key(1));
        let done = fetch(&phone, &key(1), addr, &phone_art, &want(&["local_a"])).unwrap();
        handle.join().unwrap().unwrap();
        assert_eq!(done, Fetched::default());
        assert!(names(&phone_art).is_empty());
    }

    #[test]
    fn a_server_without_an_art_folder_answers_an_empty_end() {
        let phone_art = scratch("noart-phone");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            crate::lan_sync::serve(&mem(), &key(1), stream)
        });
        assert_eq!(fetch(&mem(), &key(1), addr, &phone_art, &want(&["local_a"])).unwrap(), Fetched::default());
        handle.join().unwrap().unwrap();
    }

    fn liar(frames: Vec<(Value, Vec<u8>)>) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let challenge = crate::device_sync::random_bytes::<CHALLENGE_LEN>();
            let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToClient).unwrap();
            wire.put(&challenge).unwrap();
            let (first, _) = wire.receive_hello(HELLO_WITHIN).unwrap();
            wire.bind(nonce_from_hex(first["nonce"].as_str().unwrap()).unwrap());
            for (head, blob) in frames {
                if wire.send(&head, &blob).is_err() {
                    return;
                }
            }
        });
        (addr, handle)
    }

    #[test]
    fn a_first_cover_bigger_than_a_hello_frame_still_arrives_because_a_small_ready_frame_comes_first() {
        let phone_art = scratch("bigfirst-phone");
        let frames = vec![(json!({"op": "ready"}), vec![]), (json!({"op": "cover", "key": "local_a", "kind": "cover"}), vec![0xff; 100 * 1024]), (json!({"op": "end", "missing": []}), vec![])];
        let (addr, handle) = liar(frames);
        let done = fetch(&mem(), &key(1), addr, &phone_art, &want(&["local_a"])).unwrap();
        handle.join().unwrap();
        assert_eq!(done, Fetched { stored: 0, refused: 1 });
    }

    #[test]
    fn a_hostile_peer_cannot_write_outside_the_art_folder_or_store_what_was_not_asked() {
        let phone_art = scratch("hostile-phone");
        let outer = phone_art.parent().unwrap().to_path_buf();
        std::fs::write(phone_art.join("local_own_custom.png"), picture(300, 450, false)).unwrap();
        let ok = picture(300, 450, true);
        let frames = vec![
            (json!({"op": "cover", "key": "../moth-escaped", "kind": "cover"}), ok.clone()),
            (json!({"op": "cover", "key": "local_a", "kind": "custom"}), ok.clone()),
            (json!({"op": "cover", "key": "local_a", "kind": "../cover"}), ok.clone()),
            (json!({"op": "cover", "key": "local_a", "kind": "cover"}), b"MZ\x90\x00 an executable".to_vec()),
            (json!({"op": "cover", "key": "local_a", "kind": "cover"}), vec![0xff; cover_sync::MAX_FILE_BYTES + 1]),
            (json!({"op": "cover", "key": "local_unasked", "kind": "cover"}), ok.clone()),
            (json!({"op": "cover", "key": "local_own", "kind": "cover"}), ok.clone()),
            (json!({"op": "end", "missing": ["../x", "local_a"]}), vec![]),
        ];
        let (addr, handle) = liar(frames);
        let done = fetch(&mem(), &key(1), addr, &phone_art, &want(&["local_a", "local_own"])).unwrap();
        handle.join().unwrap();
        assert_eq!(done, Fetched { stored: 0, refused: 7 });
        assert_eq!(names(&phone_art), ["local_own_custom.png"]);
        assert!(!outer.join("moth-escaped_cover.jpg").exists());
    }

    #[test]
    fn a_peer_that_sends_more_than_the_cap_is_cut_off() {
        let phone_art = scratch("flood-phone");
        let ok = picture(100, 150, true);
        let keys: Vec<String> = (0..MAX_FILES_PER_PASS + 5).map(|i| format!("local_g{i}")).collect();
        let frames = keys.iter().map(|k| (json!({"op": "cover", "key": k, "kind": "cover"}), ok.clone())).collect();
        let (addr, handle) = liar(frames);
        assert!(fetch(&mem(), &key(1), addr, &phone_art, &keys).is_err());
        handle.join().unwrap();
        assert!(names(&phone_art).len() <= MAX_FILES_PER_PASS);
    }

    #[test]
    fn an_unknown_message_ends_the_exchange() {
        let phone_art = scratch("unknown-phone");
        let (addr, handle) = liar(vec![(json!({"op": "gift"}), vec![])]);
        assert!(fetch(&mem(), &key(1), addr, &phone_art, &want(&["local_a"])).is_err());
        handle.join().unwrap();
    }

    #[test]
    fn a_normal_hello_is_not_taken_for_a_cover_request() {
        assert!(!is_request(&json!({"proto": 2, "device": "d"})));
        assert!(is_request(&json!({"op": "covers"})));
        assert!(!is_request(&json!({"op": "hello"})));
    }
}
