use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use super::console::{switch_plays, PsnState};
use super::ids::EventId;
use super::log::EventLog;
use super::payload::{Fact, Payload};

/// Where an older session (one with no basis) would already stand for a derivation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Legacy {
    Psn { appid: String, start: String },
    Switch { device: String, date: NaiveDate, application_id: String },
}

/// A session worked out from console readings.
#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    pub basis: String,
    pub appid: String,
    pub start: String,
    pub end: String,
    pub minutes: f64,
    pub device: &'static str,
    pub source: &'static str,
    pub legacy: Legacy,
    /// The poll that found a PlayStation gain.
    pub poll_at: Option<i64>,
}

pub fn psn_basis(account: &str, appid: &str, at: i64) -> String {
    format!("psn:{account}:{appid}:{at}")
}

pub fn switch_basis(account: &str, device: &str, date: NaiveDate, application_id: &str) -> String {
    format!("switch:{account}:{device}:{date}:{application_id}")
}

/// The basis of a session made from an Xbox Live gain; `account` is `xbox:<xuid>`.
pub fn xbox_basis(account: &str, appid: &str, at: i64) -> String {
    format!("xboxlive:{account}:{appid}:{at}")
}

/// The account key Xbox Live facts are kept under: one history per Xbox account.
pub fn xbox_account(xuid: &str) -> String {
    format!("xbox:{xuid}")
}

/// What every EA account key starts with.
pub const EA_ACCOUNT_PREFIX: &str = "ea:";

/// The account key EA app facts are kept under (G9): one history per EA account, by its user id (`pd`).
pub fn ea_account(user_id: &str) -> String {
    format!("{EA_ACCOUNT_PREFIX}{user_id}")
}

/// The basis of a session made from an EA app gain; `account` is `ea:<user id>`.
pub fn ea_basis(account: &str, appid: &str, at: i64) -> String {
    format!("eaapp:{account}:{appid}:{at}")
}

/// One session per gain the PlayStation fold found.
pub fn psn_derived(state: &PsnState, account: &str) -> Vec<Derived> {
    gains_derived(state, account, psn_basis, "playstation")
}

/// One session per gain an Xbox Live account's fold found (the same fold and rule as PlayStation's).
pub fn xbox_derived(state: &PsnState, account: &str) -> Vec<Derived> {
    gains_derived(state, account, xbox_basis, "xbox")
}

/// One session per gain an EA account's fold found (the same fold and rule, G9).
pub fn ea_derived(state: &PsnState, account: &str) -> Vec<Derived> {
    gains_derived(state, account, ea_basis, "ea")
}

fn gains_derived(state: &PsnState, account: &str, basis: fn(&str, &str, i64) -> String, source: &'static str) -> Vec<Derived> {
    state
        .gains
        .iter()
        .map(|(at, g)| {
            let start = g.start.to_rfc3339();
            Derived {
                basis: basis(account, &g.appid, *at),
                appid: g.appid.clone(),
                start: start.clone(),
                end: g.end.to_rfc3339(),
                minutes: g.minutes,
                device: g.device,
                source,
                legacy: Legacy::Psn { appid: g.appid.clone(), start },
                poll_at: Some(*at),
            }
        })
        .collect()
}

/// Every Xbox Live account that has polls in the log.
pub fn xbox_accounts(log: &EventLog) -> Vec<String> {
    polled_accounts(log, "xbox:")
}

/// Every EA account that has polls in the log.
pub fn ea_accounts(log: &EventLog) -> Vec<String> {
    polled_accounts(log, EA_ACCOUNT_PREFIX)
}

fn polled_accounts(log: &EventLog, prefix: &str) -> Vec<String> {
    let mut out: Vec<String> = log
        .live()
        .into_iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::ConsolePoll { account, .. }) if account.starts_with(prefix) => Some(account.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    out.sort();
    out
}

/// One session per console, day and game, from the latest reading of that day.
pub fn switch_derived(log: &EventLog, account: &str) -> Vec<Derived> {
    switch_plays(log, account)
        .into_iter()
        .map(|d| {
            let (noon, end) = d.span();
            Derived {
                basis: switch_basis(account, &d.device, d.date, &d.application_id),
                appid: d.appid(),
                start: noon.to_rfc3339(),
                end: end.to_rfc3339(),
                minutes: d.minutes as f64,
                device: "Switch",
                source: "nintendo",
                legacy: Legacy::Switch { device: d.device, date: d.date, application_id: d.application_id },
                poll_at: None,
            }
        })
        .collect()
}

/// The times of the polls a device recorded itself; it applied those as it made them.
pub fn polls_of(log: &EventLog, account: &str, device: &super::ids::DeviceId) -> HashSet<i64> {
    log.live()
        .into_iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::ConsolePoll { account: a, at, .. }) if a == account && &e.id.device == device => Some(*at),
            _ => None,
        })
        .collect()
}

/// Every poll of the account from any device, oldest first, with the titles it could not read.
pub fn poll_readings(log: &EventLog, account: &str) -> Vec<(i64, Vec<String>)> {
    let mut out: Vec<(i64, Vec<String>)> = vec![];
    let mut polls: Vec<(i64, &Vec<String>)> = log
        .live()
        .into_iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::ConsolePoll { account: a, at, unreadable, .. }) if a == account => Some((*at, unreadable)),
            _ => None,
        })
        .collect();
    polls.sort_by_key(|p| p.0);
    for (at, unreadable) in polls {
        match out.last_mut() {
            Some((last, titles)) if *last == at => titles.extend(unreadable.iter().cloned()),
            _ => out.push((at, unreadable.clone())),
        }
    }
    out
}

/// Every Switch account that has day readings.
pub fn switch_accounts(log: &EventLog) -> Vec<String> {
    let mut out: Vec<String> = log
        .snapshots()
        .into_iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::ConsoleSnapshot { account, day: Some(_), .. }) => Some(account.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    out.sort();
    out
}

/// The session events that carry a basis, removed ones included: a derivation that was recorded and
/// then deleted must not come back.
pub fn bases(log: &EventLog) -> HashMap<String, EventId> {
    bases_from(log.iter().filter_map(|e| match &e.payload {
        Payload::Fact(Fact::SessionRecorded(r)) => r.basis.clone().map(|b| (b, e.id.clone())),
        _ => None,
    }))
}

/// `bases` over (basis, event id) pairs read straight from storage; the lowest id wins per basis.
pub fn bases_from(pairs: impl IntoIterator<Item = (String, EventId)>) -> HashMap<String, EventId> {
    let mut out: HashMap<String, EventId> = HashMap::new();
    for (basis, id) in pairs {
        out.entry(basis).and_modify(|have| *have = (*have).clone().min(id.clone())).or_insert(id);
    }
    out
}

/// The derivations nothing stands for yet, where `covered` says if an older session without a basis does.
pub fn uncovered<'a>(derived: &'a [Derived], recorded: &HashMap<String, EventId>, covered: impl Fn(&Legacy) -> bool) -> Vec<&'a Derived> {
    derived.iter().filter(|d| !recorded.contains_key(&d.basis) && !covered(&d.legacy)).collect()
}

#[cfg(test)]
mod bases_tests {
    use super::*;
    use crate::events::ids::DeviceId;

    #[test]
    fn the_lowest_event_id_wins_per_basis() {
        let id = |d: &str, seq| EventId { device: DeviceId::new(d).unwrap(), seq };
        let got = bases_from([("b".to_string(), id("d2", 1)), ("b".to_string(), id("d1", 9)), ("c".to_string(), id("d3", 4))]);
        assert_eq!(got["b"], id("d1", 9));
        assert_eq!(got.len(), 2);
    }
}
