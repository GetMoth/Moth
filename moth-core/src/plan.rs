use chrono::{Datelike, Days, NaiveDate};

use crate::i18n::{tr_plural, tr_with, Lang};

/// Plans past a century are clamped; nothing further out can be drawn or dated.
pub const MAX_PLAN_DAYS: f64 = 36_500.0;
const MAX_WEEKLY_HOURS: f64 = 168.0 * 7.0;
pub const MAX_LANES: usize = 4;
pub const DEFAULT_LANES: usize = 2;

/// One game in Up next order (the live game first). Day values are offsets
/// from today; today is 0.
#[derive(Debug, Clone, Default)]
pub struct PlanGame {
    pub appid: String,
    /// Hours still to play, already floored at half an hour by the caller
    /// (v20: `max(.5, estimate - played)`); `None` means no estimate, so the
    /// game can't be placed.
    pub left_hours: Option<f64>,
    /// `left_hours` is a stand-in for a game with no estimate, so it still has a place in the plan.
    pub assumed: bool,
    pub endless: bool,
    pub live: bool,
    /// Wishlist games can't start before they come out.
    pub release_day: Option<f64>,
    pub pinned_lane: Option<usize>,
    pub due_day: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PlanItem {
    pub appid: String,
    /// Position among planned games, for the lane colour.
    pub order: usize,
    pub lane: usize,
    pub start_day: f64,
    pub end_day: f64,
    pub left_hours: f64,
    pub assumed: bool,
    pub live: bool,
    pub due_day: Option<f64>,
    pub late: bool,
    /// Whole days between finishing and the due date; negative when late.
    pub slack_days: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Plan {
    pub lanes: usize,
    pub weekly_hours: f64,
    pub hours_per_lane: f64,
    pub items: Vec<PlanItem>,
    /// Day the last planned game finishes; at least a week out.
    pub last_day: f64,
    pub late_count: usize,
}

fn bounded_day(day: f64, nan: f64) -> f64 {
    if day.is_nan() { nan } else { day.clamp(-MAX_PLAN_DAYS, MAX_PLAN_DAYS) }
}

/// v20 `planCalc`: weekly hours split evenly across `lanes`; each game takes
/// the lane that frees up first unless pinned (or live, which takes lane 0),
/// and starts when that lane is free and the game is out.
pub fn plan(games: &[PlanGame], lanes: usize, weekly_hours: f64) -> Plan {
    let lanes = lanes.clamp(1, MAX_LANES);
    let weekly_hours = if weekly_hours.is_finite() { weekly_hours.clamp(1.0, MAX_WEEKLY_HOURS) } else if weekly_hours > 0.0 { MAX_WEEKLY_HOURS } else { 1.0 };
    let per_lane = weekly_hours / lanes as f64;
    let mut free = vec![0.0_f64; lanes];
    let mut last = 7.0_f64;
    let mut items = vec![];
    let mut seen = std::collections::HashSet::new();

    for g in games.iter().filter(|g| seen.insert(g.appid.as_str())) {
        if g.endless {
            continue;
        }
        let Some(left) = g.left_hours.filter(|h| !h.is_nan()) else { continue };
        let left = left.max(0.0);
        let earliest = (0..lanes).fold(0, |best, k| if free[k] < free[best] { k } else { best });
        let lane = match g.pinned_lane {
            Some(p) if p < lanes => p,
            _ if g.live => 0,
            _ => earliest,
        };
        let release = g.release_day.map_or(0.0, |d| bounded_day(d, 0.0));
        let start = f64::max(if g.live { 0.0 } else { free[lane] }, release);
        let end = (start + f64::max(1.0, left / per_lane * 7.0)).min(MAX_PLAN_DAYS);
        free[lane] = free[lane].max(end);
        last = last.max(end);
        let due_day = g.due_day.filter(|d| !d.is_nan()).map(|d| bounded_day(d, 0.0));
        let late = due_day.is_some_and(|due| end > due + 0.5);
        items.push(PlanItem {
            appid: g.appid.clone(),
            order: items.len(),
            lane,
            start_day: start,
            end_day: end,
            left_hours: left,
            assumed: g.assumed,
            live: g.live,
            due_day,
            late,
            slack_days: due_day.map(|due| (due - end).round() as i64),
        });
    }
    let late_count = items.iter().filter(|i| i.late).count();
    Plan { lanes, weekly_hours, hours_per_lane: per_lane, items, last_day: last, late_count }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Tick {
    /// Position along the timeline, 0..1.
    pub at: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Timeline {
    /// Days shown, starting the day before today.
    pub span_days: f64,
    pub today_at: f64,
    pub ticks: Vec<Tick>,
    pub duration_label: String,
}

/// Where a day offset (today = 0) sits on a timeline of `span_days`.
pub fn timeline_position(day: f64, span_days: f64) -> f64 {
    (day + 1.0) / span_days
}

/// v20 timeline geometry: weekly ticks for short plans, month starts for
/// longer ones, years past ~3 years; ticks crowding "Today" or the right
/// edge are dropped.
pub fn timeline(lang: Lang, today: NaiveDate, last_day: f64) -> Timeline {
    let last_day = bounded_day(last_day, 0.0);
    let span = f64::max(21.0, (last_day + 1.0) * 1.04);
    let today_at = 1.0 / span;
    let mut ticks = if span <= 120.0 { weekly_ticks(lang, today, span) } else { calendar_ticks(lang, today, span) };
    ticks.retain(|t| t.at > today_at + 0.07 && t.at < 0.93);
    Timeline { span_days: span, today_at, ticks, duration_label: duration_label(lang, last_day) }
}

/// Day `d` of the timeline (day 0 is yesterday) as a date.
fn timeline_date(today: NaiveDate, d: i64) -> Option<NaiveDate> {
    let ahead = u64::try_from(d - 1).ok()?;
    today.checked_add_days(Days::new(ahead))
}

fn weekly_ticks(lang: Lang, today: NaiveDate, span: f64) -> Vec<Tick> {
    let step = if span <= 35.0 { 7 } else if span <= 70.0 { 14 } else { 21 };
    (1..)
        .map(|k| 1 + step * k)
        .take_while(|d| (*d as f64) < span)
        .filter_map(|d| {
            let date = timeline_date(today, d)?;
            Some(Tick { at: d as f64 / span, label: crate::i18n::day_label(lang, date, date.year()) })
        })
        .collect()
}

fn calendar_ticks(lang: Lang, today: NaiveDate, span: f64) -> Vec<Tick> {
    let yearly = span > 1000.0;
    let every_years = if span > 3300.0 { 2 } else { 1 };
    let month_step = if span <= 240.0 { 1 } else if span <= 520.0 { 2 } else { 3 };
    let month_starts = (2..).take_while(|d| (*d as f64) < span).filter_map(|d| timeline_date(today, d).map(|date| (d, date))).filter(|(_, date)| date.day() == 1);
    let mut ticks = vec![];
    for (i, (d, date)) in month_starts.enumerate() {
        let january = date.month() == 1;
        let label = if yearly {
            (january && date.year() % every_years == 0).then(|| date.year().to_string())
        } else if january {
            Some(format!("{} {}", crate::i18n::month_short(lang, date), date.year()))
        } else {
            ((i + 1) % month_step == 0).then(|| crate::i18n::month_short(lang, date))
        };
        if let Some(label) = label {
            ticks.push(Tick { at: d as f64 / span, label });
        }
    }
    ticks
}

/// "3 weeks", "5 months", "2 years 3 months". From two months on it counts
/// whole months once and splits them into years, so 12 months is "1 year" and
/// a longer plan never reads as a shorter one.
pub fn duration_label(lang: Lang, days: f64) -> String {
    let days = bounded_day(days, 0.0).max(0.0);
    if days < 60.0 {
        let w = ((days / 7.0).round() as i64).max(1);
        return tr_plural(lang, w, "{} week", "{} weeks");
    }
    let months = (days / 30.4).round() as i64;
    let (y, m) = (months / 12, months % 12);
    let years = |n: i64| tr_plural(lang, n, "{} year", "{} years");
    let rest = |n: i64| tr_plural(lang, n, "{} month", "{} months");
    match (y, m) {
        (0, m) => rest(m),
        (y, 0) => years(y),
        (y, m) => tr_with(lang, "{} {}", &[&years(y), &rest(m)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(appid: &str, left: f64) -> PlanGame {
        PlanGame { appid: appid.into(), left_hours: Some(left), ..Default::default() }
    }

    #[test]
    fn games_fill_the_earliest_free_lane_in_queue_order() {
        let p = plan(&[g("a", 7.0), g("b", 14.0), g("c", 7.0)], 2, 14.0);
        assert_eq!(p.hours_per_lane, 7.0);
        let lanes: Vec<(usize, f64, f64)> = p.items.iter().map(|i| (i.lane, i.start_day, i.end_day)).collect();
        assert_eq!(lanes, vec![(0, 0.0, 7.0), (1, 0.0, 14.0), (0, 7.0, 14.0)]);
        assert_eq!(p.last_day, 14.0);
    }

    #[test]
    fn live_game_takes_lane_zero_today_and_pins_win() {
        let live = PlanGame { live: true, ..g("live", 7.0) };
        let pinned = PlanGame { pinned_lane: Some(0), ..g("pinned", 7.0) };
        let p = plan(&[g("first", 7.0), live, pinned], 2, 14.0);
        let by: Vec<(&str, usize, f64)> = p.items.iter().map(|i| (i.appid.as_str(), i.lane, i.start_day)).collect();
        assert_eq!(by, vec![("first", 0, 0.0), ("live", 0, 0.0), ("pinned", 0, 7.0)]);
    }

    #[test]
    fn a_pin_beyond_the_lane_count_is_ignored() {
        let p = plan(&[PlanGame { pinned_lane: Some(3), ..g("a", 7.0) }], 2, 14.0);
        assert_eq!(p.items[0].lane, 0);
    }

    #[test]
    fn endless_and_unestimated_games_are_skipped_and_duplicates_once() {
        let endless = PlanGame { endless: true, ..g("e", 7.0) };
        let unknown = PlanGame { left_hours: None, ..g("u", 0.0) };
        let p = plan(&[endless, unknown, g("a", 7.0), g("a", 7.0)], 2, 14.0);
        assert_eq!(p.items.len(), 1);
    }

    #[test]
    fn wishlist_games_wait_for_release_and_deadlines_flag_late() {
        let wish = PlanGame { release_day: Some(30.0), due_day: Some(32.0), ..g("w", 7.0) };
        let p = plan(&[wish], 1, 7.0);
        let it = &p.items[0];
        assert_eq!((it.start_day, it.end_day), (30.0, 37.0));
        assert!(it.late);
        assert_eq!(it.slack_days, Some(-5));
        assert_eq!(p.late_count, 1);
    }

    #[test]
    fn short_plans_tick_weekly_and_long_ones_by_month() {
        let today = NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();
        let short = timeline(Lang::English, today, 20.0);
        assert_eq!(short.span_days, 21.84);
        assert!(short.ticks.iter().all(|t| !t.label.contains(' ') || t.label.split(' ').count() == 2));
        assert!(short.ticks.iter().all(|t| t.at > short.today_at + 0.07 && t.at < 0.93));

        let long = timeline(Lang::English, today, 167.0);
        assert!(long.ticks.iter().any(|t| t.label == "Jan 2027"));
        assert!(long.ticks.iter().any(|t| t.label == "Nov"));
    }

    #[test]
    fn tick_lists_match_the_prototype_exactly() {
        let today = NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();
        let labels = |last| timeline(Lang::English, today, last).ticks.into_iter().map(|t| t.label).collect::<Vec<_>>();
        assert_eq!(labels(20.0), ["3 Oct", "10 Oct"]);
        assert_eq!(labels(167.0), ["Nov", "Dec", "Jan 2027", "Feb", "Mar"]);
    }

    #[test]
    fn duration_labels_pick_weeks_months_or_years() {
        assert_eq!(duration_label(Lang::English, 7.0), "1 week");
        assert_eq!(duration_label(Lang::English, 21.0), "3 weeks");
        assert_eq!(duration_label(Lang::English, 167.0), "5 months");
        assert_eq!(duration_label(Lang::English, 365.0 * 2.0 + 91.0), "2 years 3 months");
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 26).unwrap()
    }

    #[test]
    fn a_later_game_never_shortens_what_a_lane_already_holds() {
        let live = PlanGame { live: true, ..g("live", 1.0) };
        let p = plan(&[g("long", 70.0), live, g("after", 7.0)], 1, 7.0);
        let end_of_long = p.items[0].end_day;
        assert_eq!(p.items[2].start_day, end_of_long);
    }

    #[test]
    fn absurd_hours_and_days_are_bounded_and_never_hang_or_panic() {
        let weird = [1e9, 1e300, f64::INFINITY, f64::NAN, -5.0, 0.0, f64::MIN];
        for left in weird {
            for weekly in [0.0, -3.0, 1e-9, f64::NAN, 1e12, f64::INFINITY] {
                for day in [f64::NAN, f64::INFINITY, -1e18, 1e18, 0.0] {
                    let game = PlanGame { release_day: Some(day), due_day: Some(day), ..g("a", left) };
                    let p = plan(&[game], 3, weekly);
                    assert!(p.weekly_hours.is_finite() && p.hours_per_lane.is_finite() && p.weekly_hours >= 1.0);
                    assert!(p.last_day.is_finite() && p.last_day <= MAX_PLAN_DAYS, "{left} {weekly} {day}");
                    assert!(p.items.iter().all(|i| i.start_day.is_finite() && i.end_day.is_finite() && i.end_day >= i.start_day));
                    let t = timeline(Lang::English, today(), p.last_day);
                    assert!(t.span_days.is_finite() && !t.duration_label.is_empty());
                    assert!(t.ticks.len() < 1000);
                }
            }
        }
        let t = timeline(Lang::English, NaiveDate::MAX, 5000.0);
        assert!(t.ticks.len() < 1000);
        let t = timeline(Lang::English, NaiveDate::MIN, f64::NAN);
        assert!(t.span_days >= 21.0);
    }

    #[test]
    fn zero_or_negative_weekly_hours_plan_at_one_hour_a_week() {
        for weekly in [0.0, -4.0] {
            let p = plan(&[g("a", 2.0)], 1, weekly);
            assert_eq!((p.weekly_hours, p.items[0].end_day), (1.0, 14.0));
        }
    }

    #[test]
    fn duration_labels_never_say_twelve_months_and_only_grow() {
        let table = [
            (0.0, "1 week"),
            (59.0, "8 weeks"),
            (59.9, "9 weeks"),
            (60.0, "2 months"),
            (167.0, "5 months"),
            (340.0, "11 months"),
            (364.0, "1 year"),
            (729.0, "2 years"),
            (745.0, "2 years 1 month"),
            (1079.0, "2 years 11 months"),
            (1080.0, "3 years"),
            (f64::NAN, "1 week"),
            (-9.0, "1 week"),
        ];
        for (days, want) in table {
            assert_eq!(duration_label(Lang::English, days), want, "{days}");
        }
        let months = |d: i32| {
            let label = duration_label(Lang::English, f64::from(d));
            let (n, unit) = label.split_once(' ').unwrap();
            let n: i32 = n.parse().unwrap();
            assert!(!label.contains("12 months") && label != "0 months" && !label.ends_with(" 0 months"), "{label}");
            match unit.split(' ').next().unwrap() {
                "week" | "weeks" => f64::from(n) * 7.0 / 30.4,
                "month" | "months" => f64::from(n),
                _ => f64::from(n) * 12.0 + label.split(' ').nth(2).map_or(0.0, |m| m.parse().unwrap()),
            }
        };
        assert!((1..40_000).all(|d| months(d) + 0.6 >= months(d - 1)));
    }
}
