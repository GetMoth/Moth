//! Small helpers the Games, Collection, Platforms and Taste tabs share.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use super::facts::{shift_months, Ctx, WindowFacts};
use super::overview::CoverRef;
use super::time::{AxisTick, KeyFigure};
use super::YearGame;
use super::dates::{day_label, month_short};
use crate::i18n::{tr, tr_with, Lang};
use crate::planner::is_started;
use crate::status::{derive, Status, StatusFlags};

pub(crate) const VIOLET: &str = "#c3aeff";
pub(crate) const PINK: &str = "#e7a6d8";
pub(crate) const TEAL: &str = "#7fd4c4";
pub(crate) const GREY: &str = "#6d6786";
pub(crate) const MUTED: &str = "#a09ab8";

/// The tabs' categorical palette: genres, tag chips.
pub(crate) const PALETTE: [&str; 7] = ["#c3aeff", "#e7a6d8", "#7fd4c4", "#8fb3ff", "#e38fa0", "#b98ad8", "#a09ab8"];

pub(crate) fn key(value: impl Into<String>, label: impl Into<String>) -> KeyFigure {
    KeyFigure { value: value.into(), label: label.into() }
}

/// "a, b and c" from clauses; empty clauses are the caller's to leave out.
pub(crate) fn join_clauses(lang: Lang, parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        n => tr_with(lang, "{} and {}", &[&parts[..n - 1].join(", "), &parts[n - 1]]),
    }
}

pub(crate) fn sentence_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

pub(crate) fn cover(ctx: &Ctx, appid: &str) -> CoverRef {
    CoverRef { appid: appid.to_string(), name: ctx.name(appid) }
}

/// The library status of a game, from the stored flags (v20 §10.12).
pub(crate) fn status_of(g: &YearGame) -> Status {
    derive(StatusFlags {
        wishlist: false,
        dropped: g.dropped,
        finished: g.finished_on.is_some(),
        endless: g.endless,
        set_aside: g.set_aside,
        started: is_started(g.lifetime_hours),
    })
}

/// Status colour map, README §5.2.
pub(crate) fn status_color(s: Status) -> &'static str {
    match s {
        Status::Playing => PINK,
        Status::Finished => TEAL,
        Status::Endless => "#8f6bff",
        Status::Aside => GREY,
        Status::Dropped => "#e38fa0",
        Status::Never | Status::Wishlist => "#2a2740",
    }
}

pub(crate) fn hours_map<'a>(year: &'a WindowFacts) -> HashMap<&'a str, f64> {
    year.game_hours.iter().map(|(a, h)| (a.as_str(), *h)).collect()
}

pub(crate) fn share_label(share: f64) -> String {
    if share > 0.0 && share < 0.005 { "<1%".to_string() } else { super::facts::pct(share) }
}

/// A fraction for a chart: anything not a finite number is 0, the rest is held to 0-1.
pub(crate) fn unit(f: f64) -> f64 {
    if f.is_finite() { f.clamp(0.0, 1.0) } else { 0.0 }
}

/// Month ticks along a chart that runs `from` to today, as 0-1 positions.
pub(crate) fn month_axis(ctx: &Ctx, from: NaiveDate) -> Vec<AxisTick> {
    let days = (ctx.today() - from).num_days().max(1) as f64;
    let mut m = shift_months(from.with_day(1).unwrap_or(from), if from.day() == 1 { 0 } else { 1 });
    let mut out = vec![];
    while m <= ctx.today() {
        let label = if m.month() == 1 && from.year() != ctx.today().year() { format!("{} '{:02}", month_short(ctx.lang(), m), m.year() % 100) } else { month_short(ctx.lang(), m) };
        out.push(AxisTick { label, x: (m - from).num_days() as f64 / days });
        m = shift_months(m, 1);
    }
    out
}

/// A tick each week from `from` to today, for a chart that shows one month.
pub(crate) fn week_axis(ctx: &Ctx, from: NaiveDate) -> Vec<AxisTick> {
    let days = (ctx.today() - from).num_days().max(1);
    (0..=days).step_by(7).map(|d| AxisTick { label: day_label(ctx.lang(), from + chrono::Duration::days(d), ctx.today().year()), x: d as f64 / days as f64 }).collect()
}

/// Position of `day` along a chart from `from` to today, 0-1.
pub(crate) fn along(ctx: &Ctx, from: NaiveDate, day: NaiveDate) -> f64 {
    let days = (ctx.today() - from).num_days().max(1) as f64;
    (((day - from).num_days() as f64) / days).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StatusKey {
    /// `finished`, `playing`, `endless`, `aside`, `dropped` or `never`.
    pub key: String,
    pub label: String,
    pub color: String,
    pub count: usize,
}

pub(crate) fn status_key(lang: Lang, s: Status, count: usize) -> StatusKey {
    let label = match s {
        Status::Playing => tr(lang, "Still playing"),
        Status::Finished => tr(lang, "Finished games"),
        Status::Endless => tr(lang, "Endless"),
        Status::Never => tr(lang, "Never played"),
        Status::Aside => tr(lang, "Set aside"),
        Status::Dropped => tr(lang, "Dropped"),
        Status::Wishlist => tr(lang, "Wishlist"),
    };
    StatusKey { key: s.key().to_string(), label, color: status_color(s).to_string(), count }
}
