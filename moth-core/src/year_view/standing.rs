//! The player type, and the year's titles that only Rewind shows.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::facts::{Ctx, WindowFacts};
use super::overview::CoverRef;
use super::shared::cover;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, Lang};
use crate::numeric::median;
use crate::planner::{classify_archetype, Archetype, ArchetypeInput};
use crate::titles::{comebacks, late_share, longest_streak, titles, TitleInput};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlayerType {
    pub name: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TitleBadge {
    pub key: String,
    pub name: String,
    pub why: String,
    /// Phosphor icon name without the `ph-` prefix.
    /// The kind of title: Finishing, Streak, Ritual, Patience, Loyalty, Return or Curiosity.
    pub category: String,
    pub icon: String,
    pub color: String,
    /// The game the title is about, when it is about one.
    pub cover: Option<CoverRef>,
    /// The number that earned it: "9 games", "62%", "4.5h".
    pub figure: Option<String>,
}

fn category(lang: Lang, key: &str) -> String {
    match key {
        "finisher" => tr(lang, "Finishing"),
        "streak_keeper" => tr(lang, "Streak"),
        "night_owl" => tr(lang, "Ritual"),
        "marathoner" => tr(lang, "Patience"),
        "devoted" => tr(lang, "Loyalty"),
        "comeback" => tr(lang, "Return"),
        _ => tr(lang, "Curiosity"),
    }
}

fn style(key: &str) -> (&'static str, &'static str) {
    match key {
        "finisher" => ("flag-checkered", "#7fd4c4"),
        "streak_keeper" => ("fire", "#e38fa0"),
        "night_owl" => ("moon-stars", "#c3aeff"),
        "marathoner" => ("hourglass-high", "#e7a6d8"),
        "devoted" => ("heart", "#f0b8e4"),
        "comeback" => ("arrow-u-up-left", "#8fb3ff"),
        _ => ("compass", "#b98ad8"),
    }
}

pub(super) fn play_days(ctx: &Ctx) -> BTreeMap<String, Vec<NaiveDate>> {
    let mut out: BTreeMap<String, Vec<NaiveDate>> = BTreeMap::new();
    for s in &ctx.sessions {
        out.entry(s.appid.clone()).or_default().push(s.start.date());
    }
    out
}

fn genre_count(ctx: &Ctx, year: &WindowFacts) -> usize {
    let genres: HashSet<&str> = year.game_hours.iter().filter_map(|(a, _)| ctx.game(a)).flat_map(|g| g.genres.iter().map(String::as_str)).collect();
    genres.len()
}

fn title_input(ctx: &Ctx, year: &WindowFacts) -> TitleInput {
    let top = year.game_hours.first();
    let sitting = year.sessions.iter().max_by(|a, b| a.minutes.total_cmp(&b.minutes));
    let comeback = comebacks(&play_days(ctx)).into_iter().find(|c| year.span.contains(c.back_on));
    TitleInput {
        finished: year.finished.len(),
        goals_on: ctx.input.goals_on,
        longest_streak: longest_streak(&year.day_hours),
        late_share: late_share(&year.hour_buckets),
        longest_sitting: sitting.map(|s| (ctx.name(&s.appid), s.minutes / 60.0)),
        top_game: top.filter(|_| year.hours > 0.0).map(|(a, h)| (ctx.name(a), h / year.hours)),
        comeback: comeback.map(|c| (ctx.name(&c.appid), c.gap_days)),
        genre_count: genre_count(ctx, year),
    }
}

fn archetype(ctx: &Ctx, year: &WindowFacts) -> Option<Archetype> {
    let minutes: Vec<f64> = year.sessions.iter().map(|s| s.minutes).collect();
    let played: Vec<_> = year.game_hours.iter().filter_map(|(a, h)| ctx.game(a).map(|g| (g, *h))).collect();
    classify_archetype(ctx.lang(), &ArchetypeInput {
        finished: year.finished.len(),
        abandoned: played.iter().filter(|(g, _)| g.dropped || g.set_aside).count(),
        total_hours: year.hours,
        late_hours: late_share(&year.hour_buckets) * year.hours,
        endless_hours: played.iter().filter(|(g, _)| g.endless).map(|(_, h)| h).sum(),
        median_session_minutes: (!minutes.is_empty()).then(|| median(&minutes)),
        total_sessions: year.sessions.len(),
    })
}

/// The game with the most minutes started between 21:00 and 03:59.
fn late_game<'a>(year: &WindowFacts<'a>) -> Option<&'a str> {
    let mut per: BTreeMap<&str, f64> = BTreeMap::new();
    for s in year.sessions.iter().filter(|s| !(4..21).contains(&chrono::Timelike::hour(&s.start))) {
        *per.entry(s.appid.as_str()).or_default() += s.minutes;
    }
    per.into_iter().fold(None, |best: Option<(&str, f64)>, e| if best.is_none_or(|b| e.1 > b.1) { Some(e) } else { best }).map(|(a, _)| a)
}

/// The game and the figure a title points at, from the same facts that earned it.
fn evidence(ctx: &Ctx, year: &WindowFacts, input: &TitleInput, key: &str) -> (Option<String>, Option<String>) {
    let lang = ctx.lang();
    let by_name = |name: &str| ctx.input.games.iter().find(|g| g.name == name).map(|g| g.appid.clone());
    match key {
        "finisher" => {
            let top = year.finished.iter().max_by(|a, b| a.lifetime_hours.total_cmp(&b.lifetime_hours)).map(|g| g.appid.clone());
            (Some(tr_plural(lang, input.finished as i64, "{} game", "{} games")), top)
        }
        "streak_keeper" => (Some(tr_plural(lang, input.longest_streak as i64, "{} night", "{} nights")), None),
        "night_owl" => (Some(format!("{}%", (input.late_share * 100.0).round() as i64)), late_game(year).map(str::to_string)),
        "marathoner" => (input.longest_sitting.as_ref().map(|(_, h)| fh(*h)), input.longest_sitting.as_ref().and_then(|(n, _)| by_name(n))),
        "devoted" => (input.top_game.as_ref().map(|(_, s)| format!("{}%", (s * 100.0).round() as i64)), input.top_game.as_ref().and_then(|(n, _)| by_name(n))),
        "comeback" => (input.comeback.as_ref().map(|(_, g)| tr_plural(lang, *g, "{} day", "{} days")), input.comeback.as_ref().and_then(|(n, _)| by_name(n))),
        _ => (Some(tr_plural(lang, input.genre_count as i64, "{} genre", "{} genres")), None),
    }
}

pub(crate) fn badges(ctx: &Ctx, year: &WindowFacts) -> Vec<TitleBadge> {
    let input = title_input(ctx, year);
    titles(ctx.lang(), &input)
        .into_iter()
        .map(|t| {
            let (icon, color) = style(&t.key);
            let (figure, appid) = evidence(ctx, year, &input, &t.key);
            TitleBadge { cover: appid.map(|a| cover(ctx, &a)), figure, category: category(ctx.lang(), &t.key), key: t.key, name: t.name, why: t.why, icon: icon.into(), color: color.into() }
        })
        .collect()
}

pub(crate) fn kind(ctx: &Ctx, year: &WindowFacts) -> Option<PlayerType> {
    archetype(ctx, year).map(|a| PlayerType { name: a.name, why: a.why })
}
