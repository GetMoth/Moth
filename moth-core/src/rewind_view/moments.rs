//! Chapter 12: a dated timeline built from facts Year already has: the first
//! session, finishes after setup, a comeback, the longest sitting, the
//! biggest night, hour milestones and the streak behind a title. Skipped
//! with fewer than three.

use std::collections::BTreeMap;

use chrono::NaiveDate;

use super::{ChapterBody, Content, Moment, Rw};
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with};
use crate::titles::{comebacks, longest_streak_run};
use crate::year_view::dates::day_label;

pub(crate) const MIN_MOMENTS: usize = 3;
const MAX_MOMENTS: usize = 8;
const MAX_FINISHES: usize = 3;
const MAX_MILESTONES: usize = 3;
const MIN_SITTING_HOURS: f64 = 1.0;
const MIN_BIG_NIGHT_HOURS: f64 = 1.0;
const HOUR_MILESTONES: [f64; 9] = [10.0, 25.0, 50.0, 100.0, 200.0, 300.0, 400.0, 500.0, 1000.0];

/// A moment and how much it matters when the timeline is trimmed (lower first).
struct Pick {
    priority: u8,
    date: NaiveDate,
    text: String,
}

fn pick(priority: u8, date: NaiveDate, text: String) -> Pick {
    Pick { priority, date, text }
}

fn first_session(rw: &Rw) -> Option<Pick> {
    let s = rw.w.sessions.iter().min_by_key(|s| (s.start, s.id))?;
    let game = rw.ctx.name(&s.appid);
    // Without older play on record, the first session Moth saw is not necessarily the period's first.
    let began_late = !rw.month && !rw.ctx.has_last_year() && s.start.date() > rw.span.from;
    let lang = rw.lang();
    let text = if began_late {
        tr_with(lang, "First session: {}.", &[&game])
    } else if rw.month {
        tr_with(lang, "Your first session of the month: {}.", &[&game])
    } else {
        tr_with(lang, "Your first session of the year: {}.", &[&game])
    };
    Some(pick(1, s.start.date(), text))
}

fn finishes(rw: &Rw) -> Vec<Pick> {
    rw.w.finished
        .iter()
        .take(MAX_FINISHES)
        .enumerate()
        .filter_map(|(i, g)| {
            let date = g.finished_on?;
            let lang = rw.lang();
            let text = if i == 0 {
                if rw.month {
                    tr_with(lang, "First finish of the month: {}.", &[&g.name])
                } else {
                    tr_with(lang, "First finish of the year: {}.", &[&g.name])
                }
            } else {
                tr_with(lang, "Finished {}.", &[&g.name])
            };
            Some(pick(if i == 0 { 2 } else { 8 }, date, text))
        })
        .collect()
}

fn comeback(rw: &Rw) -> Option<Pick> {
    let mut days: BTreeMap<String, Vec<NaiveDate>> = BTreeMap::new();
    for s in &rw.ctx.sessions {
        days.entry(s.appid.clone()).or_default().push(s.start.date());
    }
    let c = comebacks(&days).into_iter().find(|c| rw.span.contains(c.back_on))?;
    Some(pick(3, c.back_on, tr_plural_with(rw.lang(), c.gap_days, "Came back to {2} after {1} day away.", "Came back to {2} after {1} days away.", &[&rw.ctx.name(&c.appid)])))
}

fn longest_sitting(rw: &Rw) -> Option<Pick> {
    let s = rw.w.sessions.iter().filter(|s| s.minutes / 60.0 >= MIN_SITTING_HOURS).max_by(|a, b| a.minutes.total_cmp(&b.minutes).then(b.start.cmp(&a.start)))?;
    Some(pick(4, s.start.date(), tr_with(rw.lang(), "Your longest session: {} of {}.", &[&fh(s.minutes / 60.0), &rw.ctx.name(&s.appid)])))
}

fn biggest_night(rw: &Rw) -> Option<Pick> {
    if rw.w.day_hours.len() < 2 {
        return None;
    }
    let (day, hours) = rw.w.day_hours.iter().fold(None, |best: Option<(NaiveDate, f64)>, (d, h)| if best.is_none_or(|b| *h > b.1) { Some((*d, *h)) } else { best })?;
    (hours >= MIN_BIG_NIGHT_HOURS).then(|| pick(5, day, tr_with(rw.lang(), "Your biggest day: {}.", &[&fh(hours)])))
}

fn hour_milestones(rw: &Rw) -> Vec<Pick> {
    let mut total = 0.0;
    let mut next = 0;
    let mut out = vec![];
    for (day, h) in &rw.w.day_hours {
        total += h;
        while next < HOUR_MILESTONES.len() && total >= HOUR_MILESTONES[next] {
            out.push(pick(4, *day, tr_plural(rw.lang(), HOUR_MILESTONES[next] as i64, "Passed {} hour.", "Passed {} hours.")));
            next += 1;
        }
    }
    out.split_off(out.len().saturating_sub(MAX_MILESTONES))
}

fn streak_title(rw: &Rw) -> Option<Pick> {
    let has = rw.badges.iter().any(|b| b.key == "streak_keeper");
    let (n, _, to) = longest_streak_run(&rw.w.day_hours).filter(|_| has)?;
    Some(pick(7, to, tr_plural(rw.lang(), n as i64, "Earned Streak keeper: {} day in a row.", "Earned Streak keeper: {} days in a row.")))
}

fn picks(rw: &Rw) -> Vec<Pick> {
    let mut out: Vec<Pick> = [first_session(rw), comeback(rw), longest_sitting(rw), biggest_night(rw), streak_title(rw)].into_iter().flatten().collect();
    out.extend(finishes(rw));
    out.extend(hour_milestones(rw));
    out
}

/// The timeline, in date order, trimmed to the moments that matter most.
pub(crate) fn timeline(rw: &Rw) -> Vec<Moment> {
    let mut all = picks(rw);
    all.sort_by_key(|p| (p.priority, p.date));
    all.truncate(MAX_MOMENTS);
    all.sort_by(|a, b| a.date.cmp(&b.date).then(a.priority.cmp(&b.priority)));
    all.into_iter().map(|p| Moment { date: p.date.to_string(), date_label: day_label(rw.lang(), p.date, rw.today_year()), text: p.text }).collect()
}

pub(super) fn chapter(rw: &Rw) -> Option<Content> {
    let items = timeline(rw);
    if items.len() < MIN_MOMENTS {
        return None;
    }
    let lang = rw.lang();
    let headline = if rw.month { tr(lang, "Month highlights") } else { tr(lang, "Year highlights") };
    let count_label = tr_plural(lang, items.len() as i64, "{} moment", "{} moments");
    Some(Content { kicker: tr(lang, "Highlights"), headline, body: ChapterBody::Moments { count_label, items } })
}
