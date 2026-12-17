//! Golden files for the event log's two on-disk forms: one event as JSON (a line of a chunk, and the
//! `event_log.json` column in SQLite, both `serde_json::to_string(&event)`), and a sealed sync chunk
//! (`MCH1`, format byte 1, nonce, XChaCha20-Poly1305 body). The files in `testdata/events/` were made by
//! this file's builders with today's writer; every test checks both ways:
//!
//! - today's reader reads each file to exactly the events below, so a log written by an older Moth
//!   still opens;
//! - today's writer turns the same events into exactly the bytes on disk, so a format change is a
//!   deliberate, visible diff and never an accident.
//!
//! Nondeterminism: the writer's only random input is the chunk nonce (fresh per chunk in the app) and
//! its only clock input is `now_ms`. Both are fixed here (`NONCE`, `WALL_MS`), with a fixed made-up sync
//! key, so sealing is deterministic and the chunk bytes can be compared whole. JSON object keys come
//! out in serde_json's map order (sorted; this crate does not turn on `preserve_order`), so the
//! `Set` value and unknown fields are stable too.
//!
//! Older shapes are hand-written from `git log -p moth-core/src/events/payload.rs` and are checked
//! for reading only (`old_*.json`, `prehistoric_*.json`).
//!
//! To regenerate after a deliberate format change: `MOTH_BLESS_GOLDEN=1 cargo test --test event_log_golden`,
//! then review the diff. A format change that old files can no longer read needs a reader first.

use std::path::PathBuf;

use moth_core::events::chunk::{self, SyncKey, NONCE_LEN};
use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Payload, Precision, SessionAmended, SessionRecorded, Source, Writer, CURRENT_SCHEMA};
use serde_json::json;

/// A made-up key: thirty-two 0x42 bytes. Not a key any device has.
const KEY: [u8; 32] = [0x42; 32];
/// Fixed for the golden files; the app draws a fresh random nonce for every chunk.
const NONCE: [u8; NONCE_LEN] = [0x24; NONCE_LEN];
/// 2025-11-24T16:00:00Z, the writer's "now" for every event here.
const WALL_MS: u64 = 1_764_000_000_000;
const MAX_SKEW_MS: u64 = 5 * 60 * 1000;
const DEVICE: &str = "golden-pc";

fn device() -> DeviceId {
    DeviceId::new(DEVICE).unwrap()
}

fn target(seq: u64) -> EventId {
    EventId { device: device(), seq }
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("testdata/events")
}

fn bless() -> bool {
    std::env::var_os("MOTH_BLESS_GOLDEN").is_some()
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e} (MOTH_BLESS_GOLDEN=1 writes it)"))
}

/// Compares `bytes` with the golden file, or writes it when blessing.
fn golden(name: &str, bytes: &[u8]) {
    if bless() {
        std::fs::create_dir_all(dir()).unwrap();
        std::fs::write(dir().join(name), bytes).unwrap();
        return;
    }
    assert!(read(name) == bytes, "{name}: today's writer no longer writes the checked-in bytes");
}

fn session_recorded() -> Payload {
    Payload::Fact(Fact::SessionRecorded(SessionRecorded {
        appid: "local:golden-fixture-game".into(),
        start: "2025-11-23T20:00:00+01:00".into(),
        end: Some("2025-11-23T21:30:00+01:00".into()),
        minutes: Some(90.0),
        source: Some("watcher".into()),
        flagged: false,
        note: Some("fixture note".into()),
        edited: false,
        kind: "auto".into(),
        place: None,
        basis: None,
        recovered: false,
    }))
}

fn session_recorded_derived() -> Payload {
    Payload::Fact(Fact::SessionRecorded(SessionRecorded {
        appid: "psn:PPSA00000_00".into(),
        start: "2025-11-22T18:00:00+00:00".into(),
        end: Some("2025-11-22T19:00:00+00:00".into()),
        minutes: Some(60.0),
        source: Some("playstation".into()),
        flagged: false,
        note: None,
        edited: false,
        kind: "auto".into(),
        place: Some("PS5".into()),
        basis: Some("psn:PPSA00000_00:540-600".into()),
        recovered: false,
    }))
}

fn session_amended() -> Payload {
    Payload::Fact(Fact::SessionAmended(SessionAmended { minutes: Some(75.0), end: Some("2025-11-23T21:15:00+01:00".into()), edited: Some(true), ..SessionAmended::of(target(1)) }))
}

fn console_snapshot() -> Payload {
    Payload::Fact(Fact::ConsoleSnapshot {
        account: "me".into(),
        title: "PPSA00000_00".into(),
        total_minutes: 600,
        play_count: Some(12),
        last_played: Some(1_763_900_000),
        at: 1_764_000_000,
        name: Some("Golden Fixture Game".into()),
        device: Some("PS5".into()),
        day: None,
        offset_secs: None,
    })
}

fn console_snapshot_switch_day() -> Payload {
    Payload::Fact(Fact::ConsoleSnapshot {
        account: "0000000000000000".into(),
        title: "0100000000000000".into(),
        total_minutes: 45,
        play_count: None,
        last_played: None,
        at: 1_764_000_000,
        name: Some("Golden Switch Game".into()),
        device: Some("Switch".into()),
        day: Some("2025-11-23".into()),
        offset_secs: Some(3600),
    })
}

fn console_poll() -> Payload {
    Payload::Fact(Fact::ConsolePoll { account: "me".into(), at: 1_764_000_000, unreadable: vec!["PPSA99999_00".into()], removed: vec!["PPSA11111_00".into()], fresh: false })
}

fn set() -> Payload {
    Payload::Fact(Fact::Set { key: "queue".into(), value: json!({"order": ["local:golden-fixture-game", "570"], "pins": {"570": 1}}) })
}

fn reverted() -> Payload {
    Payload::Fact(Fact::Reverted { target: target(1) })
}

fn restored() -> Payload {
    Payload::Fact(Fact::Restored { target: target(1) })
}

fn unknown_kind() -> Payload {
    Payload::Unknown { kind: "golden_future_kind".into(), data: json!({"answer": 42, "note": "kept as written"}) }
}

/// One fixture per event kind (plus the shapes a kind has that change what is written).
fn singles() -> Vec<(&'static str, Source, Precision, Attribution, Payload)> {
    vec![
        ("session_recorded", Source::PcWatcher, Precision::Measured, Attribution::Exact, session_recorded()),
        ("session_recorded_derived", Source::PsnPoll, Precision::Derived, Attribution::Confirmed, session_recorded_derived()),
        ("session_amended", Source::User, Precision::Measured, Attribution::Exact, session_amended()),
        ("console_snapshot", Source::PsnPoll, Precision::Lump, Attribution::Exact, console_snapshot()),
        ("console_snapshot_switch_day", Source::SwitchPoll, Precision::Derived, Attribution::Exact, console_snapshot_switch_day()),
        ("console_poll", Source::PsnPoll, Precision::Measured, Attribution::Exact, console_poll()),
        ("set", Source::User, Precision::Measured, Attribution::Exact, set()),
        ("reverted", Source::User, Precision::Measured, Attribution::Exact, reverted()),
        ("restored", Source::User, Precision::Measured, Attribution::Inferred, restored()),
        ("unknown_kind", Source::AndroidUsage, Precision::Measured, Attribution::Unattributed, unknown_kind()),
    ]
}

/// Each single fixture as the first event a fresh writer makes.
fn single_event(source: Source, precision: Precision, attribution: Attribution, payload: Payload) -> Event {
    Writer::new(device(), MAX_SKEW_MS).write(WALL_MS, source, precision, attribution, payload).unwrap()
}

/// Every single fixture in one chunk, numbered 1.. by one writer, all at the same wall time (so the
/// counter climbs), the way a busy second is written.
fn multi_events() -> Vec<Event> {
    let mut w = Writer::new(device(), MAX_SKEW_MS);
    singles().into_iter().map(|(_, s, p, a, payload)| w.write(WALL_MS, s, p, a, payload).unwrap()).collect()
}

/// An event from a newer Moth: an envelope field and a payload field this version does not know.
fn newer_fields_event() -> Event {
    let mut e = single_event(Source::PcWatcher, Precision::Measured, Attribution::Exact, session_recorded());
    e.extra.insert("golden_envelope_field".into(), json!({"added": "later"}));
    e.payload_extra.insert("golden_payload_field".into(), json!([1, 2, 3]));
    e
}

fn line(e: &Event) -> Vec<u8> {
    let mut out = serde_json::to_vec(e).unwrap();
    out.push(b'\n');
    out
}

fn parse(bytes: &[u8]) -> Event {
    serde_json::from_slice(bytes).unwrap_or_else(|e| panic!("today's reader refused it: {e}"))
}

fn seal(events: &[Event]) -> Vec<u8> {
    let (first, last) = (events[0].id.seq, events.last().unwrap().id.seq);
    chunk::seal(&SyncKey::from_bytes(KEY), NONCE, &device(), first, last, events).unwrap()
}

fn open(bytes: &[u8], first: u64, last: u64) -> Vec<Event> {
    chunk::open(&SyncKey::from_bytes(KEY), &device(), first, last, bytes).unwrap_or_else(|e| panic!("today's reader refused the chunk: {e}")).events
}

#[test]
fn every_event_kind_reads_from_its_golden_json_and_is_written_to_the_same_bytes() {
    for (name, source, precision, attribution, payload) in singles() {
        let expected = single_event(source, precision, attribution, payload);
        let file = format!("{name}.json");
        golden(&file, &line(&expected));
        let read_back = parse(&read(&file));
        assert_eq!(read_back, expected, "{file}");
        assert_eq!(read_back.schema, CURRENT_SCHEMA);
        assert_eq!(line(&read_back), read(&file), "{file}: read then written again is the same bytes");
    }
}

#[test]
fn every_event_kind_reads_from_its_golden_chunk_and_seals_to_the_same_bytes() {
    for (name, source, precision, attribution, payload) in singles() {
        let expected = vec![single_event(source, precision, attribution, payload)];
        let file = format!("{name}.chunk");
        golden(&file, &seal(&expected));
        assert_eq!(open(&read(&file), 1, 1), expected, "{file}");
        assert_eq!(chunk::parse_chunk_name(&chunk::chunk_name(1, 1)), Some((1, 1)));
    }
}

#[test]
fn a_multi_event_chunk_reads_to_every_kind_in_order_and_seals_to_the_same_bytes() {
    let expected = multi_events();
    let n = expected.len() as u64;
    assert_eq!(expected.iter().map(|e| e.id.seq).collect::<Vec<_>>(), (1..=n).collect::<Vec<_>>());
    assert!(expected.windows(2).all(|w| w[0].hlc < w[1].hlc), "one wall time, a climbing counter");
    golden("multi.chunk", &seal(&expected));
    let plain: Vec<u8> = expected.iter().flat_map(line).collect();
    golden("multi.jsonl", &plain);

    let opened = open(&read("multi.chunk"), 1, n);
    assert_eq!(opened, expected);
    let kinds: Vec<&str> = opened.iter().map(|e| e.payload.kind()).collect();
    assert_eq!(kinds, ["session_recorded", "session_recorded", "session_amended", "console_snapshot", "console_snapshot", "console_poll", "set", "reverted", "restored", "golden_future_kind"]);
    let lines: Vec<Event> = read("multi.jsonl").split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(parse).collect();
    assert_eq!(lines, expected, "the chunk's plaintext is one event per line");
}

#[test]
fn a_golden_chunk_opens_only_under_its_own_key_device_and_range() {
    let bytes = read("multi.chunk");
    assert_eq!(&bytes[..4], b"MCH1");
    assert_eq!(bytes[4], chunk::FORMAT);
    assert_eq!(&bytes[5..5 + NONCE_LEN], &NONCE);
    let n = multi_events().len() as u64;
    assert!(chunk::open(&SyncKey::from_bytes([0x43; 32]), &device(), 1, n, &bytes).is_err());
    assert!(chunk::open(&SyncKey::from_bytes(KEY), &DeviceId::new("golden-phone").unwrap(), 1, n, &bytes).is_err());
    assert!(chunk::open(&SyncKey::from_bytes(KEY), &device(), 1, n + 1, &bytes).is_err());
}

#[test]
fn fields_from_a_newer_moth_read_into_extra_and_are_written_back_unchanged() {
    let expected = newer_fields_event();
    golden("newer_fields.json", &line(&expected));
    let read_back = parse(&read("newer_fields.json"));
    assert_eq!(read_back, expected);
    assert_eq!(read_back.extra["golden_envelope_field"], json!({"added": "later"}));
    assert_eq!(read_back.payload_extra["golden_payload_field"], json!([1, 2, 3]));
    assert_eq!(line(&read_back), read("newer_fields.json"));
}

/// `ConsoleSnapshot` before 78168aaa (2026-10-19) had no `name`, `device`, `day` or `offset_secs`. Like
/// every event written before ad8f6dc2 (A17, 2026-10-21), its payload is `kind` first and the data in
/// struct order: the derived serializer's order, not today's sorted keys.
#[test]
fn an_old_console_snapshot_without_name_device_or_day_still_reads() {
    let e = parse(&read("old_console_snapshot.json"));
    let Payload::Fact(Fact::ConsoleSnapshot { account, title, total_minutes, play_count, last_played, at, name, device, day, offset_secs }) = &e.payload else {
        panic!("not a console snapshot: {:?}", e.payload)
    };
    assert_eq!((account.as_str(), title.as_str(), *total_minutes, *play_count, *last_played, *at), ("me", "PPSA00000_00", 600, Some(12), Some(1_763_900_000), 1_764_000_000));
    assert_eq!((name, device, day, offset_secs), (&None, &None, &None, &None));
    assert!(e.payload_extra.is_empty() && e.extra.is_empty(), "nothing in the old shape is mistaken for a newer field");
    assert_eq!(parse(&line(&e)), e, "written back in today's shape, it reads the same");
}

/// `SessionRecorded` before 8b88d790 (2026-10-19) had no `basis`, and was written in the pre-A17 key
/// order. It reads to the same event as `session_recorded.json`, which today's writer gives for it.
#[test]
fn an_old_session_recorded_without_basis_reads_to_the_event_today_writes_differently() {
    let old = read("old_session_recorded.json");
    let e = parse(&old);
    let Payload::Fact(Fact::SessionRecorded(r)) = &e.payload else { panic!("not a session") };
    assert_eq!((r.appid.as_str(), r.minutes, r.basis.as_deref()), ("local:golden-fixture-game", Some(90.0), None));
    assert!(e.payload_extra.is_empty() && e.extra.is_empty());
    assert_eq!(e, parse(&read("session_recorded.json")), "the same event");
    assert_eq!(line(&e), read("session_recorded.json"), "today's writer writes it in today's order");
    assert_ne!(line(&e), old);
}

/// A chunk an older Moth sealed (format 1, lines in the pre-A17 key order) opens to the same events.
/// Sealed here by hand because `chunk::seal` only writes today's lines: the AAD is the chunk format's
/// `moth-chunk-1|<device>|<first>|<last>`, as `chunk.rs` defines it.
#[test]
fn a_chunk_sealed_with_old_shaped_lines_still_opens() {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload as Aad};
    use chacha20poly1305::{XChaCha20Poly1305, XNonce};
    let plain: Vec<u8> = [read("old_session_recorded.json"), read("old_console_snapshot.json")].concat();
    let aad = format!("moth-chunk-{}|{DEVICE}|1|2", chunk::FORMAT);
    let body = XChaCha20Poly1305::new(KEY.as_slice().into()).encrypt(XNonce::from_slice(&NONCE), Aad { msg: &plain, aad: aad.as_bytes() }).unwrap();
    let sealed = [b"MCH1".as_slice(), &[chunk::FORMAT], &NONCE, &body].concat();
    golden("old_shapes.chunk", &sealed);
    let opened = open(&read("old_shapes.chunk"), 1, 2);
    assert_eq!(opened, vec![parse(&read("old_session_recorded.json")), parse(&read("old_console_snapshot.json"))]);
    assert_eq!(opened.iter().map(|e| e.payload.kind()).collect::<Vec<_>>(), ["session_recorded", "console_snapshot"]);
}

/// The very first `session_recorded` shape (8c73ba35: integer times and a required place) was replaced
/// the same day, before any build stored events (6c25e2bd added the store and the current shape), so no
/// log holds it. Pinned here so that stays a decision: under the current schema it is refused as a bad
/// known kind; from a newer schema it is kept unread, like any payload this version can't parse.
#[test]
fn the_never_stored_first_session_recorded_shape_is_refused_not_misread() {
    let bytes = read("prehistoric_session_recorded.json");
    let err = serde_json::from_slice::<Event>(&bytes).unwrap_err().to_string();
    assert!(err.contains("bad session_recorded payload"), "{err}");
    let mut newer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    newer["schema"] = json!(CURRENT_SCHEMA + 1);
    let kept: Event = serde_json::from_value(newer).unwrap();
    assert!(matches!(&kept.payload, Payload::Unknown { kind, .. } if kind == "session_recorded"));
}
