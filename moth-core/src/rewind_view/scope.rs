//! Which play a Rewind covers. A year or a month is the Year input cut down
//! to that window and read as of its last day, so every chapter (and the
//! Year view it maps) sees only that window.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};

use super::RewindScope;
use crate::year_view::{Acquired, Ctx, Span, YearGame, YearInput, YearQuery};

fn ymd(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month.clamp(1, 12), day).unwrap_or(NaiveDate::MIN)
}

pub(super) fn month_span(year: i32, month: u32) -> Span {
    let from = ymd(year, month, 1);
    let next = if month >= 12 { ymd(year.saturating_add(1), 1, 1) } else { ymd(year, month + 1, 1) };
    Span { from, to: next.pred_opt().unwrap_or(from).max(from) }
}

use crate::dateutil::FIRST_YEAR;
pub const LAST_YEAR: i32 = 9000;

/// A scope the IPC may ask for: a year people could have played in, and a real month.
pub fn validate(scope: RewindScope) -> Result<(), String> {
    let (year, month) = match scope {
        RewindScope::Year { year } => (year, 1),
        RewindScope::Month { year, month } => (year, month),
    };
    if !(FIRST_YEAR..=LAST_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return Err(crate::i18n::i18n_key("That isn't a year or month a recap can cover.").into());
    }
    Ok(())
}

pub(super) fn year_span(year: i32) -> Span {
    Span { from: ymd(year, 1, 1), to: ymd(year, 12, 31) }
}

/// A year is finished once 1 January of a later year has come.
pub(super) fn is_finished_year(today: NaiveDate, year: i32) -> bool {
    year < today.year()
}

/// Years with dated play that are over, oldest first.
pub(super) fn finished_years(ctx: &Ctx, today: NaiveDate) -> Vec<i32> {
    let years: BTreeSet<i32> = ctx.sessions.iter().map(|s| s.start.date().year()).filter(|y| *y >= FIRST_YEAR).collect();
    years.into_iter().filter(|y| is_finished_year(today, *y)).collect()
}

/// Hours and number of games of dated play in a year.
pub(super) fn year_totals(ctx: &Ctx, year: i32) -> (f64, u32) {
    let facts = ctx.window_facts(year_span(year));
    (facts.hours, facts.game_hours.len() as u32)
}

/// The window the chapters cover.
pub(super) fn span(scope: RewindScope) -> Span {
    match scope {
        RewindScope::Year { year } => year_span(year),
        RewindScope::Month { year, month } => month_span(year, month),
    }
}

/// A month is finished once the first of a later month has come.
pub(super) fn is_finished_month(today: NaiveDate, year: i32, month: u32) -> bool {
    (1..=12).contains(&month) && (year, month) < (today.year(), today.month())
}

/// Months with dated play that are over, oldest first.
pub(super) fn finished_months(ctx: &Ctx, today: NaiveDate) -> Vec<(i32, u32)> {
    let months: BTreeSet<(i32, u32)> = ctx.sessions.iter().map(|s| (s.start.date().year(), s.start.date().month())).filter(|(y, _)| *y >= FIRST_YEAR).collect();
    months.into_iter().filter(|(y, m)| is_finished_month(today, *y, *m)).collect()
}

/// Hours and number of games of dated play in a month.
pub(super) fn month_totals(ctx: &Ctx, year: i32, month: u32) -> (f64, u32) {
    let facts = ctx.window_facts(month_span(year, month));
    (facts.hours, facts.game_hours.len() as u32)
}

/// Hours recorded per game (dated play only) up to and including `to`.
fn recorded_until<'a>(ctx: &Ctx<'a>, to: NaiveDate) -> BTreeMap<&'a str, f64> {
    let mut out = BTreeMap::new();
    for s in ctx.sessions.iter().filter(|s| s.start.date() <= to) {
        *out.entry(s.appid.as_str()).or_insert(0.0) += s.minutes / 60.0;
    }
    out
}

fn recorded_all<'a>(ctx: &Ctx<'a>) -> BTreeMap<&'a str, f64> {
    let mut out = BTreeMap::new();
    for s in &ctx.sessions {
        *out.entry(s.appid.as_str()).or_insert(0.0) += s.minutes / 60.0;
    }
    out
}

/// A game as it stood at the end of the month: only that month's finish and
/// additions are its own, and its lifetime hours stop at the month's end so
/// "started this month" still means what it means in Year.
fn month_game(g: &YearGame, span: Span, all: &BTreeMap<&str, f64>, until: &BTreeMap<&str, f64>) -> YearGame {
    let unrecorded = (g.lifetime_hours - all.get(g.appid.as_str()).copied().unwrap_or(0.0)).max(0.0);
    YearGame {
        finished_on: g.finished_on.filter(|d| span.contains(*d)),
        lifetime_hours: unrecorded + until.get(g.appid.as_str()).copied().unwrap_or(0.0),
        acquired: match g.acquired {
            Acquired::Added(d) if !span.contains(d) => Acquired::Unknown,
            other => other,
        },
        ..g.clone()
    }
}

/// The history cut down to one month, as of that month's last day.
pub(super) fn month_input(input: &YearInput, year: i32, month: u32) -> YearInput {
    let span = month_span(year, month);
    window_input(input, span.to, span)
}

/// The history cut down to one calendar year, as of 31 December. Earlier years
/// stay (year on year, all time); later play is dropped.
pub(super) fn year_input(input: &YearInput, year: i32) -> YearInput {
    let span = year_span(year);
    window_input(input, span.to, Span { from: NaiveDate::MIN, to: span.to })
}

/// The input as of `today`, keeping only the play inside `keep`.
fn window_input(input: &YearInput, today: NaiveDate, keep: Span) -> YearInput {
    let ctx = Ctx::new(input);
    let (all, until) = (recorded_all(&ctx), recorded_until(&ctx, today));
    YearInput {
        lang: input.lang,
        today,
        query: YearQuery::default(),
        sessions: input.sessions.iter().filter(|s| keep.contains(s.start.date())).cloned().collect(),
        games: input.games.iter().map(|g| month_game(g, keep, &all, &until)).collect(),
        untracked: vec![],
        live: None,
        week_starts_sunday: input.week_starts_sunday,
        goals_on: input.goals_on,
        goal_hours: input.goal_hours,
        display_name: input.display_name.clone(),
        avatar_url: input.avatar_url.clone(),
        tracking_since: input.tracking_since,
    }
}

/// The input the Year view and the chapters read for `scope`.
pub(super) fn scoped(input: &YearInput, scope: RewindScope) -> Cow<'_, YearInput> {
    match scope {
        RewindScope::Month { year, month } => Cow::Owned(month_input(input, year, month)),
        RewindScope::Year { year } => Cow::Owned(year_input(input, year)),
    }
}
