use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::glow::{glow, pull, Glow, PullInput, PullStatus};
use crate::plan::plan;


mod coming_up;
mod goals;
mod notes;
mod now;
mod picks;
mod plan;
mod types;
mod week;
#[cfg(test)]
mod tests;

pub use coming_up::{coming_up_view, ComingFilter, ComingMonth, ComingUpView};
pub use goals::{GoalFull, GoalIn, GoalRow, GoalSay, GoalWeek, GoalsView};
use notes::*;
use now::*;
use picks::*;
pub use plan::*;
pub use types::*;
pub use week::week_hours;
use week::*;

pub const GOAL_MIN_HOURS: f64 = 2.0;
pub const GOAL_MAX_HOURS: f64 = 80.0;
pub const RADAR_LIMIT: usize = 5;
const RADAR_LOOKBACK_DAYS: i64 = 30;
const MORE_LIMIT: usize = 12;
const PAST_ESTIMATE_HOURS: f64 = 0.05;

fn plain(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: false }
}

fn mono(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: true }
}

/// A whole translated sentence whose `{}` slots (or numbered `{1}`, `{2}`) are filled with the given parts, so a
/// translation can move the mono numbers where its grammar needs them.
fn rich(lang: Lang, english: &str, slots: Vec<TextPart>) -> Vec<TextPart> {
    rich_text(&tr(lang, english), slots)
}

/// `rich` for a text already translated, such as a plural template.
pub(crate) fn rich_text(text: &str, slots: Vec<TextPart>) -> Vec<TextPart> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut next = 0usize;
    while let Some(at) = rest.find('{') {
        let Some(end) = rest[at..].find('}').map(|e| at + e) else { break };
        let name = &rest[at + 1..end];
        let index = if name.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            name.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        };
        let Some(part) = index.and_then(|i| slots.get(i)) else {
            out.push(plain(&rest[..=end]));
            rest = &rest[end + 1..];
            continue;
        };
        if at > 0 {
            out.push(plain(&rest[..at]));
        }
        out.push(part.clone());
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        out.push(plain(rest));
    }
    out
}

fn pull_of(g: &ViewGame, live: bool, queue_index: Option<usize>) -> Glow {
    let wishlist_release_in = g.wishlist.then_some(g.release_in_days);
    glow(pull(&PullInput {
        live,
        days_since_played: g.days_quiet,
        hours_last_14_days: g.hours_last_14_days,
        queue_index,
        status: g.status,
        wishlist_release_in,
    }))
}

pub fn night_title(lang: Lang, date: NaiveDate, _hour: u32) -> String {
    tr(lang, weekday_name(date.weekday()))
}

fn weekday_name(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

fn weekday_short(lang: Lang, w: Weekday) -> String {
    tr(lang, &weekday_name(w)[..3])
}

fn date_at(today: NaiveDate, day: f64) -> NaiveDate {
    today + Duration::days(day.round() as i64)
}

fn dl(lang: Lang, today: NaiveDate, day: f64) -> String {
    crate::i18n::day_label(lang, date_at(today, day), today.year())
}

fn phrase(lang: Lang, today: NaiveDate, day: f64, prep: crate::i18n::DatePrep) -> String {
    crate::i18n::day_phrase(lang, date_at(today, day), today.year(), prep)
}

fn live_hours(inp: &TonightInput) -> f64 {
    inp.live.as_ref().map_or(0.0, |l| l.played_secs / 3600.0)
}

/// Everything Tonight renders, computed from plain data.
pub fn build(inp: &TonightInput) -> TonightView {
    let by_id: HashMap<&str, &ViewGame> = inp.games.iter().map(|g| (g.appid.as_str(), g)).collect();
    let games = plan_games(inp, &by_id, live_hours(inp));
    let p = plan(&games, inp.lanes, inp.goal_hours);
    TonightView {
        header: HeaderView {
            title: night_title(inp.lang, inp.today, inp.hour),
            meta: format!("{} · {:02}:{:02}", crate::i18n::day_label(inp.lang, inp.today, inp.today.year()), inp.hour, inp.minute),
            date: inp.today.to_string(),
            streak: streak(inp),
        },
        now: now_view(inp, &by_id, &p),
        picks: picks_view(inp, &by_id),
        up_next: up_next_view(inp, &by_id),
        plan: plan_view(inp, &p, &games, &by_id),
        week: week_view(inp, &p, &by_id),
        radar: radar_view(inp),
        lately: lately_view(inp),
        notes: notes_view(inp),
        goals: goals::goals_view(inp),
    }
}

/// Moves `appid` to `to` among the shown games, leaving games that aren't
/// shown (`shown` false) exactly where they are in `selected`.
pub fn reorder_queue(selected: &[String], shown: impl Fn(&str) -> bool, appid: &str, to: usize) -> Vec<String> {
    let mut order: Vec<String> = selected.iter().filter(|a| shown(a)).cloned().collect();
    let Some(from) = order.iter().position(|a| a == appid) else { return selected.to_vec() };
    let moved = order.remove(from);
    order.insert(to.min(order.len()), moved);
    let mut next = order.into_iter();
    selected.iter().map(|a| if shown(a) { next.next().unwrap_or_else(|| a.clone()) } else { a.clone() }).collect()
}
