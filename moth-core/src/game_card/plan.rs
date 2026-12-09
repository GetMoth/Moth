
use chrono::NaiveDate;

use crate::estimate::TimeSource;
use crate::goal::Length;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, DatePrep};
use crate::plan::PlanItem;
use crate::status::Status;
use crate::tonight_view::TextPart;
use crate::week_picks::{finish_by_chips, week_list};


use super::*;

/// A finished game has nothing left, whatever the estimate says.
pub(super) fn left_hours(inp: &CardInput) -> Option<f64> {
    if status_of(&inp.game) == Status::Finished {
        return Some(0.0);
    }
    estimate_now(inp).map(|e| e.total - total_played(inp))
}

pub(super) fn plan_item(inp: &CardInput) -> Option<&PlanItem> {
    inp.plan.items.iter().find(|i| i.appid == inp.game.appid)
}

/// Only a game being played (or waiting its turn) has a finish date to give.
pub(super) fn done_around(inp: &CardInput, left: Option<f64>) -> Option<NaiveDate> {
    if !matches!(status_of(&inp.game), Status::Playing | Status::Never) {
        return None;
    }
    let left = left.filter(|l| *l > 0.05)?;
    Some(match plan_item(inp) {
        Some(i) => date_at(inp.today, i.end_day),
        None => date_at(inp.today, (left / inp.plan.hours_per_lane * 7.0).ceil().max(1.0)),
    })
}

pub(super) fn last_played_value(inp: &CardInput) -> String {
    let lang = inp.lang;
    if inp.live.is_some() {
        return tr(lang, "Now");
    }
    match inp.game.days_quiet {
        None if total_played(inp) > 0.0 => tr(lang, "Unknown"),
        None => tr(lang, "Never"),
        Some(d) if d <= 0 => tr(lang, "Today"),
        Some(1) => tr(lang, "Yesterday"),
        Some(d) => tr_with(lang, "{}d ago", &[&d.to_string()]),
    }
}

pub(super) fn stats(inp: &CardInput, left: Option<f64>, done: Option<NaiveDate>) -> Vec<BigStat> {
    let lang = inp.lang;
    let endless = status_of(&inp.game) == Status::Endless;
    let left_value = match left {
        Some(l) if l > 0.05 => format!("~{}", fh(l)),
        Some(_) => tr(lang, "Done"),
        None if endless => tr(lang, "Endless"),
        None => "–".to_string(),
    };
    let third = match done {
        Some(d) => BigStat { label: tr(lang, "Done around"), value: dl(lang, inp.today, d), tone: Tone::Good },
        None => BigStat { label: tr(lang, "Last played"), value: last_played_value(inp), tone: Tone::Plain },
    };
    vec![
        BigStat { label: tr(lang, "Played"), value: fh(total_played(inp)), tone: Tone::Plain },
        BigStat { label: if endless { tr(lang, "Length") } else { tr(lang, "Time left") }, value: left_value, tone: Tone::Plain },
        third,
    ]
}

pub(super) fn progress_bar(inp: &CardInput) -> Option<ProgressBar> {
    let [main, extra, full] = inp.game.hltb;
    let main = main?;
    let played = total_played(inp);
    let top = [Some(main), extra, full].into_iter().flatten().fold(played, f64::max) * 1.06;
    let at = |h: f64| h / top;
    let keys = ["main", "extras", "full"];
    let marks = [Some(main), extra, full]
        .into_iter()
        .enumerate()
        .filter_map(|(i, h)| h.map(|h| BarMark { name: tr(inp.lang, MARK_NAMES[i]), hours_label: fh(h), at: at(h), colour_key: keys[i].to_string() }))
        .collect();
    let segments = inp.copies.iter().zip(copy_hours(inp)).enumerate().map(|(i, (c, h))| BarSegment { label: c.store.clone(), width: at(h), colour_key: format!("copy_{}", i % COPY_COLOUR_KEYS) }).collect();
    Some(ProgressBar { segments, marks })
}

pub(super) fn sentence(inp: &CardInput, done: Option<NaiveDate>) -> Vec<TextPart> {
    let lang = inp.lang;
    let status = status_of(&inp.game);
    if status == Status::Endless {
        return vec![plain(tr(lang, "Endless, so there's no finish estimate."))];
    }
    let Some(e) = estimate_now(inp) else { return vec![] };
    let range = || vec![mono(fh(e.low)), mono(fh(e.high.max(total_played(inp))))];
    let total = || vec![mono(fh(e.total))];
    let mut parts = match (inp.game.time_source, e.step.as_deref()) {
        (TimeSource::Hltb, None) if e.length == Length::Extras => rich(lang, "About {} in total, from HowLongToBeat main story plus extras.", total()),
        (TimeSource::Hltb, None) if e.length == Length::Complete => rich(lang, "About {} in total, from HowLongToBeat completionist time.", total()),
        (TimeSource::Hltb, None) => rich(lang, "{}–{} in total, from HowLongToBeat main story.", range()),
        (TimeSource::Hltb, Some("main + extras")) => rich(lang, "About {} in total, from HowLongToBeat main story plus extras.", total()),
        (TimeSource::Hltb, Some("100%")) => rich(lang, "About {} in total, from HowLongToBeat completionist time.", total()),
        (TimeSource::Hltb, Some(_)) => return vec![plain(tr(lang, "You've played past every HowLongToBeat time, so there's no estimate."))],
        (TimeSource::Igdb, None) => rich(lang, "{}–{} in total, from IGDB main story.", range()),
        (TimeSource::Igdb, Some("main + extras")) => rich(lang, "About {} in total, from IGDB main story plus extras.", total()),
        (TimeSource::Igdb, Some("100%")) => rich(lang, "About {} in total, from IGDB completionist time.", total()),
        (TimeSource::Igdb, Some(_)) => return vec![plain(tr(lang, "You've played past every IGDB time, so there's no estimate."))],
        (TimeSource::Person, Some("done")) => return vec![plain(tr(lang, "You've played past the main story time you typed, so there's no estimate."))],
        (TimeSource::Person, _) => rich(lang, "{}–{} in total, from the main story time you typed.", range()),
    };
    if done.is_none() {
        return parts;
    }
    parts.push(plain(" "));
    parts.extend(pace_basis(inp, plan_item(inp)));
    parts
}

fn pace_basis(inp: &CardInput, it: Option<&PlanItem>) -> Vec<TextPart> {
    let lang = inp.lang;
    let weekly = mono(fh(inp.plan.hours_per_lane));
    match it.filter(|i| i.start_day > 0.5) {
        Some(i) => rich(lang, "Planned to start {}, at {} a week.", vec![mono(phrase(lang, inp.today, date_at(inp.today, i.start_day), DatePrep::On)), weekly]),
        None => rich(lang, "The date assumes {} a week on this game, its share of your weekly hours.", vec![weekly]),
    }
}

pub(super) fn plan_status(inp: &CardInput, it: &PlanItem) -> (String, Tone) {
    let lang = inp.lang;
    match (it.due_day, it.slack_days) {
        (Some(_), Some(s)) if it.late => (tr_plural(lang, -s, "Late by {} day", "Late by {} days"), Tone::Late),
        (Some(_), Some(s)) => (tr_plural(lang, s.max(0), "On pace · {} day to spare", "On pace · {} days to spare"), Tone::Good),
        _ => (tr_with(lang, "Slot {} · done {}", &[&(it.lane + 1).to_string(), &dl(lang, inp.today, date_at(inp.today, it.end_day))]), Tone::Plain),
    }
}

pub(super) fn slot_options(inp: &CardInput) -> Vec<SlotOption> {
    let pin = inp.game.pinned_lane.filter(|p| *p < inp.plan.lanes);
    let auto = SlotOption { label: tr(inp.lang, "Auto"), lane: None, on: pin.is_none() };
    let lanes = (0..inp.plan.lanes).map(|i| SlotOption { label: (i + 1).to_string(), lane: Some(i as u32), on: pin == Some(i) });
    std::iter::once(auto).chain(lanes).collect()
}

pub(super) fn late_callout(inp: &CardInput, it: &PlanItem) -> Option<LateCallout> {
    let lang = inp.lang;
    let (due, slack) = (it.due_day?, it.slack_days?);
    it.late.then(|| {
        let ends = tr_with(
            lang,
            "At this pace it ends {}, {} after {}. Move it earlier in the queue or play it more.",
            &[&phrase(lang, inp.today, date_at(inp.today, it.end_day), DatePrep::On), &tr_plural(lang, -slack, "{} day", "{} days"), &phrase(lang, inp.today, date_at(inp.today, due), DatePrep::After)],
        );
        let basis: String = pace_basis(inp, Some(it)).into_iter().map(|p| p.text).collect();
        LateCallout { text: format!("{ends} {basis}"), can_move_to_front: inp.game.up_next.is_some_and(|i| i > 0) }
    })
}

pub(super) fn plan_section(inp: &CardInput) -> Option<PlanSection> {
    let it = plan_item(inp)?;
    let (status_label, tone) = plan_status(inp, it);
    Some(PlanSection { status_label, tone, slots: slot_options(inp), finish_by: it.due_day.map(|d| date_at(inp.today, d).to_string()), finish_by_chips: finish_by_chips(inp.lang, inp.today, inp.week_start), week_choices: week_list(inp.lang, inp.today, inp.week_start), late: late_callout(inp, it), goal: super::goal::goal_section(inp), release: release_section(inp, it) })
}
