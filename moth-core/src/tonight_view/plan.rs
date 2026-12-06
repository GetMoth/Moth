use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;

use crate::format::fh;
use crate::plan::{timeline, timeline_position, Plan, PlanGame, PlanItem};


use super::*;

/// Weeks of play the check averages over, and how far off the plan has to be before it says so.
pub(super) const REALITY_WEEKS: i64 = 4;
pub(super) const REALITY_SHARE: f64 = 0.4;
pub(super) const REALITY_MIN_HOURS: f64 = 2.0;

/// The plan's dates rest on the weekly hours; when real play over the last four full weeks is far from
/// them, one line says so and offers the real number. Never changes anything by itself.
pub fn reality_check(lang: Lang, day_hours: &BTreeMap<NaiveDate, f64>, today: NaiveDate, weekly_hours: f64) -> Option<RealityCheck> {
    if weekly_hours <= 0.0 {
        return None;
    }
    let average = recent_average(day_hours, today)?;
    let off = (average - weekly_hours).abs();
    if off < REALITY_MIN_HOURS || off < REALITY_SHARE * weekly_hours {
        return None;
    }
    let hours = (average.round() as u32).clamp(crate::onboarding::GOAL_MIN, crate::onboarding::GOAL_MAX);
    if f64::from(hours) == weekly_hours.round() {
        return None;
    }
    Some(RealityCheck { text: tr_with(lang, "Planned: {} a week. The last 4 weeks averaged {}.", &[&fh(weekly_hours), &fh(average)]), action: tr_with(lang, "Use {}h", &[&hours.to_string()]), hours })
}

/// Hours a week over the last four full weeks; `None` until the first tracked day is at least that old.
pub(super) fn recent_average(day_hours: &BTreeMap<NaiveDate, f64>, today: NaiveDate) -> Option<f64> {
    let from = today - chrono::Duration::days(REALITY_WEEKS * 7);
    if *day_hours.keys().next()? > from {
        return None;
    }
    Some(day_hours.range(from..today).map(|(_, h)| h).sum::<f64>() / REALITY_WEEKS as f64)
}

/// The lowest whole pace in the slider's range at which no game in the plan misses its date.
pub(super) fn on_time_hours(games: &[PlanGame], lanes: usize) -> Option<f64> {
    if !games.iter().any(|g| g.due_day.is_some() && g.left_hours.is_some()) {
        return None;
    }
    let mut h = GOAL_MIN_HOURS;
    while h <= GOAL_MAX_HOURS {
        if crate::plan::plan(games, lanes, h).late_count == 0 {
            return Some(h);
        }
        h += 1.0;
    }
    None
}

pub(super) fn plan_games(inp: &TonightInput, by_id: &HashMap<&str, &ViewGame>, live_h: f64) -> Vec<PlanGame> {
    let live_id = inp.live.as_ref().map(|l| l.appid.as_str());
    let ids = live_id.into_iter().chain(inp.queue.iter().map(String::as_str));
    let mut seen = HashSet::new();
    ids.filter(|id| seen.insert(*id))
        .filter_map(|id| by_id.get(id).copied())
        .map(|g| {
            let live = live_id == Some(g.appid.as_str());
            let played = g.played_hours + if live { live_h } else { 0.0 };
            PlanGame {
                appid: g.appid.clone(),
                left_hours: g.estimate.as_ref().map(|e| f64::max(0.5, e.total - played)),
                endless: g.endless,
                live,
                release_day: g.wishlist.then(|| g.release_in_days.map_or(0.0, |d| d.max(0) as f64)),
                pinned_lane: g.pinned_lane,
                due_day: g.due.map(|d| (d - inp.today).num_days() as f64),
            }
        })
        .collect()
}

pub(super) fn sub_label(lang: Lang, it: &PlanItem, width: f64, today: NaiveDate) -> String {
    if width >= 0.17 {
        format!("{}~{} · {}", if it.live { format!("{} · ", tr(lang, "Now")) } else { String::new() }, fh(it.left_hours), dl(lang, today, it.end_day))
    } else if width >= 0.08 {
        dl(lang, today, it.end_day)
    } else {
        String::new()
    }
}

pub(super) fn plan_bar(lang: Lang, it: &PlanItem, name: &str, today: NaiveDate, span_days: f64) -> BarView {
    let start_at = timeline_position(it.start_day, span_days);
    let end_at = timeline_position(it.end_day, span_days);
    let due_label = it.due_day.map(|d| dl(lang, today, d));
    let deadline_note = match (&due_label, it.slack_days) {
        (Some(d), _) if it.late => format!(" · {}", tr_with(lang, "misses its goal of {}", &[d])),
        (Some(_), Some(s)) => format!(" · {}", tr_plural(lang, s, "{} day before its goal", "{} days before its goal")),
        _ => String::new(),
    };
    let left = tr_with(lang, "about {} left", &[&fh(it.left_hours)]);
    let tip = format!("{name} · {left} · {}{deadline_note}", tr_with(lang, "{} to {}", &[&dl(lang, today, it.start_day), &dl(lang, today, it.end_day)]));
    BarView {
        appid: it.appid.clone(),
        name: name.to_string(),
        order: it.order as u32,
        start_at,
        end_at,
        left_hours: it.left_hours,
        live: it.live,
        late: it.late,
        start_label: dl(lang, today, it.start_day),
        end_label: dl(lang, today, it.end_day),
        sub: sub_label(lang, it, end_at - start_at, today),
        due_label,
        slack_days: it.slack_days.map(|s| s as i32),
        tip,
    }
}

pub(super) fn deadline_flag(lang: Lang, it: &PlanItem, name: &str, today: NaiveDate, span_days: f64) -> Option<DeadlineFlag> {
    let due = it.due_day?;
    let at = timeline_position(due, span_days);
    (at > 0.0 && at < 1.0).then(|| DeadlineFlag { appid: it.appid.clone(), at, late: it.late, tip: tr_with(lang, "{} goal · {}", &[name, &dl(lang, today, due)]) })
}

/// The queued games the timeline leaves out for want of a length (endless games need none).
fn no_length_games(lang: Lang, games: &[PlanGame], by_id: &HashMap<&str, &ViewGame>) -> Vec<NoLengthGame> {
    games
        .iter()
        .filter(|g| g.left_hours.is_none() && !g.endless)
        .filter_map(|g| by_id.get(g.appid.as_str()))
        .map(|g| NoLengthGame { appid: g.appid.clone(), name: g.name.clone(), sub: tr_with(lang, "No length yet · {}", &[&g.store]) })
        .collect()
}

pub(super) fn plan_view(inp: &TonightInput, p: &Plan, games: &[PlanGame], by_id: &HashMap<&str, &ViewGame>) -> PlanView {
    let today = inp.today;
    let tl = timeline(inp.lang, today, p.last_day);
    let name_of = |id: &str| by_id.get(id).map_or_else(|| id.to_string(), |g| g.name.clone());
    let mut lane_rows: Vec<LaneView> = (0..p.lanes).map(|i| LaneView { label: tr_with(inp.lang, "Slot {}", &[&(i + 1).to_string()]), bars: vec![], deadlines: vec![] }).collect();
    for it in &p.items {
        let name = name_of(&it.appid);
        let row = &mut lane_rows[it.lane];
        let bar = plan_bar(inp.lang, it, &name, today, tl.span_days);
        if let Some(flag) = deadline_flag(inp.lang, it, &name, today, tl.span_days) {
            row.deadlines.push(flag);
        }
        row.bars.push(bar);
    }
    let late_count = p.late_count as u32;
    let n = p.items.len();
    let done_label = dl(inp.lang, today, p.last_day);
    let missing = no_length_games(inp.lang, games, by_id);
    let split = if p.lanes == 1 {
        tr_with(inp.lang, "Your {} a week, on one game.", &[&fh(p.weekly_hours)])
    } else {
        crate::i18n::tr_plural_with(inp.lang, p.lanes as i64, "Your {2} a week, split across {1} game: about {3} each.", "Your {2} a week, split across {1} games: about {3} each.", &[&fh(p.weekly_hours), &fh(p.hours_per_lane)])
    };
    PlanView {
        lanes: p.lanes as u32,
        weekly_hours: p.weekly_hours,
        per_lane_hours: p.hours_per_lane,
        min_hours: GOAL_MIN_HOURS,
        max_hours: GOAL_MAX_HOURS,
        recent_hours: recent_average(&inp.day_hours, today).map(|h| h.round().clamp(GOAL_MIN_HOURS, GOAL_MAX_HOURS)),
        on_time_hours: on_time_hours(games, p.lanes),
        today_at: tl.today_at,
        ticks: tl.ticks.iter().map(|t| TickView { at: t.at, label: t.label.clone() }).collect(),
        duration_label: tl.duration_label.clone(),
        note: format!("{split} {}", tr_with(inp.lang, "Everything in the queue is done around {}, {} from now.", &[&phrase(inp.lang, today, p.last_day, crate::i18n::DatePrep::Around), &tl.duration_label])),
        reality: reality_check(inp.lang, &inp.day_hours, today, p.weekly_hours),
        done_label,
        late_count,
        late_label: match late_count {
            0 => None,
            n => Some(tr_plural(inp.lang, i64::from(n), "{} game misses its goal", "{} games miss their goal")),
        },
        games_planned: n as u32,
        done_line: if p.lanes == 1 {
            tr_with(inp.lang, "Everything done by {} at {} a week, one game at a time", &[&phrase(inp.lang, today, p.last_day, crate::i18n::DatePrep::By), &fh(p.weekly_hours)])
        } else {
            crate::i18n::tr_plural_with(inp.lang, p.lanes as i64, "Everything done by {2} at {3} a week, {1} game side by side", "Everything done by {2} at {3} a week, {1} games side by side", &[&phrase(inp.lang, today, p.last_day, crate::i18n::DatePrep::By), &fh(p.weekly_hours)])
        },
        footer: tr_plural(inp.lang, n as i64, "{} game planned", "{} games planned"),
        no_length: (!missing.is_empty()).then(|| tr_plural(inp.lang, missing.len() as i64, "{} game has no length yet, so it isn't on the timeline.", "{} games have no length yet, so they aren't on the timeline.")),
        no_length_games: missing,
        lane_rows,
    }
}
