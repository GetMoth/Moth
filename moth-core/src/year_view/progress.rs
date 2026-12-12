use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::facts::{first_of_month, last_of_month, week_start, Ctx, Span, WindowFacts};
use super::overview::CoverRef;
use super::YearWindow;
use super::dates::{month_full_n, month_short, weekday_short};
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};

/// What one step of the strip is: a day of the month, a week of the year, or a month of all time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub enum ProgressKind {
    Days,
    Weeks,
    Months,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressUnit {
    /// "Tue 1", "Wk 3", "Mar".
    pub label: String,
    /// "1", "3", "M": the label when the strip is dense.
    pub short: String,
    pub hours_label: String,
    /// Against the strip's biggest unit, 0-1.
    pub fraction: f64,
    pub top: Option<CoverRef>,
    /// The unit holding today.
    pub now: bool,
    /// The biggest unit that is over; only set when there are two or more.
    pub best: bool,
    pub aria: String,
    /// The day a "Day by day" dot stands for (`YYYY-MM-DD`), so it opens that day's sessions; `None` for weeks and months.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressGroup {
    /// "1–6 Sep", "Jan", "2026".
    pub label: String,
    pub hours_label: String,
    /// The chapter a pick opens: a month of the year, or 0 with `year` for a year of all time.
    pub month: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub year: Option<i32>,
    /// False for the weeks of a month: they open no chapter.
    pub pickable: bool,
    pub selected: bool,
    pub now: bool,
    /// The group's most played game and its hours there, for the top-game list.
    pub top: Option<CoverRef>,
    pub top_hours_label: String,
    pub units: Vec<ProgressUnit>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressStat {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ZoomSpan {
    /// Start on the 12:00 to 04:00 axis, 0-1.
    pub from: f64,
    pub width: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ZoomBar {
    pub label: String,
    pub fraction: f64,
    pub now: bool,
}

/// A strip with a single unit shows one level down: a day's sessions, or the days of a week or month.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressZoom {
    pub spans: Vec<ZoomSpan>,
    pub ticks: Vec<String>,
    pub bars: Vec<ZoomBar>,
}

/// One game that was the top game of every group, so the groups need no rows of their own.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameTop {
    pub cover: CoverRef,
    /// "Hollow Knight topped all 4 weeks".
    pub line: String,
    /// The game's hours over the whole strip.
    pub hours_label: String,
}

/// The days strip laid out as a month calendar (the phone day picker).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DayCalendar {
    /// "September".
    pub title: String,
    /// The seven short weekday names in the user's week order.
    pub weekdays: Vec<String>,
    /// Empty cells before the first day, so each day sits under its weekday.
    pub lead: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressStrip {
    pub kind: ProgressKind,
    /// How far into the period today is, 0-1; none for all time or a period that is over.
    pub progress: Option<f64>,
    /// "Day 12 of 30", "Week 20 of 52"; empty without `progress`.
    pub step_label: String,
    pub stats: Vec<ProgressStat>,
    /// "Each week's top game".
    pub list_title: String,
    pub groups: Vec<ProgressGroup>,
    /// Set when one game topped every one of two or more groups.
    pub same_top: Option<SameTop>,
    pub zoom: Option<ProgressZoom>,
    /// Set for the days of a month only.
    pub calendar: Option<DayCalendar>,
}

struct Unit {
    span: Span,
    label: String,
    short: String,
    long: String,
    group: (String, u32, Option<i32>),
}

const AXIS_START: u32 = 12;
const AXIS_HOURS: f64 = 16.0;

fn day_units(from: NaiveDate, to: NaiveDate, ctx: &Ctx) -> Vec<Unit> {
    let lang = ctx.lang();
    let mon = month_short(lang, from);
    let mut out = vec![];
    let mut d = from;
    while d <= to {
        let ws = week_start(ctx, d).max(first_of_month(d));
        let we = (week_start(ctx, d) + Duration::days(6)).min(last_of_month(d));
        let range = if ws == we { format!("{} {mon}", ws.day()) } else { format!("{}–{} {mon}", ws.day(), we.day()) };
        let label = tr_with(lang, "{} {}", &[&weekday_short(lang, d), &d.day().to_string()]);
        out.push(Unit { span: Span { from: d, to: d }, short: d.day().to_string(), long: label.clone(), label, group: (range, 0, None) });
        d += Duration::days(1);
    }
    out
}

/// A week sits in the month of its first day. The week holding today moves to today's month when its
/// first month already has an earlier week, so the running month has a group and no month is lost.
fn week_units(from: NaiveDate, to: NaiveDate, ctx: &Ctx) -> Vec<Unit> {
    let year_start = NaiveDate::from_ymd_opt(from.year(), 1, 1).unwrap_or(from);
    let first_week = week_start(ctx, year_start);
    let mut out = vec![];
    let mut monday = week_start(ctx, from);
    while monday <= to {
        let start = monday.max(year_start).max(from);
        let n = (monday - first_week).num_days() / 7 + 1;
        let end = (monday + Duration::days(6)).min(to);
        let running = start <= ctx.today() && ctx.today() <= monday + Duration::days(6);
        let covered = out.last().is_some_and(|u: &Unit| u.group.1 == start.month());
        let home = if running && covered { ctx.today().max(start) } else { start };
        out.push(Unit {
            span: Span { from: start, to: end },
            label: tr_with(ctx.lang(), "Wk {}", &[&n.to_string()]),
            short: n.to_string(),
            long: tr_with(ctx.lang(), "Week {}", &[&n.to_string()]),
            group: (month_short(ctx.lang(), home), home.month(), None),
        });
        monday += Duration::days(7);
    }
    out
}

fn month_units(lang: Lang, from: NaiveDate, to: NaiveDate) -> Vec<Unit> {
    let mut out = vec![];
    let mut m = first_of_month(from);
    while m <= to {
        let name = month_short(lang, m);
        out.push(Unit {
            span: Span { from: m.max(from), to: last_of_month(m).min(to) },
            short: name.chars().next().map(String::from).unwrap_or_default(),
            long: tr_with(lang, "{} {}", &[&name, &m.year().to_string()]),
            label: name,
            group: (m.year().to_string(), 0, Some(m.year())),
        });
        m = last_of_month(m) + Duration::days(1);
    }
    out
}

fn zoom(ctx: &Ctx, kind: ProgressKind, unit: &Unit) -> ProgressZoom {
    if kind == ProgressKind::Days {
        let day = unit.span.from;
        let axis = day.and_hms_opt(AXIS_START, 0, 0).unwrap_or_default();
        let spans = ctx
            .sessions_in(unit.span)
            .iter()
            .filter_map(|s| {
                let mut start = (s.start - axis).num_minutes() as f64 / 60.0;
                let len = s.minutes / 60.0;
                if start + len <= 0.0 {
                    start += 24.0;
                }
                let (a, b) = (start.max(0.0), (start + len).min(AXIS_HOURS));
                (b > a).then(|| ZoomSpan { from: a / AXIS_HOURS, width: (b - a) / AXIS_HOURS })
            })
            .collect();
        let ticks = (0..5).map(|i| format!("{:02}:00", (AXIS_START + i * 4) % 24)).collect();
        return ProgressZoom { spans, ticks, bars: vec![] };
    }
    let w = ctx.window_facts(unit.span);
    let mut days = vec![];
    let mut d = unit.span.from;
    while d <= unit.span.to {
        days.push((d, w.day_hours.get(&d).copied().unwrap_or(0.0)));
        d += Duration::days(1);
    }
    let max = days.iter().map(|x| x.1).fold(0.0, f64::max);
    let bars = days
        .iter()
        .map(|(d, h)| ZoomBar { label: if kind == ProgressKind::Weeks { tr_with(ctx.lang(), "{} {}", &[&weekday_short(ctx.lang(), *d), &d.day().to_string()]) } else { d.day().to_string() }, fraction: if max > 0.0 { h / max } else { 0.0 }, now: *d == ctx.today() })
        .collect();
    ProgressZoom { spans: vec![], ticks: vec![], bars }
}

fn same_top(ctx: &Ctx, kind: ProgressKind, period: Span, groups: &[ProgressGroup]) -> Option<SameTop> {
    let first = groups.first()?.top.as_ref()?;
    if groups.len() < 2 || groups.iter().any(|g| g.top.as_ref().is_none_or(|t| t.appid != first.appid)) {
        return None;
    }
    let hours = ctx.window_facts(period).game_hours.iter().find(|(a, _)| *a == first.appid).map_or(0.0, |(_, h)| *h);
    let lang = ctx.lang();
    let (n, args) = (groups.len() as i64, [first.name.as_str()]);
    let line = match kind {
        ProgressKind::Days => tr_plural_with(lang, n, "{2} topped all {1} week", "{2} topped all {1} weeks", &args),
        ProgressKind::Weeks => tr_plural_with(lang, n, "{2} topped all {1} month", "{2} topped all {1} months", &args),
        ProgressKind::Months => tr_plural_with(lang, n, "{2} topped all {1} year", "{2} topped all {1} years", &args),
    };
    Some(SameTop { cover: first.clone(), line, hours_label: fh(hours) })
}

fn strip_period(ctx: &Ctx, first: NaiveDate) -> Option<(ProgressKind, Span)> {
    let today = ctx.today();
    Some(match ctx.input.query.window {
        YearWindow::Month => {
            let from = ctx.window_month_start();
            (ProgressKind::Days, Span { from, to: last_of_month(from) })
        }
        YearWindow::Year => (ProgressKind::Weeks, Span { from: ctx.year_span().from, to: NaiveDate::from_ymd_opt(today.year(), 12, 31)? }),
        YearWindow::All => (ProgressKind::Months, Span { from: first_of_month(first), to: today }),
    })
}

fn cover(ctx: &Ctx, appid: &str) -> CoverRef {
    CoverRef { appid: appid.to_string(), name: ctx.name(appid) }
}

fn strip_unit(ctx: &Ctx, u: &Unit, w: &WindowFacts, fraction: f64, now: bool, best: bool, day: bool) -> ProgressUnit {
    let top = w.game_hours.first().map(|(a, _)| cover(ctx, a));
    ProgressUnit {
        label: u.label.clone(),
        short: u.short.clone(),
        hours_label: fh(w.hours),
        fraction,
        aria: match top.as_ref() {
            Some(t) => tr_with(ctx.lang(), "{}, {}, mostly {}", &[&u.long, &fh(w.hours), &t.name]),
            None => tr_with(ctx.lang(), "{}, {}", &[&u.long, &fh(w.hours)]),
        },
        top,
        now,
        best,
        date: day.then(|| u.span.from.to_string()),
    }
}

fn group_units(units: &[Unit], strip: impl Iterator<Item = ProgressUnit>, pickable: bool, chapter: Option<(u32, Option<i32>)>) -> Vec<(ProgressGroup, Span)> {
    let mut groups: Vec<(ProgressGroup, Span)> = vec![];
    for (u, unit) in units.iter().zip(strip) {
        let (label, month, year) = &u.group;
        match groups.last_mut() {
            Some((g, span)) if g.label == *label => {
                g.units.push(unit);
                span.to = u.span.to;
            }
            _ => {
                let selected = pickable && chapter == Some((*month, *year));
                groups.push((ProgressGroup { label: label.clone(), hours_label: String::new(), month: *month, year: *year, pickable, selected, now: false, top: None, top_hours_label: String::new(), units: vec![unit] }, u.span));
            }
        }
    }
    groups
}

fn settle_groups(ctx: &Ctx, kind: ProgressKind, period: Span, shown: Span, groups: &mut [(ProgressGroup, Span)]) {
    let last = groups.len().saturating_sub(1);
    for (k, (g, span)) in groups.iter_mut().enumerate() {
        if kind == ProgressKind::Weeks {
            let m = NaiveDate::from_ymd_opt(period.from.year(), g.month, 1).unwrap_or(span.from);
            *span = Span { from: m.max(shown.from), to: if k == last { shown.to } else { last_of_month(m).min(shown.to) } };
        }
        let w = ctx.window_facts(*span);
        g.hours_label = fh(w.hours);
        g.now = g.units.iter().any(|u| u.now);
        if let Some((a, h)) = w.game_hours.first() {
            g.top = Some(cover(ctx, a));
            g.top_hours_label = fh(*h);
        }
    }
}

fn pace(ctx: &Ctx, kind: ProgressKind, period: Span) -> (Option<f64>, String) {
    let today = ctx.today();
    let n = match kind {
        ProgressKind::Days => today.day() as usize,
        _ => ((week_start(ctx, today) - week_start(ctx, period.from)).num_days() / 7 + 1) as usize,
    };
    let of = match kind {
        ProgressKind::Days => last_of_month(period.from).day() as usize,
        _ => week_units(period.from, period.to, ctx).len(),
    };
    (Some(n as f64 / of as f64), if kind == ProgressKind::Days { tr_with(ctx.lang(), "Day {} of {}", &[&n.to_string(), &of.to_string()]) } else { tr_with(ctx.lang(), "Week {} of {}", &[&n.to_string(), &of.to_string()]) })
}

/// The strip above the chapter: one step finer than the period switch (days of the month, weeks of the
/// year, months of all time), drawn only up to today, grouped one step up, with its top game per group.
pub(crate) fn build(ctx: &Ctx, chapter: Option<(u32, Option<i32>)>) -> Option<ProgressStrip> {
    let first = ctx.first_day?;
    let today = ctx.today();
    let (kind, period) = strip_period(ctx, first)?;
    let from = period.from.max(first);
    let to = period.to.min(today);
    if from > to {
        return None;
    }
    let units = match kind {
        ProgressKind::Days => day_units(from, to, ctx),
        ProgressKind::Weeks => week_units(from, to, ctx),
        ProgressKind::Months => month_units(ctx.lang(), from, to),
    };
    let facts: Vec<_> = units.iter().map(|u| ctx.window_facts(u.span)).collect();
    let max = facts.iter().map(|w| w.hours).fold(0.0, f64::max);
    let now_of = |u: &Unit| u.span.from <= today && today <= u.span.to && period.to >= today;
    let best = (units.len() > 1)
        .then(|| facts.iter().enumerate().filter(|(i, w)| !now_of(&units[*i]) && w.hours > 0.0).max_by(|a, b| a.1.hours.total_cmp(&b.1.hours)).map(|(i, _)| i))
        .flatten();
    let strip_units = units.iter().zip(&facts).enumerate().map(|(i, (u, w))| strip_unit(ctx, u, w, if max > 0.0 { w.hours / max } else { 0.0 }, now_of(u), best == Some(i), kind == ProgressKind::Days));
    let mut grouped = group_units(&units, strip_units, ctx.input.query.window != YearWindow::Month, chapter);
    settle_groups(ctx, kind, period, Span { from, to }, &mut grouped);
    let groups: Vec<ProgressGroup> = grouped.into_iter().map(|(g, _)| g).collect();
    let running = period.to >= today;
    let total: f64 = facts.iter().map(|w| w.hours).sum();
    let (progress, step_label) = if !running || kind == ProgressKind::Months { (None, String::new()) } else { pace(ctx, kind, period) };
    let mut stats = vec![];
    if running && kind != ProgressKind::Months {
        let elapsed = (today - from).num_days() + 1;
        let length = (period.to - from).num_days() + 1;
        stats.push(ProgressStat { value: fh(total / elapsed as f64 * length as f64), label: tr(ctx.lang(), "on pace") });
    }
    if kind == ProgressKind::Months {
        let n = units.len();
        stats.push(ProgressStat { value: tr_plural(ctx.lang(), n as i64, "{} month", "{} months"), label: tr(ctx.lang(), "with Moth") });
    }
    if let Some(b) = best {
        stats.push(ProgressStat { value: fh(facts[b].hours), label: tr_with(ctx.lang(), "biggest · {}", &[&units[b].long]) });
    }
    let zoom = (units.len() == 1).then(|| zoom(ctx, kind, &units[0]));
    let list_title = match kind {
        ProgressKind::Days => tr(ctx.lang(), "Each week’s top game"),
        ProgressKind::Weeks => tr(ctx.lang(), "Each month’s top game"),
        ProgressKind::Months => tr(ctx.lang(), "Each year’s top game"),
    };
    let same_top = same_top(ctx, kind, Span { from, to }, &groups);
    let calendar = (kind == ProgressKind::Days).then(|| {
        let start = week_start(ctx, from);
        DayCalendar {
            title: month_full_n(ctx.lang(), from.month()),
            weekdays: (0..7).map(|i| weekday_short(ctx.lang(), start + Duration::days(i))).collect(),
            lead: (from - start).num_days() as u32,
        }
    });
    Some(ProgressStrip { kind, progress, step_label, stats, list_title, groups, same_top, zoom, calendar })
}
