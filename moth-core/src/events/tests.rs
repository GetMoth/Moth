use serde_json::json;

use super::*;

fn dev(s: &str) -> DeviceId {
    DeviceId::new(s).unwrap()
}

fn session(w: &mut Writer, now: u64, appid: &str) -> Event {
    let fact = Fact::SessionRecorded(SessionRecorded {
        appid: appid.into(),
        start: format!("t{now}"),
        end: Some(format!("t{}", now + 60)),
        minutes: Some(1.0),
        source: None,
        flagged: false,
        note: None,
        edited: false,
        kind: "auto".into(),
        place: Some("PC".into()),
        basis: None,
        recovered: false,
    });
    w.write(now, Source::PcWatcher, Precision::Measured, Attribution::Exact, Payload::Fact(fact)).unwrap()
}

fn set(w: &mut Writer, now: u64, key: &str, value: serde_json::Value) -> Event {
    let fact = Fact::Set { key: key.into(), value };
    w.write(now, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(fact)).unwrap()
}

fn control(w: &mut Writer, now: u64, target: &EventId, revert: bool) -> Event {
    let fact = if revert { Fact::Reverted { target: target.clone() } } else { Fact::Restored { target: target.clone() } };
    w.write(now, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(fact)).unwrap()
}

fn log_of(events: &[Event]) -> EventLog {
    let mut log = EventLog::new();
    for e in events {
        log.insert(e.clone());
    }
    log
}

fn shuffled(events: &[Event], mut seed: u64) -> Vec<Event> {
    let mut out = events.to_vec();
    for i in (1..out.len()).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.swap(i, (seed >> 33) as usize % (i + 1));
    }
    out
}

fn sample() -> Vec<Event> {
    let mut a = Writer::new(dev("pc"), 60_000);
    let mut b = Writer::new(dev("phone"), 60_000);
    let s1 = session(&mut a, 1_000, "730");
    let s2 = session(&mut b, 1_500, "gog:1");
    let q1 = set(&mut a, 2_000, "queue", json!(["730"]));
    let q2 = set(&mut b, 2_500, "queue", json!(["gog:1", "730"]));
    let r = control(&mut b, 3_000, &s1.id, true);
    vec![s1, s2, q1, q2, r]
}

#[test]
fn device_ids_are_validated() {
    assert_eq!(DeviceId::new(""), Err(IdError::Empty));
    assert_eq!(DeviceId::new("a".repeat(65)), Err(IdError::TooLong));
    assert_eq!(DeviceId::new("PC"), Err(IdError::BadChar('P')));
    assert!(DeviceId::new("steam-deck_2").is_ok());
    assert!(serde_json::from_str::<DeviceId>("\"bad id\"").is_err());
}

#[test]
fn hlc_orders_by_time_then_counter_then_device() {
    let h = |w, c, d: &str| Hlc { wall_ms: w, counter: c, device: dev(d) };
    assert!(h(1, 9, "z") < h(2, 0, "a"));
    assert!(h(2, 0, "z") < h(2, 1, "a"));
    assert!(h(2, 1, "a") < h(2, 1, "b"));
}

#[test]
fn the_clock_never_goes_backwards() {
    let mut c = Clock::new(dev("pc"), 1_000);
    let a = c.tick(5_000).unwrap();
    let b = c.tick(5_000).unwrap();
    let back = c.tick(1_000).unwrap();
    assert!(a < b && b < back);
    assert_eq!((back.wall_ms, back.counter), (5_000, 2));
    let later = c.tick(9_000).unwrap();
    assert_eq!((later.wall_ms, later.counter), (9_000, 0));
}

#[test]
fn observing_a_remote_stamp_moves_past_it() {
    let mut c = Clock::new(dev("pc"), 10_000);
    c.tick(1_000).unwrap();
    let remote = Hlc { wall_ms: 4_000, counter: 7, device: dev("phone") };
    let next = c.observe(2_000, &remote).unwrap();
    assert_eq!((next.wall_ms, next.counter), (4_000, 8));
    assert!(next > remote);
}

#[test]
fn a_remote_stamp_far_in_the_future_is_refused() {
    let mut c = Clock::new(dev("pc"), 1_000);
    c.tick(1_000).unwrap();
    let remote = Hlc { wall_ms: 99_000, counter: 0, device: dev("phone") };
    assert_eq!(c.observe(2_000, &remote), Err(ClockError::TooFarAhead { ahead_ms: 97_000 }));
    assert_eq!(c.last().wall_ms, 1_000);
}

#[test]
fn the_writer_numbers_events_from_one_and_resumes() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let e1 = session(&mut w, 1_000, "730");
    let e2 = session(&mut w, 2_000, "730");
    assert_eq!((e1.id.seq, e2.id.seq), (1, 2));
    let log = log_of(&[e1, e2.clone()]);
    let mut again = Writer::resume(dev("pc"), 60_000, &log);
    let e3 = session(&mut again, 500, "730");
    assert_eq!(e3.id.seq, 3);
    assert!(e3.hlc > e2.hlc);
}

#[test]
fn inserting_twice_changes_nothing() {
    let events = sample();
    let mut log = log_of(&events);
    let before = log.clone();
    for e in &events {
        assert_eq!(log.insert(e.clone()), Inserted::Duplicate);
    }
    assert_eq!(log, before);
}

#[test]
fn merge_is_order_independent() {
    let events = sample();
    let expected = log_of(&events);
    for seed in 0..40 {
        assert_eq!(log_of(&shuffled(&events, seed)), expected, "seed {seed}");
    }
}

#[test]
fn merge_is_commutative_associative_and_idempotent() {
    let events = sample();
    let a = log_of(&events[..2]);
    let b = log_of(&events[2..4]);
    let c = log_of(&events[3..]);
    let merged = |x: &EventLog, y: &EventLog| {
        let mut m = x.clone();
        m.merge(y);
        m
    };
    assert_eq!(merged(&a, &b), merged(&b, &a));
    assert_eq!(merged(&merged(&a, &b), &c), merged(&a, &merged(&b, &c)));
    assert_eq!(merged(&a, &a), a);
    let mut m = a.clone();
    assert_eq!(m.merge(&b), 2);
    assert_eq!(m.merge(&b), 0);
}

#[test]
fn derivations_depend_only_on_the_set() {
    let events = sample();
    let expected = log_of(&events);
    for seed in 0..20 {
        let log = log_of(&shuffled(&events, seed));
        assert_eq!(log.sessions(), expected.sessions());
        assert_eq!(log.latest_set("queue"), expected.latest_set("queue"));
    }
}

#[test]
fn two_devices_writing_the_same_id_keep_the_same_one_everywhere() {
    let mut a = Writer::new(dev("pc"), 60_000);
    let mut b = Writer::new(dev("pc"), 60_000);
    let first = session(&mut a, 1_000, "730");
    let other = session(&mut b, 2_000, "440");
    assert_eq!(first.id, other.id);
    let mut x = log_of(std::slice::from_ref(&first));
    x.insert(other.clone());
    let mut y = log_of(&[other]);
    y.insert(first);
    assert_eq!(x, y);
    assert_eq!(x.len(), 1);
}

#[test]
fn the_latest_set_wins_and_a_revert_falls_back_to_the_one_before() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let s1 = set(&mut w, 1_000, "queue", json!(["a"]));
    let s2 = set(&mut w, 2_000, "queue", json!(["b"]));
    let mut log = log_of(&[s1, s2.clone()]);
    assert_eq!(log.latest_set("queue"), Some(&json!(["b"])));
    log.insert(control(&mut w, 3_000, &s2.id, true));
    assert_eq!(log.latest_set("queue"), Some(&json!(["a"])));
    log.insert(control(&mut w, 4_000, &s2.id, false));
    assert_eq!(log.latest_set("queue"), Some(&json!(["b"])));
    assert_eq!(log.latest_set("missing"), None);
}

#[test]
fn a_reverted_session_leaves_the_derived_list_and_comes_back_when_restored() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let s = session(&mut w, 1_000, "730");
    let mut log = log_of(std::slice::from_ref(&s));
    assert_eq!(log.sessions().len(), 1);
    log.insert(control(&mut w, 2_000, &s.id, true));
    assert!(log.sessions().is_empty());
    assert_eq!(log.len(), 2);
    log.insert(control(&mut w, 3_000, &s.id, false));
    assert_eq!(log.sessions().len(), 1);
}

#[test]
fn the_same_console_snapshot_from_two_devices_counts_once() {
    let snap = |w: &mut Writer, now| {
        let fact = Fact::ConsoleSnapshot { account: "acc".into(), title: "NPWR1".into(), total_minutes: 120, play_count: Some(3), last_played: Some(50), at: 9_000, name: None, device: None, day: None, offset_secs: None };
        w.write(now, Source::PsnPoll, Precision::Derived, Attribution::Exact, Payload::Fact(fact)).unwrap()
    };
    let mut a = Writer::new(dev("pc"), 60_000);
    let mut b = Writer::new(dev("phone"), 60_000);
    let log = log_of(&[snap(&mut a, 9_001), snap(&mut b, 9_002)]);
    assert_eq!(log.len(), 2);
    let kept = log.snapshots();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id.device, dev("pc"));
}

#[test]
fn events_round_trip_through_json() {
    for e in sample() {
        let text = serde_json::to_string(&e).unwrap();
        assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), e);
    }
}

#[test]
fn an_unknown_event_type_is_kept_and_written_back_unchanged() {
    let text = json!({
        "id": {"device": "tv", "seq": 4},
        "hlc": {"wall_ms": 10, "counter": 0, "device": "tv"},
        "source": "user", "precision": "measured", "attribution": "exact",
        "schema": 1,
        "payload": {"kind": "trophy_earned", "data": {"name": "Platinum"}}
    });
    let e: Event = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(e.payload, Payload::Unknown { kind: "trophy_earned".into(), data: json!({"name": "Platinum"}) });
    assert_eq!(serde_json::to_value(&e).unwrap(), text);
    let log = log_of(&[e]);
    assert!(log.live().len() == 1 && log.sessions().is_empty());
}

#[test]
fn fields_a_newer_version_added_survive_parsing_and_writing_back() {
    let envelope = |payload: serde_json::Value| {
        json!({
            "id": {"device": "tv", "seq": 4},
            "hlc": {"wall_ms": 10, "counter": 0, "device": "tv"},
            "source": "user", "precision": "measured", "attribution": "exact",
            "schema": 1, "mood": "calm",
            "payload": payload
        })
    };
    let recorded = envelope(json!({"kind": "session_recorded", "data": {"appid": "1", "start": "s", "end": null, "minutes": 1.0, "source": null, "flagged": false, "note": null, "edited": false, "kind": "auto", "place": null, "weather": {"rain": true}}}));
    let snapshot = envelope(json!({"kind": "console_snapshot", "data": {"account": "a", "title": "t", "total_minutes": 5, "play_count": null, "last_played": null, "at": 1, "name": null, "device": null, "day": null, "offset_secs": null, "trophies": 3}}));
    let set = envelope(json!({"kind": "set", "data": {"key": "k", "value": 1, "scope": "device"}}));
    for text in [recorded, snapshot, set] {
        let e: Event = serde_json::from_value(text.clone()).unwrap();
        assert_eq!(serde_json::to_value(&e).unwrap(), text);
        assert_eq!(serde_json::to_string(&serde_json::from_str::<Event>(&serde_json::to_string(&e).unwrap()).unwrap()).unwrap(), serde_json::to_string(&e).unwrap());
    }
}

#[test]
fn two_copies_of_one_event_that_differ_only_in_a_newer_field_are_not_the_same_event() {
    let build = |extra: bool| {
        let mut data = json!({"key": "k", "value": 1});
        if extra {
            data["scope"] = json!("device");
        }
        let text = json!({"id": {"device": "tv", "seq": 1}, "hlc": {"wall_ms": 10, "counter": 0, "device": "tv"}, "source": "user", "precision": "measured", "attribution": "exact", "schema": 1, "payload": {"kind": "set", "data": data}});
        serde_json::from_value::<Event>(text).unwrap()
    };
    assert_ne!(build(true), build(false));
    let mut log = EventLog::new();
    assert_eq!(log.insert(build(true)), Inserted::Added);
    assert_eq!(log.insert(build(true)), Inserted::Duplicate);
}

#[test]
fn a_known_kind_in_a_newer_schema_with_a_new_shape_is_kept_not_fatal() {
    let build = |schema: u32| {
        json!({
            "id": {"device": "tv", "seq": 1},
            "hlc": {"wall_ms": 10, "counter": 0, "device": "tv"},
            "source": "user", "precision": "measured", "attribution": "exact",
            "schema": schema,
            "payload": {"kind": "session_recorded", "data": {"appid": "1", "start": 5, "mode": "co-op"}}
        })
    };
    let newer: Event = serde_json::from_value(build(CURRENT_SCHEMA + 1)).unwrap();
    assert!(matches!(newer.payload, Payload::Unknown { .. }));
    assert!(serde_json::from_value::<Event>(build(CURRENT_SCHEMA)).is_err());
}

fn recorded(appid: &str, start: &str) -> SessionRecorded {
    SessionRecorded { appid: appid.into(), start: start.into(), end: Some(format!("{start}+")), minutes: Some(10.0), source: None, flagged: true, note: Some("n".into()), edited: false, kind: "auto".into(), place: None, basis: None, recovered: false }
}

fn write_fact(w: &mut Writer, now: u64, fact: Fact) -> Event {
    w.write(now, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(fact)).unwrap()
}

#[test]
fn a_session_projects_to_its_recorded_values() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let e = write_fact(&mut w, 1, Fact::SessionRecorded(recorded("730", "a")));
    let log = log_of(std::slice::from_ref(&e));
    let state = sessions::session_state(&log, &e.id).unwrap();
    assert_eq!((state.appid.as_str(), state.minutes, state.flagged, state.note.as_deref()), ("730", Some(10.0), true, Some("n")));
}

#[test]
fn amendments_apply_in_time_order_whatever_the_arrival_order() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let e = write_fact(&mut w, 1, Fact::SessionRecorded(recorded("730", "a")));
    let a1 = write_fact(&mut w, 2, Fact::SessionAmended(SessionAmended { minutes: Some(20.0), edited: Some(true), flagged: Some(false), ..SessionAmended::of(e.id.clone()) }));
    let a2 = write_fact(&mut w, 3, Fact::SessionAmended(SessionAmended { minutes: Some(30.0), appid: Some("440".into()), ..SessionAmended::of(e.id.clone()) }));
    let all = [e.clone(), a1, a2];
    for seed in 0..10 {
        let state = sessions::session_state(&log_of(&shuffled(&all, seed)), &e.id).unwrap();
        assert_eq!((state.minutes, state.appid.as_str(), state.edited, state.flagged), (Some(30.0), "440", true, false));
    }
}

#[test]
fn keeping_the_times_settles_a_clock_mark_in_any_arrival_order_and_a_later_mark_cannot_bring_it_back() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let e = write_fact(&mut w, 1, Fact::SessionRecorded(recorded("730", "a")));
    let mark = |w: &mut Writer, now: u64| write_fact(w, now, Fact::SessionAmended(SessionAmended { clock_off: Some(ClockOff { device: "Phone".into(), minutes: 120, seen_by: Some("PC".into()) }), ..SessionAmended::of(e.id.clone()) }));
    let (m1, kept, m2) = (mark(&mut w, 2), write_fact(&mut w, 3, Fact::SessionAmended(SessionAmended { clock_kept: Some(true), ..SessionAmended::of(e.id.clone()) })), mark(&mut w, 4));
    let flag = |events: &[Event]| sessions::session_state(&log_of(events), &e.id).unwrap().clock_flag().cloned();
    assert_eq!(flag(&[e.clone(), m1.clone()]), Some(ClockOff { device: "Phone".into(), minutes: 120, seen_by: Some("PC".into()) }));
    for seed in 0..10 {
        assert_eq!(flag(&shuffled(&[e.clone(), m1.clone(), kept.clone(), m2.clone()], seed)), None);
    }
    let edit = write_fact(&mut w, 5, Fact::SessionAmended(SessionAmended { minutes: Some(20.0), edited: Some(true), ..SessionAmended::of(e.id.clone()) }));
    assert_eq!(flag(&[e.clone(), m1, edit]), None, "edited times settle the mark too");
    let legacy: ClockOff = serde_json::from_str(r#"{"device":"Phone","minutes":120}"#).unwrap();
    assert_eq!(legacy, ClockOff { device: "Phone".into(), minutes: 120, seen_by: None });
}

#[test]
fn a_reverted_amendment_is_skipped_and_a_reverted_session_disappears() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let e = write_fact(&mut w, 1, Fact::SessionRecorded(recorded("730", "a")));
    let a = write_fact(&mut w, 2, Fact::SessionAmended(SessionAmended { minutes: Some(99.0), ..SessionAmended::of(e.id.clone()) }));
    let mut log = log_of(&[e.clone(), a.clone()]);
    assert_eq!(sessions::session_state(&log, &e.id).unwrap().minutes, Some(99.0));
    log.insert(write_fact(&mut w, 3, Fact::Reverted { target: a.id }));
    assert_eq!(sessions::session_state(&log, &e.id).unwrap().minutes, Some(10.0));
    log.insert(write_fact(&mut w, 4, Fact::Reverted { target: e.id.clone() }));
    assert_eq!(sessions::session_state(&log, &e.id), None);
}

#[test]
fn old_source_labels_map_to_a_source_and_precision() {
    assert_eq!(sessions::classify(None), (Source::PcWatcher, Precision::Measured));
    assert_eq!(sessions::classify(Some("manual")), (Source::User, Precision::Measured));
    assert_eq!(sessions::classify(Some("nintendo")), (Source::SwitchPoll, Precision::Derived));
    assert_eq!(sessions::classify(Some("playstation")), (Source::PsnPoll, Precision::Derived));
    assert_eq!(sessions::classify(Some("android_usage")), (Source::AndroidUsage, Precision::Measured));
}

#[test]
fn a_writer_built_from_stored_counters_continues_them() {
    let mut w = Writer::from_state(dev("pc"), 60_000, 8, Some((5_000, 3)));
    let e = write_fact(&mut w, 1_000, Fact::Set { key: "k".into(), value: json!(1) });
    assert_eq!((e.id.seq, e.hlc.wall_ms, e.hlc.counter), (8, 5_000, 4));
}

mod console_tests {
    use std::collections::HashMap;

    use chrono::{NaiveDate, TimeZone, Utc};

    use super::super::console::{psn_facts, psn_fold, switch_days, switch_facts, switch_plays};
    use super::super::*;
    use super::{dev, log_of, write_fact};
    use crate::nintendo::DayPlay;
    use crate::psn::{self, Title};

    fn title(id: &str, minutes: i64, played: i64) -> Title {
        Title { title_id: id.into(), name: format!("Game {id}"), category: "ps5_native_game".into(), minutes, last_played: Some(Utc.timestamp_opt(played, 0).unwrap()) }
    }

    /// Runs polls through `psn_facts` and the log, and through `psn::plan` directly, and returns both.
    fn run(polls: &[(i64, Vec<Title>)]) -> (crate::events::console::PsnState, psn::Plan, HashMap<String, i64>) {
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let (mut previous, mut lower) = (HashMap::new(), HashMap::new());
        let mut last = None;
        let mut last_plan = psn::Plan::default();
        for (at, titles) in polls {
            let state = psn_fold(&log, "me");
            for f in psn_facts(&state, "me", titles, &[], false, *at) {
                log.insert(write_fact(&mut w, *at as u64 * 1000, f));
            }
            last_plan = psn::plan(&previous, &lower, titles, &[], last, Utc.timestamp_opt(*at, 0).unwrap());
            for s in &last_plan.stored {
                previous.insert(s.appid.clone(), s.minutes);
                match s.lower {
                    Some(l) => lower.insert(s.appid.clone(), l),
                    None => lower.remove(&s.appid),
                };
            }
            last = Some(Utc.timestamp_opt(*at, 0).unwrap());
        }
        (psn_fold(&log, "me"), last_plan, previous)
    }

    #[test]
    fn an_xbox_account_folds_and_derives_like_playstation_under_its_own_key_and_basis() {
        let xbox = |id: &str, minutes: i64, played: i64| Title { category: psn::XBOX_CATEGORY.into(), ..title(id, minutes, played) };
        let account = crate::events::derive::xbox_account("2533274800000000");
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let h = 3600;
        for (at, titles) in [(1_000_000, vec![xbox("1717113201", 600, 900_000)]), (1_000_000 + 2 * h, vec![xbox("1717113201", 690, 1_000_000 + h)])] {
            for f in psn_facts(&psn_fold(&log, &account), &account, &titles, &[], false, at) {
                log.insert(write_fact(&mut w, at as u64 * 1000, f));
            }
        }
        let state = psn_fold(&log, &account);
        assert_eq!(state.previous, HashMap::from([("xbox:1717113201".to_string(), 690)]));
        assert!(psn_fold(&log, "me").previous.is_empty(), "PlayStation's history is not touched");
        let derived = crate::events::derive::xbox_derived(&state, &account);
        assert_eq!(derived.len(), 1);
        let d = &derived[0];
        assert_eq!((d.appid.as_str(), d.minutes, d.device, d.source), ("xbox:1717113201", 90.0, "Xbox", "xbox"));
        assert_eq!(d.basis, format!("xboxlive:xbox:2533274800000000:xbox:1717113201:{}", 1_000_000 + 2 * h));
        assert_eq!(crate::events::derive::xbox_accounts(&log), [account]);
    }

    #[test]
    fn an_ea_account_folds_and_derives_like_playstation_under_its_own_key_and_basis() {
        let ea = |slug: &str, minutes: i64, played: i64| Title { category: psn::EA_CATEGORY.into(), ..title(slug, minutes, played) };
        let account = crate::events::derive::ea_account("1000123456789");
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let h = 3600;
        for (at, titles) in [(1_000_000, vec![ea("titanfall-2", 600, 900_000)]), (1_000_000 + 2 * h, vec![ea("titanfall-2", 645, 1_000_000 + h)])] {
            for f in psn_facts(&psn_fold(&log, &account), &account, &titles, &[], false, at) {
                log.insert(write_fact(&mut w, at as u64 * 1000, f));
            }
        }
        let state = psn_fold(&log, &account);
        assert_eq!(state.previous, HashMap::from([("ea:titanfall-2".to_string(), 645)]));
        assert!(psn_fold(&log, "me").previous.is_empty(), "PlayStation's history is not touched");
        let derived = crate::events::derive::ea_derived(&state, &account);
        assert_eq!(derived.len(), 1);
        let d = &derived[0];
        assert_eq!((d.appid.as_str(), d.minutes, d.device, d.source), ("ea:titanfall-2", 45.0, "PC", "ea"));
        assert_eq!(d.basis, format!("eaapp:ea:1000123456789:ea:titanfall-2:{}", 1_000_000 + 2 * h));
        assert_eq!(crate::events::derive::ea_accounts(&log), [account]);
        assert!(crate::events::derive::xbox_accounts(&log).is_empty());
        assert_eq!(crate::events::sessions::classify(Some("ea")).1, crate::events::Precision::Derived);
    }

    #[test]
    fn replaying_the_polls_gives_the_same_baselines_as_the_table_rule() {
        let h = 3600;
        let polls = vec![
            (1_000_000, vec![title("A", 600, 900_000), title("B", 50, 800_000)]),
            (1_000_000 + 2 * h, vec![title("A", 660, 1_000_000 + h), title("B", 50, 800_000)]),
            (1_000_000 + 4 * h, vec![title("A", 640, 1_000_000 + 3 * h), title("B", 90, 1_000_000 + 4 * h - 60)]),
            (1_000_000 + 6 * h, vec![title("A", 640, 1_000_000 + 3 * h), title("B", 90, 1_000_000 + 4 * h - 60)]),
        ];
        let (state, _, previous) = run(&polls);
        assert_eq!(state.previous, previous);
        assert!(state.lower.is_empty());
        assert_eq!(state.gains.iter().map(|(_, g)| (g.appid.as_str(), g.minutes)).collect::<Vec<_>>(), [("ps:a", 60.0), ("ps:b", 40.0)]);
        assert_eq!(state.last_poll, Some(1_000_000 + 6 * h));
    }

    #[test]
    fn an_unchanged_title_adds_only_the_poll_and_a_waiting_lower_reading_is_stored_again() {
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let first = vec![title("A", 100, 5_000)];
        for f in psn_facts(&psn_fold(&log, "me"), "me", &first, &[], false, 10_000) {
            log.insert(write_fact(&mut w, 1, f));
        }
        let again = psn_facts(&psn_fold(&log, "me"), "me", &first, &[], false, 20_000);
        assert_eq!(again.len(), 1, "just the poll: {again:?}");
        for f in again {
            log.insert(write_fact(&mut w, 2, f));
        }
        let lower = vec![title("A", 80, 5_000)];
        for f in psn_facts(&psn_fold(&log, "me"), "me", &lower, &[], false, 30_000) {
            log.insert(write_fact(&mut w, 3, f));
        }
        let state = psn_fold(&log, "me");
        assert_eq!((state.previous["ps:a"], state.lower["ps:a"]), (100, 80));
        let repeat = psn_facts(&state, "me", &lower, &[], false, 40_000);
        assert_eq!(repeat.len(), 2, "poll and the confirming reading");
        for f in repeat {
            log.insert(write_fact(&mut w, 4, f));
        }
        let state = psn_fold(&log, "me");
        assert_eq!(state.previous["ps:a"], 80);
        assert!(state.lower.is_empty());
    }

    #[test]
    fn removed_titles_unreadable_ones_and_other_accounts_are_kept_apart() {
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let both = vec![title("A", 100, 5_000), title("B", 50, 5_000)];
        for f in psn_facts(&psn_fold(&log, "me"), "me", &both, &[], false, 10_000) {
            log.insert(write_fact(&mut w, 1, f));
        }
        for f in psn_facts(&psn_fold(&log, "other"), "other", &both, &[], false, 10_000) {
            log.insert(write_fact(&mut w, 1, f));
        }
        let only_a = vec![title("A", 100, 5_000)];
        let facts = psn_facts(&psn_fold(&log, "me"), "me", &only_a, &["ps:c".to_string()], true, 20_000);
        assert!(matches!(&facts[0], Fact::ConsolePoll { removed, unreadable, .. } if removed == &["ps:b".to_string()] && unreadable == &["ps:c".to_string()]));
        for f in facts {
            log.insert(write_fact(&mut w, 2, f));
        }
        let me = psn_fold(&log, "me");
        assert!(!me.previous.contains_key("ps:b"));
        assert_eq!(me.previous["ps:c"], psn::UNKNOWN_MINUTES);
        assert_eq!(psn_fold(&log, "other").previous.len(), 2);
    }

    #[test]
    fn a_title_listed_twice_is_stored_once_with_the_larger_values() {
        let state = crate::events::console::PsnState::default();
        let facts = psn_facts(&state, "me", &[title("A", 100, 5_000), title("A", 120, 4_000)], &[], false, 9_000);
        assert_eq!(facts.len(), 2);
        assert!(matches!(&facts[1], Fact::ConsoleSnapshot { total_minutes: 120, last_played: Some(5_000), .. }));
    }

    fn day(console: &str, date: &str, app: &str, minutes: i64) -> DayPlay {
        DayPlay { device: console.into(), date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(), application_id: app.into(), title: "Zelda".into(), minutes, offset_secs: 7200 }
    }

    #[test]
    fn switch_days_record_only_new_or_grown_days_and_the_latest_reading_wins() {
        let mut w = Writer::new(dev("pc"), u64::MAX / 4);
        let mut log = EventLog::new();
        let first = [day("c1", "2026-10-15", "APP1", 60), day("c1", "2026-10-14", "APP1", 30)];
        for f in switch_facts(&switch_days(&log, "u"), "u", &first, 100) {
            log.insert(write_fact(&mut w, 1, f));
        }
        assert_eq!(log.len(), 2);
        let second = [day("c1", "2026-10-15", "APP1", 90), day("c1", "2026-10-14", "APP1", 30), day("c2", "2026-10-15", "APP1", 5)];
        let facts = switch_facts(&switch_days(&log, "u"), "u", &second, 200);
        assert_eq!(facts.len(), 2, "the grown day and the other console's day");
        for f in facts {
            log.insert(write_fact(&mut w, 2, f));
        }
        let plays = switch_plays(&log, "u");
        assert_eq!(plays.len(), 3);
        let grown = plays.iter().find(|d| d.device == "c1" && d.date.to_string() == "2026-10-15").unwrap();
        assert_eq!((grown.minutes, grown.offset_secs, grown.title.as_str()), (90, 7200, "Zelda"));
        assert!(switch_days(&log, "someone else").is_empty());
        assert_eq!(log_of(&[]).len(), 0);
    }
}

mod set_tests {
    use super::*;
    use crate::events::sets::{identities, identity_changes, identity_key, latest};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;

    fn with(log: &mut EventLog, w: &mut Writer, ms: u64, key: &str, value: Value) -> Event {
        let e = write_fact(w, ms, Fact::Set { key: key.into(), value });
        log.insert(e.clone());
        e
    }

    #[test]
    fn the_newest_set_wins_and_reverting_it_falls_back() {
        let mut w = Writer::new(dev("pc"), 60_000);
        let mut log = EventLog::new();
        with(&mut log, &mut w, 1_000, &identity_key("gog:1"), json!("1"));
        let newer = with(&mut log, &mut w, 2_000, &identity_key("gog:1"), json!("2"));
        assert_eq!(identities(&log)["gog:1"], "2");
        log.insert(write_fact(&mut w, 3_000, Fact::Reverted { target: newer.id.clone() }));
        assert_eq!(identities(&log)["gog:1"], "1");
        assert_eq!(latest(&log).len(), 1);
    }

    #[test]
    fn a_cleared_link_is_gone_and_changes_name_exactly_what_differs() {
        let mut w = Writer::new(dev("pc"), 60_000);
        let mut log = EventLog::new();
        with(&mut log, &mut w, 1_000, &identity_key("x"), json!("1"));
        with(&mut log, &mut w, 2_000, &identity_key("x"), Value::Null);
        with(&mut log, &mut w, 3_000, &identity_key("y"), json!("1"));
        let recorded = identities(&log);
        assert_eq!(recorded.keys().collect::<Vec<_>>(), ["y"]);
        let table: BTreeMap<String, String> = [("y".into(), "2".into()), ("z".into(), "1".into())].into();
        let mut changes = identity_changes(&recorded, &table);
        changes.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(changes, vec![(identity_key("y"), json!("2")), (identity_key("z"), json!("1"))]);
        assert_eq!(identity_changes(&recorded, &BTreeMap::new()), vec![(identity_key("y"), Value::Null)]);
    }

    #[test]
    fn pref_rows_are_keyed_by_table_and_a_removed_row_is_a_null() {
        use crate::events::sets::{changes, pref_key, present};
        let mut w = Writer::new(dev("pc"), 60_000);
        let mut log = EventLog::new();
        let a = pref_key("prefs_queue", &["u".into(), "10".into()]);
        let b = pref_key("plan_pins", &["u".into(), "10".into()]);
        with(&mut log, &mut w, 1_000, &a, json!(0));
        with(&mut log, &mut w, 2_000, &b, json!(1));
        with(&mut log, &mut w, 3_000, &a, Value::Null);
        let recorded = present(&log, "pref:");
        assert_eq!(recorded.keys().collect::<Vec<_>>(), [&b]);
        let current: BTreeMap<String, Value> = [(a.clone(), json!(1))].into();
        let prefix = "pref:prefs_queue:";
        assert_eq!(changes(prefix, &recorded, &current), vec![(a, json!(1))], "other tables are left alone");
    }
}

#[test]
fn an_event_aimed_at_another_devices_pre_log_session_is_re_aimed_at_its_sender() {
    let mut w = Writer::new(dev("dtheirs"), 1_000);
    let origin = EventId { device: dev("origin"), seq: 7 };
    let revert = w.write(10, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(Fact::Reverted { target: origin.clone() })).unwrap();
    let scoped = sessions::scoped_to_sender(&revert);
    let Payload::Fact(Fact::Reverted { target }) = &scoped.payload else { panic!("kind changed") };
    assert_eq!((target.device.as_str(), target.seq), ("origin-dtheirs", 7));
    assert_eq!(scoped.id, revert.id);

    let own = EventId { device: dev("dother"), seq: 3 };
    let revert = w.write(11, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(Fact::Reverted { target: own })).unwrap();
    assert_eq!(sessions::scoped_to_sender(&revert), revert);
}

fn admit(log: &mut EventLog, now: u64, held: &mut Vec<Event>, incoming: Vec<Event>) {
    for event in incoming {
        if horizon::beyond(now, horizon::HORIZON_MS, &event) {
            held.push(event);
        } else {
            log.insert(event);
        }
    }
}

#[test]
fn a_stamp_exactly_at_the_horizon_is_taken_and_one_millisecond_past_it_is_held() {
    let mut w = Writer::from_state(dev("phone"), 60_000, 1, Some((10_000 + horizon::HORIZON_MS - 1, 0)));
    let at = set(&mut w, 10_000 + horizon::HORIZON_MS, "queue", json!(1));
    let past = set(&mut w, 10_000 + horizon::HORIZON_MS + 1, "queue", json!(2));
    assert!(!horizon::beyond(10_000, horizon::HORIZON_MS, &at));
    assert!(horizon::beyond(10_000, horizon::HORIZON_MS, &past));
    assert!(!horizon::beyond(10_000 + horizon::HORIZON_MS + 1, horizon::HORIZON_MS, &past));
}

#[test]
fn a_far_future_set_does_not_win_and_wins_once_time_has_passed() {
    let day = 24 * 3_600_000;
    let mut pc = Writer::new(dev("pc"), 60_000);
    let mut phone = Writer::new(dev("phone"), 60_000);
    let now = 100 * day;
    let honest = set(&mut pc, now, "queue", json!(["pc"]));
    let skewed = set(&mut phone, now + 30 * day, "queue", json!(["phone"]));
    let (mut log, mut held) = (EventLog::new(), Vec::new());
    admit(&mut log, now, &mut held, vec![honest.clone(), skewed.clone()]);
    assert_eq!(held.len(), 1);
    assert_eq!(sets::newest_set(&log, "queue").unwrap().2, json!(["pc"]));
    let later = now + 30 * day;
    let due: Vec<Event> = std::mem::take(&mut held);
    admit(&mut log, later, &mut held, due);
    assert!(held.is_empty());
    assert_eq!(sets::newest_set(&log, "queue").unwrap().2, json!(["phone"]));
}

#[test]
fn ordinary_events_order_the_same_with_or_without_the_hold() {
    let events = sample();
    let (mut log, mut held) = (EventLog::new(), Vec::new());
    admit(&mut log, 3_000, &mut held, events.clone());
    assert!(held.is_empty());
    assert_eq!(log, log_of(&events));
}

#[test]
fn a_clock_that_never_saw_a_held_event_stays_in_step_with_the_time() {
    let mut w = Writer::from_state(dev("pc"), 60_000, 1, Some((50_000, 0)));
    let future = Hlc { wall_ms: 50_000 + 40 * 24 * 3_600_000, counter: 9, device: dev("phone") };
    assert!(w.observe(50_000, &future).is_err());
    let next = set(&mut w, 51_000, "queue", json!(1));
    assert_eq!(next.hlc.wall_ms, 51_000);
}

#[test]
fn held_events_are_counted_per_device_with_the_furthest_stamp() {
    let mut phone = Writer::new(dev("phone"), 60_000);
    let mut deck = Writer::new(dev("deck"), 60_000);
    let now = 1_000_000;
    let events = [set(&mut phone, now + 3_600_000, "a", json!(1)), set(&mut phone, now + 7_200_000, "a", json!(2)), set(&mut deck, now + 600_000, "b", json!(1))];
    let summary = horizon::summarize(now, &events);
    assert_eq!(summary, vec![horizon::PeerSkew { device: dev("deck"), held: 1, ahead_ms: 600_000 }, horizon::PeerSkew { device: dev("phone"), held: 2, ahead_ms: 7_200_000 }]);
    assert_eq!(horizon::describe(&summary[1..]), "2 changes from device phone dated about 2 hours ahead of this device's clock");
}

#[test]
fn spans_read_in_plain_rounded_words() {
    assert_eq!(horizon::describe_span(10_000), "less than a minute");
    assert_eq!(horizon::describe_span(60_000), "about 1 minute");
    assert_eq!(horizon::describe_span(12 * 60_000), "about 12 minutes");
    assert_eq!(horizon::describe_span(3 * 3_600_000 + 20 * 60_000), "about 3 hours");
    assert_eq!(horizon::describe_span(47 * 3_600_000), "about 47 hours");
    assert_eq!(horizon::describe_span(4 * 24 * 3_600_000), "about 4 days");
}

#[test]
fn a_session_of_an_implausible_length_is_not_projected_and_its_amendment_is_ignored() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let ok = write_fact(&mut w, 1, Fact::SessionRecorded(recorded("730", "a")));
    let huge = write_fact(&mut w, 2, Fact::SessionRecorded(SessionRecorded { minutes: Some(1.7e12), ..recorded("730", "b") }));
    let amend = write_fact(&mut w, 3, Fact::SessionAmended(SessionAmended { minutes: Some(1.7e12), ..SessionAmended::of(ok.id.clone()) }));
    let log = log_of(&[ok.clone(), huge.clone(), amend]);
    assert!(sessions::session_state(&log, &huge.id).is_none());
    assert_eq!(sessions::session_state(&log, &ok.id).unwrap().minutes, Some(10.0), "the last plausible length stays");
}

#[test]
fn a_switch_day_total_from_a_peer_is_capped_at_a_day() {
    let mut w = Writer::new(dev("pc"), 60_000);
    let fact = Fact::ConsoleSnapshot { account: "acc".into(), title: "app".into(), total_minutes: u64::MAX, play_count: None, last_played: None, at: 9_000, name: None, device: Some("sw".into()), day: Some("2026-08-01".into()), offset_secs: Some(0) };
    let e = w.write(9_001, Source::SwitchPoll, Precision::Derived, Attribution::Exact, Payload::Fact(fact)).unwrap();
    let derived = crate::events::derive::switch_derived(&log_of(&[e]), "acc");
    assert_eq!(derived.iter().map(|d| d.minutes).collect::<Vec<_>>(), [1440.0]);
}
