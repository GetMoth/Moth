//! Chapters 12, 14, 15 and 17: year on year, titles, what's coming up and the
//! end card.

use serde::{Deserialize, Serialize};

use super::{ChapterBody, Content, Rw};
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::titles::longest_streak;
use crate::tonight_view::{UpNextItem, UpNextView};
use crate::year_view::{same_day_in_year, CoverRef, Span, TitleBadge, WindowFacts};

const MAX_UP_NEXT: usize = 4;
const MAX_TITLE_LIST: usize = 5;
const END_COVERS: usize = 24;

/// One year-on-year row: this year as a lit bar over last year's dim outline.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct YoyRow {
    /// `hours`, `games`, `nights`, `finished` or `streak`.
    pub key: String,
    pub label: String,
    pub this_label: String,
    pub last_label: String,
    /// "+14h", "−23m", "+3" or "−2"; absent when the two years are level.
    pub delta_label: Option<String>,
    /// Bar lengths against the longer of the two, 0-1.
    pub this_fraction: f64,
    pub last_fraction: f64,
    /// This year is below last year: drawn cream, never red.
    pub down: bool,
}

struct Side {
    hours: f64,
    games: usize,
    nights: usize,
    finished: usize,
    streak: u32,
}

fn side(w: &WindowFacts) -> Side {
    Side { hours: w.hours, games: w.game_hours.len(), nights: w.day_hours.len(), finished: w.finished.len(), streak: longest_streak(&w.day_hours) }
}

fn delta(diff: f64, show: &impl Fn(f64) -> String) -> Option<String> {
    let shown = show(diff.abs());
    (shown != show(0.0)).then(|| format!("{}{shown}", if diff < 0.0 { '−' } else { '+' }))
}

fn row(key: &str, label: &str, this: f64, last: f64, show: impl Fn(f64) -> String) -> Option<YoyRow> {
    if this <= 0.0 && last <= 0.0 {
        return None;
    }
    let max = this.max(last);
    let delta_label = delta(this - last, &show);
    Some(YoyRow { key: key.into(), label: label.into(), this_label: show(this), last_label: show(last), delta_label, this_fraction: this / max, last_fraction: last / max, down: this < last })
}

/// Counts read "+3", not "+3 games".
fn plain_delta(row: YoyRow, diff: f64) -> YoyRow {
    let n = diff.abs() as i64;
    YoyRow { delta_label: (n != 0).then(|| format!("{}{n}", if diff < 0.0 { '−' } else { '+' })), ..row }
}

fn sub_line(lang: Lang, this: &Side, last: &Side) -> Option<String> {
    let (a, b) = (this.finished.to_string(), last.finished.to_string());
    let text = if this.finished == 1 { tr_with(lang, "{} game to the credits this year, {} last year", &[&a, &b]) } else { tr_with(lang, "{} games to the credits this year, {} last year", &[&a, &b]) };
    (this.finished > 0 || last.finished > 0).then_some(text)
}

fn rows(lang: Lang, this: &Side, last: &Side) -> Vec<YoyRow> {
    let nights = |n: f64| tr_plural(lang, n as i64, "{} night", "{} nights");
    [
        row("hours", &tr(lang, "Hours"), this.hours, last.hours, fh),
        row("games", &tr(lang, "Games"), this.games as f64, last.games as f64, |n| tr_plural(lang, n as i64, "{} game", "{} games")).map(|r| plain_delta(r, this.games as f64 - last.games as f64)),
        row("nights", &tr(lang, "Nights"), this.nights as f64, last.nights as f64, nights).map(|r| plain_delta(r, this.nights as f64 - last.nights as f64)),
        row("finished", &tr(lang, "Finished"), this.finished as f64, last.finished as f64, |n| (n as i64).to_string()),
        row("streak", &tr(lang, "Longest run"), this.streak as f64, last.streak as f64, nights).map(|r| plain_delta(r, this.streak as f64 - last.streak as f64)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The big figure, the words after it, the chapter headline and whether it is a drop.
fn lead(lang: Lang, this: &Side, last: &Side, ago: i32) -> (String, String, String, bool) {
    let ago_s = ago.to_string();
    let more = this.finished as i64 - last.finished as i64;
    if more > 0 {
        let line = tr_with(lang, "more finished than {}", &[&ago_s]);
        return (format!("+{more}"), line, tr_with(lang, "+{} more finished than {}", &[&more.to_string(), &ago_s]), false);
    }
    let delta = this.hours - last.hours;
    if delta.abs() < 0.05 {
        return (tr(lang, "Even"), tr_with(lang, "with {} on hours", &[&ago_s]), tr_with(lang, "Level with {}", &[&ago_s]), false);
    }
    if delta > 0.0 {
        let line = tr_with(lang, "more play than {}", &[&ago_s]);
        return (format!("+{}", fh(delta)), line, tr_with(lang, "+{} more play than {}", &[&fh(delta), &ago_s]), false);
    }
    (format!("−{}", fh(-delta)), tr_with(lang, "a quieter year than {}", &[&ago_s]), tr_with(lang, "A quieter year than {}", &[&ago_s]), true)
}

pub(super) fn year_on_year(rw: &Rw) -> Option<Content> {
    if rw.month || !rw.ctx.has_last_year() {
        return None;
    }
    let ago = rw.today_year() - 1;
    let before = Span { from: same_day_in_year(rw.span.from, ago), to: same_day_in_year(rw.span.to, ago) };
    let last = side(&rw.ctx.window_facts(before));
    if last.hours <= 0.0 {
        return None;
    }
    let this = side(rw.w);
    let (big, line, headline, negative) = lead(rw.lang(), &this, &last, ago);
    Some(Content {
        kicker: tr(rw.lang(), "Year on year"),
        headline,
        body: ChapterBody::YearOnYear { big, line, negative, this_label: rw.today_year().to_string(), last_label: ago.to_string(), sub_line: sub_line(rw.lang(), &this, &last), rows: rows(rw.lang(), &this, &last) },
    })
}

/// The title that leads: the first one about a game, else the first.
pub(super) fn lead_index(badges: &[TitleBadge]) -> usize {
    badges.iter().position(|b| b.cover.is_some()).unwrap_or(0)
}

pub(super) fn titles(rw: &Rw) -> Option<Content> {
    let lit = lead_index(&rw.badges);
    let mut rest = rw.badges.clone();
    if rest.is_empty() {
        return None;
    }
    let lead = rest.remove(lit);
    rest.truncate(MAX_TITLE_LIST);
    let n = rw.badges.len();
    let lang = rw.lang();
    let count_label = tr_with(lang, "{} of {}", &["1", &n.to_string()]);
    let headline = if rw.month {
        tr_plural(lang, n as i64, "You earned {} title this month", "You earned {} titles this month")
    } else {
        tr_plural(lang, n as i64, "You earned {} title this year", "You earned {} titles this year")
    };
    Some(Content {
        kicker: tr(lang, "Titles"),
        headline,
        body: ChapterBody::Titles { lead, list: rest, count_label },
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpNextEntry {
    pub position: u32,
    pub game: CoverRef,
    /// "You'll likely see the end around 5 Oct"
    pub when: String,
    /// "~5 Oct"
    pub est_date_label: Option<String>,
    /// "~11h left"
    pub hours_left_label: Option<String>,
    /// The nearest finish: the lit one.
    pub nearest: bool,
}

/// One queued game as the Rewind needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct UpNextIn {
    pub appid: String,
    pub name: String,
    pub when: String,
    /// "done ~5 Oct"
    pub done_label: Option<String>,
    pub left_hours: Option<f64>,
}

fn after_tilde(done: &str) -> &str {
    done.split_once('~').map_or(done, |(_, d)| d.trim())
}

fn when(lang: Lang, item: &UpNextItem) -> String {
    if let Some(done) = &item.done_label {
        return tr_with(lang, "You'll likely see the end around {}", &[after_tilde(done)]);
    }
    if item.wishlist {
        return tr(lang, "On your wishlist");
    }
    if item.played_hours <= 0.0 {
        return tr(lang, "Not started yet");
    }
    item.line.clone()
}

/// Tonight's Up next, in the order Tonight shows it, with the timing copy.
pub fn up_next_in(lang: Lang, view: &UpNextView) -> Vec<UpNextIn> {
    view.items.iter().map(|i| UpNextIn { appid: i.appid.clone(), name: i.name.clone(), when: when(lang, i), done_label: i.done_label.clone(), left_hours: i.left_hours }).collect()
}

fn est_date(q: &UpNextIn) -> Option<String> {
    q.done_label.as_deref().map(|d| format!("~{}", after_tilde(d)))
}

fn nearest(queue: &[&UpNextIn]) -> Option<usize> {
    queue
        .iter()
        .enumerate()
        .filter(|(_, q)| q.done_label.is_some())
        .fold(None, |best: Option<(usize, f64)>, (i, q)| {
            let left = q.left_hours.unwrap_or(f64::MAX);
            if best.is_none_or(|b| left < b.1) {
                Some((i, left))
            } else {
                best
            }
        })
        .map(|(i, _)| i)
}

pub(super) fn up_next(rw: &Rw) -> Option<Content> {
    let open: Vec<&UpNextIn> = rw.input.up_next.iter().filter(|q| !rw.input.year.games.iter().any(|g| g.appid == q.appid && g.finished_on.is_some())).take(MAX_UP_NEXT).collect();
    let lit = nearest(&open);
    let items: Vec<UpNextEntry> = open
        .iter()
        .enumerate()
        .map(|(i, q)| UpNextEntry {
            position: i as u32 + 1,
            game: CoverRef { appid: q.appid.clone(), name: q.name.clone() },
            when: q.when.clone(),
            est_date_label: est_date(q),
            hours_left_label: q.left_hours.map(|h| tr_with(rw.lang(), "~{} left", &[&fh(h)])),
            nearest: lit == Some(i),
        })
        .collect();
    let lang = rw.lang();
    (!items.is_empty()).then(|| Content { kicker: tr(lang, "What's coming up"), headline: tr(lang, "Next on your list"), body: ChapterBody::UpNext { items, cta: tr(lang, "Open Tonight") } })
}

pub(super) fn end(rw: &Rw) -> Option<Content> {
    let lang = rw.lang();
    let covers = rw.w.game_hours.iter().take(END_COVERS).map(|(a, _)| rw.cover(a)).collect();
    let farewell = if rw.month { tr(lang, "See you next month.") } else { tr_with(lang, "See you in {}.", &[&(rw.today_year() + 1).to_string()]) };
    Some(Content {
        kicker: tr(lang, "The end"),
        headline: if rw.month { tr(lang, "That was your month") } else { tr(lang, "That was your year") },
        body: ChapterBody::End { covers, tagline: tr(lang, "Light in the dark."), farewell, watch_again: tr(lang, "Watch again"), back: tr(lang, "Back to Moth") },
    })
}
