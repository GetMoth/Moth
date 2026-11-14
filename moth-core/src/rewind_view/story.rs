//! Chapters 1-4: the opening, your number one, the podium and the months.

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::{hours_phrase, mono, plain, ChapterBody, Content, Rw};
use crate::format::fh;
use crate::i18n::{tr, tr_with, Lang};
use crate::titles::{month_title, MonthInput};
use crate::year_view::dates::month_full_n;
use crate::year_view::{CoverRef, MonthCell};

const MARQUEE_COVERS: usize = 30;

fn chapters_so_far(lang: Lang, n: usize) -> String {
    tr(
        lang,
        match n {
            2 => "Two chapters so far",
            3 => "Three chapters so far",
            4 => "Four chapters so far",
            5 => "Five chapters so far",
            6 => "Six chapters so far",
            7 => "Seven chapters so far",
            8 => "Eight chapters so far",
            9 => "Nine chapters so far",
            10 => "Ten chapters so far",
            11 => "Eleven chapters so far",
            12 => "Twelve chapters so far",
            _ => "Many chapters so far",
        },
    )
}

/// The period as a possessive noun: "2026" or "August".
fn period_name(rw: &Rw) -> String {
    match rw.month {
        true => month_full_n(rw.lang(), rw.span.from.month()),
        false => rw.today_year().to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OpeningStat {
    /// `games`, `nights`, `finished` or `platforms`.
    pub key: String,
    pub value: u32,
    /// "games played", "nights", "finished", "platforms"
    pub label: String,
}

fn opening_stats(rw: &Rw) -> Vec<OpeningStat> {
    let lang = rw.lang();
    let platforms = rw.view.platforms.devices.as_ref().map_or(0, |d| d.rows.len());
    let counts = [
        ("games", rw.w.game_hours.len(), "game played", "games played"),
        ("nights", rw.w.day_hours.len(), "night", "nights"),
        ("finished", rw.w.finished.len(), "finished", "finished"),
        ("platforms", platforms, "platform", "platforms"),
    ];
    counts
        .into_iter()
        .filter(|(_, n, _, _)| *n > 0)
        .map(|(key, n, one, many)| OpeningStat { key: key.into(), value: n as u32, label: tr(lang, if n == 1 { one } else { many }) })
        .collect()
}

pub(super) fn opening(rw: &Rw) -> Option<Content> {
    let hours = rw.w.hours.round();
    let marquee = rw.w.game_hours.iter().take(MARQUEE_COVERS).map(|(a, _)| rw.cover(a)).collect();
    let lang = rw.lang();
    let one = hours as i64 == 1;
    let unit = match (rw.person(), one) {
        (None, true) => tr(lang, "hour of play."),
        (None, false) => tr(lang, "hours of play."),
        (Some(n), true) => tr_with(lang, "hour of play, {}.", &[&n]),
        (Some(n), false) => tr_with(lang, "hours of play, {}.", &[&n]),
    };
    let kicker = match rw.handle() {
        Some(h) => tr_with(lang, "@{} · your {}", &[&h, &period_name(rw)]),
        None => tr_with(lang, "Your {}", &[&period_name(rw)]),
    };
    Some(Content {
        kicker,
        headline: format!("{}", hours as i64),
        body: ChapterBody::Opening { hours, hours_label: crate::format::hours_whole(lang, hours as i64), unit, stats: opening_stats(rw), marquee },
    })
}

pub(super) fn number_one(rw: &Rw) -> Option<Content> {
    let (appid, hours) = rw.w.game_hours.first()?;
    let game = rw.cover(appid);
    let share = ((hours / rw.w.hours * 100.0).round() as i64).to_string();
    let lang = rw.lang();
    let share_label = if rw.month { tr_with(lang, "{}% of your month", &[&share]) } else { tr_with(lang, "{}% of your year", &[&share]) };
    Some(Content {
        kicker: tr(lang, "Your number one"),
        headline: game.name.clone(),
        body: ChapterBody::NumberOne { game, hours_label: fh(*hours), share_label },
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PodiumGame {
    pub rank: u32,
    pub game: CoverRef,
    pub hours_label: String,
    pub share_label: String,
}

pub(super) fn podium(rw: &Rw) -> Option<Content> {
    let top: Vec<_> = rw.w.game_hours.iter().take(3).collect();
    if top.len() < 2 {
        return None;
    }
    let lang = rw.lang();
    let games = top
        .iter()
        .enumerate()
        .map(|(i, (appid, h))| PodiumGame { rank: i as u32 + 1, game: rw.cover(appid), hours_label: fh(*h), share_label: format!("{}%", (h / rw.w.hours * 100.0).round() as i64) })
        .collect();
    let together: f64 = top.iter().map(|(_, h)| h).sum();
    let line = tr_with(lang, "{} between them. That's {}%", &[&hours_phrase(lang, together), &((together / rw.w.hours * 100.0).round() as i64).to_string()]);
    let headline = if top.len() == 3 { tr(lang, "The three that kept the lights on") } else { tr(lang, "The two that kept the lights on") };
    Some(Content { kicker: tr(lang, "Your top three"), headline, body: ChapterBody::Podium { games, line } })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthCard {
    pub month: u32,
    /// "Sep"
    pub label: String,
    pub hours_label: String,
    /// "The Hades month"
    pub title: String,
    /// The game most played that month.
    pub cover: Option<CoverRef>,
    /// Bar length against the biggest month, 0-1.
    pub fraction: f64,
    pub best: bool,
}

fn month_card(rw: &Rw, cell: &crate::year_view::MonthCell) -> (MonthCard, f64) {
    let span = super::scope::month_span(rw.today_year(), cell.month);
    let facts = rw.ctx.window_facts(span);
    let named: Vec<(String, f64)> = facts.game_hours.iter().map(|(a, h)| (rw.ctx.name(a), *h)).collect();
    let card = MonthCard {
        month: cell.month,
        label: cell.label.clone(),
        hours_label: cell.hours_label.clone(),
        title: month_title(rw.lang(), &MonthInput { games: &named, finished: facts.finished.len() }),
        cover: facts.game_hours.first().map(|(a, _)| rw.cover(a)),
        fraction: 0.0,
        best: cell.best,
    };
    (card, facts.hours)
}

pub(super) fn months(rw: &Rw) -> Option<Content> {
    let cells: Vec<&MonthCell> = rw.view.overview.months.iter().filter(|c| !c.empty).collect();
    if rw.month || cells.len() < 2 {
        return None;
    }
    let built: Vec<(MonthCard, f64)> = cells.iter().map(|c| month_card(rw, c)).collect();
    let max = built.iter().map(|(_, h)| *h).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    let cards: Vec<MonthCard> = built.into_iter().map(|(c, h)| MonthCard { fraction: h / max, ..c }).collect();
    let best = cards.iter().find(|c| c.best).or_else(|| cards.first())?;
    let lang = rw.lang();
    let line = vec![
        plain(tr_with(lang, "Your biggest chapter was {}, ", &[&month_full_n(lang, best.month)])),
        mono(best.hours_label.clone()),
        plain(tr(lang, ". Each cover is the game that month belonged to.")),
    ];
    Some(Content { kicker: tr(lang, "Month by month"), headline: chapters_so_far(lang, cards.len()), body: ChapterBody::Months { cards, line } })
}
