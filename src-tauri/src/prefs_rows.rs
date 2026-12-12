use std::collections::BTreeMap;

use serde_json::Value;

use crate::prefs::Prefs;

pub type Rows = BTreeMap<(usize, &'static str, Vec<String>), Value>;

const ORDER: [&str; 29] = [
    "prefs_scalar",
    "prefs_queue",
    "plan_pins",
    "plan_due",
    "plan_due_release",
    "game_goals",
    "prefs_length_choice",
    "saved_views",
    "plan_reminders",
    "shelves",
    "shelf_games",
    "prefs_endless",
    "prefs_wishlist",
    "prefs_wishlist_alerts",
    "prefs_wishlist_dismissed",
    "prefs_wishlist_origin",
    "prefs_wishlist_added",
    "prefs_hidden",
    "prefs_dismissed_gaps",
    "prefs_completed",
    "prefs_finished_before_moth",
    "prefs_dropped",
    "prefs_set_aside",
    "prefs_ownership",
    "prefs_kind_choice",
    "prefs_hour_fixes",
    "prefs_manual_times",
    "prefs_worth_noting",
    "recon_ignored",
];

fn add(rows: &mut Rows, table: &'static str, parts: Vec<String>, value: Value) {
    if parts.iter().any(|p| p.contains(moth_core::events::sets::KEY_SEPARATOR)) {
        log::warn!("sync: leaving out a {table} row whose key holds a control character");
        return;
    }
    let order = ORDER.iter().position(|t| *t == table).unwrap_or(ORDER.len());
    rows.insert((order, table, parts), value);
}

fn flag(rows: &mut Rows, table: &'static str, keys: &[String]) {
    for k in keys {
        add(rows, table, vec![k.clone()], Value::from(1));
    }
}

fn texts(rows: &mut Rows, table: &'static str, map: &std::collections::HashMap<String, String>) {
    for (k, v) in map {
        add(rows, table, vec![k.clone()], Value::from(v.as_str()));
    }
}

fn hours(rows: &mut Rows, table: &'static str, map: &std::collections::HashMap<String, f64>) {
    for (k, v) in map {
        add(rows, table, vec![k.clone()], Value::from(*v));
    }
}

/// The rows the person's preferences stand for in the synced tables, keyed by table and key columns
/// (the profile id left out), valued as the log carries them.
pub fn rows_of(prefs: &Prefs) -> Rows {
    let mut rows = Rows::new();
    let scalars = [
        ("hours_per_week", Value::from(prefs.hours_per_week)),
        ("goal", Value::from(prefs.goal.as_str())),
        ("sort_order", Value::from(prefs.sort_order.as_str())),
        ("milestones_seen_at", prefs.milestones_seen_at.as_deref().map_or(Value::Null, Value::from)),
        ("plan_slots", Value::from(prefs.plan_slots)),
        ("tracking_since", prefs.tracking_since.as_deref().map_or(Value::Null, Value::from)),
        ("onboarding_done", Value::from(i64::from(prefs.onboarding_done))),
        ("week_start", Value::from(prefs.week_start.as_str())),
    ];
    for (column, value) in scalars.into_iter().filter(|(_, v)| !v.is_null()) {
        add(&mut rows, "prefs_scalar", vec![column.to_string()], value);
    }
    let mut seen = std::collections::HashSet::new();
    for (position, appid) in prefs.selected.iter().filter(|a| seen.insert(a.as_str())).enumerate() {
        add(&mut rows, "prefs_queue", vec![appid.clone()], Value::from(position as i64));
    }
    for (appid, lane) in &prefs.plan_pins {
        add(&mut rows, "plan_pins", vec![appid.clone()], Value::from(*lane));
    }
    texts(&mut rows, "plan_due", &prefs.plan_due);
    texts(&mut rows, "plan_due_release", &prefs.plan_due_release);
    texts(&mut rows, "game_goals", &prefs.game_goals);
    texts(&mut rows, "prefs_length_choice", &prefs.length_choice);
    texts(&mut rows, "saved_views", &prefs.saved_views);
    texts(&mut rows, "plan_reminders", &prefs.plan_reminders);
    let names: std::collections::BTreeSet<&str> = prefs.shelves.iter().map(String::as_str).chain(prefs.tags.values().flatten().map(String::as_str)).collect();
    for name in names {
        add(&mut rows, "shelves", vec![name.to_string()], Value::from(1));
    }
    for (appid, shelves) in &prefs.tags {
        for name in shelves {
            add(&mut rows, "shelf_games", vec![name.clone(), appid.clone()], Value::from(1));
        }
    }
    flag(&mut rows, "prefs_endless", &prefs.endless);
    flag(&mut rows, "prefs_wishlist", &prefs.wishlist);
    flag(&mut rows, "prefs_wishlist_alerts", &prefs.wishlist_alerts);
    flag(&mut rows, "prefs_wishlist_dismissed", &prefs.dismissed_wishlist_import);
    texts(&mut rows, "prefs_wishlist_origin", &prefs.wishlist_origin);
    texts(&mut rows, "prefs_wishlist_added", &prefs.wishlist_added);
    flag(&mut rows, "prefs_hidden", &prefs.hidden);
    flag(&mut rows, "prefs_dismissed_gaps", &prefs.dismissed_gaps);
    texts(&mut rows, "prefs_completed", &prefs.completed);
    let before: Vec<String> = prefs.finished_before_moth.iter().filter(|a| prefs.completed.contains_key(*a)).cloned().collect();
    flag(&mut rows, "prefs_finished_before_moth", &before);
    texts(&mut rows, "prefs_dropped", &prefs.dropped);
    texts(&mut rows, "prefs_set_aside", &prefs.set_aside);
    texts(&mut rows, "prefs_ownership", &prefs.ownership);
    texts(&mut rows, "prefs_kind_choice", &prefs.kind_choice);
    hours(&mut rows, "prefs_hour_fixes", &prefs.hour_fixes);
    hours(&mut rows, "prefs_manual_times", &prefs.manual_times);
    for (key, state) in &prefs.worth_noting {
        if let Some((appid, kind)) = key.rsplit_once(':') {
            add(&mut rows, "prefs_worth_noting", vec![appid.to_string(), kind.to_string()], Value::from(state.as_str()));
        }
    }
    for (key, minutes) in &prefs.recon_ignored {
        if let Some((appid, store)) = key.rsplit_once(':') {
            add(&mut rows, "recon_ignored", vec![appid.to_string(), store.to_string()], Value::from(*minutes));
        }
    }
    rows
}

/// One row that differs between two states of the preferences; `None` is a row that is absent.
#[derive(Clone)]
pub struct Change {
    pub table: &'static str,
    pub parts: Vec<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// The rows that differ between `before` and `after`, in table order.
pub fn changes(before: &Prefs, after: &Prefs) -> Vec<Change> {
    let (was, now) = (rows_of(before), rows_of(after));
    let mut keys: Vec<&(usize, &'static str, Vec<String>)> = was.keys().chain(now.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| was.get(*k) != now.get(*k))
        .map(|k| Change { table: k.1, parts: k.2.clone(), before: was.get(k).cloned(), after: now.get(k).cloned() })
        .collect()
}

/// The edits that take the rows of `old` to the rows of `new`: removals first (a shelf's games before
/// the shelf), then new and changed rows (a shelf before its games).
pub fn edits(old: &Prefs, new: &Prefs) -> Vec<crate::set_events::Edit> {
    let all = changes(old, new);
    let removed = all.iter().rev().filter(|c| c.after.is_none()).map(|c| (c.table, c.parts.clone(), None));
    let written = all.iter().filter(|c| c.after.is_some()).map(|c| (c.table, c.parts.clone(), c.after.clone()));
    removed.chain(written).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_prefs_have_no_changes_and_a_change_is_only_its_rows() {
        let a = Prefs { selected: vec!["1".into(), "2".into()], hidden: vec!["9".into()], ..Default::default() };
        let mut b = a.clone();
        assert!(changes(&a, &b).is_empty());
        b.hidden.clear();
        b.plan_pins.insert("1".into(), 2);
        let got: Vec<_> = changes(&a, &b).into_iter().map(|c| (c.table, c.before.is_some(), c.after.is_some())).collect();
        assert_eq!(got.len(), 2);
        assert!(got.contains(&("prefs_hidden", true, false)));
        assert!(got.contains(&("plan_pins", false, true)));
    }

    #[test]
    fn removals_come_before_writes_so_a_row_is_never_both() {
        let a = Prefs { hidden: vec!["9".into()], ..Default::default() };
        let mut b = Prefs::default();
        b.plan_pins.insert("1".into(), 0);
        let edits = edits(&a, &b);
        assert_eq!(edits.len(), 2);
        assert!(edits[0].2.is_none() && edits[1].2.is_some());
    }
}
