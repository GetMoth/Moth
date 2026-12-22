//! Optional service keys (IsThereAnyDeal, SteamGridDB, IGDB) shared between paired devices, so a person types
//! each once. Whichever device connects lists its keys over the sealed LAN connection; the other says which it
//! lacks and takes them, then sends the ones the connecting device lacks, so it works whichever side connected. A key a device already has is never replaced, store logins and the Steam and
//! itch.io keys are never sent, and every key is format-checked before it is saved.

use std::collections::BTreeSet;
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use anyhow::{ensure, Context, Result};
use moth_core::events::chunk::SyncKey;
use moth_core::events::frame::{Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};
use moth_core::events::lan::{nonce_from_hex, nonce_to_hex, HELLO_WITHIN};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::lan_sync::{Limits, Wire};
use crate::wiping::Wiping;
use crate::{igdb_key, itad_key, sgdb_key};

pub const OP: &str = "keys";
const PROTO: u64 = 1;
const STEP: Duration = Duration::from_secs(15);
const WITHIN: Duration = Duration::from_secs(30);
const FIELDS: [&str; 3] = [itad_key::FIELD, sgdb_key::FIELD, igdb_key::FIELD];

pub fn is_request(first: &Value) -> bool {
    first.get("op").and_then(Value::as_str) == Some(OP)
}

fn usable(field: &str, text: &str) -> bool {
    match field {
        itad_key::FIELD => itad_key::looks_valid(text.trim()),
        sgdb_key::FIELD => sgdb_key::looks_valid(text.trim()),
        igdb_key::FIELD => igdb_key::parse(text).is_some(),
        _ => false,
    }
}

fn held(data_dir: &Path) -> Result<BTreeSet<&'static str>> {
    let mut have = BTreeSet::new();
    for field in FIELDS {
        if crate::secrets::present(&data_dir.join(field))? {
            have.insert(field);
        }
    }
    Ok(have)
}

/// Saves a key that arrived, if it is a listed field, not already held and well formed. True when stored.
fn store(data_dir: &Path, wiping: &Wiping, have: &mut BTreeSet<&'static str>, header: &Value, blob: Vec<u8>) -> Result<bool> {
    let name = header.get("field").and_then(Value::as_str).unwrap_or_default();
    let (Some(field), Ok(text)) = (FIELDS.into_iter().find(|f| *f == name), String::from_utf8(blob)) else { return Ok(false) };
    if have.contains(field) || !usable(field, &text) {
        return Ok(false);
    }
    wiping.check().map_err(anyhow::Error::msg)?;
    crate::secrets::save(&data_dir.join(field), text.trim().as_bytes())?;
    if field == sgdb_key::FIELD {
        crate::cover_files::clear_all_misses(&data_dir.join("art"), crate::cover_files::MissKind::Sgdb);
    }
    have.insert(field);
    Ok(true)
}

fn names(value: Option<&Value>) -> BTreeSet<String> {
    value.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).take(FIELDS.len()).map(String::from).collect()).unwrap_or_default()
}

fn send_keys(wire: &mut Wire, dir: &Path, skip: &BTreeSet<String>) -> Result<usize> {
    let mut sent = 0;
    for field in FIELDS.into_iter().filter(|f| !skip.contains(*f)) {
        let Some(text) = crate::secrets::load_text(&dir.join(field)) else { continue };
        if usable(field, &text) {
            wire.send(&json!({"op": "key", "field": field}), text.as_bytes())?;
            sent += 1;
        }
    }
    Ok(sent)
}

/// The answering side. The first frame was sealed under the sync key, so only a paired device gets here.
/// The asker lists the keys it holds (`have`); the answerer says which of those it lacks (`want`), takes them
/// until the asker's `done`, then sends the ones the asker lacks, so either side may be the one that connected.
pub(crate) fn answer(conn: &Connection, wire: &mut Wire, first: &Value, secrets: Option<&Path>, wiping: &Wiping) -> Result<()> {
    let nonce = first.get("nonce").and_then(Value::as_str).and_then(nonce_from_hex).context("the other device sent no nonce")?;
    wire.bind(nonce);
    let device = first.get("device").and_then(Value::as_str).unwrap_or_default();
    let (Some(dir), false) = (secrets, device.is_empty() || crate::sync_peers::is_forgotten(conn, device)) else {
        return wire.send(&json!({"op": "end"}), &[]);
    };
    let asker_has = names(first.get("have"));
    let mut mine = held(dir)?;
    let want: Vec<&str> = FIELDS.into_iter().filter(|f| asker_has.contains(*f) && !mine.contains(f)).collect();
    wire.send(&json!({"op": "ready", "want": want}), &[])?;
    let mut taken = 0;
    if !want.is_empty() {
        loop {
            let (header, blob) = wire.receive()?;
            match header.get("op").and_then(Value::as_str) {
                Some("key") => taken += usize::from(store(dir, wiping, &mut mine, &header, blob)?),
                Some("done") => break,
                _ => anyhow::bail!("the other device sent something unexpected"),
            }
        }
    }
    let sent = send_keys(wire, dir, &asker_has)?;
    log::info!("keys answered sent={sent} taken={taken} asker_has={asker_has:?} mine={mine:?}");
    wire.send(&json!({"op": "end"}), &[])
}

/// The asking side: one connection, the saved keys listed, the ones the other side lacks sent first, then every
/// missing one stored as it arrives. Returns how many keys this device stored.
pub fn fetch(key: &SyncKey, addr: std::net::SocketAddr, own: &str, data_dir: &Path, wiping: &Wiping) -> Result<usize> {
    let mut have = held(data_dir)?;
    let stream = TcpStream::connect_timeout(&addr, STEP)?;
    let mut wire = Wire::within(stream, key, [0u8; CHALLENGE_LEN], Direction::ToServer, Limits { step: STEP, hello: HELLO_WITHIN, total: WITHIN })?;
    let mut challenge = [0u8; CHALLENGE_LEN];
    wire.fill(&mut challenge)?;
    wire.challenge = challenge;
    let nonce = crate::device_sync::random_bytes::<CLIENT_NONCE_LEN>();
    wire.send(&json!({"op": OP, "proto": PROTO, "device": own, "nonce": nonce_to_hex(&nonce), "have": have.iter().collect::<Vec<_>>()}), &[])?;
    wire.bind(nonce);
    let (ready, _) = wire.receive()?;
    match ready.get("op").and_then(Value::as_str) {
        Some("ready") => {
            let wanted = names(ready.get("want"));
            if !wanted.is_empty() {
                send_keys(&mut wire, data_dir, &FIELDS.iter().filter(|f| !wanted.contains(**f)).map(|f| f.to_string()).collect())?;
                wire.send(&json!({"op": "done"}), &[])?;
            }
        }
        Some("end") => return Ok(0),
        _ => anyhow::bail!("the other device sent something unexpected"),
    }
    let (mut stored, mut frames) = (0, 0);
    loop {
        let (header, blob) = wire.receive()?;
        match header.get("op").and_then(Value::as_str) {
            Some("key") => {
                frames += 1;
                ensure!(frames <= FIELDS.len(), "the other device sent more keys than there are");
                stored += usize::from(store(data_dir, wiping, &mut have, &header, blob)?);
            }
            Some("end") => return Ok(stored),
            _ => anyhow::bail!("the other device sent something unexpected"),
        }
    }
}

/// Asks each saved peer, in turn, for the keys this device lacks. Never an error: a peer that is off, refuses
/// or sends junk is only logged, and the event sync it follows is already done.
pub fn fetch_from_peers(conn: &Connection, key: &SyncKey, data_dir: &Path, wiping: &Wiping, stop: &dyn Fn() -> bool) -> usize {
    let (Ok(own), Ok(peers)) = (crate::session_events::device_id(conn), crate::lan_sync::peers(conn)) else { return 0 };
    let mut total = 0;
    for entry in peers {
        if stop() {
            break;
        }
        let Ok(addrs) = crate::lan_sync::resolve_all(&entry) else { continue };
        for addr in addrs {
            match fetch(key, addr, own.as_str(), data_dir, wiping) {
                Ok(n) => {
                    log::info!("keys received count={n}");
                    total += n;
                    break;
                }
                Err(e) => log::info!("keys not fetched reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-lan-keys-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn pc(dir: std::path::PathBuf, server_key: SyncKey) -> (std::net::SocketAddr, std::thread::JoinHandle<Result<crate::device_sync::Report>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            crate::lan_sync::serve_in_with_keys(&mem(), &server_key, stream, &dir.join("art"), &dir, &Wiping::default())
        });
        (addr, handle)
    }

    const IGDB: &str = r#"{"client_id":"abcdefghij1234567890","client_secret":"abcdefghij1234567890abcdefghij"}"#;

    fn text(dir: &Path, field: &str) -> Option<String> {
        crate::secrets::load_text(&dir.join(field))
    }

    #[test]
    fn a_phone_gets_the_keys_it_lacks_and_keeps_the_one_it_has() {
        let (pc_dir, phone) = (scratch("pc"), scratch("phone"));
        crate::secrets::save(&pc_dir.join(itad_key::FIELD), b"itad-key_1").unwrap();
        crate::secrets::save(&pc_dir.join(sgdb_key::FIELD), b"pc-sgdb").unwrap();
        crate::secrets::save(&pc_dir.join(igdb_key::FIELD), IGDB.as_bytes()).unwrap();
        crate::secrets::save(&pc_dir.join("steam_api_key"), b"STEAMKEY").unwrap();
        crate::secrets::save(&phone.join(sgdb_key::FIELD), b"phone-sgdb").unwrap();
        let (addr, handle) = pc(pc_dir, key(1));
        assert_eq!(fetch(&key(1), addr, "phone", &phone, &Wiping::default()).unwrap(), 2);
        handle.join().unwrap().unwrap();
        assert_eq!(text(&phone, itad_key::FIELD).as_deref(), Some("itad-key_1"));
        assert_eq!(text(&phone, sgdb_key::FIELD).as_deref(), Some("phone-sgdb"));
        assert_eq!(text(&phone, igdb_key::FIELD).as_deref(), Some(IGDB));
        assert_eq!(text(&phone, "steam_api_key"), None, "store keys are never shared");
    }

    #[test]
    fn the_device_that_connects_also_hands_over_the_keys_the_other_lacks() {
        let (pc_dir, phone) = (scratch("push-pc"), scratch("push-phone"));
        crate::secrets::save(&phone.join(itad_key::FIELD), b"itad-key_1").unwrap();
        crate::secrets::save(&phone.join(sgdb_key::FIELD), b"phone-sgdb").unwrap();
        crate::secrets::save(&pc_dir.join(sgdb_key::FIELD), b"pc-sgdb").unwrap();
        crate::secrets::save(&pc_dir.join(igdb_key::FIELD), IGDB.as_bytes()).unwrap();
        let (addr, handle) = pc(pc_dir.clone(), key(1));
        assert_eq!(fetch(&key(1), addr, "phone", &phone, &Wiping::default()).unwrap(), 1);
        handle.join().unwrap().unwrap();
        assert_eq!(text(&pc_dir, itad_key::FIELD).as_deref(), Some("itad-key_1"));
        assert_eq!(text(&pc_dir, sgdb_key::FIELD).as_deref(), Some("pc-sgdb"));
        assert_eq!(text(&phone, igdb_key::FIELD).as_deref(), Some(IGDB));
        assert_eq!(text(&phone, sgdb_key::FIELD).as_deref(), Some("phone-sgdb"));
    }

    #[test]
    fn a_device_with_another_sync_key_gets_nothing() {
        let (pc_dir, phone) = (scratch("other-pc"), scratch("other-phone"));
        crate::secrets::save(&pc_dir.join(itad_key::FIELD), b"itad-key_1").unwrap();
        let (addr, handle) = pc(pc_dir, key(1));
        assert!(fetch(&key(2), addr, "phone", &phone, &Wiping::default()).is_err());
        handle.join().ok();
        assert_eq!(text(&phone, itad_key::FIELD), None);
    }

    #[test]
    fn a_key_that_is_not_a_key_is_not_saved() {
        assert!(!usable(itad_key::FIELD, "has spaces and <tags>"));
        assert!(!usable(igdb_key::FIELD, "{}"));
        assert!(!usable("steam_api_key", "ABCDEF"));
        assert!(usable(igdb_key::FIELD, IGDB));
    }

    #[test]
    fn a_forgotten_device_gets_and_pushes_no_keys() {
        let (pc_dir, phone_dir) = (scratch("forgot-pc"), scratch("forgot-phone"));
        crate::secrets::save(&pc_dir.join(itad_key::FIELD), b"itad-key_1").unwrap();
        crate::secrets::save(&phone_dir.join(sgdb_key::FIELD), b"phone-sgdb").unwrap();
        let server = mem();
        crate::sync_peers::forget(&server, "dphone").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pc_dir_c = pc_dir.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            crate::lan_sync::serve_in_with_keys(&server, &key(1), stream, &pc_dir_c.join("art"), &pc_dir_c, &Wiping::default())
        });
        assert_eq!(fetch(&key(1), addr, "dphone", &phone_dir, &Wiping::default()).unwrap(), 0);
        handle.join().unwrap().unwrap();
        assert_eq!(text(&phone_dir, itad_key::FIELD), None, "forgotten peer gets no service keys");
        assert_eq!(text(&pc_dir, sgdb_key::FIELD), None, "forgotten peer cannot push service keys");
    }
}
