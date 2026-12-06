use serde::Serialize;

use super::dates::{day_label, month_full_n};
use super::facts::{Ctx, Span, WindowFacts};
use super::YearWindow;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use chrono::Datelike;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Identity {
    pub name: String,
    pub initial: String,
    /// No handle until one is chosen.
    pub handle: Option<String>,
    pub can_share: bool,
    /// The profile picture's address; none shows the initial.
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeltaChip {
    /// "+23.2h"
    pub label: String,
    /// "ahead of this point in 2025"
    pub note: String,
    pub ahead: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TopGame {
    pub rank: u32,
    pub appid: String,
    pub name: String,
    pub hours_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardStat {
    pub value: String,
    pub label: String,
    pub sub: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardView {
    pub kicker: String,
    pub identity: Identity,
    /// The big figure: "362h".
    pub hours_label: String,
    /// "Your 2026 so far · 1 Jan – 26 Sep"
    pub range_label: String,
    pub delta: Option<DeltaChip>,
    pub sentence: String,
    pub top: Vec<TopGame>,
    pub stats: Vec<CardStat>,
    /// Filled in by `rewind_view::annotate`; locked until then.
    pub rewind: crate::rewind_view::RewindEntry,
}

fn identity(ctx: &Ctx) -> Identity {
    let name = ctx.input.display_name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| tr(ctx.lang(), "You"));
    let initial = name.chars().next().map_or_else(|| "Y".to_string(), |c| c.to_uppercase().to_string());
    Identity { name, initial, handle: None, can_share: false, avatar_url: ctx.input.avatar_url.clone() }
}

fn big_hours(lang: crate::i18n::Lang, hours: f64) -> String {
    if hours < 10.0 {
        fh(hours)
    } else {
        crate::format::hours_whole(lang, hours.round() as i64)
    }
}

fn month_name(ctx: &Ctx, d: chrono::NaiveDate) -> String {
    let name = month_full_n(ctx.lang(), d.month());
    if d.year() == ctx.today().year() {
        name
    } else {
        format!("{name} {}", d.year())
    }
}

struct Library {
    games: Vec<(String, f64)>,
    pre_moth: f64,
}

impl Library {
    fn total(&self, dated: f64) -> f64 {
        dated + self.pre_moth
    }
}

fn library(ctx: &Ctx, w: &WindowFacts) -> Option<Library> {
    (ctx.input.query.window == YearWindow::All).then(|| Library { games: w.game_hours.clone(), pre_moth: w.pre_moth_total() })
}

fn range_label(ctx: &Ctx, span: Span, lib: Option<&Library>, dated: f64) -> String {
    match ctx.input.query.window {
        YearWindow::Year => year_label(ctx, span),
        YearWindow::Month => month_label(ctx, span),
        YearWindow::All => library_label(ctx.lang(), ctx.first_day, lib, dated),
    }
}

fn year_label(ctx: &Ctx, span: Span) -> String {
    let this_year = ctx.today().year();
    let lang = ctx.lang();
    tr_with(lang, "Your {} so far · {} – {}", &[&this_year.to_string(), &day_label(lang, span.from, this_year), &day_label(lang, span.to, this_year)])
}

fn month_label(ctx: &Ctx, span: Span) -> String {
    let lang = ctx.lang();
    let to = day_label(lang, span.to, ctx.today().year());
    let (name, day) = (month_name(ctx, span.from), span.from.day().to_string());
    if span.to == ctx.today() {
        tr_with(lang, "{} so far · {} – {}", &[&name, &day, &to])
    } else {
        tr_with(lang, "{} · {} – {}", &[&name, &day, &to])
    }
}

fn library_label(lang: Lang, first_day: Option<chrono::NaiveDate>, lib: Option<&Library>, dated: f64) -> String {
    let Some(lib) = lib else { return String::new() };
    let Some(first) = first_day else {
        return if lib.pre_moth > 0.0 { tr_with(lang, "Whole library · {} before Moth", &[&fh(lib.pre_moth)]) } else { tr(lang, "Whole library") };
    };
    if lib.pre_moth > 0.0 {
        tr_with(lang, "Whole library · {} before Moth + {} since {}", &[&fh(lib.pre_moth), &fh(dated), &full_day(lang, first)])
    } else {
        tr_with(lang, "Whole library · {} since {}", &[&fh(dated), &full_day(lang, first)])
    }
}

fn full_day(lang: Lang, d: chrono::NaiveDate) -> String {
    format!("{} {}", day_label(lang, d, d.year()), d.year())
}

fn delta(ctx: &Ctx, span: Span, hours: f64) -> Option<DeltaChip> {
    let last = span.from.year() - 1;
    let before = Span { from: super::facts::same_day_in_year(span.from, last), to: super::facts::same_day_in_year(span.to, last) };
    let then = ctx.hours_between(before);
    if then <= 0.0 {
        return None;
    }
    let diff = hours - then;
    let place = match ctx.input.query.window {
        YearWindow::Year => last.to_string(),
        YearWindow::Month => month_name(ctx, before.from),
        YearWindow::All => return None,
    };
    let ahead = diff >= 0.0;
    let lang = ctx.lang();
    let note = if ahead { tr_with(lang, "ahead of this point in {}", &[&place]) } else { tr_with(lang, "behind this point in {}", &[&place]) };
    Some(DeltaChip { label: format!("{}{}", if ahead { "+" } else { "−" }, fh(diff.abs())), note, ahead })
}

fn sentence(ctx: &Ctx, w: &WindowFacts, lib: Option<&Library>) -> String {
    let lang = ctx.lang();
    let n_games = lib.map_or(w.game_hours.len(), |l| l.games.len());
    if w.sessions.is_empty() && n_games == 0 {
        return tr(lang, "Nothing recorded here yet.");
    }
    let games = tr_plural(lang, n_games as i64, "{} game", "{} games");
    let days = tr_plural(lang, w.day_hours.len() as i64, "{} day", "{} days");
    let mut out = if lib.is_some() {
        if w.sessions.is_empty() {
            tr_with(lang, "Across {}.", &[&games])
        } else {
            tr_with(lang, "Across {}, with play recorded on {}.", &[&games, &days])
        }
    } else {
        tr_with(lang, "Across {} on {}.", &[&games, &days])
    };
    let mut tail = vec![];
    if !w.finished.is_empty() {
        tail.push(tr_plural(lang, w.finished.len() as i64, "{} finished", "{} finished"));
    }
    let aside = set_aside(ctx, w);
    if aside > 0 {
        tail.push(tr_plural(lang, aside as i64, "{} set aside", "{} set aside"));
    }
    if super::facts::late_hours_share(w) >= 0.5 {
        tail.push(tr(lang, "most of it after 21:00"));
    }
    match tail.len() {
        0 => {}
        1 => out.push_str(&format!(" {}", tr_with(lang, "{}.", &[&capitalise(&tail[0])]))),
        n => out.push_str(&format!(" {}", tr_with(lang, "{}, and {}.", &[&capitalise(&tail[..n - 1].join(", ")), &tail[n - 1]]))),
    }
    if ctx.input.query.window == YearWindow::Month {
        out.push_str(&top_nights(ctx, w));
    }
    out
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn top_nights(ctx: &Ctx, w: &WindowFacts) -> String {
    let Some((appid, _)) = w.game_hours.first() else { return String::new() };
    let days_with = w.sessions.iter().filter(|s| &s.appid == appid).map(|s| s.start.date()).collect::<std::collections::HashSet<_>>().len();
    if days_with * 2 > w.day_hours.len() {
        format!(" {}", tr_with(ctx.lang(), "{} has had most of your play days.", &[&ctx.name(appid)]))
    } else {
        String::new()
    }
}

fn set_aside(ctx: &Ctx, w: &WindowFacts) -> usize {
    w.game_hours.iter().filter(|(a, _)| ctx.game(a).is_some_and(|g| g.set_aside)).count()
}

fn days_sub(ctx: &Ctx, span: Span) -> String {
    let from = ctx.first_day.map_or(span.from, |d| d.max(span.from));
    let n = (span.to - from).num_days() + 1;
    let lang = ctx.lang();
    let n = n.to_string();
    if from > span.from {
        tr_with(lang, "of {} since {}", &[&n, &crate::i18n::day_phrase(lang, from, ctx.today().year(), crate::i18n::DatePrep::Since)])
    } else if span.to == ctx.today() {
        tr_with(lang, "of {} so far", &[&n])
    } else {
        tr_with(lang, "of {} in all", &[&n])
    }
}

fn stats(ctx: &Ctx, w: &WindowFacts, lib: Option<&Library>) -> Vec<CardStat> {
    let lang = ctx.lang();
    let n = w.sessions.len();
    let each = if n > 0 { tr_with(lang, "about {} each", &[&fh(w.dated_hours / n as f64)]) } else { String::new() };
    let new = ctx.started_in(w.span).len().to_string();
    let has_new = new != "0";
    let window = ctx.input.query.window;
    let aside = set_aside(ctx, w);
    let games_sub = match window {
        YearWindow::Year if has_new => tr_with(lang, "{} new this year", &[&new]),
        YearWindow::Month if has_new => tr_with(lang, "{} new this month", &[&new]),
        _ => String::new(),
    };
    let finished_sub = if aside > 0 {
        tr_plural(lang, aside as i64, "{} set aside", "{} set aside")
    } else if w.finished.is_empty() {
        match window {
            YearWindow::Year => tr(lang, "none yet this year"),
            YearWindow::Month => tr(lang, "none yet this month"),
            YearWindow::All => tr(lang, "none yet"),
        }
    } else {
        String::new()
    };
    let stat = |value: String, label: String, sub: String| CardStat { value, label, sub };
    vec![
        stat(w.day_hours.len().to_string(), tr(lang, "Days played"), days_sub(ctx, w.span)),
        stat(n.to_string(), tr(lang, "Sessions"), each),
        stat(lib.map_or(w.game_hours.len(), |l| l.games.len()).to_string(), tr(lang, "Games played"), games_sub),
        stat(w.finished.len().to_string(), tr(lang, "Finished"), finished_sub),
    ]
}

pub(crate) fn build(ctx: &Ctx, w: &WindowFacts) -> CardView {
    let lib = library(ctx, w);
    let game_hours = lib.as_ref().map_or(&w.game_hours, |l| &l.games);
    let top = game_hours.iter().take(3).enumerate().map(|(i, (appid, h))| TopGame { rank: i as u32 + 1, appid: appid.clone(), name: ctx.name(appid), hours_label: fh(*h) }).collect();
    CardView {
        kicker: match ctx.input.query.window {
            YearWindow::Year => tr(ctx.lang(), "Year card"),
            YearWindow::Month => tr(ctx.lang(), "Month card"),
            YearWindow::All => tr(ctx.lang(), "All-time card"),
        },
        identity: identity(ctx),
        hours_label: big_hours(ctx.lang(), lib.as_ref().map_or(w.hours, |l| l.total(w.dated_hours))),
        range_label: range_label(ctx, w.span, lib.as_ref(), w.dated_hours),
        delta: delta(ctx, w.span, w.hours),
        sentence: sentence(ctx, w, lib.as_ref()),
        top,
        stats: stats(ctx, w, lib.as_ref()),
        rewind: crate::rewind_view::RewindEntry::locked(),
    }
}
