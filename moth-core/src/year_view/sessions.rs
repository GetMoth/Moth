use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::card::CardStat;
use super::dates::{day_label, day_label_dow, weekday_short};
use super::facts::{hours_of, per_game, week_start, Ctx};
use super::live::LIVE_ID;
use super::time::KeyFigure;
use super::untracked::{self, UntrackedStatus};
use super::MAX_WEEK_OFFSET;
use crate::stores::store_of;
use crate::devices::device_icon;
use crate::events::ClockOff;
use crate::format::{fh, fhm};
use crate::i18n::{tr, tr_plural, tr_with, Lang};

const KEY_GAMES: usize = 6;
/// Colour slot for games beyond the key's six.
pub const OTHER_SLOT: u8 = 6;
const COLUMN_HEAD_ROOM: f64 = 0.82;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ColumnPart {
    pub appid: String,
    pub name: String,
    pub hours_label: String,
    pub hours: f64,
    /// Index into the key palette; `OTHER_SLOT` past the sixth game.
    pub slot: u8,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekColumn {
    pub date: String,
    /// "Mon"
    pub label: String,
    /// "4.6h", or "–" on a day without play.
    pub hours_label: String,
    /// Column height against the week's best day, 0-1.
    pub fraction: f64,
    pub today: bool,
    pub best: bool,
    pub tip: String,
    pub parts: Vec<ColumnPart>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KeyGame {
    pub appid: String,
    pub name: String,
    pub hours_label: String,
    pub slot: u8,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionsWeek {
    /// "This week", "Last week", "3 weeks ago"
    pub title: String,
    /// "21 Sep – 27 Sep"
    pub range: String,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub offset: i64,
    pub has_prev: bool,
    pub has_next: bool,
    pub key: Option<KeyFigure>,
    pub columns: Vec<WeekColumn>,
    pub palette: Vec<KeyGame>,
    pub stats: Vec<CardStat>,
    /// The summary shows for past weeks; this week's figures are the key figure's.
    pub show_stats: bool,
}

/// A store-hours difference: waiting for the user to place it, or already answered.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UntrackedRow {
    /// The question's id.
    pub id: String,
    /// The sync's group key: what opens its placement dialog.
    pub group: String,
    pub appid: String,
    pub name: String,
    /// "Steam says 6h of Hades between 14 and 24 Aug that Moth didn't see."
    pub title: String,
    /// "6h from Steam between 14 and 24 Aug"
    pub line: String,
    pub status: UntrackedStatus,
    /// The button's label while the hours wait for the user; answered rows have none.
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionItem {
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub id: i64,
    pub appid: String,
    pub name: String,
    /// Local `YYYY-MM-DDTHH:MM`, ready for the edit dialog.
    pub start: String,
    pub end: String,
    pub minutes: f64,
    /// "19:08 – 19:50"
    pub time_label: String,
    /// "42m", "3h 6m"
    pub length_label: String,
    pub device: String,
    /// Phosphor icon name without the `ph-` prefix.
    pub device_icon: String,
    /// `auto`, `manual` or `untracked`.
    pub kind: String,
    /// "Steam · added by you"
    pub detail: String,
    pub edited: bool,
    /// Its end was set when Moth recovered after a crash or restart.
    pub recovered: bool,
    /// The device that wrote it had a clock that looked wrong, and by about how many minutes; gone once the times are kept or edited.
    pub clock_off: Option<ClockOff>,
    /// Still being recorded: counted, but not editable until it is saved.
    pub live: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DayLog {
    pub date: String,
    /// "Today", "Yesterday", "Thu 24 Sep"
    pub label: String,
    pub total_label: String,
    pub items: Vec<SessionItem>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionsView {
    pub week: SessionsWeek,
    pub untracked: Vec<UntrackedRow>,
    pub days: Vec<DayLog>,
    /// "No sessions this week."
    pub empty_note: Option<String>,
}

fn slots(ss: &[&super::YearSession]) -> Vec<(String, f64, u8)> {
    per_game(ss).into_iter().enumerate().map(|(i, (a, h))| (a, h, if i < KEY_GAMES { i as u8 } else { OTHER_SLOT })).collect()
}

fn column(ctx: &Ctx, day: NaiveDate, ss: &[&super::YearSession], order: &[(String, f64, u8)], max: f64) -> WeekColumn {
    let on_day: Vec<_> = ss.iter().copied().filter(|s| s.start.date() == day).collect();
    let hours: f64 = on_day.iter().map(|s| hours_of(s)).sum();
    let parts = per_game(&on_day)
        .into_iter()
        .map(|(appid, h)| ColumnPart {
            slot: order.iter().find(|(a, _, _)| *a == appid).map_or(OTHER_SLOT, |o| o.2),
            name: ctx.name(&appid),
            hours_label: fh(h),
            hours: h,
            appid,
        })
        .collect();
    let lang = ctx.lang();
    let when = day_label_dow(lang, day, ctx.today().year());
    WeekColumn {
        date: day.to_string(),
        label: weekday_short(lang, day),
        hours_label: if hours > 0.0 { fh(hours) } else { "–".into() },
        fraction: if max > 0.0 { hours / max * COLUMN_HEAD_ROOM } else { 0.0 },
        today: day == ctx.today(),
        best: hours > 0.0 && hours == max,
        tip: if hours > 0.0 { tr_with(lang, "{} · {}", &[&when, &fh(hours)]) } else { tr_with(lang, "{} · no play", &[&when]) },
        parts,
    }
}

fn week_title(lang: Lang, offset: i64) -> String {
    match offset {
        0 => tr(lang, "This week"),
        1 => tr(lang, "Last week"),
        n => tr_plural(lang, n, "{} week ago", "{} weeks ago"),
    }
}

fn week_stats(ctx: &Ctx, ss: &[&super::YearSession], start: NaiveDate, total: f64) -> Vec<CardStat> {
    let lang = ctx.lang();
    let stat = |value: String, label: String, sub: String| CardStat { value, label, sub };
    let days = ss.iter().map(|s| s.start.date()).collect::<std::collections::HashSet<_>>().len();
    let goal = if !ctx.input.goals_on {
        String::new()
    } else if total >= ctx.input.goal_hours {
        tr(lang, "goal reached")
    } else {
        tr_with(lang, "goal {}h", &[&ctx.input.goal_hours.round().to_string()])
    };
    let mut out = vec![
        stat(fh(total), tr(lang, "Played"), goal),
        stat(ss.len().to_string(), tr(lang, "Sessions"), if ss.is_empty() { String::new() } else { tr_with(lang, "about {} each", &[&fh(total / ss.len() as f64)]) }),
        stat(tr_with(lang, "{} of 7", &[&days.to_string()]), tr(lang, "Days played"), String::new()),
    ];
    let last_start = start - Duration::days(7);
    if ctx.first_day.is_some_and(|d| d <= last_start) {
        let last: f64 = ctx.sessions.iter().filter(|s| (last_start..start).contains(&s.start.date())).map(|s| hours_of(s)).sum();
        let diff = total - last;
        out.push(stat(format!("{}{}", if diff >= 0.0 { "+" } else { "−" }, fh(diff.abs())), tr(lang, "Against last week"), tr_with(lang, "last week {}", &[&fh(last)])));
    }
    out
}

fn week_view(ctx: &Ctx, ss: &[&super::YearSession], start: NaiveDate, offset: i64, rolling: bool) -> SessionsWeek {
    let order = slots(ss);
    let day_totals: Vec<f64> = (0..7).map(|i| ss.iter().filter(|s| s.start.date() == start + Duration::days(i)).map(|s| hours_of(s)).sum()).collect();
    let max = day_totals.iter().copied().fold(0.0, f64::max);
    let total: f64 = day_totals.iter().sum();
    let this_year = ctx.today().year();
    SessionsWeek {
        title: week_title(ctx.lang(), offset),
        range: format!("{} – {}", day_label(ctx.lang(), start, this_year), day_label(ctx.lang(), start + Duration::days(6), this_year)),
        offset,
        has_prev: offset < MAX_WEEK_OFFSET && ctx.first_day.is_some_and(|d| (if rolling { d } else { week_start(ctx, d) }) < start),
        has_next: offset > 0,
        key: (total > 0.0).then(|| KeyFigure { value: fh(total), label: tr(ctx.lang(), "played") }),
        columns: (0..7).map(|i| column(ctx, start + Duration::days(i), ss, &order, max)).collect(),
        palette: order.iter().take(KEY_GAMES).map(|(a, h, slot)| KeyGame { appid: a.clone(), name: ctx.name(a), hours_label: fh(*h), slot: *slot }).collect(),
        stats: week_stats(ctx, ss, start, total),
        show_stats: offset != 0,
    }
}

fn detail(lang: Lang, s: &super::YearSession) -> String {
    let place = if s.device == crate::devices::PC { store_of(&s.appid).to_string() } else { s.device.clone() };
    if s.id == LIVE_ID {
        tr_with(lang, "{} · playing now", &[&place])
    } else if s.edited {
        tr_with(lang, "{} · edited", &[&place])
    } else if s.kind == "manual" {
        tr_with(lang, "{} · added by you", &[&place])
    } else if s.kind == "untracked" {
        tr_with(lang, "{} · from store hours", &[&place])
    } else {
        place
    }
}

fn item(ctx: &Ctx, s: &super::YearSession) -> SessionItem {
    let end = s.end.unwrap_or(s.start + Duration::seconds((s.minutes * 60.0).round() as i64));
    SessionItem {
        id: s.id,
        appid: s.appid.clone(),
        name: ctx.name(&s.appid),
        start: s.start.format("%Y-%m-%dT%H:%M").to_string(),
        end: end.format("%Y-%m-%dT%H:%M").to_string(),
        minutes: crate::numeric::round(s.minutes, 1),
        time_label: if s.id == LIVE_ID { tr_with(ctx.lang(), "{} – now", &[&s.start.format("%H:%M").to_string()]) } else { format!("{} – {}", s.start.format("%H:%M"), end.format("%H:%M")) },
        length_label: fhm(hours_of(s)),
        device: s.device.clone(),
        device_icon: device_icon(&s.device).to_string(),
        kind: s.kind.clone(),
        detail: detail(ctx.lang(), s),
        edited: s.edited,
        recovered: s.recovered,
        clock_off: s.clock_off.clone(),
        live: s.id == LIVE_ID,
    }
}

fn day_label_for(ctx: &Ctx, day: NaiveDate) -> String {
    if day == ctx.today() {
        tr(ctx.lang(), "Today")
    } else if day == ctx.today() - Duration::days(1) {
        tr(ctx.lang(), "Yesterday")
    } else {
        day_label_dow(ctx.lang(), day, ctx.today().year())
    }
}

fn day_logs(ctx: &Ctx, ss: &[&super::YearSession]) -> Vec<DayLog> {
    let mut by_day: HashMap<NaiveDate, Vec<&super::YearSession>> = HashMap::new();
    for s in ss {
        by_day.entry(s.start.date()).or_default().push(s);
    }
    let mut days: Vec<_> = by_day.into_iter().collect();
    days.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
    days.into_iter()
        .map(|(day, mut list)| {
            list.sort_by_key(|s| std::cmp::Reverse(s.start));
            DayLog { date: day.to_string(), label: day_label_for(ctx, day), total_label: fh(list.iter().map(|s| hours_of(s)).sum()), items: list.iter().map(|s| item(ctx, s)).collect() }
        })
        .collect()
}

/// One day's sessions, newest first, for the sheet a "Day by day" dot opens; empty items on a day without play.
pub(crate) fn day_log(ctx: &Ctx, day: NaiveDate) -> DayLog {
    let ss: Vec<_> = ctx.sessions.iter().copied().filter(|s| s.start.date() == day).collect();
    day_logs(ctx, &ss).into_iter().next().unwrap_or_else(|| DayLog { date: day.to_string(), label: day_label_for(ctx, day), total_label: fh(0.0), items: Vec::new() })
}

pub(crate) fn build(ctx: &Ctx) -> SessionsView {
    build_from(ctx, week_start(ctx, ctx.today()), false)
}

/// Tonight's Last 7 nights: seven days ending today, then the seven before them.
pub(crate) fn build_rolling(ctx: &Ctx) -> SessionsView {
    build_from(ctx, ctx.today() - Duration::days(6), true)
}

fn build_from(ctx: &Ctx, anchor: NaiveDate, rolling: bool) -> SessionsView {
    let offset = ctx.input.query.week.clamp(0, MAX_WEEK_OFFSET);
    let start = anchor - Duration::days(7 * offset);
    let ss: Vec<_> = ctx.sessions.iter().copied().filter(|s| (start..start + Duration::days(7)).contains(&s.start.date())).collect();
    SessionsView {
        week: week_view(ctx, &ss, start, offset, rolling),
        untracked: untracked::rows(ctx, (start, start + Duration::days(6))),
        days: day_logs(ctx, &ss),
        empty_note: ss.is_empty().then(|| tr(ctx.lang(), "No sessions this week.")),
    }
}
