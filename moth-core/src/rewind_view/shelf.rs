//! Chapters 9 and 10: the shelf (what was added against what was already
//! owned, and where each stands) and the games finished. A finish is never
//! tied to a purchase date: those aren't stored, so long-owned finishes carry
//! the game's release year instead.

use std::collections::BTreeSet;

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::{ChapterBody, Content, Rw};
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::year_view::dates::{day_label, month_full_n};
use crate::year_view::{Acquired, CoverRef, YearGame};

const SHELF_COVERS: usize = 3;
const NOT_STARTED_BELOW_HOURS: f64 = 0.05;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfCover {
    pub cover: CoverRef,
    /// "released 2019" on the lit cell; never a purchase year.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfCell {
    pub count: u32,
    /// Up to three, most played first.
    pub covers: Vec<ShelfCover>,
    /// Finishes from games already owned: the one lit cell.
    pub lit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfStage {
    /// `going`, `finished` or `not_started`.
    pub key: String,
    pub label: String,
    pub added: ShelfCell,
    pub owned: ShelfCell,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Going,
    Finished,
    NotStarted,
}

const STAGES: [(Stage, &str, &str); 3] = [(Stage::Going, "going", "Still going"), (Stage::Finished, "finished", "Finished"), (Stage::NotStarted, "not_started", "Not started")];

struct Placed<'a> {
    game: &'a YearGame,
    hours: f64,
    stage: Stage,
    added: bool,
}

fn stage_of(g: &YearGame, finished: &BTreeSet<&str>, played: &BTreeSet<&str>, ever: &BTreeSet<&str>) -> Option<Stage> {
    let id = g.appid.as_str();
    if finished.contains(id) {
        Some(Stage::Finished)
    } else if played.contains(id) {
        Some(Stage::Going)
    } else if !ever.contains(id) && g.lifetime_hours < NOT_STARTED_BELOW_HOURS {
        Some(Stage::NotStarted)
    } else {
        None
    }
}

fn placed<'a>(rw: &'a Rw) -> Vec<Placed<'a>> {
    let finished: BTreeSet<&str> = rw.w.finished.iter().map(|g| g.appid.as_str()).collect();
    let played: BTreeSet<&str> = rw.w.game_hours.iter().map(|(a, _)| a.as_str()).collect();
    let ever: BTreeSet<&str> = rw.ctx.sessions.iter().map(|s| s.appid.as_str()).collect();
    rw.ctx
        .input
        .games
        .iter()
        .filter_map(|g| {
            let added = match g.acquired {
                Acquired::Added(d) if rw.span.contains(d) => true,
                Acquired::AlreadyHad => false,
                _ => return None,
            };
            let stage = stage_of(g, &finished, &played, &ever)?;
            let hours = rw.w.game_hours.iter().find(|(a, _)| *a == g.appid).map_or(0.0, |(_, h)| *h);
            Some(Placed { game: g, hours, stage, added })
        })
        .collect()
}

fn cell(rw: &Rw, rows: &[&Placed], lit: bool) -> ShelfCell {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| b.hours.total_cmp(&a.hours).then_with(|| a.game.appid.cmp(&b.game.appid)));
    let covers = sorted
        .iter()
        .take(SHELF_COVERS)
        .map(|p| ShelfCover { cover: rw.cover(&p.game.appid), note: p.game.release_year.filter(|_| lit).map(|y| tr_with(rw.lang(), "released {}", &[&y.to_string()])) })
        .collect();
    ShelfCell { count: rows.len() as u32, covers, lit: lit && !rows.is_empty() }
}

fn headline(lang: Lang, added: usize, long_owned: usize) -> String {
    match (long_owned, added) {
        (0, n) => tr_plural(lang, n as i64, "{} game added", "{} games added"),
        (n, _) => tr_plural(lang, n as i64, "{} finish from a game you already owned", "{} finishes from games you already owned"),
    }
}

fn line(rw: &Rw, added: usize, long_owned: usize) -> String {
    let lang = rw.lang();
    let mut parts = vec![];
    if added > 0 {
        parts.push(if rw.month {
            tr_plural(lang, added as i64, "{} game added this month.", "{} games added this month.")
        } else {
            tr_plural(lang, added as i64, "{} game added this year.", "{} games added this year.")
        });
    }
    if long_owned > 0 {
        parts.push(tr_plural(lang, long_owned as i64, "{} finish came from a game you already owned.", "{} finishes came from games you already owned."));
    }
    parts.join(" ")
}

pub(super) fn shelf(rw: &Rw) -> Option<Content> {
    let all = placed(rw);
    let added_total = all.iter().filter(|p| p.added).count();
    let long_owned = all.iter().filter(|p| !p.added && p.stage == Stage::Finished).count();
    if added_total == 0 && long_owned == 0 {
        return None;
    }
    let lang = rw.lang();
    let rows = STAGES
        .iter()
        .map(|(stage, key, label)| {
            let pick = |added: bool| all.iter().filter(|p| p.added == added && p.stage == *stage).collect::<Vec<_>>();
            ShelfStage { key: (*key).into(), label: tr(lang, label), added: cell(rw, &pick(true), false), owned: cell(rw, &pick(false), *stage == Stage::Finished) }
        })
        .collect();
    let period = if rw.month { month_full_n(lang, rw.span.from.month()) } else { rw.today_year().to_string() };
    let line = line(rw, added_total, long_owned);
    Some(Content {
        kicker: tr(lang, "Your shelf"),
        headline: headline(lang, added_total, long_owned),
        body: ChapterBody::Shelf {
            added_label: tr_with(lang, "Added in {}", &[&period]),
            owned_label: tr(lang, "Already owned"),
            rows,
            line,
            note: tr(lang, "Added means Moth first saw the game in a store sync after it began watching. Release years come from the store."),
        },
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FinishedGame {
    pub cover: CoverRef,
    /// "21 Mar"
    pub date_label: String,
    pub hours_label: String,
}

fn set_aside_note(rw: &Rw) -> Option<String> {
    let aside = rw.w.game_hours.iter().filter(|(a, _)| rw.ctx.game(a).is_some_and(|g| g.set_aside)).count();
    match aside {
        0 => None,
        1 => Some(tr(rw.lang(), "1 game set aside along the way. It's still there when you want it.")),
        n => Some(tr_with(rw.lang(), "{} games set aside along the way. They're still there when you want them.", &[&n.to_string()])),
    }
}

pub(super) fn finished(rw: &Rw) -> Option<Content> {
    if rw.w.finished.is_empty() {
        return None;
    }
    let year = rw.today_year();
    let games: Vec<FinishedGame> = rw
        .w
        .finished
        .iter()
        .filter_map(|g| {
            let on = g.finished_on?;
            let in_period = rw.w.game_hours.iter().find(|(a, _)| *a == g.appid).map_or(0.0, |(_, h)| *h);
            Some(FinishedGame { cover: rw.cover(&g.appid), date_label: day_label(rw.lang(), on, year), hours_label: fh(g.lifetime_hours.max(in_period)) })
        })
        .collect();
    let n = games.len();
    let lang = rw.lang();
    let headline = tr_plural(lang, n as i64, "{} game to the credits", "{} games to the credits");
    Some(Content { kicker: tr(lang, "Finished"), headline, body: ChapterBody::Finished { games, note: set_aside_note(rw) } })
}
