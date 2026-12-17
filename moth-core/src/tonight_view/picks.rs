use std::collections::HashMap;

use chrono::Datelike;

use crate::format::fh;
use crate::tonight::{picks, usual_session_hours, TonightGame, NOT_INSTALLED, PICK_COUNT, SLOTS};
use crate::year_view::dates::month_full_n;

const SHORT_LEFT_HOURS: f64 = 8.0;
const STOPPED_AFTER_DAYS: i64 = 42;
const GEM_OWNED_DAYS: i64 = 90;
const WEEKS_UP_TO_DAYS: i64 = 120;
const MONTHS_UP_TO_DAYS: i64 = 365;


use super::*;

pub(super) fn picks_view(inp: &TonightInput, by_id: &HashMap<&str, &ViewGame>) -> PicksView {
    let live_id = inp.live.as_ref().map(|l| l.appid.as_str());
    let candidates: Vec<TonightGame> = inp
        .games
        .iter()
        .filter(|g| g.pick_candidate && Some(g.appid.as_str()) != live_id)
        .map(|g| TonightGame {
            appid: g.appid.clone(),
            name: g.name.clone(),
            played_hours: g.played_hours,
            left_hours: g.estimate.as_ref().map(|e| e.left),
            total_hours: g.estimate.as_ref().map(|e| e.total),
            endless: g.endless,
            dailies: false,
            played_today: g.played_today,
            days_quiet: g.days_quiet,
            queue_index: inp.queue.iter().position(|a| a == &g.appid),
            usual_session_hours: g.usual_session_hours,
            installed: g.installed,
        })
        .collect();
    let slots: Vec<SlotPicks> = SLOTS
        .iter()
        .map(|(label, hours)| SlotPicks {
            label: tr(inp.lang, label),
            hours: *hours,
            picks: picks(inp.lang, &candidates, *hours)
                .into_iter()
                .map(|p| {
                    let g = by_id[p.appid.as_str()];
                    let glow = pull_of(g, false, inp.queue.iter().position(|a| a == &p.appid));
                    PickView { appid: p.appid, name: p.name, tag: tr(inp.lang, &p.tag), tag_key: p.tag, why: p.why, score: p.score, glow, not_installed: g.installed == Some(false) }
                })
                .collect(),
        })
        .collect();
    let chosen = inp.chosen_label.as_deref().and_then(|l| slots.iter().position(|s: &SlotPicks| s.label == l)).map(|i| i as u32);
    let empty_note = slots.iter().all(|s| s.picks.is_empty()).then(|| tr(inp.lang, "Nothing to pick from yet. Put a game in the queue or start one."));
    PicksView { usual_label: fh(usual_session_hours(inp.total_session_hours, inp.session_count)), slots, kinds: kind_picks(inp, by_id), chosen, empty_note }
}

fn kind_picks(inp: &TonightInput, by_id: &HashMap<&str, &ViewGame>) -> Vec<KindPicks> {
    let lang = inp.lang;
    let hero_id = focus_game(inp, by_id).map(|g| g.appid.as_str());
    let open: Vec<&ViewGame> = inp.games.iter().filter(|g| !g.wishlist && !g.hidden && g.status == PullStatus::Other && Some(g.appid.as_str()) != hero_id).collect();
    let usual = usual_session_hours(inp.total_session_hours, inp.session_count);
    let card = |g: &ViewGame, tag_key: &str, tag: String, why: String| PickView {
        appid: g.appid.clone(),
        name: g.name.clone(),
        tag_key: tag_key.to_string(),
        tag,
        why: if g.installed == Some(false) { format!("{why} {}", tr(lang, "Not installed.")) } else { why },
        score: 0.0,
        glow: pull_of(g, false, inp.queue.iter().position(|a| a == &g.appid)),
        not_installed: g.installed == Some(false),
    };

    let mut short: Vec<(&ViewGame, f64)> = open
        .iter()
        .filter(|g| !g.playing && !g.endless)
        .filter_map(|g| g.estimate.as_ref().map(|e| (*g, e.left)))
        .filter(|(_, left)| *left > PAST_ESTIMATE_HOURS && *left <= SHORT_LEFT_HOURS)
        .collect();
    short.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.name.cmp(&b.0.name)));
    let short = short.into_iter().take(PICK_COUNT).map(|(g, left)| {
        let evenings = f64::max(1.0, (left / usual).ceil()) as i64;
        let evenings = tr_plural(lang, evenings, "{} evening", "{} evenings");
        let why = format!("{} {}", tr_with(lang, "About {} left.", &[&fh(left)]), tr_with(lang, "About {}.", &[&evenings]));
        card(g, "Short game", tr(lang, "Short game"), why)
    });

    let mut stopped: Vec<(&ViewGame, i64)> = open.iter().filter(|g| !g.endless && g.played_hours > 0.0).filter_map(|g| g.days_quiet.filter(|d| *d >= STOPPED_AFTER_DAYS).map(|d| (*g, d))).collect();
    stopped.sort_by(|a, b| b.0.played_hours.total_cmp(&a.0.played_hours).then_with(|| a.0.name.cmp(&b.0.name)));
    let stopped = stopped.into_iter().take(PICK_COUNT).map(|(g, days)| {
        let when = match days {
            d if d < WEEKS_UP_TO_DAYS => tr_plural(lang, d / 7, "{} week ago", "{} weeks ago"),
            d if d < MONTHS_UP_TO_DAYS => tr_plural(lang, d / 30, "{} month ago", "{} months ago"),
            _ => tr(lang, "over a year ago"),
        };
        let why = format!("{} {}", tr_with(lang, "Played {}.", &[&when]), tr_with(lang, "{} in.", &[&fh(g.played_hours)]));
        card(g, "Stopped playing", tr(lang, "Stopped playing"), why)
    });

    let mut gems: Vec<(&ViewGame, crate::year_view::OwnedSince)> = open
        .iter()
        .filter(|g| !g.playing && g.played_hours <= 0.0 && g.days_quiet.is_none() && !inp.queue.contains(&g.appid))
        .filter_map(|g| g.owned_since.map(|o| (*g, o)))
        .filter(|(_, o)| o.before || (inp.today - o.date).num_days() >= GEM_OWNED_DAYS)
        .collect();
    gems.sort_by(|a, b| a.1.date.cmp(&b.1.date).then_with(|| a.0.name.cmp(&b.0.name)));
    let gems = gems.into_iter().take(PICK_COUNT).map(|(g, o)| {
        let month = tr_with(lang, "{} {}", &[&month_full_n(lang, o.date.month()), &o.date.year().to_string()]);
        let why = tr_with(lang, if o.before { "Owned since before {}." } else { "Owned since {}." }, &[&month]);
        card(g, "Hidden gem", tr(lang, "Never played"), why)
    });

    let kind = |kind, label: &str, line: &str, empty: &str, picks: Vec<PickView>| KindPicks { kind, label: tr(lang, label), line: tr(lang, line), empty_note: tr(lang, empty), picks };
    vec![
        kind(PickKind::Short, "Short games", "Games you could finish in a few evenings at your pace.", "No short games to suggest right now.", short.collect()),
        kind(PickKind::Stopped, "Stopped playing", "Games you stopped before the end. Pick one back up.", "No stopped games to pick back up.", stopped.collect()),
        kind(PickKind::Gems, "Hidden gems", "Games you've owned a while and never played.", "No unplayed games waiting.", gems.collect()),
    ]
}

pub(super) fn left_meta(lang: Lang, left: f64) -> String {
    if left < PAST_ESTIMATE_HOURS {
        tr(lang, "nearly done")
    } else if left < 10.0 {
        tr_with(lang, "~{} left", &[&fh(left)])
    } else {
        tr_with(lang, "~{} left", &[&crate::format::hours_whole(lang, left.round() as i64)])
    }
}

pub(super) fn up_next_view(inp: &TonightInput, by_id: &HashMap<&str, &ViewGame>) -> UpNextView {
    let live_id = inp.live.as_ref().map(|l| l.appid.as_str());
    let live_h = live_hours(inp);
    let goal = inp.goal_hours.max(1.0);
    let mut total_left = 0.0;
    let mut items = vec![];
    for id in &inp.queue {
        let Some(g) = by_id.get(id.as_str()).copied() else { continue };
        let live = live_id == Some(id.as_str());
        let played = g.played_hours + if live { live_h } else { 0.0 };
        let left = g.estimate.as_ref().map(|e| crate::time_basis::left_at(e, played));
        if let Some(l) = left {
            total_left += l;
        }
        let line_state = if g.wishlist {
            tr(inp.lang, "on your wishlist")
        } else if played > 0.0 {
            tr_with(inp.lang, "{} played", &[&fh(played)])
        } else {
            tr(inp.lang, "not started")
        };
        let position = items.len();
        items.push(UpNextItem {
            position: position as u32 + 1,
            appid: g.appid.clone(),
            name: g.name.clone(),
            glow: pull_of(g, live, Some(position)),
            progress: g.estimate.as_ref().filter(|e| e.total > 0.0).map_or(0.0, |e| (played / e.total).clamp(0.0, 1.0)),
            live,
            elsewhere: !live && inp.elsewhere_appid.as_deref() == Some(id.as_str()),
            wishlist: g.wishlist,
            played_hours: played,
            left_hours: left,
            days_quiet: if live { Some(0) } else { g.days_quiet.map(|d| d.max(0) as u32) },
            meta: left.map_or_else(|| tr(inp.lang, "no estimate"), |l| left_meta(inp.lang, l)),
            line: format!("{} · {line_state}", left.map_or_else(|| tr(inp.lang, "No estimate yet"), |l| tr_with(inp.lang, "~{} left", &[&fh(l)]))),
            done_label: left.filter(|l| *l > 0.0).map(|l| tr_with(inp.lang, "done ~{}", &[&dl(inp.lang, inp.today, f64::max(1.0, (l / goal * 7.0).ceil()))])),
            install_note: (g.installed == Some(false) && !g.wishlist).then(|| tr(inp.lang, NOT_INSTALLED)),
            goal_flag: super::goals::goal_flag(inp, &g.appid),
            basis: g.estimate.as_ref().and_then(|e| crate::time_basis::time_basis(inp.lang, e)),
        });
    }
    let n = items.len();
    let unknown = items.iter().filter(|i| i.left_hours.is_none()).count();
    let summary = if n == 0 {
        tr(inp.lang, "No games in the queue yet. Add games from your Library.")
    } else {
        let weeks = f64::max(1.0, (total_left / goal).ceil()) as i64;
        tr_with(inp.lang, "{}, about {} left. Roughly {} at {} a week.", &[&tr_plural(inp.lang, n as i64, "{} game", "{} games"), &fh(total_left), &tr_plural(inp.lang, weeks, "{} week", "{} weeks"), &fh(goal)])
    };
    let summary = if unknown > 0 {
        format!("{summary} {}", tr_plural(inp.lang, unknown as i64, "{} game has no length yet and isn't counted.", "{} games have no length yet and aren't counted."))
    } else {
        summary
    };
    UpNextView { summary, items }
}
