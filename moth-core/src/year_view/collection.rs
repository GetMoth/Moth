//! The Collection tab (v20 §8.4, Gate 1). "Added" means first seen in a store
//! sync after that store's first one; games there at the first sync are
//! "already had". Release years come from Steam; unknown shows as "—".

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::dates::{month_full_n, month_short};
use super::facts::{first_of_month, shift_months, watch_from, Ctx, Span, WindowFacts};
use super::overview::CoverRef;
use super::shared::{along, cover, unit, hours_map, key, month_axis, sentence_case, share_label, PINK, TEAL, VIOLET};
use super::time::{AxisTick, KeyFigure};
use super::{Acquired, YearGame, YearWindow};
use crate::format::fh;
use crate::i18n::{self, tr, tr_plural, tr_plural_with, tr_with, Lang};
use crate::numeric::median;

const SHELF_ROWS: usize = 30;
const ERA_MAX_DOTS: u32 = 18;
const ERA_MAX_YEARS: i32 = 60;
const PEOPLE_COVERS: usize = 4;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionStat {
    pub value: String,
    pub label: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionSummary {
    pub kicker: String,
    pub lead: String,
    pub stats: Vec<CollectionStat>,
    /// What "added" can and can't mean here.
    pub limits: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthFlow {
    pub month: u32,
    pub label: String,
    pub added: u32,
    pub new_release: u32,
    pub older: u32,
    pub finished: u32,
    /// Bar heights against the busiest month, 0-1.
    pub new_fraction: f64,
    pub older_fraction: f64,
    pub finished_fraction: f64,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionFlow {
    pub key: KeyFigure,
    pub note: String,
    pub new_label: String,
    pub older_label: String,
    pub months: Vec<MonthFlow>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EraColumn {
    /// "'25", or "—" for games with no known release year.
    pub label: String,
    pub year: Option<i32>,
    pub added: u32,
    /// Dots drawn above the line.
    pub dots: u32,
    pub hours: f64,
    pub hours_label: String,
    pub fraction: f64,
    pub new_release: bool,
    /// The most-played game of that year.
    pub cover: Option<CoverRef>,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionEra {
    pub key: KeyFigure,
    pub note: String,
    pub columns: Vec<EraColumn>,
    pub caption: String,
    /// All time only: the legend's words for the dots and the bars.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub added_legend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub hours_legend: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfRow {
    pub game: CoverRef,
    /// "2023 release"
    pub release_label: Option<String>,
    pub new_release: bool,
    pub added: f64,
    /// First played, 0-1 along the chart; None while unopened.
    pub played: Option<f64>,
    /// Where the line ends: first play, or today.
    pub until: f64,
    pub wait_days: Option<i64>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionShelf {
    pub key: KeyFigure,
    pub note: String,
    pub axis: Vec<AxisTick>,
    pub rows: Vec<ShelfRow>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PeopleGroup {
    /// `fresh`, `dig` or `back`.
    pub key: String,
    pub label: String,
    pub sub: String,
    pub color: String,
    pub share: f64,
    pub share_label: String,
    /// "116.6h · 8 games"
    pub hours_label: String,
    pub games: Vec<CoverRef>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionPeople {
    pub key: KeyFigure,
    pub note: String,
    pub groups: Vec<PeopleGroup>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthGroup {
    /// `short`, `medium` or `long`.
    pub key: String,
    pub label: String,
    pub sub: String,
    pub color: String,
    pub count: usize,
    pub finished: usize,
    /// Finish rate, 0-1; 0 when nothing in the group.
    pub rate: f64,
    pub rate_label: String,
    /// "3 of 5 finished"
    pub line: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionLengths {
    pub key: KeyFigure,
    pub note: String,
    pub groups: Vec<LengthGroup>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CollectionView {
    pub summary: Option<CollectionSummary>,
    pub flow: Option<CollectionFlow>,
    pub era: Option<CollectionEra>,
    pub shelf: Option<CollectionShelf>,
    pub people: Option<CollectionPeople>,
    pub lengths: Option<CollectionLengths>,
}

pub(crate) fn added_in<'a>(ctx: &Ctx<'a>, span: Span) -> Vec<(&'a YearGame, NaiveDate)> {
    let mut out: Vec<(&YearGame, NaiveDate)> = ctx
        .input
        .games
        .iter()
        .filter_map(|g| match g.acquired {
            Acquired::Added(d) if span.contains(d) => Some((g, d)),
            _ => None,
        })
        .collect();
    out.sort_by_key(|(g, d)| (*d, g.appid.clone()));
    out
}

fn is_all(ctx: &Ctx) -> bool {
    ctx.input.query.window == YearWindow::All
}

fn period(ctx: &Ctx) -> String {
    if is_all(ctx) { tr(ctx.lang(), "since Moth started recording") } else { ctx.period_phrase() }
}

fn first_played<'a>(ctx: &Ctx<'a>) -> BTreeMap<&'a str, NaiveDate> {
    let mut out: BTreeMap<&str, NaiveDate> = BTreeMap::new();
    for s in &ctx.sessions {
        let e = out.entry(s.appid.as_str()).or_insert(s.start.date());
        *e = (*e).min(s.start.date());
    }
    out
}

pub(crate) fn new_release(ctx: &Ctx, g: &YearGame) -> bool {
    g.release_year.is_some_and(|y| y >= ctx.today().year() - 1)
}

fn stat(value: String, label: String, color: &str) -> CollectionStat {
    CollectionStat { value, label, color: color.into() }
}

fn summary(ctx: &Ctx, year: &WindowFacts, added: &[(&YearGame, NaiveDate)]) -> Option<CollectionSummary> {
    ctx.first_day?;
    let started = added.iter().filter(|(g, _)| first_played(ctx).contains_key(g.appid.as_str())).count();
    let finished = year.finished.len();
    let net = added.len() as i64 - finished as i64;
    let already = ctx.input.games.iter().filter(|g| g.acquired == Acquired::AlreadyHad).count();
    let lang = ctx.lang();
    let (fin, when) = (finished as i64, period(ctx));
    let lead = if added.is_empty() {
        let done = if finished == 0 { tr_with(lang, "You haven't finished any yet {}.", &[&when]) } else { tr_plural_with(lang, fin, "You finished {} game {}.", "You finished {} games {}.", &[&when]) };
        if ctx.input.query.window == YearWindow::Month {
            tr_with(lang, "No games added {}. {}", &[&ctx.period_phrase(), &done])
        } else {
            tr_with(lang, "No new games in your stores since Moth first read them. {}", &[&done])
        }
    } else {
        let n = added.len() as i64;
        let begun = if started == 0 {
            tr_plural_with(lang, n, "You added {} game {} and haven't started any of them.", "You added {} games {} and haven't started any of them.", &[&when])
        } else if started == added.len() {
            tr_plural_with(lang, n, "You added {} game {} and started all of them.", "You added {} games {} and started all of them.", &[&when])
        } else {
            tr_plural_with(lang, n, "You added {} game {} and started {} of them.", "You added {} games {} and started {} of them.", &[&when, &started.to_string()])
        };
        let (gain, lost) = (net.to_string(), (-net).to_string());
        let done = match (finished == 0, net.cmp(&0)) {
            (true, std::cmp::Ordering::Equal) => tr(lang, "You haven't finished any yet, so your backlog stayed the same size."),
            (true, std::cmp::Ordering::Greater) => tr_with(lang, "You haven't finished any yet, so your backlog grew by {}.", &[&gain]),
            (true, std::cmp::Ordering::Less) => tr_with(lang, "You haven't finished any yet, so your backlog shrank by {}.", &[&lost]),
            (false, std::cmp::Ordering::Equal) => tr_plural_with(lang, fin, "You finished {} game {}, so your backlog stayed the same size.", "You finished {} games {}, so your backlog stayed the same size.", &[&when]),
            (false, std::cmp::Ordering::Greater) => tr_plural_with(lang, fin, "You finished {} game {}, so your backlog grew by {}.", "You finished {} games {}, so your backlog grew by {}.", &[&when, &gain]),
            (false, std::cmp::Ordering::Less) => tr_plural_with(lang, fin, "You finished {} game {}, so your backlog shrank by {}.", "You finished {} games {}, so your backlog shrank by {}.", &[&when, &lost]),
        };
        format!("{begun} {done}")
    };
    Some(CollectionSummary {
        kicker: match ctx.input.query.window {
            YearWindow::All => tr(lang, "Collection, all time"),
            YearWindow::Month => tr_with(lang, "Collection {}", &[&ctx.period_phrase()]),
            YearWindow::Year => tr_with(lang, "Collection in {}", &[&ctx.today().year().to_string()]),
        },
        lead,
        stats: vec![
            stat(added.len().to_string(), tr(lang, "games added"), PINK),
            stat(started.to_string(), tr(lang, "of them started"), VIOLET),
            stat(finished.to_string(), if is_all(ctx) { tr(lang, "finished in all") } else { tr_with(lang, "finished {}", &[&ctx.period_phrase()]) }, TEAL),
            stat(format!("{}{net}", if net >= 0 { "+" } else { "" }), tr(lang, "to the backlog"), "#eeeaf7"),
        ],
        limits: limits(ctx, already),
    })
}

fn limits(ctx: &Ctx, already: usize) -> String {
    let lang = ctx.lang();
    let base = tr_plural(
        lang,
        already as i64,
        "{} game was in your library when Moth first read the store, so it isn't counted as added.",
        "{} games were in your library when Moth first read the store, so they aren't counted as added.",
    );
    if ctx.input.games.iter().all(|g| g.release_year.is_none()) {
        format!("{base} {}", tr(lang, "No release years from Steam yet."))
    } else {
        base
    }
}

fn month_spans(ctx: &Ctx, from: NaiveDate) -> Vec<Span> {
    let mut start = first_of_month(from);
    let mut out = vec![];
    while start <= ctx.today() {
        out.push(Span { from: start.max(from), to: (shift_months(start, 1) - Duration::days(1)).min(ctx.today()) });
        start = shift_months(start, 1);
    }
    out
}

fn flow_month(ctx: &Ctx, year: &WindowFacts, span: Span, added: &[(&YearGame, NaiveDate)], with_year: bool) -> MonthFlow {
    let here: Vec<&YearGame> = added.iter().filter(|(_, d)| span.contains(*d)).map(|(g, _)| *g).collect();
    let new = here.iter().filter(|g| new_release(ctx, g)).count() as u32;
    let finished = year.finished.iter().filter(|g| g.finished_on.is_some_and(|d| span.contains(d))).count() as u32;
    let lang = ctx.lang();
    let label = if with_year { format!("{} '{:02}", month_short(lang, span.from), span.from.year() % 100) } else { month_short(lang, span.from) };
    MonthFlow {
        month: span.from.month(),
        added: here.len() as u32,
        new_release: new,
        older: here.len() as u32 - new,
        finished,
        new_fraction: 0.0,
        older_fraction: 0.0,
        finished_fraction: 0.0,
        tip: tr_with(lang, "{}: {} added ({} new releases), {} finished", &[&label, &here.len().to_string(), &new.to_string(), &finished.to_string()]),
        label,
    }
}

pub(super) fn flow_note(months: &[MonthFlow], added: &[(&YearGame, NaiveDate)], ctx: &Ctx) -> String {
    let lang = ctx.lang();
    let total = added.len();
    if total == 0 {
        return tr(lang, "No games added since Moth first read your stores. Games already in your library then don't count as added.");
    }
    let Some(best) = months.iter().max_by(|a, b| a.added.cmp(&b.added).then(b.month.cmp(&a.month))) else { return String::new() };
    let new: u32 = months.iter().map(|m| m.new_release).sum();
    let unknown = added.iter().filter(|(g, _)| g.release_year.is_none()).count();
    let y = ctx.today().year();
    let most = tr_plural_with(lang, i64::from(best.added), "{2} brought the most, {1} game.", "{2} brought the most, {1} games.", &[&month_full_n(lang, best.month)]);
    let most = if ctx.input.query.window == YearWindow::Month { most } else { sentence_case(&most) };
    let older = tr_plural_with(
        lang,
        i64::from(total as u32 - new),
        "{2} of the {3} you added came out in {4} or {5}; the other {1} was an older game.",
        "{2} of the {3} you added came out in {4} or {5}; the other {1} were older games.",
        &[&new.to_string(), &total.to_string(), &(y - 1).to_string(), &y.to_string()],
    );
    let mut note = format!("{most} {older}");
    if unknown > 0 {
        note.push_str(&format!(" {}", tr_plural(lang, unknown as i64, "{} had no release year and is counted with the older games.", "{} had no release year and are counted with the older games.")));
    }
    if ctx.input.query.window == YearWindow::Month {
        tr_with(lang, "This year: {}", &[&note])
    } else {
        note
    }
}

fn flow(ctx: &Ctx, year: &WindowFacts, added: &[(&YearGame, NaiveDate)]) -> Option<CollectionFlow> {
    let from = added.first().map_or(watch_from(ctx, year.span.from), |(_, d)| (*d).min(watch_from(ctx, year.span.from)));
    let with_year = is_all(ctx) && from.year() != ctx.today().year();
    let all: Vec<MonthFlow> = month_spans(ctx, from).into_iter().map(|s| flow_month(ctx, year, s, added, with_year)).collect();
    let busy = |m: &MonthFlow| m.added > 0 || m.finished > 0;
    let (first, last) = (all.iter().position(busy)?, all.iter().rposition(busy)?);
    let mut months: Vec<MonthFlow> = all.into_iter().skip(first).take(last - first + 1).collect();
    let max = months.iter().map(|m| m.added.max(m.finished)).max().unwrap_or(1).max(1) as f64;
    for m in &mut months {
        m.new_fraction = unit(m.new_release as f64 / max);
        m.older_fraction = unit(m.older as f64 / max);
        m.finished_fraction = unit(m.finished as f64 / max);
    }
    let new: u32 = months.iter().map(|m| m.new_release).sum();
    let lang = ctx.lang();
    let figure = if added.is_empty() { key("0", tr(lang, "games added")) } else { key(share_label(new as f64 / added.len() as f64), tr(lang, "were new releases")) };
    let y = ctx.today().year();
    Some(CollectionFlow {
        key: figure,
        note: flow_note(&months, added, ctx),
        new_label: tr_with(lang, "Added, released {}–{}", &[&(y - 1).to_string(), &format!("{:02}", y % 100)]),
        older_label: tr(lang, "Added, older games"),
        months,
        caption: tr(lang, "Above the line: games added since Moth first read your stores, by release date. Below the line: games you finished."),
    })
}

struct EraBucket<'a> {
    hours: f64,
    added: u32,
    top: Option<(&'a str, f64)>,
}

fn era_buckets<'a>(year: &WindowFacts, ctx: &'a Ctx, added: &[(&YearGame, NaiveDate)]) -> BTreeMap<Option<i32>, EraBucket<'a>> {
    let hours = hours_map(year);
    let mut out: BTreeMap<Option<i32>, EraBucket> = BTreeMap::new();
    for g in &ctx.input.games {
        let h = hours.get(g.appid.as_str()).copied().unwrap_or(0.0);
        let is_added = added.iter().any(|(a, _)| a.appid == g.appid);
        if h <= 0.0 && !is_added {
            continue;
        }
        let b = out.entry(g.release_year.map(|y| y.clamp(ctx.today().year() - ERA_MAX_YEARS, ctx.today().year()))).or_insert(EraBucket { hours: 0.0, added: 0, top: None });
        b.hours += h;
        b.added += u32::from(is_added);
        if h > 0.0 && b.top.is_none_or(|t| h > t.1) {
            b.top = Some((g.appid.as_str(), h));
        }
    }
    out
}

fn era_column(ctx: &Ctx, year: Option<i32>, b: Option<&EraBucket>, max: f64) -> EraColumn {
    let (hours, added) = b.map_or((0.0, 0), |b| (b.hours, b.added));
    let label = year.map_or("—".to_string(), |y| format!("'{:02}", y % 100));
    let lang = ctx.lang();
    let name = year.map_or_else(|| tr(lang, "No release year"), |y| y.to_string());
    EraColumn {
        tip: if hours > 0.0 { tr_with(lang, "{}: {} added, {} played", &[&name, &added.to_string(), &fh(hours)]) } else { tr_with(lang, "{}: {} added, nothing played", &[&name, &added.to_string()]) },
        label,
        year,
        added,
        dots: added.min(ERA_MAX_DOTS),
        hours,
        hours_label: if hours > 0.0 { fh(hours) } else { String::new() },
        fraction: unit(hours / max),
        new_release: year.is_some_and(|y| y >= ctx.today().year() - 1),
        cover: b.and_then(|b| b.top).map(|(a, _)| cover(ctx, a)),
    }
}

fn era_note(ctx: &Ctx, buckets: &BTreeMap<Option<i32>, EraBucket>, added: &[(&YearGame, NaiveDate)]) -> (String, String) {
    let today_y = ctx.today().year();
    let known: Vec<(i32, f64)> = buckets.iter().filter_map(|(y, b)| y.map(|y| (y, b.hours))).filter(|(_, h)| *h > 0.0).collect();
    let total: f64 = known.iter().map(|(_, h)| h).sum();
    let age = known.iter().map(|(y, h)| h * (today_y - y) as f64).sum::<f64>() / total;
    let recent = known.iter().filter(|(y, _)| *y >= today_y - 1).map(|(_, h)| h).sum::<f64>() / total;
    let ages: Vec<f64> = added.iter().filter_map(|(g, _)| g.release_year).map(|y| (today_y - y) as f64).collect();
    let lang = ctx.lang();
    let added_part = if ages.is_empty() { String::new() } else { format!("{} ", tr_with(lang, "The games you added were {} years old on average.", &[&i18n::decimal(lang, ages.iter().sum::<f64>() / ages.len() as f64, 1)])) };
    let oldest = known.iter().map(|(y, _)| *y).min().and_then(|y| buckets[&Some(y)].top.map(|t| (y, t.0)));
    let oldest_part = oldest.map_or(String::new(), |(y, a)| format!(" {}", tr_with(lang, "The oldest was {}, from {}.", &[&ctx.name(a), &y.to_string()])));
    let unknown = buckets.get(&None).filter(|b| b.hours > 0.0).map_or(String::new(), |_| format!(" {}", tr(lang, "Games with no release year are left out of the ages.")));
    let age_label = i18n::decimal(lang, age, 1);
    let played = tr_with(lang, "The games you played were {} years old on average, with {}% of your hours on {} and {} releases.", &[&age_label, &((recent * 100.0).round() as i64).to_string(), &(today_y - 1).to_string(), &today_y.to_string()]);
    (tr_with(lang, "{} yrs", &[&age_label]), format!("{added_part}{played}{oldest_part}{unknown}"))
}

fn era(ctx: &Ctx, year: &WindowFacts, added: &[(&YearGame, NaiveDate)]) -> Option<CollectionEra> {
    let buckets = era_buckets(year, ctx, added);
    let known: Vec<i32> = buckets.keys().filter_map(|y| *y).collect();
    let first = *known.iter().min()?;
    if buckets.iter().all(|(y, b)| y.is_none() || b.hours <= 0.0) {
        return None;
    }
    let max = buckets.values().map(|b| b.hours).fold(0.0, f64::max).max(0.1);
    let mut columns: Vec<EraColumn> = (first..=ctx.today().year()).map(|y| era_column(ctx, Some(y), buckets.get(&Some(y)), max)).collect();
    if let Some(b) = buckets.get(&None) {
        columns.push(era_column(ctx, None, Some(b), max));
    }
    let (value, note) = era_note(ctx, &buckets, added);
    let lang = ctx.lang();
    Some(CollectionEra {
        key: key(value, tr(lang, "age of what you played")),
        note,
        columns,
        caption: if is_all(ctx) {
            tr(lang, "Columns are release years from Steam. Dots are games you added; bars are hours played. The cover is your most-played game that year. Games with no date are under \"—\".")
        } else {
            tr_with(lang, "Columns are release years from Steam. Dots are games you added {}; bars are hours played. The cover is your most-played game that year. Games with no date are under \"—\".", &[&ctx.period_phrase()])
        },
        added_legend: match ctx.input.query.window {
            YearWindow::All => Some(tr(lang, "One game added since Moth started recording")),
            YearWindow::Month => Some(tr_with(lang, "One game added {}", &[&ctx.period_phrase()])),
            YearWindow::Year => None,
        },
        hours_legend: match ctx.input.query.window {
            YearWindow::All => Some(tr(lang, "Hours played, with those from before Moth")),
            YearWindow::Month => Some(tr_with(lang, "Hours played {}", &[&ctx.period_phrase()])),
            YearWindow::Year => None,
        },
    })
}

fn wait_label(lang: Lang, wait: Option<i64>, unopened_days: i64) -> String {
    match wait {
        Some(0) => tr(lang, "Played the day it arrived"),
        Some(d) => tr_plural(lang, d, "{} day to first play", "{} days to first play"),
        None => tr_plural(lang, unopened_days, "Unopened, {} day", "Unopened, {} days"),
    }
}

fn shelf_row(ctx: &Ctx, from: NaiveDate, played: &BTreeMap<&str, NaiveDate>, g: &YearGame, added_on: NaiveDate) -> ShelfRow {
    let first = played.get(g.appid.as_str()).copied();
    let wait = first.map(|f| (f - added_on).num_days().max(0));
    let end = first.unwrap_or(ctx.today());
    ShelfRow {
        game: CoverRef { appid: g.appid.clone(), name: g.name.clone() },
        release_label: g.release_year.map(|y| tr_with(ctx.lang(), "{} release", &[&y.to_string()])),
        new_release: new_release(ctx, g),
        added: along(ctx, from, added_on),
        played: first.map(|f| along(ctx, from, f.max(added_on))),
        until: along(ctx, from, end.max(added_on)),
        wait_days: wait,
        label: wait_label(ctx.lang(), wait, (ctx.today() - added_on).num_days()),
    }
}

fn shelf(ctx: &Ctx, added: &[(&YearGame, NaiveDate)]) -> Option<CollectionShelf> {
    let from = added.first()?.1;
    let played = first_played(ctx);
    let skip = added.len().saturating_sub(SHELF_ROWS);
    let rows: Vec<ShelfRow> = added.iter().skip(skip).map(|(g, d)| shelf_row(ctx, from, &played, g, *d)).collect();
    let waits: Vec<f64> = rows.iter().filter_map(|r| r.wait_days).map(|d| d as f64).collect();
    let unopened = rows.iter().filter(|r| r.wait_days.is_none()).count();
    let lang = ctx.lang();
    let still = tr_with(lang, "{} of these are still unopened.", &[&unopened.to_string()]);
    let (figure, note) = if waits.is_empty() {
        (key("–", tr(lang, "none opened yet")), still)
    } else {
        let med = median(&waits).round() as i64;
        let days = tr_plural(lang, med, "{} day", "{} days");
        (key(days.clone(), tr(lang, "typical wait to play")), format!("{} {still}", tr_with(lang, "You usually start new games within {} of getting them.", &[&days])))
    };
    Some(CollectionShelf { key: figure, note, axis: month_axis(ctx, from), rows })
}

fn people_category(g: &YearGame, year_hours: f64, is_added: bool) -> &'static str {
    if g.lifetime_hours - year_hours > 0.05 {
        "back"
    } else if is_added {
        "fresh"
    } else {
        "dig"
    }
}

fn people_all(lang: Lang) -> [(&'static str, String, String, &'static str); 3] {
    [
        ("fresh", tr(lang, "New since Moth"), tr(lang, "Added and first played since Moth started recording"), PINK),
        ("dig", tr(lang, "From the backlog"), tr(lang, "Owned before, first played since Moth started recording"), VIOLET),
        ("back", tr(lang, "Returning games"), tr(lang, "Games with hours from before Moth"), TEAL),
    ]
}

fn people(ctx: &Ctx, year: &WindowFacts, added: &[(&YearGame, NaiveDate)]) -> Option<CollectionPeople> {
    let hours = hours_map(year);
    let mut by: BTreeMap<&str, Vec<(&YearGame, f64)>> = BTreeMap::new();
    for (appid, h) in &year.game_hours {
        let Some(g) = ctx.game(appid) else { continue };
        let cat = people_category(g, *h - year.pre_moth_of(appid), added.iter().any(|(a, _)| a.appid == g.appid));
        by.entry(cat).or_default().push((g, hours[appid.as_str()]));
    }
    let total: f64 = by.values().flatten().map(|(_, h)| h).sum();
    if total <= 0.0 {
        return None;
    }
    let lang = ctx.lang();
    let p = ctx.period_phrase();
    let named = [
        ("fresh", tr_with(lang, "New {}", &[&p]), tr_with(lang, "Added and first played {}", &[&p]), PINK),
        ("dig", tr(lang, "From the backlog"), tr_with(lang, "Owned before, first played {}", &[&p]), VIOLET),
        ("back", tr(lang, "Returning games"), tr_with(lang, "Games you'd played before {}", &[&ctx.period_name()]), TEAL),
    ];
    let group = |k: &str, label: &str, sub: &str, color: &str| people_group(lang, by.get(k).map_or(&[][..], Vec::as_slice), k, label, sub, color, total);
    let groups: Vec<PeopleGroup> = if is_all(ctx) { people_all(lang).iter().map(|(k, label, sub, color)| group(k, label, sub, color)).collect() } else { named.iter().map(|(k, label, sub, color)| group(k, label, sub, color)).collect() };
    let top = groups.iter().max_by(|a, b| a.share.total_cmp(&b.share))?;
    let share = |k: &str| groups.iter().find(|g| g.key == k).map_or(0.0, |g| g.share);
    Some(CollectionPeople {
        key: key(top.share_label.clone(), match top.key.as_str() {
            "fresh" => tr(lang, "on new games"),
            "dig" => tr(lang, "on the backlog"),
            _ => tr(lang, "on returning games"),
        }),
        note: tr_with(lang, "Returning games took {} of your hours, the backlog {}.", &[&share_label(share("back")), &share_label(share("dig"))]),
        groups,
        caption: tr(lang, "Hours from before Moth have no date, so a game with older hours counts as returning."),
    })
}

fn people_group(lang: Lang, list: &[(&YearGame, f64)], k: &str, label: &str, sub: &str, color: &str, total: f64) -> PeopleGroup {
    let hours: f64 = list.iter().map(|(_, h)| h).sum();
    let mut sorted = list.to_vec();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.appid.cmp(&b.0.appid)));
    PeopleGroup {
        key: k.into(),
        label: label.into(),
        sub: sub.into(),
        color: color.into(),
        share: unit(hours / total),
        share_label: share_label(unit(hours / total)),
        hours_label: tr_with(lang, "{} · {}", &[&fh(hours), &tr_plural(lang, list.len() as i64, "{} game", "{} games")]),
        games: sorted.iter().take(PEOPLE_COVERS).map(|(g, _)| CoverRef { appid: g.appid.clone(), name: g.name.clone() }).collect(),
    }
}

type LengthSpec = (&'static str, String, String, f64, f64, &'static str);

fn length_specs(lang: Lang) -> [LengthSpec; 3] {
    [
        ("short", tr(lang, "Short"), tr(lang, "under 12h"), 0.0, 12.0, TEAL),
        ("medium", tr(lang, "Medium"), tr(lang, "12 to 30h"), 12.0, 30.0, VIOLET),
        ("long", tr(lang, "Long"), tr(lang, "30h and up"), 30.0, f64::INFINITY, PINK),
    ]
}

fn length_group(lang: Lang, played: &[&YearGame], spec: &LengthSpec) -> LengthGroup {
    let (k, label, sub, lo, hi, color) = spec;
    let (lo, hi) = (*lo, *hi);
    let inside: Vec<&&YearGame> = played.iter().filter(|g| !g.finished_before_moth).filter(|g| g.hltb_main.is_some_and(|m| m >= lo && m < hi)).collect();
    let finished = inside.iter().filter(|g| g.finished_on.is_some()).count();
    let rate = if inside.is_empty() { 0.0 } else { unit(finished as f64 / inside.len() as f64) };
    LengthGroup {
        key: (*k).into(),
        label: label.clone(),
        sub: sub.clone(),
        color: (*color).into(),
        count: inside.len(),
        finished,
        rate,
        rate_label: if inside.is_empty() { "—".into() } else { share_label(rate) },
        line: tr_with(lang, "{} of {} finished", &[&finished.to_string(), &inside.len().to_string()]),
    }
}

fn lengths(ctx: &Ctx, year: &WindowFacts) -> Option<CollectionLengths> {
    let played: Vec<&YearGame> = year.game_hours.iter().filter(|g| g.1 > 0.0).filter_map(|(a, _)| ctx.game(a)).filter(|g| !g.endless).collect();
    let lang = ctx.lang();
    let groups: Vec<LengthGroup> = length_specs(lang).iter().map(|s| length_group(lang, &played, s)).collect();
    let best = groups.iter().filter(|g| g.finished > 0).max_by(|a, b| a.rate.total_cmp(&b.rate).then(b.count.cmp(&a.count)))?;
    let long = groups.iter().find(|g| g.key == "long").filter(|g| g.count > 0 && g.key != best.key).map_or(String::new(), |g| format!(" {}", tr_with(lang, "Long games: {}.", &[&g.rate_label])));
    Some(CollectionLengths {
        key: key(best.rate_label.clone(), match best.key.as_str() {
            "short" => tr(lang, "short games finished"),
            "medium" => tr(lang, "medium games finished"),
            _ => tr(lang, "long games finished"),
        }),
        note: format!("{}{long}", match best.key.as_str() {
            "short" => tr_with(lang, "You finish short games most often, {} of them.", &[&best.rate_label]),
            "medium" => tr_with(lang, "You finish medium games most often, {} of them.", &[&best.rate_label]),
            _ => tr_with(lang, "You finish long games most often, {} of them.", &[&best.rate_label]),
        }),
        groups,
        caption: if is_all(ctx) {
            tr(lang, "Games played, by HowLongToBeat main story length. Endless and unknown lengths are left out.")
        } else {
            tr_with(lang, "Games played {}, by HowLongToBeat main story length. Endless and unknown lengths are left out.", &[&ctx.period_phrase()])
        },
    })
}

pub(crate) fn build(ctx: &Ctx, year: &WindowFacts, flow_of: &WindowFacts) -> CollectionView {
    let span_of = |w: &WindowFacts| if is_all(ctx) { Span { from: NaiveDate::MIN, to: w.span.to } } else { w.span };
    let added = added_in(ctx, span_of(year));
    let flow_added = added_in(ctx, span_of(flow_of));
    CollectionView {
        summary: summary(ctx, year, &added),
        flow: flow(ctx, flow_of, &flow_added),
        era: era(ctx, year, &added),
        shelf: shelf(ctx, &added),
        people: people(ctx, year, &added),
        lengths: lengths(ctx, year),
    }
}
