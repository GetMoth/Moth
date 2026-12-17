//! When games reached the library, from store sync snapshots. A store's first
//! sync is its baseline: everything there was owned before Moth looked, so only
//! games first seen in a later sync count as added (Gate 1).

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;

use super::Acquired;
use crate::stores::store_of;
use crate::domain::Snapshot;

/// What the owner said about games that arrived in a bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Bought,
    Before,
}

/// Arrivals from one sync of one store, with no verdict yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub store: &'static str,
    pub at: NaiveDate,
    pub appids: Vec<String>,
}

/// Batches of more than this many undecided games are asked about.
pub const ASK_ABOVE: usize = 2;

struct Seen<'a> {
    first_seen: HashMap<&'a str, NaiveDate>,
    baseline: BTreeMap<&'a str, NaiveDate>,
}

fn seen(snapshots: &[Snapshot]) -> Seen<'_> {
    let mut first_seen: HashMap<&str, NaiveDate> = HashMap::new();
    let mut baseline: BTreeMap<&str, NaiveDate> = BTreeMap::new();
    for snap in snapshots {
        for appid in snap.games.keys() {
            let at = first_seen.entry(appid.as_str()).or_insert(snap.at);
            *at = (*at).min(snap.at);
            let base = baseline.entry(store_of(appid)).or_insert(snap.at);
            *base = (*base).min(snap.at);
        }
    }
    Seen { first_seen, baseline }
}

/// The day a store's sync first listed a game, and whether that was the store's first sync (or the person said
/// they had it before), so the game was owned earlier than `date`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnedSince {
    pub date: NaiveDate,
    pub before: bool,
}

/// One entry per copy (appid) from the day each was first listed. A stored decision overrides the guess.
pub fn owned_since<'a>(first_seen: impl IntoIterator<Item = (&'a str, NaiveDate)>, decisions: &HashMap<String, Decision>) -> HashMap<String, OwnedSince> {
    let first_seen: Vec<(&str, NaiveDate)> = first_seen.into_iter().collect();
    let mut baseline: HashMap<&str, NaiveDate> = HashMap::new();
    for (appid, at) in &first_seen {
        let base = baseline.entry(store_of(appid)).or_insert(*at);
        *base = (*base).min(*at);
    }
    first_seen
        .into_iter()
        .map(|(appid, date)| {
            let before = baseline.get(store_of(appid)) == Some(&date) || decisions.get(appid) == Some(&Decision::Before);
            (appid.to_string(), OwnedSince { date, before })
        })
        .collect()
}

/// One verdict per copy (appid) that appears in any snapshot. Games no sync
/// saw (hand-registered) are absent. A stored decision overrides the guess.
pub fn acquisitions(snapshots: &[Snapshot], decisions: &HashMap<String, Decision>) -> HashMap<String, Acquired> {
    let Seen { first_seen, .. } = seen(snapshots);
    owned_since(first_seen.iter().map(|(appid, at)| (*appid, *at)), decisions)
        .into_iter()
        .map(|(appid, owned)| (appid, if owned.before { Acquired::AlreadyHad } else { Acquired::Added(owned.date) }))
        .collect()
}

/// Games first seen after their store's baseline, grouped by store and sync day, that have no
/// decision yet; only groups bigger than `ASK_ABOVE`. Oldest first.
pub fn pending_batches(snapshots: &[Snapshot], decisions: &HashMap<String, Decision>) -> Vec<Batch> {
    let Seen { first_seen, baseline } = seen(snapshots);
    let mut groups: BTreeMap<(NaiveDate, &'static str), Vec<String>> = BTreeMap::new();
    for (appid, at) in first_seen {
        let store = store_of(appid);
        if baseline.get(store) != Some(&at) && !decisions.contains_key(appid) {
            groups.entry((at, store)).or_default().push(appid.to_string());
        }
    }
    groups
        .into_iter()
        .filter(|(_, ids)| ids.len() > ASK_ABOVE)
        .map(|((at, store), mut appids)| {
            appids.sort();
            Batch { store, at, appids }
        })
        .collect()
}

/// One game from its copies: owned at a baseline on any store means already
/// had; otherwise the earliest add; no verdicts at all means unknown.
pub fn combine(copies: impl IntoIterator<Item = Acquired>) -> Acquired {
    let mut added: Option<NaiveDate> = None;
    for c in copies {
        match c {
            Acquired::AlreadyHad => return Acquired::AlreadyHad,
            Acquired::Added(d) => added = Some(added.map_or(d, |a| a.min(d))),
            Acquired::Unknown => {}
        }
    }
    added.map_or(Acquired::Unknown, Acquired::Added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn acquisitions_of(snaps: &[Snapshot]) -> HashMap<String, Acquired> {
        acquisitions(snaps, &HashMap::new())
    }

    fn snap(at: &str, ids: &[&str]) -> Snapshot {
        Snapshot { at: day(at), total_minutes: 0, games: ids.iter().map(|i| (i.to_string(), 0)).collect(), reads: Default::default() }
    }

    #[test]
    fn the_first_sync_is_a_baseline_and_later_arrivals_are_added() {
        let out = acquisitions_of(&[snap("2026-08-12", &["1", "2"]), snap("2026-08-20", &["1", "2", "3"])]);
        assert_eq!(out["1"], Acquired::AlreadyHad);
        assert_eq!(out["3"], Acquired::Added(day("2026-08-20")));
    }

    #[test]
    fn each_store_has_its_own_baseline() {
        let out = acquisitions_of(&[snap("2026-08-12", &["1"]), snap("2026-09-01", &["1", "gog:7"]), snap("2026-09-05", &["1", "gog:7", "gog:8"])]);
        assert_eq!(out["gog:7"], Acquired::AlreadyHad, "GOG was first synced on 1 Sep");
        assert_eq!(out["gog:8"], Acquired::Added(day("2026-09-05")));
    }

    #[test]
    fn a_single_sync_adds_nothing() {
        let out = acquisitions_of(&[snap("2026-08-12", &["1", "2"])]);
        assert!(out.values().all(|a| *a == Acquired::AlreadyHad));
    }

    #[test]
    fn a_game_owned_at_any_baseline_was_already_had() {
        let added = Acquired::Added(day("2026-09-01"));
        assert_eq!(combine([added, Acquired::AlreadyHad]), Acquired::AlreadyHad);
        assert_eq!(combine([added, Acquired::Added(day("2026-09-09"))]), added);
        assert_eq!(combine([]), Acquired::Unknown);
    }

    fn ids(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}{i}")).collect()
    }

    fn with_arrivals(store_prefix: &str, n: usize) -> Vec<Snapshot> {
        let owned = format!("{store_prefix}base");
        let base = snap("2026-08-12", &["1", &owned]);
        let later: Vec<String> = ids(store_prefix, n);
        let refs: Vec<&str> = ["1", owned.as_str()].into_iter().chain(later.iter().map(String::as_str)).collect();
        vec![base, snap("2026-09-01", &refs)]
    }

    #[test]
    fn two_arrivals_are_not_asked_about_and_three_are() {
        assert!(pending_batches(&with_arrivals("epic:", 2), &HashMap::new()).is_empty());
        let out = pending_batches(&with_arrivals("epic:", 3), &HashMap::new());
        assert_eq!(out, vec![Batch { store: "Epic", at: day("2026-09-01"), appids: ids("epic:", 3) }]);
    }

    #[test]
    fn the_baseline_is_never_asked_about() {
        assert!(pending_batches(&[snap("2026-08-12", &["1", "2", "3", "4"])], &HashMap::new()).is_empty());
    }

    #[test]
    fn decided_games_are_not_asked_again_and_can_drop_a_batch_below_the_bar() {
        let snaps = with_arrivals("epic:", 4);
        let mut d = HashMap::new();
        d.insert("epic:0".to_string(), Decision::Bought);
        assert_eq!(pending_batches(&snaps, &d)[0].appids, ids("epic:", 4)[1..].to_vec());
        d.insert("epic:1".to_string(), Decision::Before);
        assert!(pending_batches(&snaps, &d).is_empty());
    }

    #[test]
    fn stores_and_days_are_asked_about_separately() {
        let mut snaps = with_arrivals("epic:", 3);
        snaps.push(snap("2026-09-01", &["gog:1"]));
        snaps.push(snap("2026-09-05", &["gog:1", "gog:2", "gog:3", "gog:4"]));
        snaps.push(snap("2026-09-09", &["gog:1", "gog:2", "gog:3", "gog:4", "gog:5"]));
        let out = pending_batches(&snaps, &HashMap::new());
        assert_eq!(out.iter().map(|b| (b.store, b.appids.len())).collect::<Vec<_>>(), vec![("Epic", 3), ("GOG", 3)]);
        assert_eq!(out[1].at, day("2026-09-05"), "gog:5 came alone on 9 Sep");
    }

    #[test]
    fn a_decision_decides_the_outcome() {
        let snaps = with_arrivals("epic:", 3);
        let mut d = HashMap::new();
        d.insert("epic:0".to_string(), Decision::Before);
        d.insert("epic:1".to_string(), Decision::Bought);
        let out = acquisitions(&snaps, &d);
        assert_eq!(out["epic:0"], Acquired::AlreadyHad);
        assert_eq!(out["epic:1"], Acquired::Added(day("2026-09-01")));
        assert_eq!(out["epic:2"], Acquired::Added(day("2026-09-01")), "undecided stays a guess");
        assert_eq!(out["1"], Acquired::AlreadyHad, "a decision cannot make a baseline game new");
    }

    #[test]
    fn a_copy_bought_now_still_loses_to_a_copy_owned_before() {
        let snaps = vec![snap("2026-08-12", &["7"]), snap("2026-09-01", &["7", "epic:7"])];
        let mut d = HashMap::new();
        d.insert("epic:7".to_string(), Decision::Bought);
        let out = acquisitions(&snaps, &d);
        assert_eq!(combine([out["7"], out["epic:7"]]), Acquired::AlreadyHad);
    }
}
