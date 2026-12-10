//! Library and game-card changes as plain edits to `Prefs`: no database, no
//! clock (dates are arguments). A game is a group of copies; flags are read
//! from every copy and written to all of them, except the ones keyed by the
//! game as a whole (pin, finish-by, ownership, hour fix, Up next), which live
//! on the group's first copy.

use serde::Deserialize;

use crate::game_card::HideReason;
use crate::game_kind::Choice;
use crate::status::Status;

use crate::prefs::{Prefs, MAX_PLAN_LANES, OWNERSHIP_KINDS};

pub type Members<'a> = &'a [String];

fn without(list: &mut Vec<String>, members: Members) {
    list.retain(|a| !members.contains(a));
}

fn clear_status(prefs: &mut Prefs, members: Members) {
    without(&mut prefs.finished_before_moth, members);
    for m in members {
        prefs.completed.remove(m);
        prefs.set_aside.remove(m);
        prefs.dropped.remove(m);
    }
    without(&mut prefs.endless, members);
}

/// Playing and Never played just clear what was set; the game's own hours
/// decide which of the two it reads as.
pub fn set_status(prefs: &mut Prefs, members: Members, status: Status, today: &str) {
    let kept_dates: Vec<(String, String)> = members.iter().filter_map(|m| prefs.completed.get(m).map(|d| (m.clone(), d.clone()))).collect();
    let kept_before: Vec<String> = members.iter().filter(|m| prefs.finished_before_moth.contains(m)).cloned().collect();
    clear_status(prefs, members);
    let leaves_queue = matches!(status, Status::Finished | Status::Aside | Status::Dropped);
    for m in members {
        match status {
            Status::Endless => prefs.endless.push(m.clone()),
            Status::Finished => {
                let date = kept_dates.iter().find(|(k, _)| k == m).map_or(today, |(_, d)| d.as_str());
                prefs.completed.insert(m.clone(), date.to_string());
                if kept_before.contains(m) {
                    prefs.finished_before_moth.push(m.clone());
                }
            }
            Status::Aside => {
                prefs.set_aside.insert(m.clone(), today.to_string());
            }
            Status::Dropped => {
                prefs.dropped.insert(m.clone(), today.to_string());
            }
            _ => {}
        }
    }
    if leaves_queue {
        without(&mut prefs.selected, members);
    }
    prefs.endless.sort();
}

/// Whether a finished game's finish predates Moth. Does nothing for a game that isn't finished.
pub fn set_finished_before_moth(prefs: &mut Prefs, members: Members, on: bool) {
    without(&mut prefs.finished_before_moth, members);
    if on {
        let finished: Vec<String> = members.iter().filter(|m| prefs.completed.contains_key(*m)).cloned().collect();
        prefs.finished_before_moth.extend(finished);
    }
    prefs.finished_before_moth.sort();
}

/// Adds the game to the end of Up next and clears what had taken it out.
pub fn up_next_add(prefs: &mut Prefs, members: Members) {
    let Some(primary) = members.first() else { return };
    if !prefs.selected.iter().any(|a| members.contains(a)) {
        prefs.selected.push(primary.clone());
    }
    for m in members {
        prefs.set_aside.remove(m);
        prefs.dropped.remove(m);
        prefs.completed.remove(m);
    }
    without(&mut prefs.finished_before_moth, members);
}

pub fn up_next_remove(prefs: &mut Prefs, members: Members) {
    without(&mut prefs.selected, members);
}

/// A game that is not in Up next yet joins it (clearing what had taken it out) and goes first.
pub fn move_to_front(prefs: &mut Prefs, members: Members) {
    up_next_add(prefs, members);
    let (mut queued, rest): (Vec<String>, Vec<String>) = std::mem::take(&mut prefs.selected).into_iter().partition(|a| members.contains(a));
    queued.extend(rest);
    prefs.selected = queued;
}

pub fn set_release_alert(prefs: &mut Prefs, members: Members, on: bool) {
    without(&mut prefs.wishlist_alerts, members);
    if on {
        prefs.wishlist_alerts.extend(members.iter().take(1).cloned());
    }
}

pub fn set_hidden(prefs: &mut Prefs, members: Members, on: bool) {
    without(&mut prefs.hidden, members);
    if on {
        prefs.hidden.extend(members.iter().cloned());
    }
}

/// The person's call on whether this is a game; `None` hands the decision back to Moth.
pub fn set_kind_choice(prefs: &mut Prefs, members: Members, choice: Option<Choice>) {
    for m in members {
        prefs.kind_choice.remove(m);
        if let Some(c) = choice {
            prefs.kind_choice.insert(m.clone(), c.key().to_string());
        }
    }
}

pub fn held<'a, V>(map: &'a std::collections::HashMap<String, V>, members: &[String]) -> Option<&'a V> {
    members.iter().find_map(|m| map.get(m))
}

pub fn pin_of(prefs: &Prefs, members: &[String]) -> Option<usize> {
    held(&prefs.plan_pins, members).and_then(|l| usize::try_from(*l).ok())
}

pub fn due_of(prefs: &Prefs, members: &[String]) -> Option<chrono::NaiveDate> {
    held(&prefs.plan_due, members).and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
}

/// `lane` is 0-based; `None` goes back to Auto.
pub fn set_pin(prefs: &mut Prefs, members: Members, lane: Option<i64>) -> Result<(), String> {
    if let Some(l) = lane.filter(|l| !(0..MAX_PLAN_LANES).contains(l)) {
        return Err(format!("lane {l} is outside 0..{MAX_PLAN_LANES}"));
    }
    for m in members {
        prefs.plan_pins.remove(m);
    }
    if let (Some(primary), Some(l)) = (members.first(), lane) {
        prefs.plan_pins.insert(primary.clone(), l);
    }
    Ok(())
}

/// The longest main-story time that can be typed, in hours.
pub const MAX_MAIN_HOURS: f64 = 10_000.0;

/// The main-story time the person typed, kept on the primary copy (`Prefs::manual_times`, synced). It
/// wins over HowLongToBeat and IGDB.
pub fn set_main_time(prefs: &mut Prefs, members: Members, hours: f64) -> Result<(), String> {
    if !(hours.is_finite() && hours > 0.0 && hours <= MAX_MAIN_HOURS) {
        return Err(format!("a main story time is more than 0 and at most {MAX_MAIN_HOURS} hours"));
    }
    for m in members {
        prefs.manual_times.remove(m);
    }
    if let Some(primary) = members.first() {
        prefs.manual_times.insert(primary.clone(), crate::numeric::round(hours, 2));
    }
    Ok(())
}

/// The HowLongToBeat length this game's estimate counts, kept on the primary copy (`Prefs::length_choice`,
/// synced). The main story is the default and stores nothing.
pub fn set_length_choice(prefs: &mut Prefs, members: Members, length: crate::goal::Length) {
    for m in members {
        prefs.length_choice.remove(m);
    }
    if let (Some(primary), true) = (members.first(), length != crate::goal::Length::Main) {
        prefs.length_choice.insert(primary.clone(), length.key().to_string());
    }
}

/// The length chosen for a game, the main story when none was.
pub fn length_choice(prefs: &Prefs, appid: &str) -> crate::goal::Length {
    prefs.length_choice.get(appid).and_then(|k| crate::goal::Length::from_key(k)).unwrap_or_default()
}

pub fn set_due(prefs: &mut Prefs, members: Members, due: Option<&str>) -> Result<(), String> {
    if let Some(d) = due {
        chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| format!("not a date: {d}"))?;
    }
    for m in members {
        prefs.plan_due.remove(m);
        prefs.plan_due_release.remove(m);
        if due.is_none() {
            prefs.game_goals.remove(m);
        }
    }
    if let (Some(primary), Some(d)) = (members.first(), due) {
        prefs.plan_due.insert(primary.clone(), d.to_string());
    }
    Ok(())
}

/// Sets how a game's goal is raced. The run starts `today` for a new goal or when the mode changes, and keeps
/// its start otherwise. The date is set separately, through `set_due`.
pub fn set_goal(prefs: &mut Prefs, members: Members, mode: crate::goal::Mode, length: crate::goal::Length, today: chrono::NaiveDate) -> Result<(), String> {
    let primary = members.first().ok_or("no such game")?;
    let kept = held(&prefs.game_goals, members).and_then(|b| crate::goal::GameGoal::from_body(b)).filter(|g| g.mode == mode).map(|g| g.start_day);
    let goal = crate::goal::GameGoal { mode, length, start_day: kept.unwrap_or(today) };
    for m in members {
        prefs.game_goals.remove(m);
    }
    prefs.game_goals.insert(primary.clone(), goal.to_body());
    Ok(())
}

/// Ownership of one copy; Digital is the default and is stored as no row.
pub fn set_copy_ownership(prefs: &mut Prefs, members: Members, copy_appid: &str, kind: &str) -> Result<(), String> {
    if !OWNERSHIP_KINDS.contains(&kind) {
        return Err(format!("ownership must be one of {OWNERSHIP_KINDS:?}"));
    }
    if !members.iter().any(|m| m == copy_appid) {
        return Err(format!("{copy_appid} is not one of this game's copies"));
    }
    prefs.ownership.remove(copy_appid);
    if kind != "digital" {
        prefs.ownership.insert(copy_appid.to_string(), kind.to_string());
    }
    Ok(())
}

/// "Hide from library": `NotAGame` is the person's kind call (out of the statistics too);
/// `DontWant` only keeps the game out of the grid. One reason at a time.
pub fn hide(prefs: &mut Prefs, members: Members, reason: HideReason) {
    match reason {
        HideReason::NotAGame => {
            set_hidden(prefs, members, false);
            set_kind_choice(prefs, members, Some(Choice::NotGame));
        }
        HideReason::DontWant => {
            for m in members {
                if prefs.kind_choice.get(m).is_some_and(|c| c == Choice::NotGame.key()) {
                    prefs.kind_choice.remove(m);
                }
            }
            set_hidden(prefs, members, true);
        }
    }
}

/// Puts a hidden game back; `not_game` is whether the game is currently left out as a not-game,
/// which is answered with an explicit "this is a game".
pub fn show_again(prefs: &mut Prefs, members: Members, not_game: bool) {
    set_hidden(prefs, members, false);
    if not_game {
        set_kind_choice(prefs, members, Some(Choice::Game));
    }
}

pub const MAX_SHELF_NAME_CHARS: usize = 60;

pub fn create_shelf(prefs: &mut Prefs, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a shelf needs a name".to_string());
    }
    if name.chars().count() > MAX_SHELF_NAME_CHARS {
        return Err(format!("a shelf name is at most {MAX_SHELF_NAME_CHARS} characters"));
    }
    if name.chars().any(char::is_control) {
        return Err("a shelf name cannot hold control characters".to_string());
    }
    if prefs.shelves.iter().any(|s| s == name) {
        return Err(format!("there is already a shelf called {name}"));
    }
    prefs.shelves.push(name.to_string());
    Ok(name.to_string())
}

pub fn delete_shelf(prefs: &mut Prefs, name: &str) {
    prefs.shelves.retain(|s| s != name);
    for shelves in prefs.tags.values_mut() {
        shelves.retain(|s| s != name);
    }
    prefs.tags.retain(|_, s| !s.is_empty());
}

pub fn shelf_add(prefs: &mut Prefs, name: &str, members: Members) -> Result<(), String> {
    if !prefs.shelves.iter().any(|s| s == name) {
        return Err(format!("no shelf called {name}"));
    }
    for m in members {
        let on = prefs.tags.entry(m.clone()).or_default();
        if !on.iter().any(|s| s == name) {
            on.push(name.to_string());
        }
    }
    Ok(())
}

pub fn shelf_remove(prefs: &mut Prefs, name: &str, members: Members) {
    for m in members {
        if let Some(on) = prefs.tags.get_mut(m) {
            on.retain(|s| s != name);
        }
    }
    prefs.tags.retain(|_, s| !s.is_empty());
}

/// How the card's "Fix total hours" stepper changes the total.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoursFix {
    /// Add (or take off, when negative) this many hours.
    Step { hours: f64 },
    /// The total as it should read, live session included.
    Total { hours: f64 },
    /// Back to what Moth tracked.
    UseTracked,
}

const FIX_EPSILON: f64 = 0.01;

/// `tracked` is the game's hours before any fix (primary copy's own, which is
/// what the fix is keyed to); `others` the other copies' hours and `live` the
/// running session, both of which a total includes but a fix doesn't touch. Back to tracked also clears a fix
/// left on another copy (one that joined later); a step or total changes only the first copy's.
pub fn fix_hours(prefs: &mut Prefs, members: Members, change: &HoursFix, tracked: f64, others: f64, live: f64) -> Result<(), String> {
    let Some(primary) = members.first() else { return Ok(()) };
    let current = prefs.hour_fixes.get(primary).copied().unwrap_or(0.0);
    let wanted = match change {
        HoursFix::Step { hours } => current + hours,
        HoursFix::Total { hours } => hours - live - others - tracked,
        HoursFix::UseTracked => 0.0,
    };
    if !wanted.is_finite() {
        return Err("hours must be a number".to_string());
    }
    if matches!(change, HoursFix::UseTracked) {
        for m in members.iter().skip(1) {
            prefs.hour_fixes.remove(m);
        }
    }
    let fix = (wanted.max(-tracked) * 100.0).round() / 100.0;
    if fix.abs() < FIX_EPSILON {
        prefs.hour_fixes.remove(primary);
    } else {
        prefs.hour_fixes.insert(primary.clone(), fix);
    }
    Ok(())
}

pub fn ignore_store_hours(prefs: &mut Prefs, appid: &str, store: &str, store_minutes: i64) {
    prefs.recon_ignored.insert(crate::recon::ignore_key(appid, store), store_minutes);
}

/// "Keep Moth's hours": Moth counts more than the store, and that excess stays quiet until it grows.
pub fn keep_moths_excess(prefs: &mut Prefs, appid: &str, store: &str, excess_hours: f64) {
    prefs.recon_ignored.insert(crate::recon::excess_ignore_key(appid, store), (excess_hours * 60.0).round() as i64);
}

#[cfg(test)]
mod goal_tests {
    use super::*;
    use crate::goal::{Length, Mode};

    fn day(s: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_goal_keeps_its_start_unless_the_mode_changes_and_clearing_the_date_clears_it() {
        let mut p = Prefs::default();
        let members = vec!["1".to_string(), "2".to_string()];
        set_goal(&mut p, &members, Mode::NewRun, Length::Main, day("2026-11-01")).unwrap();
        set_goal(&mut p, &members, Mode::NewRun, Length::Extras, day("2026-11-09")).unwrap();
        let g = crate::goal::GameGoal::from_body(&p.game_goals["1"]).unwrap();
        assert_eq!((g.length, g.start_day), (Length::Extras, day("2026-11-01")));
        set_goal(&mut p, &members, Mode::FinishRun, Length::Extras, day("2026-11-09")).unwrap();
        assert_eq!(crate::goal::GameGoal::from_body(&p.game_goals["1"]).unwrap().start_day, day("2026-11-09"));
        set_due(&mut p, &members, Some("2026-12-01")).unwrap();
        assert!(p.game_goals.contains_key("1"));
        set_due(&mut p, &members, None).unwrap();
        assert!(p.game_goals.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn use_tracked_clears_a_fix_left_on_another_copy_and_a_step_leaves_it() {
        let mut p = Prefs::default();
        p.hour_fixes.insert("gog:9".into(), -15.0);
        fix_hours(&mut p, &ids(&["10", "gog:9"]), &HoursFix::Step { hours: 1.0 }, 2.0, 5.0, 0.0).unwrap();
        assert_eq!(p.hour_fixes.get("gog:9"), Some(&-15.0));
        assert_eq!(p.hour_fixes.get("10"), Some(&1.0));
        fix_hours(&mut p, &ids(&["10", "gog:9"]), &HoursFix::UseTracked, 2.0, 5.0, 0.0).unwrap();
        assert!(p.hour_fixes.is_empty());
    }

    #[test]
    fn a_typed_main_time_sits_on_the_primary_copy_and_must_be_a_real_length() {
        let mut p = Prefs::default();
        p.manual_times.insert("gog:9".into(), 3.0);
        set_main_time(&mut p, &ids(&["10", "gog:9"]), 12.345).unwrap();
        assert_eq!(p.manual_times.len(), 1);
        assert_eq!(p.manual_times.get("10"), Some(&12.35));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, MAX_MAIN_HOURS + 1.0] {
            assert!(set_main_time(&mut p, &ids(&["10"]), bad).is_err(), "{bad}");
        }
        assert_eq!(p.manual_times.get("10"), Some(&12.35), "a refused time changes nothing");
    }

    #[test]
    fn finishing_an_already_finished_game_keeps_its_date() {
        let mut p = Prefs::default();
        p.completed.insert("a".into(), "2024-01-02".into());
        set_status(&mut p, &ids(&["a", "b"]), Status::Finished, "2026-10-14");
        assert_eq!(p.completed["a"], "2024-01-02");
        assert_eq!(p.completed["b"], "2026-10-14");
    }

    #[test]
    fn the_before_moth_flag_follows_the_finish_and_goes_when_it_goes() {
        let mut p = Prefs::default();
        let game = ids(&["a", "g"]);
        set_finished_before_moth(&mut p, &game, true);
        assert!(p.finished_before_moth.is_empty(), "an unfinished game can't carry the flag");
        set_status(&mut p, &game, Status::Finished, "2026-10-14");
        set_finished_before_moth(&mut p, &game, true);
        assert_eq!(p.finished_before_moth, game);
        set_status(&mut p, &game, Status::Finished, "2026-10-15");
        assert_eq!(p.finished_before_moth, game, "finishing again keeps the flag");
        set_finished_before_moth(&mut p, &game, false);
        assert!(p.finished_before_moth.is_empty() && p.completed.len() == 2);
        set_finished_before_moth(&mut p, &game, true);
        set_status(&mut p, &game, Status::Aside, "2026-10-15");
        assert!(p.finished_before_moth.is_empty() && p.completed.is_empty());
        set_status(&mut p, &game, Status::Finished, "2026-10-16");
        set_finished_before_moth(&mut p, &game, true);
        up_next_add(&mut p, &game);
        assert!(p.finished_before_moth.is_empty());
    }

    #[test]
    fn shelf_names_are_trimmed_and_capped_at_sixty() {
        let mut p = Prefs::default();
        assert_eq!(create_shelf(&mut p, "  Couch  ").unwrap(), "Couch");
        assert!(create_shelf(&mut p, &"x".repeat(61)).is_err());
        assert!(create_shelf(&mut p, &"x".repeat(60)).is_ok());
    }

    #[test]
    fn finishing_sets_every_copy_and_leaves_up_next_dropping_clears_the_rest() {
        let mut p = Prefs { selected: ids(&["a", "x", "g"]), ..Prefs::default() };
        let game = ids(&["a", "g"]);
        set_status(&mut p, &game, Status::Finished, "2026-10-14");
        assert_eq!(p.completed.len(), 2);
        assert_eq!(p.selected, ids(&["x"]));
        set_status(&mut p, &game, Status::Dropped, "2026-10-15");
        assert!(p.completed.is_empty() && p.dropped.len() == 2);
        set_status(&mut p, &game, Status::Endless, "2026-10-15");
        assert!(p.dropped.is_empty());
        assert_eq!(p.endless, ids(&["a", "g"]));
        set_status(&mut p, &game, Status::Playing, "2026-10-15");
        assert!(p.endless.is_empty());
    }

    #[test]
    fn set_aside_leaves_up_next_and_adding_back_clears_it() {
        let mut p = Prefs { selected: ids(&["a"]), ..Prefs::default() };
        let game = ids(&["a"]);
        set_status(&mut p, &game, Status::Aside, "2026-10-14");
        assert!(p.selected.is_empty() && p.set_aside.contains_key("a"));
        up_next_add(&mut p, &game);
        up_next_add(&mut p, &game);
        assert_eq!(p.selected, ids(&["a"]));
        assert!(p.set_aside.is_empty());
    }

    #[test]
    fn up_next_uses_the_first_copy_and_removal_takes_all() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        up_next_add(&mut p, &game);
        assert_eq!(p.selected, ids(&["1"]));
        p.selected.push("gog:1".into());
        up_next_remove(&mut p, &game);
        assert!(p.selected.is_empty());
        p.selected = ids(&["b", "gog:1", "c"]);
        move_to_front(&mut p, &game);
        assert_eq!(p.selected, ids(&["gog:1", "b", "c"]));
    }

    #[test]
    fn a_pin_date_or_goal_held_by_any_copy_belongs_to_the_game_and_keeps_its_run() {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let game = ids(&["1", "gog:1"]);
        let mut p = Prefs::default();
        p.plan_pins.insert("gog:1".into(), 1);
        p.plan_due.insert("gog:1".into(), "2026-12-25".into());
        assert_eq!((pin_of(&p, &game), due_of(&p, &game)), (Some(1), Some(day(25))));
        assert!(crate::goal::goal_of(&p, &game, day(1)).is_some());
        set_goal(&mut p, &ids(&["gog:1"]), crate::goal::Mode::NewRun, crate::goal::Length::Main, day(2)).unwrap();
        set_goal(&mut p, &game, crate::goal::Mode::NewRun, crate::goal::Length::Extras, day(9)).unwrap();
        assert_eq!(crate::goal::goal_of(&p, &game, day(9)).unwrap().start_day, day(2));
        assert_eq!(p.game_goals.keys().collect::<Vec<_>>(), ["1"]);
    }

    #[test]
    fn pins_and_due_dates_validate_and_clear() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        p.plan_pins.insert("gog:1".into(), 0);
        set_pin(&mut p, &game, Some(1)).unwrap();
        assert_eq!(p.plan_pins.len(), 1);
        assert_eq!(p.plan_pins["1"], 1);
        assert!(set_pin(&mut p, &game, Some(9)).is_err());
        set_pin(&mut p, &game, None).unwrap();
        assert!(p.plan_pins.is_empty());
        assert!(set_due(&mut p, &game, Some("soon")).is_err());
        set_due(&mut p, &game, Some("2026-12-25")).unwrap();
        assert_eq!(p.plan_due["1"], "2026-12-25");
        set_due(&mut p, &game, None).unwrap();
        assert!(p.plan_due.is_empty());
    }

    #[test]
    fn ownership_only_takes_the_known_kinds() {
        let mut p = Prefs::default();
        set_copy_ownership(&mut p, &ids(&["1"]), "1", "game_pass").unwrap();
        assert_eq!(p.ownership["1"], "game_pass");
        assert!(set_copy_ownership(&mut p, &ids(&["1"]), "1", "stolen").is_err());
    }

    #[test]
    fn shelves_are_created_filled_emptied_and_deleted() {
        let mut p = Prefs::default();
        assert!(create_shelf(&mut p, "  ").is_err());
        create_shelf(&mut p, "Couch").unwrap();
        assert!(create_shelf(&mut p, "Couch").is_err());
        shelf_add(&mut p, "Couch", &ids(&["1", "gog:1"])).unwrap();
        shelf_add(&mut p, "Couch", &ids(&["1"])).unwrap();
        assert_eq!(p.tags["1"], ids(&["Couch"]));
        assert!(shelf_add(&mut p, "Nope", &ids(&["1"])).is_err());
        shelf_remove(&mut p, "Couch", &ids(&["1", "gog:1"]));
        assert!(p.tags.is_empty() && p.shelves == ids(&["Couch"]));
        shelf_add(&mut p, "Couch", &ids(&["1"])).unwrap();
        delete_shelf(&mut p, "Couch");
        assert!(p.tags.is_empty() && p.shelves.is_empty());
    }

    #[test]
    fn hour_fixes_step_set_total_and_reset() {
        let mut p = Prefs::default();
        let game = ids(&["1"]);
        fix_hours(&mut p, &game, &HoursFix::Step { hours: 0.5 }, 10.0, 0.0, 0.0).unwrap();
        assert_eq!(p.hour_fixes["1"], 0.5);
        fix_hours(&mut p, &game, &HoursFix::Total { hours: 12.0 }, 10.0, 0.0, 1.5).unwrap();
        assert_eq!(p.hour_fixes["1"], 0.5);
        fix_hours(&mut p, &game, &HoursFix::Step { hours: -100.0 }, 10.0, 0.0, 0.0).unwrap();
        assert_eq!(p.hour_fixes["1"], -10.0);
        fix_hours(&mut p, &game, &HoursFix::UseTracked, 10.0, 0.0, 0.0).unwrap();
        assert!(p.hour_fixes.is_empty());
        assert!(fix_hours(&mut p, &game, &HoursFix::Total { hours: f64::NAN }, 1.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn store_check_ignore_records_the_store_value() {
        let mut p = Prefs::default();
        ignore_store_hours(&mut p, "gog:1", "GOG", 720);
        assert_eq!(p.recon_ignored["gog:1:GOG"], 720);
        assert!(p.hour_fixes.is_empty());
    }

    #[test]
    fn a_length_choice_lives_on_the_primary_copy_and_the_main_story_stores_nothing() {
        use crate::goal::Length;
        let mut p = Prefs::default();
        let game = ["1".to_string(), "gog:2".to_string()];
        assert_eq!(length_choice(&p, "1"), Length::Main);
        set_length_choice(&mut p, &game, Length::Extras);
        assert_eq!((p.length_choice.len(), length_choice(&p, "1"), length_choice(&p, "gog:2")), (1, Length::Extras, Length::Main));
        set_length_choice(&mut p, &game, Length::Complete);
        assert_eq!(p.length_choice["1"], "complete");
        set_length_choice(&mut p, &game, Length::Main);
        assert!(p.length_choice.is_empty());
        p.length_choice.insert("1".into(), "sideways".into());
        assert_eq!(length_choice(&p, "1"), Length::Main, "an unknown stored value reads as the main story");
    }

    #[test]
    fn a_kind_choice_covers_every_copy_and_can_be_handed_back() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        set_kind_choice(&mut p, &game, Some(Choice::NotGame));
        assert_eq!(p.kind_choice.len(), 2);
        set_kind_choice(&mut p, &game, Some(Choice::Game));
        assert!(p.kind_choice.values().all(|v| v == "game"));
        set_kind_choice(&mut p, &game, None);
        assert!(p.kind_choice.is_empty());
    }

    #[test]
    fn release_alert_and_hide_follow_the_whole_game() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        set_hidden(&mut p, &game, true);
        assert_eq!(p.hidden.len(), 2);
        set_hidden(&mut p, &game, false);
        assert!(p.hidden.is_empty());
        set_release_alert(&mut p, &game, true);
        set_release_alert(&mut p, &game, true);
        assert_eq!(p.wishlist_alerts, ids(&["1"]));
        set_release_alert(&mut p, &game, false);
        assert!(p.wishlist_alerts.is_empty());
    }

    #[test]
    fn moving_a_game_that_is_not_in_up_next_to_the_front_queues_it_and_clears_what_hid_it() {
        let mut p = Prefs { selected: ids(&["x"]), ..Prefs::default() };
        p.completed.insert("a".into(), "2026-01-01".into());
        p.dropped.insert("a".into(), "2026-01-01".into());
        p.set_aside.insert("a".into(), "2026-01-01".into());
        p.finished_before_moth = ids(&["a"]);
        move_to_front(&mut p, &ids(&["a"]));
        assert_eq!(p.selected, ids(&["a", "x"]));
        assert!(p.completed.is_empty() && p.dropped.is_empty() && p.set_aside.is_empty() && p.finished_before_moth.is_empty());
    }

    #[test]
    fn moving_to_front_keeps_the_queued_copy_with_its_pin_and_date() {
        let mut p = Prefs { selected: ids(&["x", "gog:1"]), ..Prefs::default() };
        p.plan_pins.insert("gog:1".into(), 1);
        p.plan_due.insert("gog:1".into(), "2027-01-05".into());
        move_to_front(&mut p, &ids(&["1", "gog:1"]));
        assert_eq!(p.selected, ids(&["gog:1", "x"]));
        assert_eq!((p.plan_pins.get("gog:1"), p.plan_due.get("gog:1").map(String::as_str)), (Some(&1), Some("2027-01-05")));
        move_to_front(&mut p, &ids(&["2", "gog:2"]));
        assert_eq!(p.selected, ids(&["2", "gog:1", "x"]));
    }

    #[test]
    fn each_copy_keeps_its_own_ownership_and_digital_is_the_default() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        set_copy_ownership(&mut p, &game, "gog:1", "physical").unwrap();
        set_copy_ownership(&mut p, &game, "1", "game_pass").unwrap();
        assert_eq!((p.ownership["1"].as_str(), p.ownership["gog:1"].as_str()), ("game_pass", "physical"));
        set_copy_ownership(&mut p, &game, "gog:1", "digital").unwrap();
        assert!(!p.ownership.contains_key("gog:1"));
        assert!(set_copy_ownership(&mut p, &game, "gog:1", "stolen").is_err());
        assert!(set_copy_ownership(&mut p, &game, "epic:9", "borrowed").is_err(), "not a copy of this game");
        assert_eq!(p.ownership.len(), 1);
    }

    #[test]
    fn hiding_as_not_a_game_leaves_the_hidden_list_and_dont_want_leaves_the_kind_alone() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        hide(&mut p, &game, HideReason::DontWant);
        assert_eq!(p.hidden.len(), 2);
        assert!(p.kind_choice.is_empty(), "the hours still count");
        hide(&mut p, &game, HideReason::NotAGame);
        assert!(p.hidden.is_empty(), "one reason at a time");
        assert!(p.kind_choice.values().all(|v| v == "not_game") && p.kind_choice.len() == 2);
        hide(&mut p, &game, HideReason::DontWant);
        assert_eq!(p.hidden.len(), 2);
        assert!(p.kind_choice.is_empty(), "switching to dont_want hands the call back");
    }

    #[test]
    fn dont_want_keeps_an_explicit_game_choice() {
        let mut p = Prefs::default();
        let game = ids(&["1"]);
        set_kind_choice(&mut p, &game, Some(Choice::Game));
        hide(&mut p, &game, HideReason::DontWant);
        assert_eq!(p.kind_choice["1"], "game");
    }

    #[test]
    fn show_again_restores_either_kind_of_hiding() {
        let mut p = Prefs::default();
        let game = ids(&["1", "gog:1"]);
        hide(&mut p, &game, HideReason::DontWant);
        show_again(&mut p, &game, false);
        assert!(p.hidden.is_empty() && p.kind_choice.is_empty());
        hide(&mut p, &game, HideReason::NotAGame);
        show_again(&mut p, &game, true);
        assert!(p.kind_choice.values().all(|v| v == "game") && p.kind_choice.len() == 2);
        assert!(p.hidden.is_empty());
    }
}
