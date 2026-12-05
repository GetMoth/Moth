//! Merging a backup's `Prefs` into the current ones. Pure: plain data in, plain data out.
//! See src-tauri/README.md "Layering (P14)".

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use crate::events::sets::KEY_SEPARATOR;
use crate::i18n::{i18n_key, tr, tr_with, Lang};
use crate::prefs::Prefs;

#[derive(Default)]
struct Tally {
    lang: Lang,
    added: usize,
    conflicts: Vec<String>,
}

impl Tally {
    fn keyed<V: Clone + PartialEq + Display>(&mut self, label: &str, current: &mut HashMap<String, V>, incoming: &HashMap<String, V>) {
        let mut keys: Vec<&String> = incoming.keys().collect();
        keys.sort();
        for key in keys {
            let value = &incoming[key];
            match current.get(key) {
                None => {
                    current.insert(key.clone(), value.clone());
                    self.added += 1;
                }
                Some(have) if have != value => self.conflicts.push(tr_with(self.lang, "{} for {}: kept {}, the backup had {}.", &[&tr(self.lang, label), key, &have.to_string(), &value.to_string()])),
                Some(_) => {}
            }
        }
    }

    fn list(&mut self, current: &mut Vec<String>, incoming: &[String]) {
        let mut seen: HashSet<String> = current.iter().cloned().collect();
        for item in incoming {
            if seen.insert(item.clone()) {
                current.push(item.clone());
                self.added += 1;
            }
        }
    }

    fn single<V: Clone + PartialEq + Display>(&mut self, label: &str, current: &mut V, default: &V, incoming: &V) {
        if current == incoming {
            return;
        }
        if current == default {
            *current = incoming.clone();
            self.added += 1;
        } else {
            self.conflicts.push(tr_with(self.lang, "{}: kept {}, the backup had {}.", &[&tr(self.lang, label), &current.to_string(), &incoming.to_string()]));
        }
    }
}

/// A backup's shelves and dates are read back by every view, so what cannot be read is dropped
/// here and listed, and numbers are held to the range the app itself allows.
pub fn sanitise_prefs(incoming: &Prefs) -> (Prefs, Vec<String>) {
    sanitise_prefs_in(Lang::English, incoming)
}

/// `sanitise_prefs` with what was skipped worded in `lang`.
pub fn sanitise_prefs_in(lang: Lang, incoming: &Prefs) -> (Prefs, Vec<String>) {
    let mut p = incoming.clone();
    let mut bad = vec![];
    let goal = crate::onboarding::GOAL_MIN as f64..=crate::onboarding::GOAL_MAX as f64;
    p.hours_per_week = if p.hours_per_week.is_finite() { p.hours_per_week.clamp(*goal.start(), *goal.end()) } else { Prefs::default().hours_per_week };
    for (label, map) in [(i18n_key("Finished date"), &mut p.completed), (i18n_key("Set aside"), &mut p.set_aside), (i18n_key("Dropped"), &mut p.dropped), (i18n_key("Finish-by date"), &mut p.plan_due)] {
        map.retain(|appid, day| {
            let ok = crate::dateutil::try_parse_date(day).is_some();
            if !ok {
                bad.push(tr_with(lang, "{} for {} (\"{}\") is not a date and was skipped.", &[&tr(lang, label), appid, day]));
            }
            ok
        });
    }
    let finished: HashSet<&String> = p.completed.keys().collect();
    let mut before: Vec<String> = p.finished_before_moth.iter().filter(|a| finished.contains(a)).cloned().collect();
    before.sort();
    before.dedup();
    p.finished_before_moth = before;
    p.plan_reminders.retain(|day, appid| {
        let ok = crate::dateutil::try_parse_date(day).is_some();
        if !ok {
            bad.push(tr_with(lang, "{} for {} (\"{}\") is not a date and was skipped.", &[&tr(lang, "Night reminder"), appid, day]));
        }
        ok
    });
    p.manual_times.retain(|appid, h| {
        let ok = crate::data_io::hours_ok(*h);
        if !ok {
            bad.push(tr_with(lang, "{} for {} is out of range and was skipped.", &[&tr(lang, "Manual length"), appid]));
        }
        ok
    });
    p.hour_fixes.retain(|appid, h| {
        let ok = h.is_finite() && h.abs() <= 100_000.0;
        if !ok {
            bad.push(tr_with(lang, "{} for {} is out of range and was skipped.", &[&tr(lang, "Hours fix"), appid]));
        }
        ok
    });
    let wished: HashSet<&String> = p.wishlist.iter().collect();
    p.wishlist_origin.retain(|appid, origin| wished.contains(appid) && crate::wishlist_import::origin_label(origin).is_some());
    p.wishlist_added.retain(|appid, day| wished.contains(appid) && crate::wishlist_import::is_day(day));
    p.dismissed_wishlist_import.sort();
    p.dismissed_wishlist_import.dedup();
    drop_separator_keys(lang, &mut p, &mut bad);
    clean_shelves(lang, &mut p, &mut bad);
    bad.sort();
    (p, bad)
}

fn drop_separator_keys(lang: Lang, p: &mut Prefs, bad: &mut Vec<String>) {
    let mut dropped = 0usize;
    fn keep_keys<V>(map: &mut HashMap<String, V>, dropped: &mut usize) {
        map.retain(|k, _| {
            let ok = !k.contains(KEY_SEPARATOR);
            *dropped += usize::from(!ok);
            ok
        });
    }
    let Prefs {
        hours_per_week: _,
        selected,
        goal: _,
        sort_order: _,
        completed,
        finished_before_moth,
        endless,
        manual_times,
        dismissed_gaps,
        milestones_seen_at: _,
        tags,
        wishlist,
        hidden,
        plan_slots: _,
        tracking_since: _,
        onboarding_done: _,
        week_start: _,
        set_aside,
        worth_noting,
        wishlist_alerts,
        dropped: dropped_games,
        plan_pins,
        plan_due,
        plan_due_release,
        game_goals,
        length_choice,
        saved_views,
        plan_reminders,
        ownership,
        hour_fixes,
        recon_ignored,
        shelves: _,
        kind_choice,
        wishlist_origin,
        wishlist_added,
        dismissed_wishlist_import,
    } = p;
    keep_keys(completed, &mut dropped);
    keep_keys(manual_times, &mut dropped);
    keep_keys(tags, &mut dropped);
    keep_keys(set_aside, &mut dropped);
    keep_keys(worth_noting, &mut dropped);
    keep_keys(dropped_games, &mut dropped);
    keep_keys(plan_pins, &mut dropped);
    keep_keys(plan_due, &mut dropped);
    keep_keys(plan_due_release, &mut dropped);
    keep_keys(game_goals, &mut dropped);
    keep_keys(length_choice, &mut dropped);
    keep_keys(saved_views, &mut dropped);
    keep_keys(plan_reminders, &mut dropped);
    keep_keys(ownership, &mut dropped);
    keep_keys(hour_fixes, &mut dropped);
    keep_keys(recon_ignored, &mut dropped);
    keep_keys(kind_choice, &mut dropped);
    keep_keys(wishlist_origin, &mut dropped);
    keep_keys(wishlist_added, &mut dropped);
    plan_reminders.retain(|_, appid| {
        let ok = !appid.contains(KEY_SEPARATOR);
        dropped += usize::from(!ok);
        ok
    });
    for list in [selected, finished_before_moth, endless, dismissed_gaps, wishlist, hidden, wishlist_alerts, dismissed_wishlist_import] {
        list.retain(|k| {
            let ok = !k.contains(KEY_SEPARATOR);
            dropped += usize::from(!ok);
            ok
        });
    }
    if dropped > 0 {
        bad.push(crate::i18n::tr_plural(lang, dropped as i64, "1 game id holding a control character could not be kept and was skipped.", "{} game ids holding a control character could not be kept and were skipped."));
    }
}

/// Shelves come in under the rules `create_shelf` applies to a typed one.
fn clean_shelves(lang: Lang, p: &mut Prefs, bad: &mut Vec<String>) {
    let mut dropped = 0usize;
    let mut fine = |name: &str| {
        let name = name.trim();
        let ok = !name.is_empty() && name.chars().count() <= crate::library_ops::MAX_SHELF_NAME_CHARS && !name.chars().any(char::is_control);
        dropped += usize::from(!ok);
        ok
    };
    let mut seen = HashSet::new();
    p.shelves = p.shelves.iter().filter(|s| fine(s)).map(|s| s.trim().to_string()).filter(|s| seen.insert(s.clone())).collect();
    for names in p.tags.values_mut() {
        names.retain(|s| fine(s));
        for s in names.iter_mut() {
            *s = s.trim().to_string();
        }
    }
    if dropped > 0 {
        bad.push(crate::i18n::tr_plural(lang, dropped as i64, "1 list name that was empty, too long or held control characters was skipped.", "{} list names that were empty, too long or held control characters were skipped."));
    }
}

pub struct PrefsMerge {
    pub prefs: Prefs,
    pub added: usize,
    pub conflicts: Vec<String>,
}

/// Adds what the backup has and you don't; anything you already chose differently stays and is
/// reported. Scalars (weekly goal, order, ...) are taken only while yours is still the default.
pub fn merge_prefs(current: &Prefs, incoming: &Prefs) -> PrefsMerge {
    merge_prefs_in(Lang::English, current, incoming)
}

/// `merge_prefs` with the conflicts worded in `lang`.
pub fn merge_prefs_in(lang: Lang, current: &Prefs, incoming: &Prefs) -> PrefsMerge {
    let (mut p, d, mut t) = (current.clone(), Prefs::default(), Tally { lang, ..Tally::default() });
    let mut incoming = incoming.clone();
    let has_status = |a: &String| current.completed.contains_key(a) || current.set_aside.contains_key(a) || current.dropped.contains_key(a) || current.endless.contains(a);
    incoming.completed.retain(|a, _| current.completed.contains_key(a) || !has_status(a));
    incoming.set_aside.retain(|a, _| current.set_aside.contains_key(a) || !has_status(a));
    incoming.dropped.retain(|a, _| current.dropped.contains_key(a) || !has_status(a));
    incoming.endless.retain(|a| !has_status(a));
    incoming.finished_before_moth.retain(|a| !has_status(a));
    let incoming = &incoming;
    t.single(i18n_key("Weekly hours"), &mut p.hours_per_week, &d.hours_per_week, &incoming.hours_per_week);
    t.single(i18n_key("Goal"), &mut p.goal, &d.goal, &incoming.goal);
    t.single(i18n_key("Order"), &mut p.sort_order, &d.sort_order, &incoming.sort_order);
    t.single(i18n_key("Plan slots"), &mut p.plan_slots, &d.plan_slots, &incoming.plan_slots);
    t.single(i18n_key("Week start"), &mut p.week_start, &d.week_start, &incoming.week_start);
    t.list(&mut p.selected, &incoming.selected);
    t.list(&mut p.endless, &incoming.endless);
    t.list(&mut p.wishlist, &incoming.wishlist);
    t.list(&mut p.hidden, &incoming.hidden);
    t.list(&mut p.dismissed_gaps, &incoming.dismissed_gaps);
    t.list(&mut p.wishlist_alerts, &incoming.wishlist_alerts);
    t.list(&mut p.shelves, &incoming.shelves);
    for (appid, shelves) in &incoming.tags {
        t.list(p.tags.entry(appid.clone()).or_default(), shelves);
    }
    t.keyed(i18n_key("Finished date"), &mut p.completed, &incoming.completed);
    for appid in incoming.finished_before_moth.iter().filter(|a| !current.completed.contains_key(*a) && p.completed.contains_key(*a)) {
        if !p.finished_before_moth.contains(appid) {
            p.finished_before_moth.push(appid.clone());
        }
    }
    t.keyed(i18n_key("Manual length"), &mut p.manual_times, &incoming.manual_times);
    t.keyed(i18n_key("Set aside"), &mut p.set_aside, &incoming.set_aside);
    t.keyed(i18n_key("Worth noting"), &mut p.worth_noting, &incoming.worth_noting);
    t.keyed(i18n_key("Dropped"), &mut p.dropped, &incoming.dropped);
    t.keyed(i18n_key("Pinned Plan slots"), &mut p.plan_pins, &incoming.plan_pins);
    t.keyed(i18n_key("Finish-by date"), &mut p.plan_due, &incoming.plan_due);
    t.keyed(i18n_key("Finish-by release"), &mut p.plan_due_release, &incoming.plan_due_release);
    t.keyed(i18n_key("Goal"), &mut p.game_goals, &incoming.game_goals);
    t.keyed(i18n_key("Length that counts"), &mut p.length_choice, &incoming.length_choice);
    t.keyed(i18n_key("Saved view"), &mut p.saved_views, &incoming.saved_views);
    t.keyed(i18n_key("Night reminder"), &mut p.plan_reminders, &incoming.plan_reminders);
    t.keyed(i18n_key("Ownership"), &mut p.ownership, &incoming.ownership);
    t.keyed(i18n_key("Hours fix"), &mut p.hour_fixes, &incoming.hour_fixes);
    t.keyed(i18n_key("Ignored store hours"), &mut p.recon_ignored, &incoming.recon_ignored);
    t.keyed(i18n_key("Game or not"), &mut p.kind_choice, &incoming.kind_choice);
    let imported: Vec<(String, String)> = incoming.wishlist_origin.iter().filter(|(a, _)| p.wishlist.contains(a) && !current.wishlist.contains(a)).map(|(a, o)| (a.clone(), o.clone())).collect();
    p.wishlist_origin.extend(imported);
    for (appid, day) in incoming.wishlist_added.iter().filter(|(a, d)| p.wishlist.contains(a) && crate::wishlist_import::is_day(d)) {
        match p.wishlist_added.get(appid) {
            Some(have) if have <= day => {}
            _ => {
                p.wishlist_added.insert(appid.clone(), day.clone());
            }
        }
    }
    t.list(&mut p.dismissed_wishlist_import, &incoming.dismissed_wishlist_import);
    PrefsMerge { prefs: p, added: t.added, conflicts: t.conflicts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_merge_adds_missing_keeps_conflicts_and_fills_default_scalars() {
        let mut cur = Prefs::default();
        cur.completed.insert("1".into(), "2026-01-01".into());
        cur.hidden.push("h1".into());
        cur.goal = "full".into();
        let mut inc = Prefs::default();
        inc.completed.insert("1".into(), "2026-02-02".into());
        inc.completed.insert("2".into(), "2026-03-03".into());
        inc.hidden = vec!["h1".into(), "h2".into()];
        inc.goal = "extra".into();
        inc.hours_per_week = 9.0;
        inc.tags.insert("1".into(), vec!["Cozy".into()]);
        let m = merge_prefs(&cur, &inc);
        assert_eq!(m.prefs.completed["1"], "2026-01-01");
        assert_eq!(m.prefs.completed["2"], "2026-03-03");
        assert_eq!(m.prefs.hidden, vec!["h1", "h2"]);
        assert_eq!((m.prefs.goal.as_str(), m.prefs.hours_per_week), ("full", 9.0));
        assert_eq!(m.prefs.tags["1"], vec!["Cozy"]);
        assert_eq!(m.conflicts.len(), 2, "{:?}", m.conflicts);
        assert_eq!(merge_prefs(&m.prefs, &inc).added, 0);
    }

    #[test]
    fn a_game_you_already_have_a_status_for_takes_no_other_status_from_the_backup() {
        let mut cur = Prefs::default();
        cur.completed.insert("1".into(), "2026-01-01".into());
        let mut inc = Prefs::default();
        inc.dropped.insert("1".into(), "2025-01-01".into());
        inc.dropped.insert("2".into(), "2025-01-01".into());
        let m = merge_prefs(&cur, &inc);
        assert!(!m.prefs.dropped.contains_key("1"));
        assert!(m.prefs.dropped.contains_key("2"));
    }

    #[test]
    fn the_before_moth_flag_comes_with_a_finish_the_merge_adds_and_never_changes_one_you_have() {
        let mut cur = Prefs::default();
        cur.completed.insert("1".into(), "2026-01-01".into());
        let mut inc = Prefs::default();
        inc.completed.insert("1".into(), "2020-02-02".into());
        inc.completed.insert("2".into(), "2019-03-03".into());
        inc.finished_before_moth = vec!["1".into(), "2".into(), "3".into()];
        let m = merge_prefs(&cur, &inc);
        assert_eq!(m.prefs.finished_before_moth, ["2"]);
        let (clean, _) = sanitise_prefs(&inc);
        assert_eq!(clean.finished_before_moth, ["1", "2"], "a flag without a finish is dropped");
    }

    #[test]
    fn a_restore_keeps_a_hand_added_entry_manual_and_drops_sources_without_an_entry() {
        let cur = Prefs { wishlist: vec!["gog:5".into()], ..Prefs::default() };
        let mut inc = Prefs {
            wishlist: vec!["gog:5".into(), "gog:6".into()],
            wishlist_origin: [("gog:5", "gog"), ("gog:6", "gog")].iter().map(|(a, o)| (a.to_string(), o.to_string())).collect(),
            ..Prefs::default()
        };
        let m = merge_prefs(&cur, &inc);
        assert_eq!(m.prefs.wishlist_origin.keys().collect::<Vec<_>>(), ["gog:6"]);
        inc.wishlist_origin.insert("gog:7".into(), "gog".into());
        inc.wishlist_origin.insert("gog:6".into(), "nowhere".into());
        let (clean, _) = sanitise_prefs(&inc);
        assert!(clean.wishlist_origin.is_empty() || clean.wishlist_origin.keys().all(|k| k == "gog:5"));
        assert!(!clean.wishlist_origin.contains_key("gog:7") && !clean.wishlist_origin.contains_key("gog:6"));
    }

    #[test]
    fn a_merge_keeps_the_earlier_wishlist_day_and_a_game_that_left_the_wishlist_loses_its_day() {
        let cur = Prefs { wishlist: vec!["1".into(), "2".into()], wishlist_added: [("1", "2026-03-05"), ("2", "2026-01-01")].iter().map(|(a, d)| (a.to_string(), d.to_string())).collect(), ..Prefs::default() };
        let inc = Prefs {
            wishlist: vec!["1".into(), "2".into(), "3".into(), "4".into()],
            wishlist_added: [("1", "2026-02-01"), ("2", "2026-06-01"), ("3", "2026-04-04"), ("4", "not a day")].iter().map(|(a, d)| (a.to_string(), d.to_string())).collect(),
            ..Prefs::default()
        };
        let m = merge_prefs(&cur, &inc);
        let day = |a: &str| m.prefs.wishlist_added.get(a).map(String::as_str);
        assert_eq!((day("1"), day("2"), day("3"), day("4")), (Some("2026-02-01"), Some("2026-01-01"), Some("2026-04-04"), None));
        let mut left = inc.clone();
        left.wishlist = vec!["1".into()];
        let (clean, _) = sanitise_prefs(&left);
        assert_eq!(clean.wishlist_added.keys().collect::<Vec<_>>(), ["1"]);
    }

    #[test]
    fn restored_numbers_are_clamped_and_unusable_ones_dropped() {
        let mut inc = Prefs { hours_per_week: 1e9, ..Default::default() };
        inc.hour_fixes.insert("a".into(), f64::NAN);
        let (p, bad) = sanitise_prefs(&inc);
        assert_eq!(p.hours_per_week, crate::onboarding::GOAL_MAX as f64);
        assert!(p.hour_fixes.is_empty() && bad.len() == 1);
        inc.hours_per_week = f64::NAN;
        assert_eq!(sanitise_prefs(&inc).0.hours_per_week, Prefs::default().hours_per_week);
    }

    #[test]
    fn a_backup_cannot_bring_in_bad_shelves_or_game_ids_holding_the_key_separator() {
        let mut inc = Prefs { shelves: vec!["Cozy".into(), "  ".into(), "x".repeat(61), "bad\u{1f}name".into(), " Cozy ".into(), "Co-op".into()], ..Prefs::default() };
        inc.tags.insert("1".into(), vec!["Cozy".into(), "tab\there".into()]);
        inc.tags.insert("a\u{1f}b".into(), vec!["Cozy".into()]);
        inc.completed.insert("2\u{1f}x".into(), "2026-01-01".into());
        inc.completed.insert("3".into(), "2026-01-01".into());
        inc.hidden = vec!["h\u{1f}".into(), "h2".into()];
        let (clean, bad) = sanitise_prefs(&inc);
        assert_eq!(clean.shelves, ["Cozy", "Co-op"]);
        assert_eq!(clean.tags.keys().collect::<Vec<_>>(), ["1"]);
        assert_eq!(clean.tags["1"], ["Cozy"]);
        assert_eq!(clean.completed.keys().collect::<Vec<_>>(), ["3"]);
        assert_eq!(clean.hidden, ["h2"]);
        assert_eq!(bad.len(), 2, "{bad:?}");
    }

    #[test]
    fn no_keyed_field_keeps_a_key_holding_the_separator() {
        let bad = || "k\u{1f}x".to_string();
        let mut inc = Prefs::default();
        inc.completed.insert(bad(), "2026-01-01".into());
        inc.manual_times.insert(bad(), 1.0);
        inc.tags.insert(bad(), vec!["Cozy".into()]);
        inc.set_aside.insert(bad(), "2026-01-01".into());
        inc.worth_noting.insert(bad(), "n".into());
        inc.dropped.insert(bad(), "2026-01-01".into());
        inc.plan_pins.insert(bad(), 1);
        inc.plan_due.insert(bad(), "2026-01-01".into());
        inc.plan_reminders.insert(bad(), "a".into());
        inc.plan_reminders.insert("2026-01-02".into(), bad());
        inc.ownership.insert(bad(), "owned".into());
        inc.hour_fixes.insert(bad(), 1.0);
        inc.recon_ignored.insert(bad(), 1);
        inc.kind_choice.insert(bad(), "game".into());
        inc.wishlist_origin.insert(bad(), "steam".into());
        inc.wishlist_added.insert(bad(), "2026-01-01".into());
        inc.selected = vec![bad()];
        inc.finished_before_moth = vec![bad()];
        inc.endless = vec![bad()];
        inc.dismissed_gaps = vec![bad()];
        inc.wishlist = vec![bad()];
        inc.hidden = vec![bad()];
        inc.wishlist_alerts = vec![bad()];
        inc.dismissed_wishlist_import = vec![bad()];
        let (clean, _) = sanitise_prefs(&inc);
        let json = serde_json::to_string(&clean).unwrap();
        assert!(!json.contains("\\u001f") && !json.contains(KEY_SEPARATOR), "{json}");
    }

    #[test]
    fn a_german_reader_gets_the_conflicts_in_german() {
        let mut mine = Prefs { hours_per_week: 31.0, ..Prefs::default() };
        mine.completed.insert("7".into(), "2026-01-02".into());
        let mut theirs = Prefs { hours_per_week: 33.0, ..Prefs::default() };
        theirs.completed.insert("7".into(), "2026-03-04".into());
        let merged = merge_prefs_in(Lang::German, &mine, &theirs);
        assert_eq!(merged.conflicts.len(), 2);
        assert!(merged.conflicts.iter().all(|c| !c.contains("the backup had")), "{:?}", merged.conflicts);
    }
}
