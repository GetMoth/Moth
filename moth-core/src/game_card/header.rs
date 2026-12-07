
use chrono::{Datelike, Duration, NaiveDate};

use crate::estimate::{Estimate, EstimateGame};
use crate::format::fh;
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};
use crate::glow::{glow, pull, Glow, PullInput};
use crate::planner::is_started;
use crate::recon::Mismatch;
use crate::status::{Status, SETTABLE};


use super::*;

pub(super) fn status_of(g: &CardGame) -> Status {
    g.status.unwrap_or(Status::Never)
}

pub(super) fn month_short(lang: Lang, d: NaiveDate) -> String {
    crate::i18n::month_short(lang, d)
}

pub(super) fn day_label(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label(lang, date, this_year)
}

pub(super) fn day_label_dow(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label_dow(lang, date, this_year)
}

pub(super) fn dl(lang: Lang, today: NaiveDate, d: NaiveDate) -> String {
    day_label(lang, d, today.year())
}

pub(super) fn phrase(lang: Lang, today: NaiveDate, d: NaiveDate, prep: crate::i18n::DatePrep) -> String {
    crate::i18n::day_phrase(lang, d, today.year(), prep)
}

pub(super) fn date_at(today: NaiveDate, day: f64) -> NaiveDate {
    today + Duration::days(day.round() as i64)
}

pub(super) fn live_hours(inp: &CardInput) -> f64 {
    inp.live.map_or(0.0, |l| l.elapsed_hours.max(0.0))
}

/// Everything played, the open session included. Every number on the card is built from this one.
pub(super) fn total_played(inp: &CardInput) -> f64 {
    inp.game.played_hours + live_hours(inp)
}

pub(super) fn live_copy(inp: &CardInput) -> usize {
    inp.live.and_then(|l| l.copy).filter(|i| *i < inp.copies.len()).unwrap_or(0)
}

/// Each copy's hours with the open session added to the copy being played.
pub(super) fn copy_hours(inp: &CardInput) -> Vec<f64> {
    let (live, at) = (live_hours(inp), live_copy(inp));
    inp.copies.iter().enumerate().map(|(i, c)| if i == at { c.hours + live } else { c.hours }).collect()
}

/// The estimate for what has been played including the open session. The stored one was built from
/// the hours without it, so a step up (extras, 100%, done) is worked out again here.
pub(super) fn estimate_now(inp: &CardInput) -> Option<Estimate> {
    let stored = inp.game.estimate.as_ref()?;
    if live_hours(inp) <= 0.0 {
        return Some(stored.clone());
    }
    let [main, extra, full] = inp.game.hltb;
    let game = EstimateGame { hltb_main: main, hltb_extra: extra, hltb_completionist: full, length: Default::default() }.counting(inp.game.length_choice, inp.game.time_source);
    match crate::estimate::pred_for(&game, total_played(inp)) {
        Some(e) => crate::estimate::with_source(Some(e), inp.game.time_source),
        None => Some(stored.clone()),
    }
}

pub(super) fn card_glow(inp: &CardInput) -> Glow {
    let g = &inp.game;
    let status = status_of(g);
    glow(pull(&PullInput {
        live: inp.live.is_some(),
        days_since_played: g.days_quiet,
        hours_last_14_days: g.hours_last_14_days,
        queue_index: g.up_next,
        status: status.pull_status(),
        wishlist_release_in: (status == Status::Wishlist).then(|| inp.details.release_date.map(|d| (d - inp.today).num_days())),
    }))
}

pub(super) fn meta_line(d: &CardDetails) -> String {
    match (&d.developer, d.release_date.map(|r| r.year().to_string()).or_else(|| d.release_text.clone())) {
        (None, None) => "—".to_string(),
        (dev, year) => format!("{} · {}", dev.as_deref().unwrap_or("—"), year.as_deref().unwrap_or("—")),
    }
}

pub(super) fn copies_line(lang: Lang, copies: &[CardCopy]) -> Option<CopiesLine> {
    if copies.len() < 2 {
        return None;
    }
    let mut stores: Vec<String> = vec![];
    for c in copies {
        if !stores.contains(&c.store) {
            stores.push(c.store.clone());
        }
    }
    Some(CopiesLine { label: tr_plural_with(lang, copies.len() as i64, "{} copy · {}", "{} copies · {}", &[&stores.join(", ")]), stores })
}

pub(super) fn header(inp: &CardInput) -> CardHeader {
    let status = status_of(&inp.game);
    let status_label = match inp.live {
        Some(l) if l.paused => tr(inp.lang, "Paused"),
        Some(_) => tr(inp.lang, "Recording now"),
        None => tr(inp.lang, status.label()),
    };
    CardHeader {
        appid: inp.game.appid.clone(),
        name: inp.game.name.clone(),
        glow: card_glow(inp),
        status,
        status_label,
        status_icon: status.icon().to_string(),
        live: inp.live.is_some(),
        meta: meta_line(&inp.details),
        copies: copies_line(inp.lang, &inp.copies),
        shared_tag: inp.game.family_shared.then(|| tr(inp.lang, "Shared")),
        shared_line: inp.game.family_shared.then(|| tr(inp.lang, "From a family member's Steam library")),
    }
}

pub(super) fn play_action(inp: &CardInput) -> PlayAction {
    let (kind, label, icon) = match (inp.live, inp.other_live) {
        (Some(l), _) if l.paused => (PlayKind::Resume, "Resume", "play"),
        (Some(_), _) => (PlayKind::Pause, "Pause", "pause"),
        (None, true) => (PlayKind::Switch, "Switch to this game", "play"),
        (None, false) => (PlayKind::Start, "Start session", "play"),
    };
    PlayAction { kind, label: tr(inp.lang, label), icon: icon.to_string() }
}

pub(super) fn extra_action(inp: &CardInput) -> ExtraAction {
    if status_of(&inp.game) != Status::Wishlist {
        return ExtraAction::LogTime { label: tr(inp.lang, "Log missed play") };
    }
    let on = inp.game.release_alert;
    ExtraAction::Bell { on, label: if on { tr(inp.lang, "Alert on") } else { tr(inp.lang, "Alert me on release") }, icon: if on { "bell-ringing" } else { "bell" }.to_string() }
}

pub(super) fn status_enabled(status: Status, started: bool) -> bool {
    match status {
        Status::Never => !started,
        Status::Playing => started,
        _ => true,
    }
}

/// Whether the player may pick `status` for a game with this much play.
pub fn status_allowed(status: Status, played_hours: f64) -> bool {
    status_enabled(status, is_started(played_hours))
}

pub(super) fn actions(inp: &CardInput) -> CardActions {
    let status = status_of(&inp.game);
    let wishlist = status == Status::Wishlist;
    let in_queue = inp.game.up_next.is_some();
    CardActions {
        play: (!wishlist).then(|| play_action(inp)),
        status_options: if wishlist {
            vec![]
        } else {
            let started = is_started(total_played(inp));
            SETTABLE.iter().map(|&s| StatusOption { status: s, label: tr(inp.lang, s.label()), icon: s.icon().to_string(), current: s == status, enabled: status_enabled(s, started) }).collect()
        },
        up_next: (!wishlist).then(|| UpNextAction {
            on: in_queue,
            position: inp.game.up_next.map(|i| i as u32 + 1),
            label: inp.game.up_next.map_or_else(|| tr(inp.lang, "Queue"), |i| tr_with(inp.lang, "Queue · {}", &[&(i + 1).to_string()])),
            short_label: tr(inp.lang, "Queue"),
            long_label: if in_queue { tr(inp.lang, "In queue. Click to remove.") } else { tr(inp.lang, "Add to queue") },
        }),
        extra: extra_action(inp),
        finished_before_moth: (status == Status::Finished).then_some(inp.game.finished_before_moth),
        hidden: inp.game.hidden,
        hide_reason: hide_reason(&inp.game),
        is_wishlist: wishlist,
        goal_before: (wishlist && inp.details.release_date.is_none_or(|d| d > inp.today)).then(|| tr(inp.lang, "Set a goal")),
    }
}

pub(super) fn hide_reason(g: &CardGame) -> Option<HideReason> {
    if g.kind.as_ref().is_some_and(|k| k.hidden) {
        Some(HideReason::NotAGame)
    } else {
        g.hidden.then_some(HideReason::DontWant)
    }
}

pub(super) fn store_alert(lang: Lang, m: &Mismatch) -> CardAlert {
    let more = m.diff_hours > 0.0;
    let offer = more && !m.held;
    let hours = fh(m.store_hours);
    let text = match (more, m.held) {
        (true, true) => tr_with(lang, "{} reports {}. Moth didn't record some of this play. Notifications asks you to place it.", &[&m.store, &hours]),
        (true, false) => tr_with(lang, "{} reports {}. Moth didn't record some of this play.", &[&m.store, &hours]),
        (false, _) => tr_with(lang, "{} reports {}. Moth may have counted idle time.", &[&m.store, &hours]),
    };
    CardAlert::StoreHours {
        appid: m.appid.clone(),
        store: m.store.clone(),
        store_minutes: (m.store_hours * 60.0).round() as i64,
        diff_hours: m.diff_hours,
        text,
        ignore_label: if more { tr(lang, "Ignore") } else { tr(lang, "Keep Moth's hours") },
        fix_label: offer.then(|| tr_with(lang, "Add {}", &[&fh(m.diff_hours)])),
        fix_kind: offer.then_some(FixKind::AddMissed),
    }
}

/// v20 §8.3: "Leaves Game Pass on 3 Nov. At your pace you'd finish after that."
pub fn subscription_note(lang: Lang, ownership: &str, leaves_on: Option<NaiveDate>, finish_on: Option<NaiveDate>, today: NaiveDate) -> Option<OwnershipNote> {
    let service = match ownership {
        "game_pass" => "Game Pass",
        "ps_plus" => "PS Plus",
        _ => return None,
    };
    let leaves = leaves_on?;
    let args = [service, &phrase(lang, today, leaves, crate::i18n::DatePrep::On)];
    let text = match finish_on {
        Some(f) if f > leaves => tr_with(lang, "Leaves {} on {}. At your pace you'd finish after that.", &args),
        Some(_) => tr_with(lang, "Leaves {} on {}. You'll finish before then.", &args),
        None => tr_with(lang, "Leaves {} on {}.", &args),
    };
    Some(OwnershipNote { text, icon: "clock-countdown".to_string(), urgent: (leaves - today).num_days() < URGENT_LEAVE_DAYS })
}

pub(super) fn ownership_note(inp: &CardInput, finish_on: Option<NaiveDate>) -> Option<OwnershipNote> {
    let own = inp.game.ownership.as_str();
    if let Some(n) = subscription_note(inp.lang, own, inp.game.leaves_on, finish_on, inp.today) {
        return Some(n);
    }
    let (text, icon) = match own {
        "borrowed" => (tr(inp.lang, "Borrowed copy."), "hand-arrow-down"),
        "physical" => (tr(inp.lang, "Physical copy. Hours still come from the console."), "disc"),
        _ => return None,
    };
    Some(OwnershipNote { text, icon: icon.to_string(), urgent: false })
}

pub(super) fn alerts(inp: &CardInput, note: Option<&OwnershipNote>) -> Vec<CardAlert> {
    let mut out: Vec<CardAlert> = inp.store_check.iter().map(|m| store_alert(inp.lang, m)).collect();
    if let Some(n) = note.filter(|_| matches!(inp.game.ownership.as_str(), "game_pass" | "ps_plus")) {
        out.push(CardAlert::Subscription { text: n.text.clone(), urgent: n.urgent });
    }
    out
}
