
use chrono::{Datelike, NaiveDate};

use crate::devices::device_icon;
use crate::format::{fh, fhm};
use crate::i18n::{tr, tr_plural, tr_with, Lang};


use super::*;

pub(super) fn fix_modes(lang: Lang) -> Vec<FixMode> {
    vec![
        FixMode {
            id: "before".into(),
            label: tr(lang, "Before Moth"),
            note: tr(lang, "Hours played before Moth. They add to the game's total, not to any month or year."),
        },
        FixMode { id: "session".into(), label: tr(lang, "A missed session"), note: tr(lang, "Play Moth didn't see. Counts like a recorded session.") },
    ]
}

pub(super) fn month_start(today: NaiveDate, back: i64) -> NaiveDate {
    let idx = today.year() as i64 * 12 + today.month0() as i64 - back;
    NaiveDate::from_ymd_opt((idx / 12) as i32, (idx % 12) as u32 + 1, 1).unwrap_or(today)
}

pub(super) fn month_bars(inp: &CardInput) -> Vec<MonthBar> {
    let starts: Vec<NaiveDate> = (0..MONTH_BARS).rev().map(|b| month_start(inp.today, b)).collect();
    let hours: Vec<f64> = starts.iter().map(|s| inp.sessions.iter().filter(|x| x.day.year() == s.year() && x.day.month() == s.month()).fold(0.0, |a, x| a + x.minutes / 60.0)).collect();
    let max = hours.iter().copied().fold(0.0, f64::max);
    starts
        .iter()
        .zip(&hours)
        .map(|(s, &h)| {
            let name = month_short(inp.lang, *s);
            let tier = if h <= 0.0 { MonthTier::Empty } else if (h - max).abs() < 1e-9 { MonthTier::Top } else { MonthTier::Other };
            MonthBar { letter: name.chars().next().map(String::from).unwrap_or_default(), height: if max > 0.0 { (h / max * 100.0).round() } else { 0.0 }, tier, tip: format!("{name} · {}", fh(h)) }
        })
        .collect()
}

fn day_text_for(lang: Lang, today: NaiveDate, day: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => tr(lang, "Today"),
        1 => tr(lang, "Yesterday"),
        _ => day_label_dow(lang, day, today.year()),
    }
}

pub(super) fn day_text(inp: &CardInput, day: NaiveDate) -> String {
    day_text_for(inp.lang, inp.today, day)
}

pub(super) fn session_lines(inp: &CardInput, all: &[&CardSession]) -> Vec<SessionLine> {
    all.iter()
        .take(RECENT_SESSIONS)
        .map(|s| SessionLine { day_label: day_text(inp, s.day), time: s.clock.clone(), device: s.device.clone(), icon: device_icon(&s.device).to_string(), length_label: fhm(s.minutes / 60.0) })
        .collect()
}

fn session_days_for(lang: Lang, today: NaiveDate, all: &[&CardSession], limit: usize) -> Vec<SessionDay> {
    let mut days: Vec<SessionDay> = vec![];
    let mut last: Option<NaiveDate> = None;
    for s in all.iter().take(limit) {
        if last != Some(s.day) {
            days.push(SessionDay { day: s.day.to_string(), day_label: day_text_for(lang, today, s.day), total_label: String::new(), sessions: vec![] });
            last = Some(s.day);
        }
        let Some(d) = days.last_mut() else { continue };
        d.sessions.push(SessionEntry {
            id: s.id,
            time: s.clock.clone(),
            device: s.device.clone(),
            logo: crate::devices::device_logo(&s.device).to_string(),
            icon: device_icon(&s.device).to_string(),
            kind: s.kind,
            kind_label: tr(lang, s.kind.label()),
            length_label: fhm(s.minutes / 60.0),
            minutes: s.minutes,
            edited: s.edited,
            recovered: s.recovered,
            clock_off: s.clock_off.clone(),
        });
    }
    for d in &mut days {
        d.total_label = fhm(d.sessions.iter().map(|s| s.minutes).sum::<f64>() / 60.0);
    }
    days
}

pub(super) fn session_days(inp: &CardInput, all: &[&CardSession]) -> Vec<SessionDay> {
    session_days_for(inp.lang, inp.today, all, SESSION_DAY_LIMIT)
}

/// Maximum number of sessions returned in a single card sessions page.
pub const MAX_SESSIONS_PAGE: usize = 5000;

/// Builds a page of up to `limit` newest sessions grouped by day for a game card.
pub fn sessions_page(lang: Lang, today: NaiveDate, sessions: &[CardSession], limit: usize) -> SessionsPage {
    let mut all: Vec<&CardSession> = sessions.iter().filter(|s| s.minutes > 0.0).collect();
    all.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| b.clock.cmp(&a.clock)));
    let take = limit.clamp(1, MAX_SESSIONS_PAGE).min(all.len().max(1));
    let shown = all.len().min(take);
    let beyond = all.len().saturating_sub(shown);
    SessionsPage {
        days: session_days_for(lang, today, &all, shown),
        more_label: (beyond > 0 && shown < MAX_SESSIONS_PAGE).then(|| tr_plural(lang, beyond as i64, "Show {} earlier session", "Show {} earlier sessions")),
        shown: shown as u32,
        total: all.len() as u32,
    }
}

pub(super) fn fix_hours(inp: &CardInput) -> FixHours {
    let live = inp.live.map_or(0.0, |l| l.elapsed_hours);
    let adjustment = inp.game.played_hours - inp.game.tracked_hours;
    let has = adjustment.abs() >= 0.01;
    let tracked = inp.game.tracked_hours;
    let lang = inp.lang;
    let base = if !has {
        tr(lang, "Recorded by Moth. Fix it if the total is wrong.")
    } else if adjustment > 0.0 {
        tr_with(lang, "Moth recorded {}, you added {}", &[&fh(tracked), &fh(adjustment.abs())])
    } else {
        tr_with(lang, "Moth recorded {}, you removed {}", &[&fh(tracked), &fh(adjustment.abs())])
    };
    let note = if live > 0.01 { tr_with(lang, "{}. Includes {} recording now.", &[&base, &fhm(live)]) } else { tr_with(lang, "{}.", &[&base]) };
    FixHours {
        modes: fix_modes(lang),
        value: (total_played(inp) * 10.0).round() / 10.0,
        step: FIX_STEP_HOURS,
        can_step_down: inp.game.played_hours - FIX_STEP_HOURS >= 0.0,
        has_adjustment: has,
        tracked_hours: tracked,
        note,
    }
}

pub(super) fn sessions_tab(inp: &CardInput) -> SessionsTab {
    let mut all: Vec<&CardSession> = inp.sessions.iter().filter(|s| s.minutes > 0.0).collect();
    all.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| b.clock.cmp(&a.clock)));
    let lang = inp.lang;
    let last_line = match (inp.live, inp.game.days_quiet) {
        (Some(_), _) => tr(lang, "Playing now"),
        (None, Some(d)) if d <= 0 => tr(lang, "Last played today"),
        (None, Some(1)) => tr(lang, "Last played yesterday"),
        (None, Some(d)) => tr_plural(lang, d, "Last played {} day ago", "Last played {} days ago"),
        (None, None) if total_played(inp) > 0.0 => tr(lang, "No sessions recorded by Moth yet"),
        (None, None) => tr(lang, "Not played yet"),
    };
    let earlier = all.len().saturating_sub(RECENT_SESSIONS);
    let beyond = all.len().saturating_sub(SESSION_DAY_LIMIT);
    let months = month_bars(inp);
    SessionsTab {
        idle_line: inp.idle_minutes.map(|m| tr_with(lang, "A session ends after {} with no input.", &[&tr_with(lang, "{} min", &[&m.to_string()])])),
        days: session_days(inp, &all),
        more_label: (beyond > 0).then(|| tr_plural(lang, beyond as i64, "Show {} earlier session", "Show {} earlier sessions")),
        busiest_month: months.iter().position(|m| m.tier == MonthTier::Top).map(|i| i as u32),
        count: all.len() as u32,
        count_label: tr_plural(lang, all.len() as i64, "{} session", "{} sessions"),
        last_line,
        months,
        recent: session_lines(inp, &all),
        earlier_label: (earlier > 0).then(|| tr_plural(lang, earlier as i64, "{} earlier session", "{} earlier sessions")),
        fix: fix_hours(inp),
    }
}
