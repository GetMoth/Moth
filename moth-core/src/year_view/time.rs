use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use super::YearWindow;
use super::shared::sentence_case;
use super::dates::{day_label, day_label_dow, month_full_n, month_short, weekday_full_n, weekday_short_n};
use super::facts::{first_of_month, hours_of, late_hours_share, pct, same_day_in_year, shift_months, watch_from, week_start, Ctx, Span, WindowFacts};
use crate::format::fh;
use crate::i18n::{tr, tr_with, DatePrep, Lang};


const HEAT_TIERS: [f64; 5] = [0.5, 1.0, 2.0, 3.5, f64::INFINITY];
const SAMPLE_EVERY_DAYS: i64 = 3;
const LABEL_MIN_SHARE: f64 = 0.08;
const CIRCLE_BASE_PX: f64 = 28.0;
const CIRCLE_RANGE_PX: f64 = 84.0;
fn lengths(lang: Lang) -> [(String, String, String); 5] {
    [
        (tr(lang, "Under 30m"), tr(lang, "Under 30m"), tr(lang, "under 30 minutes")),
        (tr(lang, "30m to 1h"), tr(lang, "30m–1h"), tr(lang, "30 minutes to 1 hour")),
        (tr(lang, "1 to 2h"), tr(lang, "1–2h"), tr(lang, "1 to 2 hours")),
        (tr(lang, "2 to 3h"), tr(lang, "2–3h"), tr(lang, "2 to 3 hours")),
        (tr(lang, "Over 3h"), tr(lang, "3h+"), tr(lang, "over 3 hours")),
    ]
}

/// A chart's lead: the one number it is about.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KeyFigure {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeatCell {
    pub date: String,
    /// 0 none, 1 under 0.5h, 2 under 1h, 3 under 2h, 4 under 3.5h, 5 3.5h and up.
    pub tier: u8,
    pub today: bool,
    /// Before Moth's first day, after today, or padding.
    pub blank: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeatWeek {
    /// Month name on the week a month starts.
    pub label: String,
    pub cells: Vec<HeatCell>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeatChart {
    pub key: KeyFigure,
    pub note: String,
    pub weeks: Vec<HeatWeek>,
    pub legend_min: String,
    pub legend_max: String,
    pub caption: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Point {
    /// 0-1 along the chart's days.
    pub x: f64,
    /// 0-1 up the chart.
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AxisTick {
    pub label: String,
    pub x: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RunningChart {
    pub key: KeyFigure,
    pub note: String,
    /// How to read the chart: the line under it.
    pub foot: String,
    pub points: Vec<Point>,
    /// Last year at the same dates; only when last year has data.
    pub last_year: Option<Vec<Point>>,
    pub axis: Vec<AxisTick>,
    pub this_label: String,
    pub last_label: Option<String>,
    /// All time only: what the lit line is called in the legend.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub this_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthHoursBar {
    pub label: String,
    pub hours_label: String,
    pub fraction: f64,
    /// Last year's same month; only when last year has data.
    pub last_year: Option<f64>,
    /// `biggest`, `current` or `normal`.
    pub tone: String,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthsChart {
    pub key: KeyFigure,
    pub note: String,
    /// How to read the chart: the line under it.
    pub foot: String,
    pub bars: Vec<MonthHoursBar>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HourBar {
    pub hour: u32,
    pub fraction: f64,
    pub peak: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DayPart {
    pub label: String,
    pub share_label: String,
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HourChart {
    pub key: KeyFigure,
    pub note: String,
    /// How to read the chart: the line under it.
    pub foot: String,
    pub peak_label: String,
    pub hours: Vec<HourBar>,
    pub parts: Vec<DayPart>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekdayCircle {
    /// "Mon"
    pub label: String,
    pub hours_label: String,
    pub size_px: u32,
    /// Radius against the biggest circle, 0-1.
    pub scale: f64,
    /// Average against the biggest day, 0-1: the height of its bar.
    pub fraction: f64,
    pub weekend: bool,
    pub best: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekChart {
    pub key: KeyFigure,
    pub note: String,
    /// How to read the chart: the line under it.
    pub foot: String,
    pub circles: Vec<WeekdayCircle>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthBucket {
    pub label: String,
    pub short_label: String,
    pub count: usize,
    pub share: f64,
    /// Printed on the bar only from 8%.
    pub share_label: String,
    /// "66 · 21%"
    pub legend: String,
    pub most_common: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthChart {
    pub key: KeyFigure,
    pub note: String,
    /// How to read the chart: the line under it.
    pub foot: String,
    pub buckets: Vec<LengthBucket>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BeforeMoth {
    /// "146.8h"
    pub hours_label: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TimeView {
    /// All time only: the hours from before Moth, which the dated charts cannot place.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub before_moth: Option<BeforeMoth>,
    pub heat: Option<HeatChart>,
    pub running: Option<RunningChart>,
    pub months: Option<MonthsChart>,
    pub hours: Option<HourChart>,
    pub week: Option<WeekChart>,
    pub lengths: Option<LengthChart>,
    /// "Devices": PC / Phone / Steam Deck with hours, share and sitting length. The same data as the Stores tab's `devices`.
    pub devices: Option<super::PlatformsDevices>,
}

pub(super) fn tier(hours: f64) -> u8 {
    if hours <= 0.0 {
        return 0;
    }
    1 + HEAT_TIERS.iter().position(|t| hours < *t).unwrap_or(HEAT_TIERS.len() - 1) as u8
}

fn heat_cell(ctx: &Ctx, year: &WindowFacts, day: NaiveDate, from: NaiveDate) -> HeatCell {
    let blank = day < from || day > ctx.today();
    let hours = year.day_hours.get(&day).copied().unwrap_or(0.0);
    let lang = ctx.lang();
    let when = day_label_dow(lang, day, ctx.today().year());
    HeatCell {
        date: day.to_string(),
        tier: if blank { 0 } else { tier(hours) },
        today: day == ctx.today(),
        blank,
        tip: if blank { String::new() } else if hours > 0.0 { tr_with(lang, "{} · {}", &[&when, &fh(hours)]) } else { tr_with(lang, "{} · no play", &[&when]) },
    }
}

fn since_day(lang: Lang, from: NaiveDate, this_year: i32) -> String {
    if crate::i18n::joins_date(lang) {
        crate::i18n::day_phrase(lang, from, this_year, DatePrep::Since)
    } else {
        tr_with(lang, "since {}", &[&day_label(lang, from, this_year)])
    }
}

fn since_phrase(ctx: &Ctx, year: &WindowFacts, from: NaiveDate) -> String {
    if from > year.span.from {
        since_day(ctx.lang(), from, ctx.today().year())
    } else if is_all(ctx) {
        tr(ctx.lang(), "in all")
    } else {
        ctx.period_phrase()
    }
}

fn heat(ctx: &Ctx, year: &WindowFacts) -> Option<HeatChart> {
    ctx.first_day?;
    let lang = ctx.lang();
    let from = watch_from(ctx, year.span.from);
    let mut day = week_start(ctx, from);
    let mut weeks = vec![];
    let mut last_month = None;
    while day <= ctx.today() {
        let cells: Vec<_> = (0..7).map(|i| heat_cell(ctx, year, day + Duration::days(i), from)).collect();
        let first_shown = cells.iter().position(|c| !c.blank).map(|i| day + Duration::days(i as i64));
        let label = first_shown.filter(|d| last_month != Some(d.month())).map(|d| {
            last_month = Some(d.month());
            month_short(lang, d)
        });
        weeks.push(HeatWeek { label: label.unwrap_or_default(), cells });
        day += Duration::days(7);
    }
    let total_days = (ctx.today() - from).num_days() + 1;
    let played = year.day_hours.len();
    let phrase = since_phrase(ctx, year, from);
    Some(HeatChart {
        key: KeyFigure { value: tr_with(lang, "{} of {}", &[&played.to_string(), &total_days.to_string()]), label: tr(lang, "days played") },
        note: tr_with(lang, "You played on {} of {} days {}. The most played days are highlighted.", &[&played.to_string(), &total_days.to_string(), &phrase]),
        weeks,
        legend_min: tr(lang, "None"),
        legend_max: tr(lang, "3.5h and up"),
        caption: tr(lang, "One cell per day, weeks run left to right. Brighter means longer play."),
    })
}

fn is_all(ctx: &Ctx) -> bool {
    ctx.input.query.window == YearWindow::All
}

fn multi_year(ctx: &Ctx) -> bool {
    is_all(ctx) && ctx.first_day.is_some_and(|d| d.year() != ctx.today().year())
}

fn month_label(ctx: &Ctx, m: NaiveDate) -> String {
    if multi_year(ctx) {
        format!("{} '{:02}", month_short(ctx.lang(), m), m.year() % 100)
    } else {
        month_short(ctx.lang(), m)
    }
}

/// "in Aug", or "in Aug '25" when the chart spans years: the year is its own slot so the month can take a case ending.
fn in_month(ctx: &Ctx, m: NaiveDate) -> String {
    let lang = ctx.lang();
    if let Some(phrase) = crate::i18n::in_month(lang, m.month(), multi_year(ctx).then_some(m.year())) {
        return phrase;
    }
    if multi_year(ctx) {
        tr_with(lang, "in {} {}", &[&month_short(lang, m), &format!("'{:02}", m.year() % 100)])
    } else {
        tr_with(lang, "in {}", &[&month_short(lang, m)])
    }
}

fn cumulative(ctx: &Ctx, from: NaiveDate, days: i64, start: f64) -> Vec<f64> {
    let mut by_day = std::collections::HashMap::new();
    for s in &ctx.sessions {
        *by_day.entry(s.start.date()).or_insert(0.0) += hours_of(s);
    }
    let mut total = start;
    (0..=days)
        .map(|d| {
            total += by_day.get(&(from + Duration::days(d))).copied().unwrap_or(0.0);
            total
        })
        .collect()
}

fn sampled(series: &[f64], max: f64) -> Vec<Point> {
    let n = (series.len() as i64 - 1).max(1);
    series
        .iter()
        .enumerate()
        .filter(|(d, _)| *d as i64 % SAMPLE_EVERY_DAYS == 0 || *d == series.len() - 1)
        .map(|(d, v)| Point { x: d as f64 / n as f64, y: if max > 0.0 { v / max } else { 0.0 } })
        .collect()
}

fn axis(ctx: &Ctx, from: NaiveDate, days: i64) -> Vec<AxisTick> {
    let n = days.max(1) as f64;
    let mut ticks = vec![];
    if ctx.input.query.window == YearWindow::Month {
        return super::shared::week_axis(ctx, from);
    }
    if from.day() != 1 {
        ticks.push(AxisTick { label: day_label(ctx.lang(), from, ctx.today().year()), x: 0.0 });
    }
    let mut m = if from.day() == 1 { first_of_month(from) } else { shift_months(first_of_month(from), 1) };
    while m <= ctx.today() {
        ticks.push(AxisTick { label: if m.month() == 1 { month_label(ctx, m) } else { month_short(ctx.lang(), m) }, x: (m - from).num_days() as f64 / n });
        m = shift_months(m, 1);
    }
    ticks
}

fn running_foot(ctx: &Ctx) -> String {
    tr_with(ctx.lang(), "The line adds up every hour you played {}.", &[&ctx.period_phrase()])
}

fn running(ctx: &Ctx, year: &WindowFacts) -> Option<RunningChart> {
    let lang = ctx.lang();
    let from = watch_from(ctx, year.span.from);
    let days = (ctx.today() - from).num_days();
    let before = year.pre_moth_total();
    let this = cumulative(ctx, from, days, before);
    let total = *this.last()?;
    let last_from = same_day_in_year(from, from.year() - 1);
    let last = cumulative(ctx, last_from, days, 0.0);
    let last_total = last.last().copied().unwrap_or(0.0);
    let has_last = last_total > 0.0 && !is_all(ctx);
    let max = total.max(if has_last { last_total } else { 0.0 }) * 1.05;
    let (key, note) = if has_last {
        let diff = total - last_total;
        (
            KeyFigure { value: format!("{}{}%", if total >= last_total { "+" } else { "−" }, ((total / last_total - 1.0).abs() * 100.0).round() as i64), label: tr(lang, "on last year") },
            if diff >= 0.0 { tr_with(lang, "{} so far, {} ahead of last year at this date.", &[&fh(total), &fh(diff.abs())]) } else { tr_with(lang, "{} so far, {} behind last year at this date.", &[&fh(total), &fh(diff.abs())]) },
        )
    } else {
        let place = if from > year.span.from {
            tr_with(lang, "since Moth started recording on {}", &[&crate::i18n::day_phrase(lang, from, ctx.today().year(), DatePrep::On)])
        } else if is_all(ctx) {
            tr(lang, "in all")
        } else {
            ctx.period_phrase()
        };
        let (total_label, before_label) = (fh(total), fh(before));
        let note = match (is_all(ctx), before > 0.0) {
            (true, true) => tr_with(lang, "{} in all, {} of it from before Moth.", &[&total_label, &before_label]),
            (true, false) => tr_with(lang, "{} in all.", &[&total_label]),
            (false, true) => tr_with(lang, "{} so far, {}, {} of it from before Moth.", &[&total_label, &place, &before_label]),
            (false, false) => tr_with(lang, "{} so far, {}.", &[&total_label, &place]),
        };
        (KeyFigure { value: fh(total), label: if is_all(ctx) { tr(lang, "in all") } else { tr(lang, "so far") } }, note)
    };
    Some(RunningChart {
        key,
        note,
        foot: if has_last {
            format!("{} {}", running_foot(ctx), tr(lang, "The dashed line is last year at the same date."))
        } else if is_all(ctx) {
            tr(lang, "The line starts at the hours you had before Moth and adds every hour recorded since.").to_string()
        } else {
            running_foot(ctx)
        },
        points: sampled(&this, max),
        last_year: has_last.then(|| sampled(&last, max)),
        axis: axis(ctx, from, days),
        this_label: fh(total),
        last_label: has_last.then(|| fh(last_total)),
        this_name: match ctx.input.query.window {
            YearWindow::All => Some(tr(lang, "In all")),
            YearWindow::Month => Some(tr(lang, "This month")),
            YearWindow::Year => None,
        },
    })
}

fn month_rows(ctx: &Ctx, year: &WindowFacts) -> Vec<(NaiveDate, f64, f64)> {
    let Some(first) = ctx.first_day else { return vec![] };
    let mut start = first_of_month(first.max(year.span.from));
    let mut rows = vec![];
    while start <= ctx.today() {
        let end = shift_months(start, 1) - Duration::days(1);
        let from = shift_months(start, -12);
        let last_year = ctx.hours_between(Span { from, to: shift_months(from, 1) - Duration::days(1) });
        rows.push((start, ctx.hours_between(Span { from: start, to: end }), last_year));
        start = shift_months(start, 1);
    }
    rows.retain(|r| r.1 > 0.0);
    rows
}

fn best_month(rows: &[(NaiveDate, f64, f64)]) -> Option<usize> {
    rows.iter().enumerate().filter(|(_, r)| r.1 > 0.0).max_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then(b.0.cmp(&a.0))).map(|(i, _)| i)
}

fn month_bar(ctx: &Ctx, rows: &[(NaiveDate, f64, f64)], i: usize, max: f64, best: Option<usize>, has_last: bool) -> MonthHoursBar {
    let (m, h, ly) = rows[i];
    let lang = ctx.lang();
    let name = month_label(ctx, m);
    let tone = if i == rows.len() - 1 && m == first_of_month(ctx.today()) {
        "current"
    } else if rows.len() > 1 && best == Some(i) {
        "biggest"
    } else {
        "normal"
    };
    MonthHoursBar {
        label: name.clone(),
        hours_label: fh(h),
        fraction: if max > 0.0 { h / max } else { 0.0 },
        last_year: has_last.then(|| if max > 0.0 { ly / max } else { 0.0 }),
        tone: tone.into(),
        tip: if has_last { tr_with(lang, "{} · {} (last year {})", &[&name, &fh(h), &fh(ly)]) } else { tr_with(lang, "{} · {}", &[&name, &fh(h)]) },
    }
}

fn months_headline(ctx: &Ctx, rows: &[(NaiveDate, f64, f64)], best: Option<usize>) -> (KeyFigure, String) {
    let lang = ctx.lang();
    match best {
        Some(i) if rows.len() > 1 => (
            KeyFigure { value: fh(rows[i].1), label: in_month(ctx, rows[i].0) },
            sentence_case(&tr_with(lang, "{} was your biggest month at {}.", &[&month_label(ctx, rows[i].0), &fh(rows[i].1)])),
        ),
        _ => {
            let (m, h, _) = rows[rows.len() - 1];
            (KeyFigure { value: fh(h), label: in_month(ctx, m) }, tr_with(lang, "Only {} so far, at {}.", &[&month_full_n(lang, m.month()), &fh(h)]))
        }
    }
}

fn months(ctx: &Ctx, year: &WindowFacts) -> Option<MonthsChart> {
    let rows = month_rows(ctx, year);
    if rows.is_empty() {
        return None;
    }
    let lang = ctx.lang();
    let has_last = ctx.has_last_year() && !is_all(ctx);
    let max = rows.iter().map(|r| r.1.max(if has_last { r.2 } else { 0.0 })).fold(0.0, f64::max);
    let best = best_month(&rows);
    let bars = (0..rows.len()).map(|i| month_bar(ctx, &rows, i, max, best, has_last)).collect();
    let (key, mut note) = months_headline(ctx, &rows, best);
    if ctx.input.query.window == YearWindow::Month {
        note = tr_with(lang, "This year: {}", &[&note]);
    }
    let foot = if has_last {
        tr(lang, "Bars are this year. Lines are the same month last year. Highlighted: your biggest month and this month.")
    } else if is_all(ctx) {
        tr(lang, "Bars are months. Hours from before Moth are in the total, not on a bar. Highlighted: your biggest month and this month.")
    } else {
        tr(lang, "Bars are this year. Highlighted: your biggest month and this month.")
    };
    Some(MonthsChart { key, note, foot, bars })
}

fn part(buckets: &[f64; 24], from: usize, to: usize) -> f64 {
    let total: f64 = buckets.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    (from..to).map(|h| buckets[h % 24]).sum::<f64>() / total
}

fn hour_chart(ctx: &Ctx, year: &WindowFacts) -> Option<HourChart> {
    let b = &year.hour_buckets;
    let max = b.iter().copied().fold(0.0, f64::max);
    if max <= 0.0 {
        return None;
    }
    let peak = b.iter().position(|h| *h == max)?;
    let lang = ctx.lang();
    let late = late_hours_share(year);
    let peak_label = format!("{peak:02}:00");
    let parts = [(tr(lang, "Morning 06–12"), 6, 12), (tr(lang, "Afternoon 12–18"), 12, 18), (tr(lang, "Evening 18–22"), 18, 22), (tr(lang, "Late night 22–06"), 22, 30)]
        .into_iter()
        .map(|(label, a, z)| DayPart { label, share_label: pct(part(b, a, z)), fraction: part(b, a, z) })
        .collect();
    Some(HourChart {
        key: KeyFigure { value: pct(late), label: tr(lang, "after 21:00") },
        foot: if is_all(ctx) { tr(lang, "Hours played by time of day. Hours from before Moth are left out. The largest wedge is when you play most.") } else { tr(lang, "Hours played by time of day. The largest wedge is when you play most.") },
        note: tr_with(lang, "You play most at {}. {} of your play is after 21:00.", &[&peak_label, &pct(late)]),
        hours: b.iter().enumerate().map(|(h, v)| HourBar { hour: h as u32, fraction: v / max, peak: h == peak, tip: format!("{h:02}:00 · {}", fh(*v)) }).collect(),
        peak_label,
        parts,
    })
}

pub(super) fn weekday_averages(ctx: &Ctx, year: &WindowFacts) -> [f64; 7] {
    let from = watch_from(ctx, year.span.from);
    let to = year.span.to.min(ctx.today());
    let (mut sum, mut count) = ([0.0; 7], [0u32; 7]);
    let mut d = from;
    while d <= to {
        let w = d.weekday().num_days_from_monday() as usize;
        sum[w] += year.day_hours.get(&d).copied().unwrap_or(0.0);
        count[w] += 1;
        d += Duration::days(1);
    }
    std::array::from_fn(|i| if count[i] > 0 { sum[i] / count[i] as f64 } else { 0.0 })
}

#[cfg(test)]
pub(super) fn weekend_sentence_for_test(avg: &[f64; 7]) -> String {
    weekend_sentence(Lang::English, avg)
}

fn weekend_sentence(lang: Lang, avg: &[f64; 7]) -> String {
    let weekend = (avg[5] + avg[6]) / 2.0;
    let weekdays = avg[..5].iter().sum::<f64>() / 5.0;
    if weekdays <= 0.0 {
        return String::new();
    }
    let gap = (weekend / weekdays - 1.0).abs();
    if gap < 0.1 {
        return format!(" {}", tr(lang, "Weekends and weekdays run about the same."));
    }
    if weekend >= weekdays {
        format!(" {}", tr_with(lang, "Weekends run {}% longer than weekdays.", &[&(((weekend / weekdays - 1.0) * 100.0).round() as i64).to_string()]))
    } else {
        format!(" {}", tr_with(lang, "Weekends run {}% shorter than weekdays.", &[&(((1.0 - weekend / weekdays) * 100.0).round() as i64).to_string()]))
    }
}

fn week_chart(ctx: &Ctx, year: &WindowFacts) -> Option<WeekChart> {
    let lang = ctx.lang();
    let avg = weekday_averages(ctx, year);
    let max = avg.iter().copied().fold(0.0, f64::max);
    if max <= 0.0 {
        return None;
    }
    let best = avg.iter().position(|a| *a == max)?;
    let circles = (0..7)
        .map(|i| {
            let scale = (avg[i] / max).sqrt();
            WeekdayCircle {
                label: weekday_short_n(lang, i),
                hours_label: fh(avg[i]),
                size_px: (CIRCLE_BASE_PX + scale * CIRCLE_RANGE_PX).round() as u32,
                scale,
                fraction: (avg[i] / max * 10_000.0).round() / 10_000.0,
                weekend: i >= 5,
                best: i == best,
                tip: tr_with(lang, "{} · {} on average", &[&weekday_full_n(lang, i), &fh(avg[i])]),
            }
        })
        .collect();
    Some(WeekChart {
        key: KeyFigure { value: weekday_short_n(lang, best), label: tr_with(lang, "{} on average", &[&fh(max)]) },
        note: format!("{}{}", tr_with(lang, "{}s are your biggest day at {} on average.", &[&weekday_full_n(lang, best), &fh(max)]), weekend_sentence(lang, &avg)),
        foot: if is_all(ctx) { tr(lang, "Average hours per weekday. Bigger marks mean more hours. Hours from before Moth are left out.") } else { tr(lang, "Average hours per weekday. Bigger marks mean more hours.") },
        circles,
    })
}

fn bucket_of(minutes: f64) -> usize {
    [30.0, 60.0, 120.0, 180.0].iter().position(|b| minutes < *b).unwrap_or(4)
}

fn length_chart(ctx: &Ctx, year: &WindowFacts) -> Option<LengthChart> {
    let lang = ctx.lang();
    let total = year.sessions.len();
    if total == 0 {
        return None;
    }
    let mut counts = [0usize; 5];
    for s in &year.sessions {
        counts[bucket_of(s.minutes)] += 1;
    }
    let most = counts.iter().enumerate().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0))).map(|(i, _)| i)?;
    let longest = year.sessions.iter().max_by(|a, b| a.minutes.total_cmp(&b.minutes))?;
    let table = lengths(lang);
    let buckets = table
        .iter()
        .enumerate()
        .map(|(i, (label, short, _))| {
            let share = counts[i] as f64 / total as f64;
            LengthBucket { label: label.clone(), short_label: short.clone(), count: counts[i], share, share_label: if share >= LABEL_MIN_SHARE { pct(share) } else { String::new() }, legend: tr_with(lang, "{} · {}", &[&counts[i].to_string(), &pct(share)]), most_common: i == most }
        })
        .collect();
    Some(LengthChart {
        key: KeyFigure { value: table[most].1.clone(), label: tr(lang, "most sessions") },
        note: tr_with(lang, "Most of your sessions run {}. Your longest was {} of {}.", &[&table[most].2, &fh(hours_of(longest)), &ctx.name(&longest.appid)]),
        foot: if is_all(ctx) { tr(lang, "Every session, short on the left to long on the right.") } else { tr_with(lang, "Every session {}, short on the left to long on the right.", &[&ctx.period_phrase()]) },
        buckets,
    })
}

pub(crate) fn build(ctx: &Ctx, year: &WindowFacts, months_of: &WindowFacts) -> TimeView {
    let lang = ctx.lang();
    let before_moth = (is_all(ctx) && year.has_pre_moth()).then(|| BeforeMoth { hours_label: fh(year.pre_moth_total()), note: tr(lang, "These hours have no date. Charts show only dated days; totals include them.") });
    TimeView { before_moth, heat: heat(ctx, year), running: running(ctx, year), months: months(ctx, months_of), hours: hour_chart(ctx, year), week: week_chart(ctx, year), lengths: length_chart(ctx, year), devices: super::platforms::devices(lang, year) }
}
