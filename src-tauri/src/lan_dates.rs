//! Wishlist release dates shared between paired devices. A phone runs no store sync, so it never looks dates up
//! itself; whichever device connects sends its `release_dates.json` over the sealed LAN connection and gets the
//! other's back, and each keeps, per game, the entry checked most recently. Only dates, kinds and lengths are read from the
//! other side, every entry is shape-checked, and the file is never replaced, only added to.

use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use moth_core::events::chunk::SyncKey;
use moth_core::events::frame::{Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};
use moth_core::events::lan::{nonce_from_hex, nonce_to_hex, HELLO_WITHIN};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::lan_sync::{Limits, Wire};
use crate::wiping::Wiping;

pub const OP: &str = "dates";
const KINDS: &str = "kinds";
const LENGTHS: &str = "lengths";
const PROTO: u64 = 1;
const STEP: Duration = Duration::from_secs(15);
const WITHIN: Duration = Duration::from_secs(30);
const FILE: &str = "release_dates.json";
const MAX_ENTRIES: usize = 20_000;

pub fn is_request(first: &Value) -> bool {
    first.get("op").and_then(Value::as_str) == Some(OP)
}

fn own_bytes(data_dir: &Path) -> Vec<u8> {
    let map = crate::json_io::read_json(&data_dir.join(FILE)).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
    serde_json::to_vec(&map).unwrap_or_else(|_| b"{}".to_vec())
}

fn well_formed(entry: &Value) -> bool {
    let Some(o) = entry.as_object() else { return false };
    o.get("date").and_then(Value::as_str).is_some_and(|d| d.len() <= 40)
        && o.get("coming_soon").is_some_and(Value::is_boolean)
        && o.get("fetched_at").and_then(Value::as_str).is_some_and(|d| d.len() <= 40)
        && o.get("steam_appid").is_none_or(|s| s.as_str().is_some_and(|s| s.len() <= 40))
}

/// Adds the other side's entries that are new or checked more recently. Returns how many changed.
pub(crate) fn merge(local: &mut Map<String, Value>, other: &[u8]) -> usize {
    let Ok(Value::Object(theirs)) = serde_json::from_slice::<Value>(other) else { return 0 };
    let mut changed = 0;
    for (appid, entry) in theirs.into_iter().take(MAX_ENTRIES) {
        if appid.len() > 80 || !well_formed(&entry) {
            continue;
        }
        let newer = local.get(&appid).and_then(|l| l.get("fetched_at")).and_then(Value::as_str).is_none_or(|mine| entry.get("fetched_at").and_then(Value::as_str).unwrap_or_default() > mine);
        if newer {
            local.insert(appid, entry);
            changed += 1;
        }
    }
    changed
}

fn take(data_dir: &Path, wiping: &Wiping, other: &[u8]) -> Result<usize> {
    let path = data_dir.join(FILE);
    let mut local = match crate::json_io::read_json(&path) {
        Ok(Value::Object(o)) => o,
        _ => Map::new(),
    };
    let changed = merge(&mut local, other);
    if changed > 0 {
        wiping.check().map_err(anyhow::Error::msg)?;
        crate::json_io::write_json(&path, &Value::Object(local))?;
    }
    Ok(changed)
}

const MAX_KINDS: usize = 20_000;
const SYNCED: &str = "synced";

/// Our own verdicts about what is and is not a game, worked out from the stores' data: every entry that is not a plain game, and the games those entries belong to. Verdicts taken from another device are not sent on.
fn kinds_bytes(conn: &Connection) -> Vec<u8> {
    let rows = (|| -> Result<Vec<Value>> {
        let mut stmt = conn.prepare(
            "SELECT appid, kind, reason, parent FROM game_kinds WHERE source != ?1 AND (kind != 'game' OR appid IN (SELECT parent FROM game_kinds WHERE parent IS NOT NULL AND kind != 'game' AND source != ?1))",
        )?;
        let rows = stmt
            .query_map([SYNCED], |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?])))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })();
    serde_json::to_vec(&rows.unwrap_or_default()).unwrap_or_else(|_| b"[]".to_vec())
}

/// Takes the other device's verdicts for games this device owns no store copy of (a phone has no store of its own). They are marked, replaced as a set, never sent on, and never touch an entry this device classified itself.
pub(crate) fn take_kinds(conn: &Connection, other: &[u8]) -> Result<usize> {
    let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(other) else { return Ok(0) };
    let kinds: Vec<&str> = moth_core::game_kind::Kind::ALL.iter().map(|k| k.key()).collect();
    let mut taken = Vec::new();
    for row in rows.iter().take(MAX_KINDS) {
        let Some([appid, kind, reason, parent]) = row.as_array().map(Vec::as_slice).and_then(|a| <&[Value; 4]>::try_from(a).ok()) else { continue };
        let (Some(appid), Some(kind), Some(reason)) = (appid.as_str(), kind.as_str().filter(|k| kinds.contains(k)), reason.as_str()) else { continue };
        let parent = parent.as_str();
        if appid.len() > 80 || reason.len() > 80 || parent.is_some_and(|p| p.len() > 80) {
            continue;
        }
        taken.push((appid.to_string(), kind.to_string(), reason.to_string(), parent.map(str::to_string)));
    }
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let mut changed = 0;
    crate::db::write(conn, |tx| {
        let keep: std::collections::BTreeSet<&str> = taken.iter().map(|t| t.0.as_str()).collect();
        let held: Vec<String> = tx.prepare("SELECT appid FROM game_kinds WHERE source = ?1")?.query_map([SYNCED], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for appid in held.iter().filter(|a| !keep.contains(a.as_str())) {
            changed += tx.execute("DELETE FROM game_kinds WHERE appid = ?1", [appid])?;
        }
        for (appid, kind, reason, parent) in &taken {
            let known: i64 = tx.query_row(
                "SELECT (SELECT count(*) FROM shared_games WHERE appid = ?1) - (SELECT count(*) FROM owned_games WHERE appid = ?1) - (SELECT count(*) FROM game_kinds WHERE appid = ?1 AND source != ?2)",
                rusqlite::params![appid, SYNCED],
                |r| r.get(0),
            )?;
            if known < 1 {
                continue;
            }
            changed += tx.execute(
                "INSERT INTO game_kinds (appid, kind, reason, source, confidence, parent, meta, decided_at, announced) VALUES (?1, ?2, ?3, ?4, 'high', ?5, '', ?6, 1)
                 ON CONFLICT(appid) DO UPDATE SET kind = excluded.kind, reason = excluded.reason, parent = excluded.parent WHERE game_kinds.source = ?4 AND (game_kinds.kind != excluded.kind OR game_kinds.reason != excluded.reason OR game_kinds.parent IS NOT excluded.parent)",
                rusqlite::params![appid, kind, reason, SYNCED, parent, at],
            )?;
        }
        anyhow::Ok(())
    })?;
    Ok(changed)
}

/// The answering side: the first frame carried the asker's dates, which are merged; ours go back.
pub(crate) fn answer(conn: &Connection, wire: &mut Wire, first: &Value, blob: &[u8], data_dir: Option<&Path>, wiping: &Wiping) -> Result<()> {
    let nonce = first.get("nonce").and_then(Value::as_str).and_then(nonce_from_hex).context("the other device sent no nonce")?;
    wire.bind(nonce);
    let device = first.get("device").and_then(Value::as_str).unwrap_or_default();
    let (Some(dir), false) = (data_dir, device.is_empty() || crate::sync_peers::is_forgotten(conn, device)) else {
        return wire.send(&json!({"op": "end"}), &[]);
    };
    let taken = take(dir, wiping, blob)?;
    log::info!("dates answered taken={taken}");
    wire.send(&json!({"op": OP}), &own_bytes(dir))?;
    wire.send(&json!({"op": KINDS}), &kinds_bytes(conn))?;
    if first.get(LENGTHS).and_then(Value::as_bool) == Some(true) {
        wire.send(&json!({"op": LENGTHS}), &crate::lan_lengths::bytes(conn))?;
    }
    wire.send(&json!({"op": "end"}), &[])
}

/// The asking side: our dates out, theirs in. Returns how many entries this device gained.
pub fn fetch(conn: &Connection, key: &SyncKey, addr: std::net::SocketAddr, own: &str, data_dir: &Path, wiping: &Wiping) -> Result<usize> {
    let stream = TcpStream::connect_timeout(&addr, STEP)?;
    let mut wire = Wire::within(stream, key, [0u8; CHALLENGE_LEN], Direction::ToServer, Limits { step: STEP, hello: HELLO_WITHIN, total: WITHIN })?;
    let mut challenge = [0u8; CHALLENGE_LEN];
    wire.fill(&mut challenge)?;
    wire.challenge = challenge;
    let nonce = crate::device_sync::random_bytes::<CLIENT_NONCE_LEN>();
    wire.send(&json!({"op": OP, "proto": PROTO, "device": own, "nonce": nonce_to_hex(&nonce), LENGTHS: true}), &own_bytes(data_dir))?;
    wire.bind(nonce);
    let mut gained = 0;
    loop {
        let (header, blob) = wire.receive()?;
        match header.get("op").and_then(Value::as_str) {
            Some(OP) => gained += take(data_dir, wiping, &blob)?,
            Some(KINDS) => gained += take_kinds(conn, &blob)?,
            Some(LENGTHS) => gained += crate::lan_lengths::take(conn, &blob)?,
            Some("end") => return Ok(gained),
            _ => anyhow::bail!("the other device sent something unexpected"),
        }
    }
}

/// Swaps dates with each saved peer in turn. Never an error: an unreachable or unwilling peer is only logged.
pub fn fetch_from_peers(conn: &Connection, key: &SyncKey, data_dir: &Path, wiping: &Wiping, stop: &dyn Fn() -> bool) -> usize {
    let (Ok(own), Ok(peers)) = (crate::session_events::device_id(conn), crate::lan_sync::peers(conn)) else { return 0 };
    let mut total = 0;
    for entry in peers {
        if stop() {
            break;
        }
        let Ok(addrs) = crate::lan_sync::resolve_all(&entry) else { continue };
        for addr in addrs {
            match fetch(conn, key, addr, own.as_str(), data_dir, wiping) {
                Ok(n) => {
                    log::info!("dates received count={n}");
                    total += n;
                    break;
                }
                Err(e) => log::info!("dates not fetched reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(date: &str, at: &str) -> Value {
        json!({"date": date, "coming_soon": false, "fetched_at": at})
    }

    #[test]
    fn newer_and_missing_entries_are_taken_older_and_malformed_ones_are_not() {
        let mut local = Map::new();
        local.insert("1".into(), entry("Jan 1, 2025", "2026-11-19"));
        local.insert("2".into(), entry("Feb 1, 2025", "2026-11-25"));
        let other = json!({
            "1": entry("Jan 2, 2025", "2026-11-26"),
            "2": entry("Feb 9, 2025", "2026-11-01"),
            "3": entry("Mar 1, 2025", "2026-11-20"),
            "4": {"date": 5},
            "5": "junk"
        });
        assert_eq!(merge(&mut local, other.to_string().as_bytes()), 2);
        assert_eq!(local["1"]["date"], "Jan 2, 2025");
        assert_eq!(local["2"]["date"], "Feb 1, 2025");
        assert!(local.contains_key("3") && !local.contains_key("4") && !local.contains_key("5"));
        assert_eq!(merge(&mut local, b"not json"), 0);
    }

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE shared_games (appid TEXT PRIMARY KEY, name TEXT NOT NULL, minutes INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE owned_games (appid TEXT, name TEXT);
             CREATE TABLE game_kinds (appid TEXT PRIMARY KEY, kind TEXT NOT NULL, reason TEXT NOT NULL DEFAULT '', source TEXT NOT NULL, confidence TEXT NOT NULL, parent TEXT, meta TEXT NOT NULL DEFAULT '', decided_at TEXT NOT NULL, announced INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn a_device_without_stores_takes_the_verdicts_and_a_device_with_them_keeps_its_own() {
        let pc = db();
        pc.execute_batch(
            "INSERT INTO game_kinds VALUES ('g', 'game', 'Game', 'store', 'high', NULL, '', 'x', 1), ('plain', 'game', 'Game', 'store', 'high', NULL, '', 'x', 1),
             ('s', 'soundtrack', 'Soundtrack', 'store', 'high', 'g', '', 'x', 1);",
        )
        .unwrap();
        let sent = kinds_bytes(&pc);
        let rows: Vec<Value> = serde_json::from_slice(&sent).unwrap();
        assert_eq!(rows.len(), 2, "the soundtrack and its game, not the plain game");

        let phone = db();
        phone.execute_batch("INSERT INTO shared_games (appid, name) VALUES ('g', 'G'), ('s', 'S'), ('plain', 'P');").unwrap();
        assert_eq!(take_kinds(&phone, &sent).unwrap(), 2);
        assert_eq!(phone.query_row("SELECT kind FROM game_kinds WHERE appid = 's'", [], |r| r.get::<_, String>(0)).unwrap(), "soundtrack");
        assert!(kinds_bytes(&phone) == b"[]", "taken verdicts are not sent on");
        assert_eq!(take_kinds(&phone, &sent).unwrap(), 0);
        assert!(take_kinds(&phone, b"[]").unwrap() > 0, "verdicts the other device dropped are dropped here");

        let owner = db();
        owner.execute_batch("INSERT INTO shared_games (appid, name) VALUES ('s', 'S'); INSERT INTO owned_games VALUES ('s', 'S');").unwrap();
        assert_eq!(take_kinds(&owner, &sent).unwrap(), 0);
    }

    #[test]
    fn a_forgotten_device_gets_and_pushes_no_dates() {
        let pc_dir = std::env::temp_dir().join(format!("moth-lan-dates-forgot-pc-{}", std::process::id()));
        let phone_dir = std::env::temp_dir().join(format!("moth-lan-dates-forgot-phone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pc_dir);
        let _ = std::fs::remove_dir_all(&phone_dir);
        std::fs::create_dir_all(&pc_dir).unwrap();
        std::fs::create_dir_all(&phone_dir).unwrap();
        crate::json_io::write_json(&pc_dir.join(FILE), &json!({ "10": entry("Jan 1, 2025", "2026-11-19") })).unwrap();
        crate::json_io::write_json(&phone_dir.join(FILE), &json!({ "20": entry("Feb 1, 2025", "2026-11-20") })).unwrap();
        let server = crate::db::open(Path::new(":memory:")).unwrap();
        let phone = crate::db::open(Path::new(":memory:")).unwrap();
        let phone_id = crate::session_events::device_id(&phone).unwrap();
        crate::sync_peers::forget(&server, phone_id.as_str()).unwrap();

        let key = SyncKey::from_bytes([7; 32]);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pc_dir_c = pc_dir.clone();
        let key_c = key.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            crate::lan_sync::serve_in_with_keys(&server, &key_c, stream, &pc_dir_c.join("art"), &pc_dir_c, &Wiping::default())
        });
        let gained = fetch(&phone, &key, addr, phone_id.as_str(), &phone_dir, &Wiping::default()).unwrap();
        handle.join().unwrap().unwrap();
        assert_eq!(gained, 0);
        let pc_dates = crate::json_io::read_json(&pc_dir.join(FILE)).unwrap();
        let phone_dates = crate::json_io::read_json(&phone_dir.join(FILE)).unwrap();
        assert!(pc_dates.get("20").is_none(), "forgotten peer cannot push dates");
        assert!(phone_dates.get("10").is_none(), "forgotten peer receives no dates");
        let _ = std::fs::remove_dir_all(&pc_dir);
        let _ = std::fs::remove_dir_all(&phone_dir);
    }
}
