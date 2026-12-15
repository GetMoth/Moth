//! Chapters 5, 7 and 8: the biggest night, your rhythm and where you played.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{mono, plain, ChapterBody, Content, DeviceBar, Rw};
use crate::devices::device_logo;
use crate::format::fhm;
use super::recap_hours;
use crate::i18n::{plural_template, tr, tr_with, Lang};
use crate::titles::{late_share, longest_streak_run};
use crate::tonight_view::{rich_text, TextPart};
use crate::year_view::dates::{day_label, day_label_dow};
use crate::year_view::{CoverRef, DeviceRow, StoreCard, YearSession};

const MIN_NIGHT_HOURS: f64 = 1.0;
const MIN_RHYTHM_SESSIONS: usize = 3;
const MIN_DEVICES: usize = 2;
const MIN_STORES: usize = 2;
const SHORT_SITTING_MIN_SESSIONS: u32 = 3;

/// The day with the most play; the earliest wins a tie.
fn biggest_day(rw: &Rw) -> Option<(NaiveDate, f64)> {
    rw.w.day_hours.iter().fold(None, |best: Option<(NaiveDate, f64)>, (d, h)| if best.is_none_or(|b| *h > b.1) { Some((*d, *h)) } else { best })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NightSession {
    pub cover: CoverRef,
    /// "21:00"
    pub start: String,
    pub end: String,
    pub minutes: f64,
    pub hours_label: String,
}

fn clock(t: chrono::NaiveDateTime) -> String {
    t.format("%H:%M").to_string()
}

fn end_of(s: &YearSession) -> chrono::NaiveDateTime {
    s.start + Duration::seconds((s.minutes * 60.0) as i64)
}

fn night_of<'a>(rw: &Rw<'a>, day: NaiveDate) -> Vec<&'a YearSession> {
    let mut sessions: Vec<&YearSession> = rw.w.sessions.iter().copied().filter(|s| s.start.date() == day).collect();
    sessions.sort_by_key(|s| (s.start, s.id));
    sessions
}

fn night_sessions(rw: &Rw, sessions: &[&YearSession]) -> Vec<NightSession> {
    sessions
        .iter()
        .map(|s| NightSession { cover: rw.cover(&s.appid), start: clock(s.start), end: clock(end_of(s)), minutes: s.minutes, hours_label: recap_hours(s.minutes / 60.0) })
        .collect()
}

/// The game with the most minutes in the night; the earliest wins a tie.
fn main_cover(sessions: &[NightSession]) -> Option<CoverRef> {
    let mut per: Vec<(&CoverRef, f64)> = vec![];
    for s in sessions {
        match per.iter_mut().find(|(c, _)| c.appid == s.cover.appid) {
            Some(e) => e.1 += s.minutes,
            None => per.push((&s.cover, s.minutes)),
        }
    }
    per.iter().fold(None, |best: Option<&(&CoverRef, f64)>, e| if best.is_none_or(|b| e.1 > b.1) { Some(e) } else { best }).map(|(c, _)| (*c).clone())
}

pub(super) fn night(rw: &Rw) -> Option<Content> {
    if rw.w.day_hours.len() < 2 {
        return None;
    }
    let (day, hours) = biggest_day(rw).filter(|(_, h)| *h >= MIN_NIGHT_HOURS)?;
    let raw = night_of(rw, day);
    let sessions = night_sessions(rw, &raw);
    let main = main_cover(&sessions)?;
    let lang = rw.lang();
    let span_label = tr_with(lang, "{} until {}", &[&clock(raw.first()?.start), &clock(raw.iter().map(|s| end_of(s)).max()?)]);
    Some(Content {
        kicker: tr(lang, "Biggest day"),
        headline: tr_with(lang, "{} in one day", &[&recap_hours(hours)]),
        body: ChapterBody::Night { date_label: day_label_dow(lang, day, rw.today_year()), duration_label: fhm(hours), span_label, main, sessions },
    })
}

fn device_line(rw: &Rw) -> String {
    let mut per: BTreeMap<&str, (f64, u32)> = BTreeMap::new();
    for s in &rw.w.sessions {
        let e = per.entry(s.device.as_str()).or_insert((0.0, 0));
        e.0 += s.minutes / 60.0;
        e.1 += 1;
    }
    let shortest = per.iter().filter(|(_, (_, n))| *n >= SHORT_SITTING_MIN_SESSIONS).min_by(|a, b| (a.1 .0 / a.1 .1 as f64).total_cmp(&(b.1 .0 / b.1 .1 as f64)));
    match shortest {
        Some((name, (h, n))) => tr_with(rw.lang(), "Short sessions on {}, about {} each.", &[name, &recap_hours(h / *n as f64)]),
        None => tr(rw.lang(), "Hours from all your devices."),
    }
}

/// The game with the most minutes on `device` and those minutes; the lowest appid wins a tie.
fn device_top_game(rw: &Rw, device: &str) -> Option<(CoverRef, f64)> {
    let mut per: BTreeMap<&str, f64> = BTreeMap::new();
    for s in rw.w.sessions.iter().filter(|s| s.device == device) {
        *per.entry(s.appid.as_str()).or_insert(0.0) += s.minutes;
    }
    per.into_iter().fold(None, |best: Option<(&str, f64)>, e| if best.is_none_or(|b| e.1 > b.1) { Some(e) } else { best }).map(|(a, m)| (rw.cover(a), m))
}

/// "Logged by hand" when most of the device's minutes were typed in, otherwise "Recorded".
fn device_source(rw: &Rw, device: &str) -> String {
    let (hand, all) = rw.w.sessions.iter().filter(|s| s.device == device).fold((0.0, 0.0), |(h, a), s| (if s.kind == "manual" { h + s.minutes } else { h }, a + s.minutes));
    if all > 0.0 && hand * 2.0 > all {
        tr(rw.lang(), "Logged by hand")
    } else {
        tr(rw.lang(), "Recorded")
    }
}

fn device_bar(rw: &Rw, row: &DeviceRow) -> DeviceBar {
    let top = device_top_game(rw, &row.name);
    DeviceBar {
        name: row.name.clone(),
        icon: row.icon.clone(),
        logo: device_logo(&row.name).into(),
        color: row.color.clone(),
        hours: row.hours,
        hours_label: row.hours_label.clone(),
        top_game_hours_label: top.as_ref().map(|(_, m)| recap_hours(m / 60.0)),
        top_game: top.map(|(c, _)| c),
        source_label: device_source(rw, &row.name),
        share_label: format!("{}%", (row.share * 100.0).round() as i64),
        fraction: row.fraction,
        detail: tr_with(rw.lang(), "{} · {} a session", &[&row.hours_label, &row.sitting_label]),
        top: row.top,
    }
}

/// One store's slice of the hours in chapter 8's strip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoreBucket {
    /// `steam`, `gog`, `epic`, `google_play`, `itch`, `xbox`, `manual`, `local`.
    pub key: String,
    pub name: String,
    /// The bundled logo, by key; `generic` when the store has none.
    pub logo: String,
    pub color: String,
    pub hours: f64,
    pub hours_label: String,
    /// Games in the library on this store; none for hand-logged play.
    pub owned_games: Option<u32>,
}

fn store_key(lang: Lang, name: &str) -> &'static str {
    if name == tr(lang, "Logged by hand") {
        return "manual";
    }
    match name {
        "Steam" => "steam",
        "GOG" => "gog",
        "Epic" => "epic",
        "Google Play" => "google_play",
        "itch.io" => "itch",
        "Xbox" => "xbox",
        _ => "local",
    }
}

fn store_strip(rw: &Rw) -> Vec<StoreBucket> {
    let Some(stores) = rw.view.platforms.stores.as_ref() else { return vec![] };
    if stores.cards.len() < MIN_STORES {
        return vec![];
    }
    let owned = |card: &StoreCard| rw.view.platforms.library.as_ref().and_then(|l| l.rows.iter().find(|r| r.name == card.name)).map(|r| r.owned as u32);
    stores
        .cards
        .iter()
        .map(|c| {
            let key = store_key(rw.lang(), &c.name);
            let logo = if key == "local" { "generic" } else { key };
            StoreBucket { key: key.into(), name: c.name.clone(), logo: logo.into(), color: c.color.clone(), hours: c.hours, hours_label: c.hours_label.clone(), owned_games: owned(c) }
        })
        .collect()
}

pub(super) fn devices(rw: &Rw) -> Option<Content> {
    let devices = rw.view.platforms.devices.as_ref()?;
    let top = devices.rows.first().filter(|_| devices.rows.len() >= MIN_DEVICES)?;
    Some(Content {
        kicker: tr(rw.lang(), "Devices"),
        headline: tr_with(rw.lang(), "{} on your {}", &[&top.hours_label, &top.name]),
        body: ChapterBody::Devices { rows: devices.rows.iter().map(|r| device_bar(rw, r)).collect(), line: device_line(rw), store_strip: store_strip(rw) },
    })
}

fn rhythm_line(rw: &Rw) -> Vec<TextPart> {
    let lang = rw.lang();
    let late = late_share(&rw.w.hour_buckets);
    let usual = rw.w.hours / rw.w.sessions.len().max(1) as f64;
    if late >= 0.1 {
        vec![mono(format!("{}%", (late * 100.0).round() as i64)), plain(tr(lang, " of your hours came after 21:00. Usually ")), mono(recap_hours(usual)), plain(tr(lang, " at a time."))]
    } else {
        vec![plain(tr(lang, "Usually ")), mono(recap_hours(usual)), plain(tr(lang, " at a time."))]
    }
}

fn streak_line(rw: &Rw) -> Option<Vec<TextPart>> {
    let (year, lang) = (rw.today_year(), rw.lang());
    let (n, from, to) = longest_streak_run(&rw.w.day_hours).filter(|(n, _, _)| *n >= 2)?;
    let text = plural_template(lang, n as i64, "Your longest streak was {} day in a row, {} to {}.", "Your longest streak was {} days in a row, {} to {}.");
    Some(rich_text(&text, vec![mono(n.to_string()), mono(day_label(lang, from, year)), mono(day_label(lang, to, year))]))
}

pub(super) fn rhythm(rw: &Rw) -> Option<Content> {
    let chart = rw.view.time.hours.as_ref().filter(|_| rw.w.sessions.len() >= MIN_RHYTHM_SESSIONS)?;
    let week = rw.view.time.week.as_ref();
    Some(Content {
        kicker: tr(rw.lang(), "When you play"),
        headline: tr_with(rw.lang(), "You play most at {}", &[&chart.peak_label]),
        body: ChapterBody::Rhythm {
            peak_label: chart.peak_label.clone(),
            hours: chart.hours.clone(),
            week: week.map(|w| w.circles.clone()).unwrap_or_default(),
            top_night: week.map(|w| w.key.value.clone()).unwrap_or_default(),
            line: rhythm_line(rw),
            streak: streak_line(rw),
        },
    })
}
