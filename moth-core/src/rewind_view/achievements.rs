//! Chapter 11, from the achievement snapshots Moth stores on each sync day.
//! "Unlocked in the period" is the newest snapshot minus the one just before
//! the period (or the first one inside it): approximate, because snapshots
//! exist only on the days a sync ran. Rarity comes from the stored per-achievement list when a sync fetched
//! one (Phase 12); games without a list simply add nothing to it.

use std::collections::BTreeSet;

use chrono::NaiveDate;

use super::{AchievementGame, ChapterBody, Content, Rw};
use crate::achievements::{rarest_unlocked, Achievement};
use crate::i18n::{self, tr, tr_plural, tr_with, Lang};
use crate::year_view::Span;

const SHOWN_GAMES: usize = 3;

/// One game's achievements: how many there are, and the unlocked count on
/// each day a sync recorded it.
#[derive(Debug, Clone, Default)]
pub struct AchievementIn {
    pub appid: String,
    pub name: String,
    pub total: u32,
    pub history: Vec<(NaiveDate, i64)>,
    /// Per achievement with global percentages; empty for count-only entries.
    pub list: Vec<Achievement>,
}

pub(crate) struct GameProgress {
    pub appid: String,
    pub unlocked_now: u32,
    pub total: u32,
    pub gained: u32,
    pub perfect: bool,
}

/// The newest snapshot in the span and the one to measure from.
fn bounds(history: &[(NaiveDate, i64)], span: Span) -> Option<((NaiveDate, i64), (NaiveDate, i64))> {
    let mut points = history.to_vec();
    points.sort();
    let latest = points.iter().rev().find(|(at, _)| *at <= span.to).copied()?;
    let before = points.iter().rev().find(|(at, _)| *at < span.from).copied();
    let base = before.or_else(|| points.iter().find(|(at, _)| *at >= span.from).copied())?;
    Some((base, latest))
}

fn progress(a: &AchievementIn, span: Span) -> Option<GameProgress> {
    if a.total == 0 {
        return None;
    }
    let (base, latest) = bounds(&a.history, span)?;
    let now = latest.1.clamp(0, a.total as i64) as u32;
    Some(GameProgress { appid: a.appid.clone(), unlocked_now: now, total: a.total, gained: (latest.1 - base.1).max(0) as u32, perfect: now >= a.total })
}

/// Progress for every game played in the span, most gained first.
pub(crate) fn progress_in(achievements: &[AchievementIn], played: &BTreeSet<&str>, span: Span) -> Vec<GameProgress> {
    let mut out: Vec<GameProgress> = achievements.iter().filter(|a| played.contains(a.appid.as_str())).filter_map(|a| progress(a, span)).collect();
    out.sort_by(|a, b| b.gained.cmp(&a.gained).then(b.perfect.cmp(&a.perfect)).then_with(|| a.appid.cmp(&b.appid)));
    out
}

pub(crate) struct Tally {
    pub unlocked: u32,
    pub perfect: u32,
    pub games: Vec<GameProgress>,
}

pub(crate) fn tally(rw: &Rw) -> Tally {
    let played: BTreeSet<&str> = rw.w.game_hours.iter().map(|(a, _)| a.as_str()).collect();
    let games = progress_in(&rw.input.achievements, &played, rw.span);
    Tally { unlocked: games.iter().map(|g| g.gained).sum(), perfect: games.iter().filter(|g| g.perfect).count() as u32, games }
}

fn headline(lang: Lang, t: &Tally) -> String {
    match (t.unlocked, t.perfect) {
        (0, n) => tr_plural(lang, i64::from(n), "{} game at 100%", "{} games at 100%"),
        (n, _) => tr_plural(lang, i64::from(n), "{} achievement unlocked", "{} achievements unlocked"),
    }
}

/// "Your rarest: 3.2% of players" across the games that moved this period, when percentages exist.
fn rarest_text(rw: &Rw, t: &Tally) -> Option<String> {
    let lists: Vec<&[Achievement]> = t.games.iter().filter_map(|g| rw.input.achievements.iter().find(|a| a.appid == g.appid)).map(|a| a.list.as_slice()).collect();
    rarest_unlocked(&lists).map(|p| tr_with(rw.lang(), "Rarest: {}% of players.", &[&i18n::decimal(rw.lang(), p, 1)]))
}

fn line(rw: &Rw, t: &Tally) -> String {
    let lang = rw.lang();
    let mut parts = vec![];
    if t.unlocked > 0 && t.perfect > 0 {
        parts.push(tr_plural(lang, i64::from(t.perfect), "{} game at 100%.", "{} games at 100%."));
    }
    parts.extend(rarest_text(rw, t));
    parts.push(tr(lang, "Moth counts achievements when the stores refresh; some may be missing."));
    parts.join(" ")
}

fn shown(rw: &Rw, t: &Tally) -> Vec<AchievementGame> {
    let lang = rw.lang();
    t.games
        .iter()
        .filter(|g| g.gained > 0 || g.perfect)
        .take(SHOWN_GAMES)
        .map(|g| AchievementGame {
            game: rw.cover(&g.appid),
            line: match (g.gained > 0, rw.month) {
                (true, true) => tr_with(lang, "{} this month", &[&g.gained.to_string()]),
                (true, false) => tr_with(lang, "{} this year", &[&g.gained.to_string()]),
                (false, _) => "100%".into(),
            },
            tally: format!("{}/{}", g.unlocked_now, g.total),
            fraction: g.unlocked_now as f64 / g.total as f64,
        })
        .collect()
}

pub(super) fn chapter(rw: &Rw) -> Option<Content> {
    let t = tally(rw);
    if t.unlocked == 0 && t.perfect == 0 {
        return None;
    }
    Some(Content {
        kicker: tr(rw.lang(), "Achievements"),
        headline: headline(rw.lang(), &t),
        body: ChapterBody::Achievements { unlocked: t.unlocked, perfect: t.perfect, line: line(rw, &t), games: shown(rw, &t) },
    })
}
