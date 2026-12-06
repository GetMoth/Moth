//! Year -> Overview: the At a glance cards and the shelf balance. Both follow the period switch.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use super::dates::weekday_short_n;
use super::facts::{pct, Ctx, WindowFacts};
use super::overview::CoverRef;
use super::time::weekday_averages;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GlanceCard {
    /// `device`, `top`, `finishing` or `night`.
    pub key: String,
    /// The tab the card opens: `games` or `time` (the `platforms` tab id is the Stores tab).
    pub tab: String,
    pub kicker: String,
    pub big: String,
    pub line: String,
    /// The tab's name, as the card's link text.
    pub cta: String,
    pub cover: Option<CoverRef>,
    /// The top device's name, so the card can draw its logo.
    pub device: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfBalance {
    pub net: i64,
    /// "+2", "0" or "-1".
    pub net_label: String,
    pub line: String,
    pub started: usize,
    pub finished: usize,
    /// Bar lengths against the larger of the two, 0-1.
    pub started_fraction: f64,
    pub finished_fraction: f64,
}

fn card(key: &str, tab: &str, kicker: &str, big: String, line: String, cta: &str) -> GlanceCard {
    GlanceCard { key: key.into(), tab: tab.into(), kicker: kicker.into(), big, line, cta: cta.into(), cover: None, device: None }
}

fn device(lang: Lang, w: &WindowFacts) -> Option<GlanceCard> {
    let mut by: BTreeMap<&str, f64> = BTreeMap::new();
    for s in &w.sessions {
        *by.entry(s.device.as_str()).or_insert(0.0) += s.minutes / 60.0;
    }
    let total: f64 = by.values().sum();
    let (name, hours) = by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))?;
    let mut c = card("device", "time", &tr(lang, "Top device"), pct(hours / total), tr_with(lang, "on {}, {} of {}", &[name, &fh(hours), &fh(total)]), &tr(lang, "Time"));
    c.device = Some(name.to_string());
    Some(c)
}

fn top(ctx: &Ctx, w: &WindowFacts) -> Option<GlanceCard> {
    let (appid, hours) = w.game_hours.first()?;
    let mut c = card("top", "games", &tr(ctx.lang(), "Top game"), fh(*hours), ctx.name(appid), &tr(ctx.lang(), "Games"));
    c.cover = Some(CoverRef { appid: appid.clone(), name: ctx.name(appid) });
    Some(c)
}

fn finishing(lang: Lang, w: &WindowFacts) -> Option<GlanceCard> {
    let finished: HashSet<&str> = w.finished.iter().map(|g| g.appid.as_str()).collect();
    let mut seen: HashSet<&str> = w.game_hours.iter().map(|(a, _)| a.as_str()).collect();
    seen.extend(finished.iter().copied());
    if seen.is_empty() {
        return None;
    }
    let line = tr_plural_with(lang, seen.len() as i64, "{2} of {1} game you played", "{2} of {1} games you played", &[&finished.len().to_string()]);
    Some(card("finishing", "games", &tr(lang, "Finishing"), pct(finished.len() as f64 / seen.len() as f64), line, &tr(lang, "Games")))
}

fn night(ctx: &Ctx, w: &WindowFacts) -> Option<GlanceCard> {
    let avg = weekday_averages(ctx, w);
    let max = avg.iter().copied().fold(0.0, f64::max);
    let best = avg.iter().position(|a| *a == max).filter(|_| max > 0.0)?;
    Some(card("night", "time", &tr(ctx.lang(), "Best weekday"), weekday_short_n(ctx.lang(), best), tr_with(ctx.lang(), "{} on average, your biggest day of the week", &[&fh(max)]), &tr(ctx.lang(), "Time")))
}

pub(crate) fn cards(ctx: &Ctx, w: &WindowFacts) -> Vec<GlanceCard> {
    if w.hours <= 0.0 {
        return vec![];
    }
    [device(ctx.lang(), w), top(ctx, w), finishing(ctx.lang(), w), night(ctx, w)].into_iter().flatten().collect()
}

pub(crate) fn balance(ctx: &Ctx, w: &WindowFacts) -> Option<ShelfBalance> {
    let started = ctx.started_in(w.span).len();
    let finished = w.finished.len();
    if started + finished == 0 {
        return None;
    }
    let net = finished as i64 - started as i64;
    let lang = ctx.lang();
    let line = match net {
        n if n > 0 => tr(lang, "You finished more than you started. The backlog got smaller."),
        0 => tr(lang, "You finished as many as you started. The backlog stayed the same size."),
        n => tr_plural(lang, -n, "You started {} more than you finished.", "You started {} more than you finished."),
    };
    let most = started.max(finished) as f64;
    let net_label = if net > 0 { format!("+{net}") } else { net.to_string() };
    Some(ShelfBalance { net, net_label, line, started, finished, started_fraction: started as f64 / most, finished_fraction: finished as f64 / most })
}

#[cfg(test)]
mod tests;
