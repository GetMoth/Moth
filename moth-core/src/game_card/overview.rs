use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::achievements::Achievement;
use crate::copies::{copy_roles, CopyRole};
use crate::devices::{device_icon, device_split};
use crate::format::fh;
use crate::goal::Length;
use crate::i18n::{tr, tr_with, Lang};
use crate::status::Status;


use super::*;

pub(super) fn device_colour_key(device: &str) -> String {
    device.to_lowercase().replace(' ', "_")
}

pub(super) fn store_parts(inp: &CardInput) -> Vec<WherePart> {
    let hours = copy_hours(inp);
    let roles = copy_roles(&hours);
    let total: f64 = hours.iter().sum();
    inp.copies
        .iter()
        .zip(roles)
        .zip(&hours)
        .enumerate()
        .map(|(i, ((c, role), &h))| WherePart {
            kind: WherePartKind::Store,
            logo: None,
            label: c.store.clone(),
            hours_label: fh(h),
            share_label: format!("{}%", (h / total.max(0.01) * 100.0).round()),
            flex: h.max(0.02),
            colour_key: format!("copy_{}", i % COPY_COLOUR_KEYS),
            role: Some(role_label(inp.lang, role)),
            icon: None,
            tag: unofficial_store(&c.store).then(|| crate::unofficial::UNOFFICIAL_TAG.to_string()),
        })
        .collect()
}

/// The stores whose hours come from an unofficial connector, by their display name.
pub(super) fn unofficial_store(store: &str) -> bool {
    [crate::stores::Store::PlayStation, crate::stores::Store::Switch, crate::stores::Store::Ea].iter().any(|s| s.name() == store)
}

/// The devices an unofficial connector's copy puts hours on.
pub(super) fn unofficial_devices(inp: &CardInput) -> Vec<&'static str> {
    let mut out = vec![];
    for c in &inp.copies {
        if c.store == crate::stores::Store::PlayStation.name() {
            out.extend(["PS5", "PS4"]);
        } else if c.store == crate::stores::Store::Switch.name() {
            out.push("Switch");
        }
        // An EA copy (G9) puts its hours on "PC", which Moth's own watcher shares: the device isn't tagged.
    }
    out
}

pub(super) fn role_label(lang: Lang, role: CopyRole) -> String {
    tr(lang, role.label())
}

pub(super) fn device_parts(shares: &[crate::devices::DeviceShare], unofficial: &[&str]) -> Vec<WherePart> {
    let total: f64 = shares.iter().map(|s| s.hours).sum::<f64>().max(0.01);
    shares
        .iter()
        .map(|s| WherePart {
            kind: WherePartKind::Device,
            logo: Some(crate::devices::device_logo(&s.device).to_string()),
            label: s.device.clone(),
            hours_label: fh(s.hours),
            share_label: format!("{}%", (s.hours / total * 100.0).round()),
            flex: s.hours.max(0.1),
            colour_key: device_colour_key(&s.device),
            role: None,
            icon: Some(device_icon(&s.device).to_string()),
            tag: unofficial.contains(&s.device.as_str()).then(|| crate::unofficial::UNOFFICIAL_TAG.to_string()),
        })
        .collect()
}

pub(super) fn hours_bar(lang: Lang, by_device: &BTreeMap<String, f64>, hand_logged: f64, before_moth: f64) -> Vec<WherePart> {
    let mut devices: Vec<(&String, &f64)> = by_device.iter().filter(|(_, h)| **h > 0.0).collect();
    devices.sort_by(|a, b| b.1.total_cmp(a.1));
    let total = before_moth + hand_logged + devices.iter().map(|d| *d.1).sum::<f64>();
    let part = |kind, logo: Option<String>, label: &str, colour: String, h: f64| WherePart {
        kind,
        logo,
        label: label.to_string(),
        hours_label: fh(h),
        share_label: format!("{}%", (h / total.max(0.01) * 100.0).round()),
        flex: h.max(0.1),
        colour_key: colour,
        role: None,
        icon: None,
        tag: None,
    };
    let mut out = vec![];
    if before_moth > 0.0 {
        out.push(part(WherePartKind::BeforeMoth, None, &tr(lang, "Before Moth"), "before_moth".to_string(), before_moth));
    }
    for (device, &h) in devices {
        let mut p = part(WherePartKind::Device, Some(crate::devices::device_logo(device).to_string()), device, device_colour_key(device), h);
        p.icon = Some(device_icon(device).to_string());
        out.push(p);
    }
    if hand_logged > 0.0 {
        out.push(part(WherePartKind::HandLogged, None, &tr(lang, "Logged by hand"), "hand_logged".to_string(), hand_logged));
    }
    out
}

pub(super) fn where_hours(inp: &CardInput) -> Option<WhereHours> {
    let total = total_played(inp);
    let mut recorded: BTreeMap<String, f64> = BTreeMap::new();
    let mut by_device: BTreeMap<String, f64> = BTreeMap::new();
    let mut hand_logged = 0.0;
    for s in &inp.sessions {
        *recorded.entry(s.device.clone()).or_default() += s.minutes / 60.0;
        if s.kind == SessionKind::Logged {
            hand_logged += s.minutes / 60.0;
        } else {
            *by_device.entry(s.device.clone()).or_default() += s.minutes / 60.0;
        }
    }
    let hours: Vec<f64> = inp.copies.iter().map(|c| c.hours).collect();
    let main = crate::copies::copy_roles(&hours).iter().position(|r| *r == crate::copies::CopyRole::Main).unwrap_or(0);
    let main_store = inp.copies.get(main).map_or("Steam", |c| c.store.as_str());
    if let Some(live) = inp.live.filter(|l| l.elapsed_hours > 0.0) {
        let store = inp.copies.get(live_copy(inp)).map_or(main_store, |c| c.store.as_str());
        let device = crate::devices::store_default_device(store).to_string();
        *recorded.entry(device.clone()).or_default() += live.elapsed_hours;
        *by_device.entry(device).or_default() += live.elapsed_hours;
    }
    let split = device_split(&recorded, total, main_store);
    let mut rows = vec![];
    if inp.copies.len() > 1 {
        rows.push(WhereRow { label: tr(inp.lang, "Stores"), parts: store_parts(inp) });
    }
    if split.devices.len() > 1 {
        rows.push(WhereRow { label: tr(inp.lang, "Devices"), parts: device_parts(&split.devices, &unofficial_devices(inp)) });
    }
    let bar = hours_bar(inp.lang, &by_device, hand_logged, split.before_moth_hours);
    if rows.is_empty() && bar.len() < 2 {
        return None;
    }
    let lang = inp.lang;
    let split_note = tr(lang, "Recorded sessions are split by the device each store reported.");
    let note = if split.before_moth_hours > 0.0 {
        let pre = tr_with(lang, "Includes {} from before Moth, from your {} play time, counted as {}.", &[&fh(split.before_moth_hours), main_store, &split.before_moth_device]);
        format!("{pre} {split_note}")
    } else {
        split_note
    };
    Some(WhereHours { bar, rows, note: Some(note) })
}

pub(super) fn achievement_line(lang: Lang, a: &Achievement, today: NaiveDate, rarest: bool) -> AchievementLine {
    AchievementLine {
        id: a.id.clone(),
        name: a.name.clone(),
        unlocked: a.unlocked,
        percent: a.global_percent,
        percent_label: a.global_percent.map(|p| format!("{}%", crate::i18n::decimal(lang, p, 1))),
        unlocked_on: a.unlocked_on.map(|d| dl(lang, today, d)),
        rarest,
    }
}

pub(super) fn overview_achievements(inp: &CardInput) -> Option<OverviewAchievements> {
    if status_of(&inp.game) == Status::Wishlist {
        return None;
    }
    let a = inp.achievements.as_ref().filter(|a| inp.achievements_on && a.total > 0)?;
    let rarest_at = a
        .list
        .iter()
        .enumerate()
        .filter(|(_, x)| x.unlocked && x.global_percent.is_some())
        .min_by(|x, y| x.1.global_percent.unwrap_or(100.0).total_cmp(&y.1.global_percent.unwrap_or(100.0)))
        .map(|(i, _)| i);
    let line = |i: usize, x: &Achievement| achievement_line(inp.lang, x, inp.today, rarest_at == Some(i));
    let mut dated: Vec<(usize, &Achievement)> = a.list.iter().enumerate().filter(|(_, x)| x.unlocked && x.unlocked_on.is_some()).collect();
    dated.sort_by_key(|x| std::cmp::Reverse(x.1.unlocked_on));
    let mut all: Vec<(usize, &Achievement)> = a.list.iter().enumerate().collect();
    all.sort_by(|x, y| y.1.unlocked.cmp(&x.1.unlocked).then(x.1.global_percent.unwrap_or(101.0).total_cmp(&y.1.global_percent.unwrap_or(101.0))));
    Some(OverviewAchievements {
        earned: a.unlocked as u32,
        total: a.total as u32,
        line: format!("{} / {}", a.unlocked, a.total),
        percent: crate::achievements::percent_of(a.unlocked, a.total),
        latest: dated.into_iter().take(LATEST_ACHIEVEMENTS).map(|(i, x)| line(i, x)).collect(),
        rarest: rarest_at.map(|i| line(i, &a.list[i])),
        all: all.into_iter().map(|(i, x)| line(i, x)).collect(),
        see_all_label: tr_with(inp.lang, "See all {}", &[&a.total.to_string()]),
        source: tr_with(inp.lang, "Source: {}", &[&a.source]),
    })
}

/// The main-story box: for a game no source has a main time for, or one whose time the person typed.
pub(super) fn main_time_entry(inp: &CardInput) -> Option<MainTimeEntry> {
    let main = inp.game.hltb[0].filter(|h| *h > 0.0);
    let typed = inp.game.time_source == crate::estimate::TimeSource::Person;
    let open = !matches!(status_of(&inp.game), Status::Endless | Status::Finished) && (main.is_none() || typed);
    let hint = main.is_none().then(|| inp.game.hltb_problem.map_or_else(|| tr(inp.lang, "No length found. Type the main story time, or add an IGDB key in Settings > Extra sources."), |p| p.game_note(inp.lang)));
    open.then(|| MainTimeEntry { label: tr(inp.lang, MARK_NAMES[0]), hours: main.filter(|_| typed), hint })
}

/// The three time-to-beat lengths that exist, and their source. A typed time is the main story only.
pub(super) fn lengths(inp: &CardInput) -> Option<CardLengths> {
    let [main, extra, full] = inp.game.hltb;
    let typed = inp.game.time_source == crate::estimate::TimeSource::Person;
    let lang = inp.lang;
    let parts: Vec<LengthPart> = [("main", "Main story", main), ("extras", "main + extras", extra), ("full", "100%", full)]
        .into_iter()
        .filter(|(key, _, _)| !typed || *key == "main")
        .filter_map(|(key, label, hours)| hours.filter(|h| *h > 0.0).map(|h| LengthPart { key: key.to_string(), label: tr(lang, label), hours_label: fh(h) }))
        .collect();
    (!parts.is_empty()).then(|| CardLengths { parts, source: super::times_line(lang, inp.game.time_source), choice: length_choice(inp) })
}

/// The "Length that counts" control. Only HowLongToBeat times can be chosen from; any other source keeps the main story.
fn length_choice(inp: &CardInput) -> LengthChoice {
    let lang = inp.lang;
    let enabled = inp.game.time_source == crate::estimate::TimeSource::Hltb;
    let [main, extra, full] = inp.game.hltb;
    let hours = |h: Option<f64>| h.filter(|h| *h > 0.0).map(fh);
    let options: Vec<LengthOption> = [(Length::Main, "Main story", main), (Length::Extras, "Main + extras", extra), (Length::Complete, "Completionist", full)]
        .into_iter()
        .map(|(l, label, h)| LengthOption { key: l.key().to_string(), label: tr(lang, label), hours_label: hours(h) })
        .collect();
    let chosen = if enabled { inp.game.length_choice } else { Length::Main };
    let used = inp.game.estimate.as_ref().map_or(chosen, |e| e.length);
    let label_of = |l: Length| options.iter().find(|o| o.key == l.key()).map(|o| o.label.clone()).unwrap_or_default();
    let note = if !enabled {
        Some(tr(lang, "Only HowLongToBeat lengths can be chosen."))
    } else if used != chosen {
        Some(tr_with(lang, "No time for that length, so {} counts.", &[&label_of(used)]))
    } else {
        None
    };
    LengthChoice { label: tr(lang, "Length that counts"), selected: chosen.key().to_string(), used: used.key().to_string(), options, enabled, note }
}

pub(super) fn overview(inp: &CardInput, done: Option<NaiveDate>) -> Overview {
    let left = left_hours(inp);
    Overview { stats: stats(inp, left, done), bar: progress_bar(inp), sentence: sentence(inp, done), plan: plan_section(inp), where_hours: where_hours(inp), achievements: overview_achievements(inp), main_time: main_time_entry(inp), lengths: lengths(inp) }
}
