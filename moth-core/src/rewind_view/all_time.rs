//! Chapter 13: every hour, once. "Before Moth" is one block derived from the
//! stores' lifetime playtime minus what Moth recorded (stores give totals,
//! never per year); the years since joining come from Moth's own sessions.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{ChapterBody, Content, Rw};
use super::recap_hours;
use crate::i18n::{self, tr, tr_with, Lang};
use crate::stores::Store;
use crate::year_view::dates::month_short_n;
use crate::year_view::{Acquired, CoverRef, Span};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AllTimeYear {
    /// "2025"
    pub label: String,
    pub hours: f64,
    pub hours_label: String,
    /// Share of the all-time total, 0-1.
    pub fraction: f64,
    /// The year in progress: the lit block.
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FinishedYear {
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MostPlayed {
    pub cover: CoverRef,
    pub total_label: String,
    /// The part of the total from before Moth, when there is one.
    pub before_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AllTime {
    pub total_hours: f64,
    /// "5,030h"
    pub total_label: String,
    /// "Every hour you've played, Mira."
    pub line: String,
    pub before_hours: f64,
    pub before_label: Option<String>,
    pub before_fraction: f64,
    /// Recorded hours since joining: the total minus the before block.
    pub with_moth_hours: f64,
    /// "3,980h"; only when there is a before block to set it against.
    pub with_moth_label: Option<String>,
    /// "since you joined Moth on 28 Sep 2024"; only with a join date.
    pub joined_label: Option<String>,
    /// "From Steam and GOG, counted before Moth"; names only stores with pre-Moth hours.
    pub provenance_note: Option<String>,
    pub years: Vec<AllTimeYear>,
    pub library: Option<u32>,
    pub library_at_join: Option<u32>,
    pub added_since: Option<u32>,
    pub finished_total: u32,
    pub finished_by_year: Vec<FinishedYear>,
    pub most_played: Option<MostPlayed>,
}

fn whole_hours(lang: Lang, h: f64) -> String {
    tr_with(lang, "{}h", &[&i18n::group(lang, h.round() as i64)])
}

fn list(lang: Lang, names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => tr_with(lang, "{} and {}", &[&rest.join(", "), last]),
    }
}

fn provenance(rw: &Rw, pre: &[(&str, f64)]) -> Option<String> {
    let held = |appid: &str| -> Vec<Store> {
        let game = rw.ctx.game(appid);
        let named: Vec<Store> = game.map(|g| g.stores.iter().filter_map(|n| Store::from_name(n)).collect()).unwrap_or_default();
        if named.is_empty() {
            vec![Store::of(appid)]
        } else {
            named
        }
    };
    let names: Vec<&str> = Store::ALL
        .iter()
        .filter(|s| !matches!(s, Store::Local | Store::Other))
        .filter(|s| pre.iter().any(|(a, h)| *h > 0.0 && held(a).contains(s)))
        .map(|s| s.name())
        .collect();
    (!names.is_empty()).then(|| tr_with(rw.lang(), "From {}, counted before Moth", &[&list(rw.lang(), &names)]))
}

fn year_span(year: i32, today: NaiveDate) -> Option<Span> {
    let from = NaiveDate::from_ymd_opt(year, 1, 1)?;
    let to = NaiveDate::from_ymd_opt(year, 12, 31)?.min(today);
    Some(Span { from, to })
}

fn year_hours(rw: &Rw) -> Vec<(i32, f64)> {
    let first = [rw.input.joined.map(|d| d.year()), rw.ctx.first_day.map(|d| d.year())].into_iter().flatten().min();
    let Some(first) = first else { return vec![] };
    (first..=rw.today_year()).filter_map(|y| year_span(y, rw.ctx.today()).map(|s| (y, rw.ctx.hours_between(s)))).filter(|(_, h)| *h > 0.0).collect()
}

fn finished_by_year(rw: &Rw) -> Vec<FinishedYear> {
    let mut per: BTreeMap<i32, u32> = BTreeMap::new();
    for g in rw.ctx.finished_in(Span { from: NaiveDate::MIN, to: rw.ctx.today() }) {
        if let Some(d) = g.finished_on {
            *per.entry(d.year()).or_default() += 1;
        }
    }
    per.into_iter().map(|(y, count)| FinishedYear { label: y.to_string(), count }).collect()
}

fn most_played(rw: &Rw, pre: &[(&str, f64)]) -> Option<MostPlayed> {
    let top = rw.ctx.input.games.iter().filter(|g| g.lifetime_hours > 0.0).fold(None, |best: Option<&crate::year_view::YearGame>, g| {
        if best.is_none_or(|b| g.lifetime_hours > b.lifetime_hours) {
            Some(g)
        } else {
            best
        }
    })?;
    let before = pre.iter().find(|(a, _)| *a == top.appid).map(|(_, h)| *h).filter(|h| *h > 0.0);
    Some(MostPlayed { cover: rw.cover(&top.appid), total_label: recap_hours(top.lifetime_hours), before_label: before.map(recap_hours) })
}

pub(super) fn chapter(rw: &Rw) -> Option<Content> {
    if rw.month {
        return None;
    }
    let pre = rw.ctx.pre_moth_hours();
    let before: f64 = pre.iter().map(|(_, h)| h).sum();
    let per_year = year_hours(rw);
    let total = before + per_year.iter().map(|(_, h)| h).sum::<f64>();
    if total <= 0.0 || (before <= 0.0 && per_year.len() < 2) {
        return None;
    }
    let lang = rw.lang();
    let this_year = rw.today_year();
    let years = per_year
        .iter()
        .map(|(y, h)| AllTimeYear { label: y.to_string(), hours: *h, hours_label: whole_hours(lang, *h), fraction: h / total, current: *y == this_year })
        .collect();
    let games = &rw.ctx.input.games;
    let count = |f: fn(&Acquired) -> bool| games.iter().filter(|g| f(&g.acquired)).count() as u32;
    let (at_join, added) = (count(|a| matches!(a, Acquired::AlreadyHad)), count(|a| matches!(a, Acquired::Added(_))));
    let finished = finished_by_year(rw);
    let line = rw.person().map_or_else(|| tr(lang, "Every hour you've played."), |n| tr_with(lang, "Every hour you've played, {}.", &[&n]));
    let label = whole_hours(lang, total);
    Some(Content {
        kicker: tr(lang, "All time"),
        headline: label.clone(),
        body: ChapterBody::AllTime(AllTime {
            total_hours: total,
            total_label: label,
            line,
            before_hours: before,
            before_label: (before > 0.0).then(|| whole_hours(lang, before)),
            before_fraction: before / total,
            with_moth_hours: total - before,
            with_moth_label: (before > 0.0).then(|| whole_hours(lang, total - before)),
            joined_label: rw.input.joined.map(|d| tr_with(lang, "since you started using Moth on {}", &[&format!("{} {} {}", d.day(), month_short_n(lang, d.month()), d.year())])),
            provenance_note: provenance(rw, &pre),
            years,
            library: (!games.is_empty()).then_some(games.len() as u32),
            library_at_join: (at_join + added > 0).then_some(at_join),
            added_since: (at_join + added > 0).then_some(added),
            finished_total: finished.iter().map(|f| f.count).sum(),
            finished_by_year: finished,
            most_played: most_played(rw, &pre),
        }),
    })
}
