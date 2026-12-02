use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use super::log::EventLog;
use super::payload::{Fact, Payload};
use crate::nintendo::{self, DayKey, DayPlay};
use crate::psn::{self, Cut, Gain, Title};

/// The account a console fact belongs to, used to index and load a console's history.
pub fn account_of(payload: &Payload) -> Option<&str> {
    match payload {
        Payload::Fact(Fact::ConsoleSnapshot { account, .. } | Fact::ConsolePoll { account, .. }) => Some(account),
        _ => None,
    }
}

fn at_time(at: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(at, 0).single().unwrap_or(DateTime::UNIX_EPOCH)
}

/// The last total read for a title, which the next reading is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub total: i64,
    pub last_played: Option<i64>,
    pub name: String,
    pub device: Option<String>,
}

/// What the PlayStation history of one account adds up to: the same baselines the old
/// `psn_minutes` table keeps, and every gain the rule found, each with the poll that found it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PsnState {
    pub readings: HashMap<String, Reading>,
    pub previous: HashMap<String, i64>,
    pub lower: HashMap<String, i64>,
    pub last_poll: Option<i64>,
    pub gains: Vec<(i64, Gain)>,
    pub cuts: Vec<(i64, Cut)>,
}

/// The category a snapshot's title is read back under: an EA account's (`ea:<id>`, G9) games are EA
/// app games whatever device they name; otherwise the device says which console.
fn category(account: &str, device: Option<&str>) -> &'static str {
    if account.starts_with(super::derive::EA_ACCOUNT_PREFIX) {
        psn::EA_CATEGORY
    } else if device == Some("PS4") {
        "ps4_game"
    } else if device == Some("Xbox") {
        psn::XBOX_CATEGORY
    } else {
        "ps5_native_game"
    }
}

struct Poll {
    at: i64,
    unreadable: Vec<String>,
    removed: Vec<String>,
    fresh: bool,
}

/// Replays the account's polls oldest first through `psn::plan`, each with the snapshots taken at
/// it. A title with no snapshot at a poll was read again unchanged, so it changes nothing. An Xbox
/// Live account (`xbox:<xuid>`) folds the same way: its snapshots carry the device "Xbox". So does an
/// EA account (`ea:<id>`, G9): its titles are `ea:<game slug>` on the device "PC".
pub fn psn_fold(log: &EventLog, account: &str) -> PsnState {
    let mut polls: Vec<Poll> = vec![];
    for e in log.live() {
        if let Payload::Fact(Fact::ConsolePoll { account: a, at, unreadable, removed, fresh }) = &e.payload {
            if a == account {
                polls.push(Poll { at: *at, unreadable: unreadable.clone(), removed: removed.clone(), fresh: *fresh });
            }
        }
    }
    polls.sort_by_key(|p| p.at);
    let mut merged: Vec<Poll> = vec![];
    for p in polls {
        match merged.last_mut() {
            Some(last) if last.at == p.at && !p.fresh && !last.fresh => {
                last.unreadable.extend(p.unreadable);
                last.removed.extend(p.removed);
            }
            _ => merged.push(p),
        }
    }
    let polls = merged;
    let mut by_poll: BTreeMap<i64, Vec<Title>> = BTreeMap::new();
    let mut meta: HashMap<(i64, String), (Option<i64>, Option<String>)> = HashMap::new();
    for e in log.snapshots() {
        if let Payload::Fact(Fact::ConsoleSnapshot { account: a, title, total_minutes, last_played, at, name, device, day: None, .. }) = &e.payload {
            if a != account {
                continue;
            }
            let t = Title {
                title_id: title.strip_prefix("ps:").or_else(|| title.strip_prefix("xbox:")).or_else(|| title.strip_prefix("ea:")).unwrap_or(title).to_string(),
                name: name.clone().unwrap_or_default(),
                category: category(account, device.as_deref()).to_string(),
                minutes: i64::try_from(*total_minutes).unwrap_or(i64::MAX),
                last_played: last_played.map(at_time),
            };
            meta.insert((*at, title.clone()), (*last_played, device.clone()));
            by_poll.entry(*at).or_default().push(t);
        }
    }
    let mut state = PsnState::default();
    for Poll { at, unreadable, removed, fresh } in polls {
        if fresh {
            state = PsnState::default();
        }
        let titles = by_poll.remove(&at).unwrap_or_default();
        let since = state.last_poll.map(at_time);
        let plan = psn::plan(&state.previous, &state.lower, &titles, &unreadable, since, at_time(at));
        for s in &plan.stored {
            state.previous.insert(s.appid.clone(), s.minutes);
            match s.lower {
                Some(l) => state.lower.insert(s.appid.clone(), l),
                None => state.lower.remove(&s.appid),
            };
        }
        for g in plan.gains {
            state.gains.push((at, g));
        }
        for c in plan.cuts {
            state.cuts.push((at, c));
        }
        for t in &titles {
            let (last_played, device) = meta.remove(&(at, t.appid())).unwrap_or((None, None));
            state.readings.insert(t.appid(), Reading { total: t.minutes, last_played, name: t.name.clone(), device });
        }
        for appid in &removed {
            state.previous.remove(appid);
            state.lower.remove(appid);
            state.readings.remove(appid);
        }
        state.last_poll = Some(at);
    }
    state
}

/// The facts one PlayStation poll adds: the poll itself, and a snapshot for each title whose reading
/// differs from the last one stored or that is waiting for a lower reading to be confirmed (the
/// repeat is the confirmation). Titles are merged the way `psn::plan` merges them. `remove_missing`
/// also forgets the titles the list no longer holds.
pub fn psn_facts(state: &PsnState, account: &str, titles: &[Title], unreadable: &[String], remove_missing: bool, at: i64) -> Vec<Fact> {
    let believable = |m: i64| (0..=psn::MAX_LIFETIME_MINUTES).contains(&m);
    let mut merged: BTreeMap<String, Title> = BTreeMap::new();
    let mut doubtful: Vec<String> = unreadable.to_vec();
    for t in titles {
        if !believable(t.minutes) {
            doubtful.push(t.appid());
            continue;
        }
        merged
            .entry(t.appid())
            .and_modify(|m| {
                m.minutes = m.minutes.max(t.minutes);
                m.last_played = m.last_played.max(t.last_played);
            })
            .or_insert_with(|| t.clone());
    }
    let listed: HashSet<String> = merged.keys().cloned().chain(doubtful.iter().cloned()).collect();
    let removed: Vec<String> = if remove_missing && !listed.is_empty() {
        let mut gone: Vec<String> = state.previous.keys().filter(|a| !listed.contains(*a)).cloned().collect();
        gone.sort();
        gone
    } else {
        vec![]
    };
    doubtful.sort();
    doubtful.dedup();
    let mut facts = vec![Fact::ConsolePoll { account: account.to_string(), at, unreadable: doubtful, removed, fresh: false }];
    for (appid, t) in merged {
        let last_played = t.last_played.map(|d| d.timestamp());
        let device = Some(t.device().to_string());
        let same = state.readings.get(&appid).is_some_and(|r| r.total == t.minutes && r.last_played == last_played && r.device == device);
        if same && !state.lower.contains_key(&appid) {
            continue;
        }
        facts.push(Fact::ConsoleSnapshot {
            account: account.to_string(),
            title: appid,
            total_minutes: t.minutes as u64,
            play_count: None,
            last_played,
            at,
            name: Some(t.name),
            device,
            day: None,
            offset_secs: None,
        });
    }
    facts
}

/// The latest minutes read for each (console, date, game) of a Switch account.
pub fn switch_days(log: &EventLog, account: &str) -> HashMap<DayKey, i64> {
    latest_days(log, account).into_iter().map(|(k, (_, d))| (k, d.minutes)).collect()
}

/// Each day's latest reading as a `DayPlay`, so a session can be placed from it.
pub fn switch_plays(log: &EventLog, account: &str) -> Vec<DayPlay> {
    let mut days: Vec<DayPlay> = latest_days(log, account).into_values().map(|(_, d)| d).collect();
    days.sort_by_key(DayPlay::key);
    days
}

fn latest_days(log: &EventLog, account: &str) -> HashMap<DayKey, (i64, DayPlay)> {
    let mut out: HashMap<DayKey, (i64, DayPlay)> = HashMap::new();
    for e in log.snapshots() {
        let Payload::Fact(Fact::ConsoleSnapshot { account: a, title, total_minutes, at, name, device: Some(device), day: Some(day), offset_secs, .. }) = &e.payload else { continue };
        let Ok(date) = NaiveDate::parse_from_str(day, "%Y-%m-%d") else { continue };
        if a != account {
            continue;
        }
        let play = DayPlay {
            device: device.clone(),
            date,
            application_id: title.clone(),
            title: name.clone().unwrap_or_else(|| title.clone()),
            minutes: i64::try_from(*total_minutes).unwrap_or(i64::MAX).min(nintendo::MAX_DAY_SECONDS / 60),
            offset_secs: offset_secs.unwrap_or(0),
        };
        let key = play.key();
        if out.get(&key).is_none_or(|(prev, _)| prev <= at) {
            out.insert(key, (*at, play));
        }
    }
    out
}

/// A snapshot for each day that is new or grew since the log last read it.
pub fn switch_facts(known: &HashMap<DayKey, i64>, account: &str, days: &[DayPlay], at: i64) -> Vec<Fact> {
    nintendo::changes(known, days)
        .into_iter()
        .map(|c| {
            let (nintendo::DayChange::Add(d) | nintendo::DayChange::Replace(d)) = c;
            Fact::ConsoleSnapshot {
                account: account.to_string(),
                title: d.application_id.clone(),
                total_minutes: d.minutes.max(0) as u64,
                play_count: None,
                last_played: None,
                at,
                name: Some(d.title.clone()),
                device: Some(d.device.clone()),
                day: Some(d.date.format("%Y-%m-%d").to_string()),
                offset_secs: Some(d.offset_secs),
            }
        })
        .collect()
}
