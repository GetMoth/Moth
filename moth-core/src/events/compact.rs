use std::collections::{BTreeMap, BTreeSet};

use super::ids::{DeviceId, EventId};
use super::log::{Event, EventLog, CURRENT_SCHEMA};
use super::payload::{Fact, Payload};

pub const WINDOW_MS: u64 = 90 * 86_400_000;

/// How many of a key's live sets older than the window are kept besides its newest one.
pub const KEEP_BASES: usize = 2;

/// Events dated before this are old enough to be compacted.
pub fn cutoff(now_ms: u64, window_ms: u64) -> u64 {
    now_ms.saturating_sub(window_ms)
}

/// The "now" compaction may use: never later than the newest event the log holds (a clock set far ahead
/// compacts nothing newer than that event minus the window) nor than the oldest contact with a paired
/// device (`None` for a device never heard from). `None` as the result means skip this run.
pub fn safe_now(now_ms: u64, newest_event_ms: u64, peers_heard_ms: &[Option<u64>]) -> Option<u64> {
    let mut safe = now_ms.min(newest_event_ms);
    for heard in peers_heard_ms {
        safe = safe.min((*heard)?);
    }
    Some(safe)
}

fn set_key(e: &Event) -> Option<&str> {
    match &e.payload {
        Payload::Fact(Fact::Set { key, .. }) => Some(key),
        _ => None,
    }
}

fn control_target(e: &Event) -> Option<&EventId> {
    match &e.payload {
        Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) => Some(target),
        _ => None,
    }
}

fn recent_control_targets(group: &EventLog, cutoff_ms: u64) -> BTreeSet<&EventId> {
    group.iter().filter(|e| e.hlc.wall_ms >= cutoff_ms).filter_map(control_target).collect()
}

fn may_go(e: &Event, cutoff_ms: u64, protected: &BTreeSet<EventId>) -> bool {
    e.hlc.wall_ms < cutoff_ms && e.schema <= CURRENT_SCHEMA && !protected.contains(&e.id)
}

/// The sets of `key` in `group` (its sets and the controls aimed at them) that can be removed without
/// changing what any later fold of the key can answer.
pub fn droppable_sets(group: &EventLog, key: &str, cutoff_ms: u64, protected: &BTreeSet<EventId>) -> BTreeSet<EventId> {
    let sets: Vec<&Event> = group.iter().filter(|e| set_key(e) == Some(key)).collect();
    let newest = sets.iter().max_by(|a, b| (&a.hlc, &a.id).cmp(&(&b.hlc, &b.id))).map(|e| e.id.clone());
    let reverted = group.reverted();
    let mut live_old: Vec<&&Event> = sets.iter().filter(|e| e.hlc.wall_ms < cutoff_ms && !reverted.contains(&e.id)).collect();
    live_old.sort_by(|a, b| (&b.hlc, &b.id).cmp(&(&a.hlc, &a.id)));
    let bases: BTreeSet<&EventId> = live_old.iter().take(KEEP_BASES).map(|e| &e.id).collect();
    let controlled = recent_control_targets(group, cutoff_ms);
    sets.iter()
        .filter(|e| may_go(e, cutoff_ms, protected) && newest.as_ref() != Some(&e.id) && !bases.contains(&e.id) && !controlled.contains(&e.id))
        .map(|e| e.id.clone())
        .collect()
}

/// The recorded event of session `target` and its amendments in `group`, when the session is reverted, was
/// not derived from a console reading and nothing about it is as recent as the window.
pub fn droppable_session(group: &EventLog, target: &EventId, cutoff_ms: u64, protected: &BTreeSet<EventId>) -> BTreeSet<EventId> {
    let none = BTreeSet::new();
    let Some(recorded) = group.get(target) else { return none };
    if !matches!(&recorded.payload, Payload::Fact(Fact::SessionRecorded(r)) if r.basis.is_none()) || !group.reverted().contains(target) {
        return none;
    }
    let amendments: Vec<&Event> = group.iter().filter(|e| matches!(&e.payload, Payload::Fact(Fact::SessionAmended(a)) if &a.target == target)).collect();
    let about = |e: &&Event| &e.id == target || control_target(e) == Some(target) || amendments.iter().any(|a| a.id == e.id);
    if group.iter().filter(about).any(|e| e.hlc.wall_ms >= cutoff_ms) {
        return none;
    }
    let controlled = recent_control_targets(group, cutoff_ms);
    std::iter::once(recorded).chain(amendments).filter(|e| may_go(e, cutoff_ms, protected) && !controlled.contains(&e.id)).map(|e| e.id.clone()).collect()
}

/// The newest event of every device or stream: the sync position, so it is never removed.
pub fn heads(log: &EventLog) -> BTreeSet<EventId> {
    let mut newest: BTreeMap<&DeviceId, u64> = BTreeMap::new();
    for e in log.iter() {
        let seq = newest.entry(&e.id.device).or_insert(0);
        *seq = (*seq).max(e.id.seq);
    }
    newest.into_iter().map(|(device, seq)| EventId { device: device.clone(), seq }).collect()
}

/// Everything in `log` that compaction removes at `now_ms`.
pub fn plan(log: &EventLog, now_ms: u64, window_ms: u64) -> BTreeSet<EventId> {
    let cutoff_ms = cutoff(now_ms, window_ms);
    let protected = heads(log);
    let keys: BTreeSet<&str> = log.iter().filter_map(set_key).collect();
    let mut drop = BTreeSet::new();
    for key in keys {
        drop.extend(droppable_sets(log, key, cutoff_ms, &protected));
    }
    for target in log.reverted() {
        drop.extend(droppable_session(log, &target, cutoff_ms, &protected));
    }
    drop
}

/// `log` without the events in `drop`.
pub fn without(log: &EventLog, drop: &BTreeSet<EventId>) -> EventLog {
    let mut out = EventLog::new();
    for e in log.iter().filter(|e| !drop.contains(&e.id)) {
        out.insert(e.clone());
    }
    out
}

/// How far a device's stream has been compacted: the highest sequence number removed so far.
pub fn compacted_through(device: &DeviceId, dropped: &BTreeSet<EventId>, previous: u64) -> u64 {
    dropped.iter().filter(|id| &id.device == device).map(|id| id.seq).fold(previous, u64::max)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Map, Value};

    use super::*;
    use crate::events::derive::bases;
    use crate::events::ids::Hlc;
    use crate::events::payload::{Attribution, Precision, SessionAmended, SessionRecorded, Source};
    use crate::events::{console, sessions, sets};

    const DAY: u64 = 86_400_000;
    const NOW: u64 = 300 * DAY;

    fn dev(s: &str) -> DeviceId {
        DeviceId::new(s).unwrap()
    }

    fn id(device: &str, seq: u64) -> EventId {
        EventId { device: dev(device), seq }
    }

    fn ev(device: &str, seq: u64, wall: u64, payload: Payload) -> Event {
        Event {
            id: id(device, seq),
            hlc: Hlc { wall_ms: wall, counter: 0, device: dev(device) },
            source: Source::User,
            precision: Precision::Measured,
            attribution: Attribution::Exact,
            schema: CURRENT_SCHEMA,
            payload,
            extra: Map::new(),
            payload_extra: Map::new(),
        }
    }

    fn set(device: &str, seq: u64, wall: u64, key: &str, value: Value) -> Event {
        ev(device, seq, wall, Payload::Fact(Fact::Set { key: key.into(), value }))
    }

    fn recorded(device: &str, seq: u64, wall: u64, basis: Option<&str>) -> Event {
        let r = SessionRecorded { appid: "730".into(), start: format!("s{wall}"), end: None, minutes: Some(1.0), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, basis: basis.map(String::from), recovered: false };
        ev(device, seq, wall, Payload::Fact(Fact::SessionRecorded(r)))
    }

    fn amended(device: &str, seq: u64, wall: u64, target: &EventId, minutes: f64) -> Event {
        ev(device, seq, wall, Payload::Fact(Fact::SessionAmended(SessionAmended { minutes: Some(minutes), ..SessionAmended::of(target.clone()) })))
    }

    fn revert(device: &str, seq: u64, wall: u64, target: &EventId) -> Event {
        ev(device, seq, wall, Payload::Fact(Fact::Reverted { target: target.clone() }))
    }

    fn restore(device: &str, seq: u64, wall: u64, target: &EventId) -> Event {
        ev(device, seq, wall, Payload::Fact(Fact::Restored { target: target.clone() }))
    }

    fn log_of(events: impl IntoIterator<Item = Event>) -> EventLog {
        let mut log = EventLog::new();
        for e in events {
            log.insert(e);
        }
        log
    }

    fn dropped(log: &EventLog) -> BTreeSet<EventId> {
        plan(log, NOW, WINDOW_MS)
    }

    type Fold = (BTreeMap<String, Value>, BTreeMap<EventId, sessions::SessionState>, Vec<EventId>, std::collections::HashMap<String, EventId>, console::PsnState);

    /// Every projection a fold gives: the settings and lists, the sessions, the session list, the derivation
    /// bases and the console baselines with their gains.
    fn fold(log: &EventLog) -> Fold {
        (sets::latest(log), sessions::project(log), log.sessions().into_iter().map(|e| e.id.clone()).collect(), bases(log), console::psn_fold(log, "me"))
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    const DEVICES: [&str; 3] = ["pc", "phone", "deck"];
    const KEYS: [&str; 5] = ["pref:a", "pref:b", "queue", "identity:1", "pref:c"];

    fn wall_of(rng: &mut Rng) -> u64 {
        match rng.next(10) {
            0 => 0,
            1..=6 => rng.next(NOW - WINDOW_MS),
            _ => NOW - WINDOW_MS + rng.next(WINDOW_MS),
        }
    }

    fn random_log(seed: u64) -> Vec<Event> {
        let mut rng = Rng(seed);
        let mut seqs = [0u64; 3];
        let mut events: Vec<Event> = Vec::new();
        for _ in 0..(40 + rng.next(80)) {
            let d = rng.next(3) as usize;
            seqs[d] += 1;
            let (device, seq, wall) = (DEVICES[d], seqs[d], wall_of(&mut rng));
            let picked = events.get(rng.next(events.len().max(1) as u64) as usize).map(|e| e.id.clone());
            let e = match rng.next(12) {
                10 => {
                    let title = ["t1", "t2", "t3"][rng.next(3) as usize];
                    let snapshot = Fact::ConsoleSnapshot { account: "me".into(), title: title.into(), total_minutes: rng.next(5000), play_count: None, last_played: None, at: (wall / 1000) as i64, name: None, device: None, day: None, offset_secs: None };
                    ev(device, seq, wall, Payload::Fact(snapshot))
                }
                11 => ev(device, seq, wall, Payload::Fact(Fact::ConsolePoll { account: "me".into(), at: (wall / 1000) as i64, unreadable: vec![], removed: vec![], fresh: rng.next(20) == 0 })),
                0..=4 => {
                    let value = if rng.next(6) == 0 { Value::Null } else { json!(rng.next(1000)) };
                    set(device, seq, wall, KEYS[rng.next(5) as usize], value)
                }
                5 => recorded(device, seq, wall, if rng.next(4) == 0 { Some("psn:me:1:1") } else { None }),
                6 => match picked.clone() {
                    Some(t) => amended(device, seq, wall, &t, rng.next(100) as f64),
                    None => recorded(device, seq, wall, None),
                },
                7 | 8 => match picked.clone() {
                    Some(t) => revert(device, seq, wall, &t),
                    None => recorded(device, seq, wall, None),
                },
                _ => match picked.clone() {
                    Some(t) => restore(device, seq, wall, &t),
                    None => recorded(device, seq, wall, None),
                },
            };
            events.push(e);
        }
        events
    }

    #[test]
    fn a_compacted_log_folds_to_the_same_answers() {
        let mut shrunk = 0;
        for seed in 0..300 {
            let log = log_of(random_log(seed));
            let gone = dropped(&log);
            shrunk += gone.len();
            assert_eq!(fold(&without(&log, &gone)), fold(&log), "seed {seed}");
        }
        assert!(shrunk > 300, "the logs held something to remove");
    }

    #[test]
    fn compacting_twice_removes_nothing_more() {
        for seed in 0..200 {
            let log = log_of(random_log(seed));
            let once = without(&log, &dropped(&log));
            assert!(dropped(&once).is_empty(), "seed {seed}");
        }
    }

    fn future_events(compacted: &EventLog, seed: u64) -> Vec<Event> {
        let mut rng = Rng(seed ^ 0x9e37);
        let cutoff_ms = cutoff(NOW, WINDOW_MS);
        let mut old_revert_of_key: BTreeSet<String> = BTreeSet::new();
        let mut out = Vec::new();
        let mut seq = [100_000u64; 3];
        let mut late = 0u64;
        for _ in 0..(10 + rng.next(30)) {
            let all: Vec<&Event> = compacted.iter().collect();
            let pick = all[rng.next(all.len() as u64) as usize];
            let old = pick.hlc.wall_ms < cutoff_ms;
            let d = rng.next(3) as usize;
            seq[d] += 1;
            let wall = NOW + rng.next(DAY);
            let e = match rng.next(6) {
                0 => {
                    late += 1;
                    let wall = if rng.next(3) == 0 { 0 } else { rng.next(NOW) };
                    set("tablet", late, wall, KEYS[rng.next(5) as usize], json!(rng.next(1000)))
                }
                1 => set(DEVICES[d], seq[d], wall, KEYS[rng.next(5) as usize], json!(rng.next(1000))),
                2 => recorded(DEVICES[d], seq[d], wall, Some("switch:x:1")),
                3 => match &pick.payload {
                    Payload::Fact(Fact::SessionRecorded(_)) if !old || !compacted.reverted().contains(&pick.id) => amended(DEVICES[d], seq[d], wall, &pick.id, 7.0),
                    _ => amended(DEVICES[d], seq[d], wall, &id("pc", 1 + rng.next(30)), 7.0),
                },
                _ => {
                    let spent = set_key(pick).is_some_and(|k| old && !old_revert_of_key.insert(k.to_string()));
                    let session_old = old && matches!(pick.payload, Payload::Fact(Fact::SessionRecorded(_) | Fact::SessionAmended(_)));
                    if control_target(pick).is_some() || spent || session_old {
                        continue;
                    }
                    if rng.next(3) == 0 {
                        restore(DEVICES[d], seq[d], wall, &pick.id)
                    } else {
                        revert(DEVICES[d], seq[d], wall, &pick.id)
                    }
                }
            };
            out.push(e);
        }
        out
    }

    #[test]
    fn events_arriving_later_fold_the_same_on_a_compacted_log() {
        for seed in 0..300 {
            let log = log_of(random_log(seed));
            let compacted = without(&log, &dropped(&log));
            let later = future_events(&compacted, seed);
            let (mut a, mut b) = (compacted.clone(), log.clone());
            for e in &later {
                a.insert(e.clone());
                b.insert(e.clone());
            }
            assert_eq!(fold(&a), fold(&b), "seed {seed}");
        }
    }

    #[test]
    fn a_late_old_set_a_seed_and_a_removal_of_a_base_land_the_same() {
        let mut events: Vec<Event> = (1..=6).map(|n| set("pc", n, n * DAY, "pref:a", json!(n))).collect();
        events.push(set("pc", 7, NOW, "pref:z", json!(1)));
        let log = log_of(events);
        let compacted = without(&log, &dropped(&log));
        assert_eq!(compacted.len(), 3, "the two newest old sets and the head");
        for late in [set("tab", 1, 0, "pref:a", json!("seed")), set("tab", 1, 3 * DAY + 1, "pref:a", json!("late")), revert("tab", 1, NOW, &id("pc", 6))] {
            let (mut a, mut b) = (compacted.clone(), log.clone());
            a.insert(late.clone());
            b.insert(late);
            assert_eq!(fold(&a), fold(&b));
        }
    }

    #[test]
    fn a_set_keeps_its_newest_two_old_live_ones_and_everything_recent() {
        let mut events: Vec<Event> = (1..=5).map(|n| set("pc", n, n * DAY, "k", json!(n))).collect();
        events.push(set("pc", 6, NOW - DAY, "k", json!(6)));
        events.push(set("pc", 7, NOW - 2 * DAY, "k", json!(7)));
        let log = log_of(events);
        assert_eq!(dropped(&log), BTreeSet::from([id("pc", 1), id("pc", 2), id("pc", 3)]));
    }

    #[test]
    fn the_newest_set_stays_in_any_state_so_a_removal_survives() {
        let log = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 2 * DAY, "k", json!(2)), set("pc", 3, 3 * DAY, "k", json!(3)), set("pc", 4, 4 * DAY, "k", Value::Null), revert("pc", 5, 5 * DAY, &id("pc", 4)), set("pc", 6, 6 * DAY, "j", json!(1))]);
        assert!(!dropped(&log).contains(&id("pc", 4)));
        let wiped = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 2 * DAY, "k", json!(2)), set("pc", 3, 3 * DAY, "k", json!(3)), set("pc", 4, 4 * DAY, "k", Value::Null), set("pc", 5, 5 * DAY, "j", json!(1))]);
        let gone = dropped(&wiped);
        assert!(!gone.contains(&id("pc", 4)));
        assert_eq!(sets::latest(&without(&wiped, &gone))["k"], Value::Null);
    }

    #[test]
    fn controls_and_the_newest_event_of_each_device_are_never_removed() {
        let log = log_of([set("pc", 1, DAY, "k", json!(1)), revert("pc", 2, 2 * DAY, &id("pc", 1)), restore("pc", 3, 3 * DAY, &id("pc", 1)), set("pc", 4, 4 * DAY, "k", json!(4)), set("pc", 5, 5 * DAY, "k", json!(5)), set("pc", 6, 6 * DAY, "k", json!(6)), set("pc", 7, 7 * DAY, "k", json!(7))]);
        let gone = dropped(&log);
        assert!(gone.is_empty() || gone.iter().all(|i| !matches!(log.get(i).unwrap().payload, Payload::Fact(Fact::Reverted { .. } | Fact::Restored { .. }))));
        let heads_only = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 2 * DAY, "k", json!(2)), set("pc", 3, 3 * DAY, "k", json!(3)), set("pc", 4, 4 * DAY, "k", json!(4)), set("pc", 5, 5 * DAY, "j", json!(4)), set("pc", 6, 6 * DAY, "j", json!(4)), set("pc", 7, 7 * DAY, "j", json!(4)), set("pc", 8, 8 * DAY, "j", json!(4))]);
        assert!(!dropped(&heads_only).contains(&id("pc", 8)));
        let old_head = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 2 * DAY, "k", json!(2)), set("pc", 3, 3 * DAY, "k", json!(3)), set("pc", 4, 4 * DAY, "k", json!(4))]);
        assert!(!dropped(&old_head).contains(&id("pc", 4)));
        let moved = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 9 * DAY, "k", json!(2)), set("pc", 3, 8 * DAY, "k", json!(3)), set("pc", 4, 7 * DAY, "k", json!(4))]);
        assert!(heads(&moved).contains(&id("pc", 4)));
    }

    #[test]
    fn a_set_with_a_recent_control_aimed_at_it_is_kept() {
        let log = log_of([set("pc", 1, DAY, "k", json!(1)), set("pc", 2, 2 * DAY, "k", json!(2)), set("pc", 3, 3 * DAY, "k", json!(3)), set("pc", 4, 4 * DAY, "k", json!(4)), revert("pc", 5, NOW - DAY, &id("pc", 1)), set("pc", 6, NOW, "j", json!(0))]);
        assert!(!dropped(&log).contains(&id("pc", 1)));
        assert!(dropped(&log).contains(&id("pc", 2)));
    }

    #[test]
    fn a_set_from_a_newer_schema_and_one_that_is_not_understood_are_kept() {
        let mut newer = set("pc", 1, DAY, "k", json!(1));
        newer.schema = CURRENT_SCHEMA + 1;
        let unknown = ev("pc", 2, DAY, Payload::Unknown { kind: "future".into(), data: json!({"a": 1}) });
        let log = log_of([newer, unknown, set("pc", 3, 2 * DAY, "k", json!(2)), set("pc", 4, 3 * DAY, "k", json!(3)), set("pc", 5, 4 * DAY, "k", json!(4)), set("pc", 6, NOW, "j", json!(0))]);
        let gone = dropped(&log);
        assert!(!gone.contains(&id("pc", 1)) && !gone.contains(&id("pc", 2)));
        assert_eq!(gone, BTreeSet::from([id("pc", 3)]));
    }

    #[test]
    fn console_readings_are_not_touched() {
        let snapshot = |seq| ev("pc", seq, DAY, Payload::Fact(Fact::ConsoleSnapshot { account: "me".into(), title: "t".into(), total_minutes: 5, play_count: None, last_played: None, at: 1, name: None, device: None, day: None, offset_secs: None }));
        let poll = ev("pc", 3, DAY, Payload::Fact(Fact::ConsolePoll { account: "me".into(), at: 1, unreadable: vec![], removed: vec![], fresh: false }));
        let log = log_of([snapshot(1), snapshot(2), poll, set("pc", 4, NOW, "k", json!(1))]);
        assert!(dropped(&log).is_empty());
    }

    #[test]
    fn a_reverted_session_with_its_amendments_goes_when_all_of_it_is_old() {
        let t = id("pc", 1);
        let log = log_of([recorded("pc", 1, DAY, None), amended("pc", 2, 2 * DAY, &t, 5.0), revert("pc", 3, 3 * DAY, &t), set("pc", 4, NOW, "k", json!(1))]);
        assert_eq!(dropped(&log), BTreeSet::from([id("pc", 1), id("pc", 2)]));
    }

    #[test]
    fn a_session_is_kept_when_live_derived_recent_or_touched_recently() {
        let live = log_of([recorded("pc", 1, DAY, None), set("pc", 2, NOW, "k", json!(1))]);
        assert!(dropped(&live).is_empty());
        let t = id("pc", 1);
        let derived = log_of([recorded("pc", 1, DAY, Some("psn:me:1:1")), revert("pc", 2, 2 * DAY, &t), set("pc", 3, NOW, "k", json!(1))]);
        assert!(dropped(&derived).is_empty());
        assert_eq!(bases(&without(&derived, &dropped(&derived))).len(), 1);
        let recent = log_of([recorded("pc", 1, NOW - DAY, None), revert("pc", 2, NOW - DAY, &t), set("pc", 3, NOW, "k", json!(1))]);
        assert!(dropped(&recent).is_empty());
        let amended_late = log_of([recorded("pc", 1, DAY, None), revert("pc", 2, 2 * DAY, &t), amended("pc", 3, NOW - DAY, &t, 3.0), set("pc", 4, NOW, "k", json!(1))]);
        assert!(dropped(&amended_late).is_empty());
        let restored = log_of([recorded("pc", 1, DAY, None), revert("pc", 2, 2 * DAY, &t), restore("pc", 3, 3 * DAY, &t), set("pc", 4, NOW, "k", json!(1))]);
        assert!(dropped(&restored).is_empty(), "restored, so live");
    }

    #[test]
    fn the_mark_is_the_highest_removed_sequence_number_of_the_device() {
        let gone = BTreeSet::from([id("pc", 3), id("pc", 9), id("phone", 40)]);
        assert_eq!(compacted_through(&dev("pc"), &gone, 0), 9);
        assert_eq!(compacted_through(&dev("pc"), &gone, 12), 12);
        assert_eq!(compacted_through(&dev("deck"), &gone, 0), 0);
    }

    #[test]
    fn the_cutoff_is_capped_by_the_newest_event_and_the_oldest_peer_contact() {
        assert_eq!(safe_now(500 * DAY, 500 * DAY, &[]), Some(500 * DAY));
        assert_eq!(safe_now(500 * DAY, 200 * DAY, &[Some(300 * DAY)]), Some(200 * DAY), "a clock far ahead");
        assert_eq!(safe_now(500 * DAY, 400 * DAY, &[Some(300 * DAY), Some(350 * DAY)]), Some(300 * DAY), "a peer away");
        assert_eq!(safe_now(100 * DAY, 400 * DAY, &[Some(300 * DAY)]), Some(100 * DAY));
        assert_eq!(cutoff(safe_now(500 * DAY, 200 * DAY, &[]).unwrap(), WINDOW_MS), 110 * DAY);
    }

    #[test]
    fn a_peer_never_heard_from_skips_the_run() {
        assert_eq!(safe_now(500 * DAY, 400 * DAY, &[Some(400 * DAY), None]), None);
    }

    #[test]
    fn the_window_ends_ninety_days_before_now() {
        assert_eq!(cutoff(100 * DAY, WINDOW_MS), 10 * DAY);
        assert_eq!(cutoff(DAY, WINDOW_MS), 0);
    }
}
