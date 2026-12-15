//! Chapter 16: the share card's data. Every lead, stat and footer is built
//! here; only what the Settings "Shared in your monthly recap" switches allow may
//! appear on the card. The support nudge is for non-supporters.

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use super::achievements::tally;
use super::closing::lead_index;
use super::{mono, plain, ChapterBody, Content, Rw};
use super::recap_hours;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::titles::longest_streak;
use crate::tonight_view::TextPart;
use crate::year_view::dates::month_full_n;
use crate::year_view::CoverRef;

const MOSAIC_COVERS: usize = 9;
const CARD_STATS: usize = 6;

/// The Settings switches under "Shared in your monthly recap".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareFlags {
    pub hours: bool,
    pub top: bool,
    pub kind: bool,
    pub genres: bool,
    pub achievements: bool,
    pub dropped: bool,
}

impl Default for ShareFlags {
    /// The out-of-the-box Settings values (repo.rs `SETTINGS_TOGGLES`).
    fn default() -> Self {
        ShareFlags { hours: true, top: true, kind: true, genres: true, achievements: true, dropped: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareStat {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareLead {
    /// `hours`, `game`, `title`, `finished`, `type` or `days`.
    pub key: String,
    /// "Hours", "Top game", "Finishes", "Play type"
    pub label: String,
    /// "hours played"
    pub kicker: String,
    pub big: String,
    pub sub: String,
    /// Up to six, without the figure the lead already shows.
    pub stats: Vec<ShareStat>,
    pub footer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareBody {
    /// The profile's display name.
    pub name: String,
    /// The account handle, no "@"; none when there is no account.
    pub handle: Option<String>,
    /// "2026" or "August 2026"
    pub period_label: String,
    /// "Only what you chose in Settings is shown."
    pub note: String,
    pub default_lead: String,
    pub leads: Vec<ShareLead>,
    /// The top covers; empty when the top-games switch is off.
    pub mosaic: Vec<CoverRef>,
    /// Appids of the mosaic covers finished in the period; the card marks them.
    pub finished: Vec<String>,
    pub covers_allowed: bool,
    pub show_nudge: bool,
    pub nudge: Vec<TextPart>,
    pub nudge_cta: String,
}

struct Facts {
    hours: f64,
    games: usize,
    finished: Vec<String>,
    nights: usize,
    peak: Option<String>,
    streak: u32,
    sessions: usize,
    achievements: u32,
    aside: usize,
    kind: Option<String>,
    genre: Option<String>,
    top: Option<(String, f64)>,
    /// The leading title: (name, what earned it).
    title: Option<(String, String)>,
}

fn facts(rw: &Rw) -> Facts {
    let w = rw.w;
    Facts {
        hours: w.hours,
        games: w.game_hours.len(),
        finished: w.finished.iter().map(|g| g.name.clone()).collect(),
        nights: w.day_hours.len(),
        peak: rw.view.time.hours.as_ref().map(|h| h.peak_label.clone()),
        streak: longest_streak(&w.day_hours),
        sessions: w.sessions.len(),
        achievements: tally(rw).unlocked,
        aside: w.game_hours.iter().filter(|(a, _)| rw.ctx.game(a).is_some_and(|g| g.set_aside)).count(),
        kind: rw.view.overview.kind.as_ref().map(|k| k.name.clone()),
        genre: rw.view.taste.genres.as_ref().and_then(|g| g.tiles.first()).map(|t| t.genre.clone()),
        top: w.game_hours.first().map(|(a, h)| (rw.ctx.name(a), *h)),
        title: rw.badges.get(lead_index(&rw.badges)).map(|b| (b.name.clone(), b.why.clone())),
    }
}

fn stat(lang: Lang, value: impl Into<String>, label: &str) -> ShareStat {
    ShareStat { value: value.into(), label: tr(lang, label) }
}

/// Every figure the card may show, in the order the card prefers, tagged
/// with the lead that already shows it.
fn pool(lang: Lang, f: &Facts, flags: ShareFlags) -> Vec<(&'static str, ShareStat)> {
    let mut out = vec![];
    let mut add = |on: bool, lead: &'static str, s: ShareStat| {
        if on {
            out.push((lead, s));
        }
    };
    add(flags.hours, "hours", stat(lang, recap_hours(f.hours), "played"));
    add(f.games > 0, "hours", stat(lang, f.games.to_string(), "games"));
    add(!f.finished.is_empty(), "finished", stat(lang, f.finished.len().to_string(), "finished"));
    add(f.nights > 0, "", stat(lang, f.nights.to_string(), "days"));
    add(flags.hours && f.peak.is_some(), "", stat(lang, f.peak.clone().unwrap_or_default(), "peak hour"));
    add(f.streak >= 2, "", stat(lang, f.streak.to_string(), "day streak"));
    add(f.sessions > 0, "", stat(lang, f.sessions.to_string(), "sessions"));
    add(flags.achievements && f.achievements > 0, "", stat(lang, f.achievements.to_string(), "achievements"));
    add(flags.dropped && f.aside > 0, "", stat(lang, f.aside.to_string(), "set aside"));
    out
}

fn stats_without(pool: &[(&'static str, ShareStat)], lead: &str) -> Vec<ShareStat> {
    pool.iter().filter(|(l, _)| *l != lead).take(CARD_STATS).map(|(_, s)| s.clone()).collect()
}

fn footer(lang: Lang, f: &Facts, flags: ShareFlags, lead: &str) -> String {
    let genre = f.genre.clone().filter(|_| flags.genres);
    if lead == "type" {
        return genre.map_or_else(String::new, |g| tr_with(lang, "Mostly {}", &[&g.to_lowercase()]));
    }
    let kind = f.kind.clone().filter(|_| flags.kind);
    [kind, genre].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn lead(key: &str, label: String, kicker: String, big: String, sub: String) -> ShareLead {
    ShareLead { key: key.into(), label, kicker, big, sub, stats: vec![], footer: String::new() }
}

fn finished_sub(lang: Lang, names: &[String]) -> String {
    let shown = names.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > 2 {
        tr_with(lang, "{} and more", &[&shown])
    } else {
        shown
    }
}

fn lead_options(lang: Lang, f: &Facts, flags: ShareFlags, month: bool) -> Vec<ShareLead> {
    let mut out = vec![];
    if !f.finished.is_empty() {
        out.push(lead("finished", tr(lang, "Finishes"), tr(lang, "games finished"), f.finished.len().to_string(), if flags.top { finished_sub(lang, &f.finished) } else { String::new() }));
    }
    if flags.hours {
        out.push(lead("hours", tr(lang, "Hours"), tr(lang, "hours played"), f.hours.round().to_string(), tr_plural(lang, f.games as i64, "across {} game", "across {} games")));
    }
    if let Some((name, hours)) = f.top.as_ref().filter(|_| flags.top) {
        let kicker = if month { tr(lang, "my game of the month") } else { tr(lang, "my game of the year") };
        out.push(lead("game", tr(lang, "Top game"), kicker, name.clone(), if flags.hours { tr_with(lang, "{} together", &[&recap_hours(*hours)]) } else { String::new() }));
    }
    if let Some((name, why)) = f.title.as_ref() {
        let kicker = if month { tr(lang, "my title this month") } else { tr(lang, "my title this year") };
        out.push(lead("title", tr(lang, "A title"), kicker, name.clone(), if flags.hours && flags.top { why.clone() } else { String::new() }));
    }
    if let Some(kind) = f.kind.as_ref().filter(|_| flags.kind) {
        let kicker = if month { tr(lang, "this month I was") } else { tr(lang, "this year I was") };
        out.push(lead("type", tr(lang, "Play type"), kicker, kind.clone(), if flags.hours { tr_with(lang, "{} played", &[&recap_hours(f.hours)]) } else { String::new() }));
    }
    if out.is_empty() {
        out.push(lead("days", tr(lang, "Days"), tr(lang, "days played"), f.nights.to_string(), String::new()));
    }
    out
}

/// The most played games, with every finished one swapped in for the least played so none is left off the card.
fn mosaic_ids(game_hours: &[(String, f64)], finished: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = game_hours.iter().take(MOSAIC_COVERS).map(|(a, _)| a.clone()).collect();
    for a in finished.iter().take(MOSAIC_COVERS) {
        if ids.contains(a) {
            continue;
        }
        if ids.len() < MOSAIC_COVERS {
            ids.push(a.clone());
        } else if let Some(i) = ids.iter().rposition(|x| !finished.contains(x)) {
            ids[i] = a.clone();
        }
    }
    ids
}

fn nudge(lang: Lang, hours_label: String, month: bool) -> Vec<TextPart> {
    let tail = if month { tr(lang, " of play this month. You can support Moth.") } else { tr(lang, " of play this year. You can support Moth.") };
    vec![plain(tr(lang, "Moth recorded ")), mono(hours_label), plain(tail)]
}

fn period_label(rw: &Rw) -> String {
    if rw.month {
        tr_with(rw.lang(), "{} {}", &[&month_full_n(rw.lang(), rw.span.from.month()), &rw.span.from.year().to_string()])
    } else {
        rw.today_year().to_string()
    }
}

pub(super) fn chapter(rw: &Rw) -> Option<Content> {
    let lang = rw.lang();
    let flags = rw.input.share;
    let f = facts(rw);
    let pool = pool(lang, &f, flags);
    let mut leads = lead_options(lang, &f, flags, rw.month);
    for l in &mut leads {
        l.stats = stats_without(&pool, &l.key);
        l.footer = footer(lang, &f, flags, &l.key);
    }
    let finished: Vec<String> = if flags.top { rw.w.finished.iter().map(|g| g.appid.clone()).collect() } else { vec![] };
    let mosaic = if flags.top { mosaic_ids(&rw.w.game_hours, &finished).iter().map(|a| rw.cover(a)).collect() } else { vec![] };
    let body = ShareBody {
        name: rw.name.clone(),
        handle: rw.handle(),
        period_label: period_label(rw),
        note: tr(lang, "Only what you chose in Settings is shown."),
        default_lead: leads.first().map(|l| l.key.clone()).unwrap_or_default(),
        leads,
        mosaic,
        finished,
        covers_allowed: flags.top,
        show_nudge: rw.input.support_link,
        nudge: nudge(lang, crate::format::hours_whole(lang, rw.w.hours.round() as i64), rw.month),
        nudge_cta: tr(lang, "Support Moth"),
    };
    let kicker = if rw.month { tr(lang, "Share your month") } else { tr(lang, "Share your year") };
    Some(Content { kicker, headline: tr(lang, "Customise your card, then share it"), body: ChapterBody::Share(body) })
}
