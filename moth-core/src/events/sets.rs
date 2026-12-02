use std::collections::BTreeMap;

use serde_json::Value;

use super::ids::{EventId, Hlc};
use super::log::EventLog;
use super::payload::{Fact, Payload};

pub const IDENTITY_PREFIX: &str = "identity:";
pub const IDENTITY_MERGE_PREFIX: &str = "identity_merge:";

pub fn identity_key(appid: &str) -> String {
    format!("{IDENTITY_PREFIX}{appid}")
}

/// The newest live value of every key. Reverting a value falls back to the one before it.
pub fn latest(log: &EventLog) -> BTreeMap<String, Value> {
    latest_by(log, str::to_string)
}

/// Like `latest`, but keys are first mapped through `norm`, so sets written under different spellings
/// of one key (the same row under another profile id) compete as one.
pub fn latest_by(log: &EventLog, norm: impl Fn(&str) -> String) -> BTreeMap<String, Value> {
    let mut newest: BTreeMap<String, ((&Hlc, &EventId), &Value)> = BTreeMap::new();
    for e in log.live() {
        if let Payload::Fact(Fact::Set { key, value }) = &e.payload {
            let at = (&e.hlc, &e.id);
            let key = norm(key);
            if newest.get(&key).is_none_or(|(prev, _)| *prev < at) {
                newest.insert(key, (at, value));
            }
        }
    }
    newest.into_iter().map(|(k, (_, v))| (k, v.clone())).collect()
}

/// The newest live `Set` of one key with the stamp it won by, or `None` when every set of it was reverted.
pub fn newest_set(log: &EventLog, key: &str) -> Option<(Hlc, EventId, Value)> {
    log.live()
        .into_iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::Set { key: k, value }) if k == key => Some((&e.hlc, &e.id, value)),
            _ => None,
        })
        .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)))
        .map(|(hlc, id, value)| (hlc.clone(), id.clone(), value.clone()))
}

/// `present_by` over rows that already hold the winning set of each key (the stored per-key latest
/// values) instead of the whole log: keys are mapped through `norm`, the newest stamp per mapped key
/// wins, and removed (null) rows and keys outside `prefix` are left out.
pub fn present_from_latest(rows: impl IntoIterator<Item = (String, Hlc, EventId, Value)>, prefix: &str, norm: impl Fn(&str) -> String) -> BTreeMap<String, Value> {
    let mut newest: BTreeMap<String, (Hlc, EventId, Value)> = BTreeMap::new();
    for (key, hlc, id, value) in rows {
        let key = norm(&key);
        if newest.get(&key).is_none_or(|(h, i, _)| (h, i) < (&hlc, &id)) {
            newest.insert(key, (hlc, id, value));
        }
    }
    newest.into_iter().filter(|(k, (_, _, v))| k.starts_with(prefix) && !v.is_null()).map(|(k, (_, _, v))| (k, v)).collect()
}

/// appid -> canonical game id from the `identity:{appid}` values; a null or non-text value is a cleared link.
pub fn identities(log: &EventLog) -> BTreeMap<String, String> {
    latest(log).into_iter().filter_map(|(k, v)| Some((k.strip_prefix(IDENTITY_PREFIX)?.to_string(), v.as_str()?.to_string()))).collect()
}

/// The sets that bring `current` (what the table holds) in line with `recorded` (what the log says):
/// a value for each link that is new or changed, a null for each that is gone.
pub fn identity_changes(recorded: &BTreeMap<String, String>, current: &BTreeMap<String, String>) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = current.iter().filter(|(a, c)| recorded.get(*a) != Some(*c)).map(|(a, c)| (identity_key(a), Value::String(c.clone()))).collect();
    out.extend(recorded.keys().filter(|a| !current.contains_key(*a)).map(|a| (identity_key(a), Value::Null)));
    out
}

/// What bringing the links table in line with the log writes, removes and refuses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityPlan {
    pub write: Vec<(String, String)>,
    pub remove: Vec<String>,
    pub refused: Vec<String>,
}

fn identity_root(links: &BTreeMap<String, String>, start: &str) -> Option<String> {
    let mut at = start;
    for _ in 0..=links.len() {
        match links.get(at) {
            None => return Some(at.to_string()),
            Some(next) if next == at => return Some(at.to_string()),
            Some(next) => at = next,
        }
    }
    None
}

/// The stamp a link won its place in the log by.
pub type LinkStamps = BTreeMap<String, (Hlc, EventId)>;

/// The link writes that make the table (`current`) follow the log (`recorded`). The links are taken
/// newest first (`stamps`; one with no stamp counts as oldest), and one that would close a loop with
/// the newer ones is refused, so every device keeps the same links whatever its table held; every
/// link ends up pointing straight at its root, as `merge::record_identity` keeps them.
pub fn plan_identity_apply(recorded: &BTreeMap<String, String>, current: &BTreeMap<String, String>, stamps: &LinkStamps) -> IdentityPlan {
    let mut work: BTreeMap<String, String> = recorded.iter().filter(|(a, c)| a == c).map(|(a, c)| (a.clone(), c.clone())).collect();
    let mut order: Vec<(&String, &String)> = recorded.iter().filter(|(a, c)| a != c).collect();
    order.sort_by(|(a, _), (b, _)| stamps.get(*b).cmp(&stamps.get(*a)).then_with(|| a.cmp(b)));
    let mut plan = IdentityPlan::default();
    for (appid, canonical) in order {
        work.insert(appid.clone(), canonical.clone());
        if identity_root(&work, canonical).is_none_or(|root| root == *appid) {
            work.remove(appid);
            plan.refused.push(appid.clone());
        }
    }
    let flat: BTreeMap<String, String> = work.iter().map(|(a, c)| (a.clone(), identity_root(&work, c).unwrap_or_else(|| c.clone()))).collect();
    plan.write = flat.iter().filter(|(a, c)| current.get(*a) != Some(*c)).map(|(a, c)| (a.clone(), c.clone())).collect();
    plan.remove = current.keys().filter(|a| !flat.contains_key(*a)).cloned().collect();
    plan
}

pub const PREF_PREFIX: &str = "pref:";

/// Joins the key columns of a synced row into one log key.
pub const KEY_SEPARATOR: char = '\u{1f}';

/// The key a row of a synced table is kept under: the table and the row's key columns.
pub fn pref_key(table: &str, key: &[String]) -> String {
    format!("{PREF_PREFIX}{table}:{}", key.join(&KEY_SEPARATOR.to_string()))
}

/// A row the app created itself (a first read inserted it) and nobody edited: it holds the seed
/// values and the log has never carried a value for its key. Such a row is recorded with wall time 0,
/// so any real value from another device wins over it.
pub fn is_unrecorded_seed(key_known_to_log: bool, value: &Value, seed: &Value) -> bool {
    !key_known_to_log && value == seed
}

/// Every live value under `prefix`; a null value is a row that was removed, so it is left out.
pub fn present(log: &EventLog, prefix: &str) -> BTreeMap<String, Value> {
    present_by(log, prefix, str::to_string)
}

pub fn present_by(log: &EventLog, prefix: &str, norm: impl Fn(&str) -> String) -> BTreeMap<String, Value> {
    latest_by(log, norm).into_iter().filter(|(k, v)| k.starts_with(prefix) && !v.is_null()).collect()
}

/// The sets that bring `recorded` in line with `current`, looking only at keys under `prefix`.
pub fn changes(prefix: &str, recorded: &BTreeMap<String, Value>, current: &BTreeMap<String, Value>) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = current.iter().filter(|(k, v)| k.starts_with(prefix) && recorded.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
    out.extend(recorded.keys().filter(|k| k.starts_with(prefix) && !current.contains_key(*k)).map(|k| (k.clone(), Value::Null)));
    out
}

#[cfg(test)]
mod latest_rows_tests {
    use super::*;
    use crate::events::ids::DeviceId;
    use serde_json::json;

    fn row(key: &str, wall: u64, device: &str, seq: u64, value: Value) -> (String, Hlc, EventId, Value) {
        let d = DeviceId::new(device).unwrap();
        (key.to_string(), Hlc { wall_ms: wall, counter: 0, device: d.clone() }, EventId { device: d, seq }, value)
    }

    #[test]
    fn the_newest_stamp_wins_after_keys_are_mapped_together() {
        let rows = vec![row("pref:t:u1\u{1f}a", 5, "d1", 1, json!(1)), row("pref:t:u2\u{1f}a", 9, "d2", 1, json!(2)), row("other:x", 1, "d1", 2, json!(3))];
        let norm = |k: &str| k.replace("u1\u{1f}", "").replace("u2\u{1f}", "");
        let got = present_from_latest(rows, "pref:", norm);
        assert_eq!(got.len(), 1);
        assert_eq!(got["pref:t:a"], json!(2));
    }

    #[test]
    fn a_removed_row_is_left_out_but_still_beats_an_older_value() {
        let rows = vec![row("pref:t:a", 5, "d1", 1, json!(1)), row("pref:t:a", 6, "d1", 2, Value::Null)];
        assert!(present_from_latest(rows, "pref:", str::to_string).is_empty());
    }
}

#[cfg(test)]
mod seed_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_an_untouched_row_the_log_has_never_seen_counts_as_a_seed() {
        let seed = json!([4.0, "main"]);
        assert!(is_unrecorded_seed(false, &seed, &seed));
        assert!(!is_unrecorded_seed(true, &seed, &seed));
        assert!(!is_unrecorded_seed(false, &json!([9.0, "main"]), &seed));
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(a, c)| (a.to_string(), c.to_string())).collect()
    }

    #[test]
    fn a_new_link_is_written_and_a_missing_one_removed() {
        let plan = plan_identity_apply(&map(&[("a", "b")]), &map(&[("x", "y")]), &LinkStamps::new());
        assert_eq!(plan.write, [("a".to_string(), "b".to_string())]);
        assert_eq!(plan.remove, ["x"]);
        assert!(plan.refused.is_empty());
    }

    #[test]
    fn a_table_that_already_follows_the_log_has_nothing_to_do() {
        let same = map(&[("a", "b"), ("c", "b")]);
        assert_eq!(plan_identity_apply(&same, &same, &LinkStamps::new()), IdentityPlan::default());
    }

    #[test]
    fn chains_are_flattened_to_the_root() {
        let plan = plan_identity_apply(&map(&[("a", "b"), ("b", "c")]), &BTreeMap::new(), &LinkStamps::new());
        assert_eq!(plan.write, [("a".to_string(), "c".to_string()), ("b".to_string(), "c".to_string())]);
    }

    #[test]
    fn a_link_that_closes_a_loop_in_the_log_is_refused() {
        let plan = plan_identity_apply(&map(&[("a", "b"), ("b", "a")]), &BTreeMap::new(), &LinkStamps::new());
        assert_eq!(plan.refused, ["b"]);
        assert_eq!(plan.write, [("a".to_string(), "b".to_string())]);
    }

    #[test]
    fn a_link_the_log_replaced_does_not_make_the_new_one_look_like_a_loop() {
        let plan = plan_identity_apply(&map(&[("a", "b")]), &map(&[("b", "a")]), &LinkStamps::new());
        assert!(plan.refused.is_empty());
        assert_eq!(plan.write, [("a".to_string(), "b".to_string())]);
        assert_eq!(plan.remove, ["b"]);
    }

    #[test]
    fn swapping_which_copy_is_the_main_one_is_not_refused_whatever_the_key_order() {
        let recorded = map(&[("1", "gog:7"), ("gog:7", "gog:7")]);
        let current = map(&[("1", "1"), ("gog:7", "1")]);
        let plan = plan_identity_apply(&recorded, &current, &LinkStamps::new());
        assert!(plan.refused.is_empty(), "{plan:?}");
        assert_eq!(plan.write, [("1".to_string(), "gog:7".to_string()), ("gog:7".to_string(), "gog:7".to_string())]);
    }

    #[test]
    fn a_link_to_itself_is_written_and_kept() {
        let plan = plan_identity_apply(&map(&[("a", "a"), ("b", "a")]), &BTreeMap::new(), &LinkStamps::new());
        assert!(plan.refused.is_empty());
        assert_eq!(plan.write, [("a".to_string(), "a".to_string()), ("b".to_string(), "a".to_string())]);
        let again = plan_identity_apply(&map(&[("a", "a"), ("b", "a")]), &map(&[("a", "a"), ("b", "a")]), &LinkStamps::new());
        assert!(again.write.is_empty() && again.remove.is_empty());
    }

    #[test]
    fn a_changed_target_replaces_the_old_one() {
        let plan = plan_identity_apply(&map(&[("a", "c")]), &map(&[("a", "b")]), &LinkStamps::new());
        assert_eq!(plan.write, [("a".to_string(), "c".to_string())]);
    }

    fn stamp(wall: u64) -> (Hlc, EventId) {
        let d = crate::events::ids::DeviceId::new("d1").unwrap();
        (Hlc { wall_ms: wall, counter: 0, device: d.clone() }, EventId { device: d, seq: wall })
    }

    #[test]
    fn links_made_from_both_sides_offline_keep_the_newer_on_every_device_whatever_its_table_held() {
        let recorded = map(&[("x", "r"), ("r", "x")]);
        let stamps: LinkStamps = [("x".to_string(), stamp(1)), ("r".to_string(), stamp(2))].into_iter().collect();
        let on_a = plan_identity_apply(&recorded, &map(&[("x", "r")]), &stamps);
        let on_b = plan_identity_apply(&recorded, &map(&[("r", "x")]), &stamps);
        assert_eq!(on_a.refused, ["x"]);
        assert_eq!(on_b.refused, ["x"]);
        assert_eq!((on_a.write, on_a.remove), (vec![("r".to_string(), "x".to_string())], vec!["x".to_string()]));
        assert_eq!((on_b.write, on_b.remove), (vec![], vec![]));
    }
}
