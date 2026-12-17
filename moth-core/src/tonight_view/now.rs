use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};

use crate::format::{fh, fhm};
use crate::plan::Plan;


use super::*;

pub(super) fn estimate_sentence(lang: Lang, g: &ViewGame, played: f64, p: &Plan, today: NaiveDate) -> EstimateSentence {
    let weekly = p.hours_per_lane;
    let base = EstimateSentence { kind: EstimateKind::None, parts: Vec::new(), left_hours: None, weekly_hours: weekly, credits_date: None, credits_label: None, in_plan: false, step: None, basis: None };
    if g.endless {
        return EstimateSentence { kind: EstimateKind::Endless, parts: vec![plain(tr(lang, "Endless, so there's no finish date."))], ..base };
    }
    let Some(e) = &g.estimate else {
        return EstimateSentence { parts: vec![plain(tr(lang, "No length yet, so there's no finish date. Type one on the game's card."))], ..base };
    };
    let left = crate::time_basis::left_at(e, played);
    let (step, basis) = (e.step.clone(), Some(e.basis.clone()));
    if left < PAST_ESTIMATE_HOURS {
        let parts = vec![plain(tr(lang, "You've played past every estimate Moth has, so there's no estimate."))];
        return EstimateSentence { kind: EstimateKind::PastEstimate, parts, step, basis, ..base };
    }
    let planned = p.items.iter().find(|i| i.appid == g.appid);
    let day = match planned {
        Some(i) => i.end_day.round(),
        None => (left / weekly * 7.0).ceil().max(1.0),
    };
    let date = date_at(today, day);
    let credits_label = crate::i18n::day_label(lang, date, today.year());
    let slots = vec![mono(fh(left)), mono(fh(weekly)), mono(crate::i18n::day_phrase(lang, date, today.year(), crate::i18n::DatePrep::Around))];
    let parts = match step.as_deref().filter(|s| *s != "done") {
        Some(s) => rich(lang, "About {} left ({}). At {} a week you'll finish around {}.", vec![slots[0].clone(), plain(s), slots[1].clone(), slots[2].clone()]),
        None => rich(lang, "About {} left. At {} a week you'll finish around {}.", slots),
    };
    EstimateSentence {
        kind: EstimateKind::Left,
        parts,
        left_hours: Some(left),
        credits_date: Some(date.to_string()),
        credits_label: Some(credits_label),
        in_plan: planned.is_some(),
        step,
        basis,
        ..base
    }
}

fn now_game(inp: &TonightInput, g: &ViewGame, p: &Plan, extra_hours: f64, live: bool) -> NowGame {
    let played = g.played_hours + extra_hours;
    let queue_index = inp.queue.iter().position(|a| a == &g.appid);
    let percent = g.estimate.as_ref().filter(|e| e.total > 0.0 && !g.endless).map(|e| (played / e.total * 100.0).clamp(0.0, 100.0).round() as u32);
    NowGame {
        appid: g.appid.clone(),
        name: g.name.clone(),
        store: g.store.clone(),
        glow: pull_of(g, live, queue_index),
        played_label: match g.session_count {
            0 => tr_with(inp.lang, "{} played", &[&fh(played)]),
            n => tr_with(inp.lang, "{} played over {}", &[&fh(played), &tr_plural(inp.lang, n as i64, "{} session", "{} sessions")]),
        },
        endless: g.endless,
        percent,
        percent_label: match percent {
            Some(p) => tr_with(inp.lang, "{}% done", &[&p.to_string()]),
            None if g.endless => tr(inp.lang, "No ending"),
            None => String::new(),
        },
        estimate: estimate_sentence(inp.lang, g, played, p, inp.today),
    }
}

/// The game the Now card shows: the one being recorded, else the last played, else the first owned.
pub(super) fn focus_game<'a>(inp: &'a TonightInput, by_id: &HashMap<&str, &'a ViewGame>) -> Option<&'a ViewGame> {
    inp.live
        .as_ref()
        .and_then(|l| by_id.get(l.appid.as_str()).copied())
        .or_else(|| inp.last_played_appid.as_deref().and_then(|id| by_id.get(id).copied()))
        .or_else(|| inp.games.iter().find(|g| !g.wishlist))
}

pub(super) fn now_view(inp: &TonightInput, by_id: &HashMap<&str, &ViewGame>, p: &Plan) -> NowView {
    let live_h = live_hours(inp);
    let state = match &inp.live {
        Some(l) if l.paused => NowState::Paused,
        Some(_) => NowState::Recording,
        None => NowState::Idle,
    };
    let focus = focus_game(inp, by_id);
    let game = focus.map(|g| {
        let live = state != NowState::Idle && inp.live.as_ref().is_some_and(|l| l.appid == g.appid);
        now_game(inp, g, p, if live { live_h } else { 0.0 }, live)
    });
    let elsewhere = inp
        .elsewhere_appid
        .as_deref()
        .filter(|id| inp.live.as_ref().is_none_or(|l| l.appid != *id))
        .and_then(|id| by_id.get(id).copied())
        .map(|g| {
            let shown = now_game(inp, g, p, 0.0, false);
            match &inp.elsewhere_raw_appid {
                Some(raw) => NowGame { appid: raw.clone(), ..shown },
                None => shown,
            }
        });
    NowView {
        state,
        last_played_ago: focus.filter(|_| state == NowState::Idle).map(|g| crate::i18n::helpers::ago_text(inp.lang, g.days_quiet)),
        since: inp.live.as_ref().map(|l| l.started_clock.clone()),
        source_label: inp.live.as_ref().map(|l| l.source_label.clone()),
        played_secs: inp.live.as_ref().map(|l| l.played_secs),
        played_label: inp.live.as_ref().map(|l| fhm(l.played_secs / 3600.0)),
        game,
        elsewhere,
    }
}
