//! The week choices on a pad: the Finish by chips, the "Pick a week" list and the "Earlier" weeks
//! of the day row. A week starts where `prefs.week_start` says (`stats::WeekStart`), so the choices
//! end on a Sunday for a Monday-first week and on a Saturday for a Sunday-first one.

use chrono::{Datelike, Duration, Months, NaiveDate};
use serde::Serialize;

use crate::i18n::{self, tr, tr_with, Lang};
use crate::stats::WeekStart;

pub const WEEKS_AHEAD: usize = 12;
pub const WEEKS_BACK: usize = 8;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DateChip {
    pub key: String,
    pub label: String,
    /// `YYYY-MM-DD`, the day the chip finishes by.
    pub date: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekPick {
    /// `YYYY-MM-DD`: the day the week ends on, or starts on for the earlier weeks.
    pub value: String,
    pub label: String,
}

fn day_month(lang: Lang, d: NaiveDate) -> String {
    i18n::day_label(lang, d, d.year())
}

fn long_day(lang: Lang, d: NaiveDate) -> String {
    i18n::day_label_dow(lang, d, d.year())
}

fn week_end(ws: WeekStart, d: NaiveDate) -> NaiveDate {
    ws.week_start_of(d) + Duration::days(6)
}

/// This week, next week, in two weeks, in a month; each is the date it ends on, a chip that would
/// repeat an earlier date is dropped and the rest are in date order.
pub fn finish_by_chips(lang: Lang, today: NaiveDate, ws: WeekStart) -> Vec<DateChip> {
    let end = week_end(ws, today);
    let month = today.checked_add_months(Months::new(1)).unwrap_or(today);
    let all = [("week", tr(lang, "This week"), end), ("next", tr(lang, "Next week"), end + Duration::days(7)), ("two", tr(lang, "In 2 weeks"), end + Duration::days(14)), ("month", tr(lang, "In a month"), month)];
    let mut chips: Vec<DateChip> = Vec::new();
    for (key, label, date) in all {
        if !chips.iter().any(|c| c.date == date.to_string()) {
            chips.push(DateChip { key: key.into(), label, date: date.to_string() });
        }
    }
    chips.sort_by(|a, b| a.date.cmp(&b.date));
    chips
}

/// The weeks "Pick a week…" lists: this week and the next eleven, each valued by the day it ends on.
pub fn week_list(lang: Lang, today: NaiveDate, ws: WeekStart) -> Vec<WeekPick> {
    let first = week_end(ws, today);
    (0..WEEKS_AHEAD as i64)
        .map(|i| {
            let end = first + Duration::days(i * 7);
            let name = if i == 0 { tr(lang, "This week") } else { tr_with(lang, "Week of {}", &[&day_month(lang, end - Duration::days(6))]) };
            WeekPick { value: end.to_string(), label: tr_with(lang, "{} · ends {}", &[&name, &long_day(lang, end)]) }
        })
        .collect()
}

/// The weeks "Earlier…" lists when the last seven days are not enough: newest first, starting with
/// the one holding the day just before the row's window, each valued by the day it starts on.
pub fn earlier_weeks(lang: Lang, today: NaiveDate, ws: WeekStart) -> Vec<WeekPick> {
    let first = ws.week_start_of(today - Duration::days(7));
    (0..WEEKS_BACK as i64)
        .map(|i| {
            let start = first - Duration::days(7 * i);
            WeekPick { value: start.to_string(), label: tr_with(lang, "Week of {}", &[&day_month(lang, start)]) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn dates(chips: &[DateChip]) -> Vec<&str> {
        chips.iter().map(|c| c.date.as_str()).collect()
    }

    #[test]
    fn a_monday_week_ends_on_sunday() {
        let chips = finish_by_chips(Lang::English, d(2026, 9, 26), WeekStart::Monday);
        assert_eq!(dates(&chips), ["2026-09-27", "2026-10-04", "2026-10-11", "2026-10-26"]);
        assert_eq!(chips[0].label, "This week");
    }

    #[test]
    fn a_sunday_week_ends_on_saturday() {
        let chips = finish_by_chips(Lang::English, d(2026, 9, 26), WeekStart::Sunday);
        assert_eq!(dates(&chips), ["2026-09-26", "2026-10-03", "2026-10-10", "2026-10-26"]);
        assert_eq!(dates(&finish_by_chips(Lang::English, d(2026, 9, 27), WeekStart::Sunday))[0], "2026-10-03");
    }

    #[test]
    fn a_month_that_lands_on_a_week_end_is_listed_once() {
        let chips = finish_by_chips(Lang::English, d(2026, 9, 8), WeekStart::Monday);
        assert_eq!(dates(&chips), ["2026-09-13", "2026-09-20", "2026-09-27", "2026-10-08"]);
        let one = finish_by_chips(Lang::English, d(2026, 1, 31), WeekStart::Monday);
        assert_eq!(one.last().map(|c| c.date.as_str()), Some("2026-02-28"));
    }

    #[test]
    fn the_week_list_is_valued_by_the_day_each_week_ends() {
        let list = week_list(Lang::English, d(2026, 9, 26), WeekStart::Sunday);
        assert_eq!(list.len(), WEEKS_AHEAD);
        assert_eq!((list[0].value.as_str(), list[0].label.as_str()), ("2026-09-26", "This week · ends Sat 26 Sep"));
        assert_eq!(list[1].label, "Week of 27 Sep · ends Sat 3 Oct");
        let monday = week_list(Lang::English, d(2026, 9, 26), WeekStart::Monday);
        assert_eq!(monday[1].label, "Week of 28 Sep · ends Sun 4 Oct");
    }

    #[test]
    fn earlier_weeks_start_on_the_week_start() {
        let monday = earlier_weeks(Lang::English, d(2026, 9, 26), WeekStart::Monday);
        assert_eq!((monday[0].value.as_str(), monday[0].label.as_str()), ("2026-09-14", "Week of 14 Sep"));
        assert_eq!(monday[1].value, "2026-09-07");
        let sunday = earlier_weeks(Lang::English, d(2026, 9, 26), WeekStart::Sunday);
        assert_eq!((sunday[0].value.as_str(), sunday[0].label.as_str()), ("2026-09-13", "Week of 13 Sep"));
        assert_eq!(sunday.len(), WEEKS_BACK);
    }
}
