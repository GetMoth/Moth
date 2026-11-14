//! The Taste tab: the hero sentence, genre mix and a backlog ranked by fit
//! (v20 §8.4, §10.9). A game with several genres gives each an equal share
//! of its hours, so a genre's weight never counts the same hour twice.

use std::collections::{BTreeSet, HashMap};

use chrono::Datelike;
use serde::Serialize;

use super::facts::{Ctx, WindowFacts};
use super::YearWindow;
use super::overview::CoverRef;
use super::shared::{cover, key, share_label, status_of, MUTED, PALETTE};
use super::time::KeyFigure;
use super::YearGame;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::planner::wishlist_taste_match_pct;
use crate::status::Status;

const TILES: usize = 7;
const LEAD_TILES: usize = 2;
const LEAD_COVERS: usize = 4;
const SMALL_COVERS: usize = 2;
const TAGS: usize = 5;
const BACKLOG_CARDS: usize = 4;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TasteTag {
    pub label: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FanCover {
    pub game: CoverRef,
    /// `left`, `centre` or `right`.
    pub slot: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TasteHero {
    /// "Your taste in 2026"
    pub kicker: String,
    pub sentence: String,
    pub tags: Vec<TasteTag>,
    /// Three covers from the top genre, in display order.
    pub fan: Vec<FanCover>,
    /// The top game's art for the faint backdrop.
    pub backdrop: Option<CoverRef>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GenreTile {
    pub genre: String,
    pub hours: f64,
    pub hours_label: String,
    pub share: f64,
    pub share_label: String,
    pub color: String,
    /// The biggest genre: a solid tile.
    pub top: bool,
    /// The first two tiles are drawn larger.
    pub lead: bool,
    pub games: Vec<CoverRef>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TasteGenres {
    pub key: KeyFigure,
    pub note: String,
    pub tiles: Vec<GenreTile>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BacklogCard {
    pub game: CoverRef,
    pub match_pct: u32,
    /// "91% match"
    pub match_label: String,
    /// "Because you play Action"
    pub why: String,
    pub why_color: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TasteBacklog {
    pub lead: String,
    pub cards: Vec<BacklogCard>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TasteView {
    pub hero: Option<TasteHero>,
    pub genres: Option<TasteGenres>,
    pub backlog: Option<TasteBacklog>,
}

fn is_all(ctx: &Ctx) -> bool {
    ctx.input.query.window == YearWindow::All
}

fn unique_genres(g: &YearGame) -> Vec<&str> {
    g.genres.iter().map(String::as_str).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Hours per genre, each game's hours split evenly over its genres.
fn genre_hours(ctx: &Ctx, year: &WindowFacts) -> Vec<(String, f64)> {
    let mut by: HashMap<&str, f64> = HashMap::new();
    for (appid, h) in &year.game_hours {
        let Some(g) = ctx.game(appid) else { continue };
        let genres = unique_genres(g);
        for name in &genres {
            *by.entry(name).or_default() += h / genres.len() as f64;
        }
    }
    let mut out: Vec<(String, f64)> = by.into_iter().map(|(k, h)| (k.to_string(), h)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

fn covers_of(ctx: &Ctx, year: &WindowFacts, genre: &str, n: usize) -> Vec<CoverRef> {
    year.game_hours.iter().filter(|(a, _)| ctx.game(a).is_some_and(|g| g.genres.iter().any(|x| x == genre))).take(n).map(|(a, _)| cover(ctx, a)).collect()
}

fn sentence(lang: Lang, genres: &[(String, f64)]) -> String {
    let name = |i: usize| genres[i].0.to_lowercase();
    match genres.len() {
        0 => String::new(),
        1 => tr_with(lang, "Mostly {} games.", &[&name(0)]),
        2 => tr_with(lang, "Mostly {} and {} games.", &[&name(0), &name(1)]),
        _ => tr_with(lang, "Mostly {} and {} games, with {} close behind.", &[&name(0), &name(1), &name(2)]),
    }
}

fn tags(ctx: &Ctx, year: &WindowFacts) -> Vec<TasteTag> {
    let mut by: HashMap<&str, f64> = HashMap::new();
    for (appid, h) in &year.game_hours {
        let Some(g) = ctx.game(appid) else { continue };
        for t in g.tags.iter().collect::<BTreeSet<_>>() {
            *by.entry(t.as_str()).or_default() += h;
        }
    }
    let mut ranked: Vec<(&str, f64)> = by.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    ranked.iter().take(TAGS).enumerate().map(|(i, (t, _))| TasteTag { label: t.to_string(), color: PALETTE[i % PALETTE.len()].into() }).collect()
}

fn fan(covers: &[CoverRef]) -> Vec<FanCover> {
    let at = |i: usize, slot: &str| covers.get(i).map(|c| FanCover { game: c.clone(), slot: slot.into() });
    [at(1, "left"), at(0, "centre"), at(2, "right")].into_iter().flatten().collect()
}

fn hero(ctx: &Ctx, year: &WindowFacts, genres: &[(String, f64)]) -> Option<TasteHero> {
    let top = genres.first()?;
    let lang = ctx.lang();
    let covers = covers_of(ctx, year, &top.0, 3);
    Some(TasteHero {
        kicker: match ctx.input.query.window {
            YearWindow::All => tr(lang, "Your taste, all time"),
            YearWindow::Month => tr_with(lang, "Your taste {}", &[&ctx.period_phrase()]),
            YearWindow::Year => tr_with(lang, "Your taste in {}", &[&ctx.today().year().to_string()]),
        },
        sentence: sentence(lang, genres),
        tags: tags(ctx, year),
        backdrop: covers.first().cloned(),
        fan: fan(&covers),
    })
}

fn tile(ctx: &Ctx, year: &WindowFacts, i: usize, genre: &(String, f64), total: f64) -> GenreTile {
    GenreTile {
        genre: genre.0.clone(),
        hours: genre.1,
        hours_label: fh(genre.1),
        share: genre.1 / total,
        share_label: share_label(genre.1 / total),
        color: PALETTE[i].into(),
        top: i == 0,
        lead: i < LEAD_TILES,
        games: covers_of(ctx, year, &genre.0, if i < LEAD_TILES { LEAD_COVERS } else { SMALL_COVERS }),
    }
}

fn genre_note(ctx: &Ctx, year: &WindowFacts, genres: &[(String, f64)], total: f64) -> String {
    let lang = ctx.lang();
    let top = &genres[0];
    let lead = match genres.get(1) {
        Some(next) if (next.1 - top.1).abs() < f64::EPSILON => tr_with(lang, "{} and {} are level at {} of your hours.", &[&top.0, &next.0, &share_label(top.1 / total)]),
        Some(_) => tr_with(lang, "{} took {} of your hours, more than any other genre.", &[&top.0, &share_label(top.1 / total)]),
        None => tr_with(lang, "All of your hours with a genre went to {}.", &[&top.0]),
    };
    let bare = year.game_hours.iter().filter(|(a, _)| ctx.game(a).is_none_or(|g| g.genres.is_empty())).count();
    if bare > 0 {
        format!("{lead} {}", tr_plural(lang, bare as i64, "{} game has no genre and is left out.", "{} games have no genre and are left out."))
    } else {
        lead
    }
}

fn genre_section(ctx: &Ctx, year: &WindowFacts, genres: &[(String, f64)]) -> Option<TasteGenres> {
    let total: f64 = genres.iter().map(|g| g.1).sum();
    if total <= 0.0 {
        return None;
    }
    let tiles: Vec<GenreTile> = genres.iter().take(TILES).enumerate().map(|(i, g)| tile(ctx, year, i, g, total)).collect();
    Some(TasteGenres {
        key: key(tiles[0].share_label.clone(), tiles[0].genre.clone()),
        note: genre_note(ctx, year, genres, total),
        tiles,
        caption: if is_all(ctx) {
            tr(ctx.lang(), "Hours by genre, from Steam, including hours from before Moth. Tiles are sized by share. A game with two genres counts half its time to each.")
        } else {
            tr_with(ctx.lang(), "Hours {} by genre, from Steam. Tiles are sized by share. A game with two genres counts half its time to each.", &[&ctx.period_phrase()])
        },
    })
}

fn backlog(ctx: &Ctx, genres: &[(String, f64)]) -> Option<TasteBacklog> {
    let lang = ctx.lang();
    let weights: HashMap<String, f64> = genres.iter().cloned().collect();
    let weight = |g: &str| weights.get(g).copied().unwrap_or(0.0);
    let mut ranked: Vec<(&YearGame, u32, &str)> = ctx
        .input
        .games
        .iter()
        .filter(|g| status_of(g) == Status::Never)
        .filter_map(|g| {
            let pct = wishlist_taste_match_pct(&weights, &g.genres)?;
            let why = unique_genres(g).into_iter().max_by(|a, b| weight(a).total_cmp(&weight(b)).then(b.cmp(a)))?;
            (pct > 0.0).then_some((g, pct as u32, why))
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.cmp(&b.0.name)));
    let cards: Vec<BacklogCard> = ranked
        .iter()
        .take(BACKLOG_CARDS)
        .map(|(g, pct, why)| BacklogCard {
            game: CoverRef { appid: g.appid.clone(), name: g.name.clone() },
            match_pct: *pct,
            match_label: tr_with(lang, "{}% match", &[&pct.to_string()]),
            why: tr_with(lang, "Because you play {}", &[why]),
            why_color: genres.iter().take(TILES).position(|x| x.0 == *why).map_or(MUTED, |i| PALETTE[i]).into(),
        })
        .collect();
    let lead = if is_all(ctx) { tr(lang, "Games you own but haven't started, ranked by how well they fit everything you've played.") } else { tr_with(lang, "Games you own but haven't started, ranked by how well they fit what you played {}.", &[&ctx.period_phrase()]) };
    (!cards.is_empty()).then_some(TasteBacklog { lead, cards })
}

pub(crate) fn build(ctx: &Ctx, year: &WindowFacts) -> TasteView {
    let genres = genre_hours(ctx, year);
    TasteView { hero: hero(ctx, year, &genres), genres: genre_section(ctx, year, &genres), backlog: backlog(ctx, &genres) }
}
