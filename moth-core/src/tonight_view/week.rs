use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};

use crate::format::fh;
use crate::plan::{Plan, PlanItem};


use super::*;

pub(super) fn week_start(inp: &TonightInput) -> NaiveDate {
    let wd = inp.today.weekday();
    let since_start = if inp.week_starts_sunday { wd.num_days_from_sunday() } else { wd.num_days_from_monday() };
    inp.today - Duration::days(since_start as i64)
}

pub(super) fn hours_on(inp: &TonightInput, live_h: f64, d: NaiveDate) -> f64 {
    inp.day_hours.get(&d).copied().unwrap_or(0.0) + if d == inp.today { live_h } else { 0.0 }
}

pub(super) fn week_note(inp: &TonightInput, total: f64, days_left: i64) -> String {
    let last_day = days_left <= 1;
    if !inp.goals_on {
        return if last_day { tr(inp.lang, "Last day of the week.") } else { tr_plural(inp.lang, days_left, "{} day left this week.", "{} days left this week.") };
    }
    let to_go = inp.goal_hours - total;
    if to_go > 0.0 {
        if last_day {
            tr_with(inp.lang, "{} to go, and today is the last day.", &[&fh(to_go)])
        } else {
            tr_with(inp.lang, "{} to go, {}", &[&fh(to_go), &tr_plural(inp.lang, days_left, "{} day left.", "{} days left.")])
        }
    } else {
        tr_with(inp.lang, "Goal reached with {} to spare.", &[&fh(total - inp.goal_hours)])
    }
}

pub(super) fn week_of_label(inp: &TonightInput, nights_left: i64) -> String {
    if inp.goals_on {
        return tr_with(inp.lang, "of {} played", &[&fh(inp.goal_hours)]);
    }
    let left = match nights_left {
        n if n <= 0 => tr(inp.lang, "last day of the week"),
        n => tr_plural(inp.lang, n, "{} day left", "{} days left"),
    };
    format!("{} · {left}", tr(inp.lang, "played"))
}

pub(super) fn plan_pick(p: &Plan, today: NaiveDate, d: NaiveDate) -> Option<&PlanItem> {
    let off = (d - today).num_days() as f64;
    let lane = ((d - today).num_days() as usize) % p.lanes;
    let covering: Vec<&PlanItem> = p.items.iter().filter(|i| i.start_day <= off + 0.5 && i.end_day >= off).collect();
    covering.iter().copied().find(|i| i.lane == lane).or_else(|| covering.first().copied())
}

pub(super) fn top_played_game(inp: &TonightInput, d: NaiveDate, live_h: f64) -> Option<String> {
    let mut played: Vec<(String, f64)> = inp.day_games.get(&d).cloned().unwrap_or_default();
    if let (true, Some(l)) = (d == inp.today, &inp.live) {
        match played.iter_mut().find(|(a, _)| a == &l.appid) {
            Some(e) => e.1 += live_h,
            None => played.push((l.appid.clone(), live_h)),
        }
    }
    played.retain(|(_, h)| *h > 0.0);
    played.sort_by(|a, b| b.1.total_cmp(&a.1));
    played.into_iter().next().map(|(id, _)| id)
}

pub(super) fn week_tile(inp: &TonightInput, p: &Plan, by_id: &HashMap<&str, &ViewGame>, d: NaiveDate, live_h: f64) -> WeekTile {
    let today = inp.today;
    let name = |id: &str| by_id.get(id).map_or_else(|| id.to_string(), |g| g.name.clone());
    let wd = weekday_short(inp.lang, d.weekday());
    let iso = d.to_string();
    let base = |state, game: Option<TileGame>, hours_label: String, tip: String| WeekTile {
        date: iso.clone(),
        weekday: wd.clone(),
        day_of_month: d.day(),
        hours_label,
        state,
        today: d == today,
        game,
        can_remind: false,
        reminder: false,
        tip,
    };
    if let (Some(id), true) = (top_played_game(inp, d, live_h), d <= today) {
        let hours = hours_on(inp, live_h, d);
        let tip = format!("{wd} · {} · {}", fh(hours), tr_with(inp.lang, "mostly {}", &[&name(&id)]));
        return base(TileState::Played, Some(TileGame { name: name(&id), appid: id }), fh(hours), tip);
    }
    if d < today {
        return base(TileState::Empty, None, "–".to_string(), format!("{wd} · {}", tr(inp.lang, "no play")));
    }
    let Some(it) = plan_pick(p, today, d) else {
        return base(TileState::Free, None, tr(inp.lang, "free"), format!("{wd} · {}", tr(inp.lang, "nothing planned")));
    };
    let tip = format!("{wd} · {}", tr_with(inp.lang, "planned: {}", &[&name(&it.appid)]));
    let mut t = base(TileState::Planned, Some(TileGame { appid: it.appid.clone(), name: name(&it.appid) }), name(&it.appid), tip);
    t.can_remind = true;
    t.reminder = inp.reminders.get(&iso).is_some_and(|a| a == &it.appid);
    t
}

/// Hours played this week up to today, the running session included: the number behind the week's total label.
pub fn week_hours(inp: &TonightInput) -> f64 {
    let (ws, live_h) = (week_start(inp), live_hours(inp));
    (0..7).map(|i| ws + Duration::days(i)).filter(|d| *d <= inp.today).map(|d| hours_on(inp, live_h, d)).sum()
}

pub(super) fn week_view(inp: &TonightInput, p: &Plan, by_id: &HashMap<&str, &ViewGame>) -> WeekView {
    let today = inp.today;
    let live_h = live_hours(inp);
    let ws = week_start(inp);
    let total = week_hours(inp);
    let last: f64 = (1..=7).map(|i| ws - Duration::days(i)).map(|d| hours_on(inp, live_h, d)).sum();
    let goal = inp.goal_hours;
    let nights_left = (ws + Duration::days(6) - today).num_days();
    let diff = total - last;
    WeekView {
        range_label: format!("{} – {}", crate::i18n::day_label(inp.lang, ws, today.year()), crate::i18n::day_label(inp.lang, ws + Duration::days(6), today.year())),
        total_label: fh(total),
        of_label: week_of_label(inp, nights_left),
        note: week_note(inp, total, nights_left + 1),
        goal: inp.goals_on.then_some(GoalView { hours: goal, label: fh(goal), min: GOAL_MIN_HOURS, max: GOAL_MAX_HOURS }),
        vs_last_hours: diff,
        vs_last_label: tr_with(inp.lang, "{} vs last week", &[&format!("{}{}", if diff >= 0.0 { "+" } else { "−" }, fh(diff.abs()))]),
        tiles: (0..7).map(|i| week_tile(inp, p, by_id, ws + Duration::days(i), live_h)).collect(),
    }
}

pub(super) struct RadarEntry<'a> {
    appid: &'a str,
    pub(super) name: &'a str,
    glow: Glow,
    pub(super) days: i64,
    line: String,
    in_up_next: bool,
    alert: bool,
    pub(super) dlc_of: Option<DlcOf>,
    stores: &'a [String],
    added: Option<NaiveDate>,
}

pub(super) fn radar_entries(inp: &TonightInput) -> Vec<RadarEntry<'_>> {
    let games = inp.games.iter().filter(|g| g.wishlist).filter_map(|g| g.release_in_days.map(|d| (g, d))).map(|(g, days)| RadarEntry {
        appid: &g.appid,
        name: &g.name,
        glow: pull_of(g, false, None),
        days,
        line: g.hltb_main.filter(|m| *m > 0.0).map(|m| format!("~{}", fh(m))).unwrap_or_default(),
        in_up_next: inp.queue.contains(&g.appid),
        alert: g.has_alert,
        dlc_of: None,
        stores: &g.stores,
        added: g.wishlist_added,
    });
    let dlc = inp.dlc.iter().map(|d| RadarEntry {
        appid: &d.appid,
        name: &d.name,
        glow: glow(pull(&PullInput { live: false, days_since_played: None, hours_last_14_days: 0.0, queue_index: None, status: PullStatus::Other, wishlist_release_in: Some(Some(d.release_in_days)) })),
        days: d.release_in_days,
        line: String::new(),
        in_up_next: false,
        alert: false,
        dlc_of: Some(DlcOf { appid: d.parent_appid.clone(), name: d.parent_name.clone() }),
        stores: &[],
        added: None,
    });
    let mut all: Vec<_> = games.chain(dlc.filter(|e| e.days >= -RADAR_LOOKBACK_DAYS)).collect();
    let long_out = |e: &RadarEntry<'_>| e.days < -RADAR_LOOKBACK_DAYS;
    all.sort_by(|a, b| {
        long_out(a)
            .cmp(&long_out(b))
            .then_with(|| if long_out(a) { b.days.cmp(&a.days) } else { a.days.cmp(&b.days) })
            .then_with(|| a.dlc_of.is_some().cmp(&b.dlc_of.is_some()))
            .then_with(|| a.name.cmp(b.name))
    });
    all
}

/// Every wishlisted game and DLC for an owned game: out newest first, then upcoming soonest first, then undated.
fn wishlist_items(inp: &TonightInput) -> Vec<(RadarItem, Option<NaiveDate>)> {
    let entries = radar_entries(inp);
    let mut dated: Vec<(RadarItem, Option<NaiveDate>)> = entries.iter().map(|e| (radar_item(inp, e), e.added)).collect();
    let (out, soon): (Vec<_>, Vec<_>) = dated.drain(..).partition(|(i, _)| i.out);
    let mut out = out;
    out.sort_by(|a, b| b.0.days_until.cmp(&a.0.days_until).then_with(|| a.0.dlc_of.is_some().cmp(&b.0.dlc_of.is_some())).then_with(|| lower(&a.0.name).cmp(&lower(&b.0.name))));
    let mut soon = soon;
    soon.sort_by(|a, b| a.0.days_until.cmp(&b.0.days_until).then_with(|| a.0.dlc_of.is_some().cmp(&b.0.dlc_of.is_some())).then_with(|| lower(&a.0.name).cmp(&lower(&b.0.name))));
    let mut undated: Vec<&ViewGame> = inp.games.iter().filter(|g| g.wishlist && g.release_in_days.is_none()).collect();
    undated.sort_by_key(|g| lower(&g.name));
    out.into_iter().chain(soon).chain(undated.into_iter().map(|g| (undated_item(inp, g), g.wishlist_added))).collect()
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

pub(super) fn undated_item(inp: &TonightInput, g: &ViewGame) -> RadarItem {
    RadarItem {
        appid: g.appid.clone(),
        name: g.name.clone(),
        glow: pull_of(g, false, None),
        date: String::new(),
        day_of_month: 0,
        month: tr(inp.lang, "TBA"),
        out: false,
        days_until: 0,
        when: tr(inp.lang, "Date not announced"),
        line: g.hltb_main.filter(|m| *m > 0.0).map(|m| format!("~{}", fh(m))).unwrap_or_default(),
        in_up_next: inp.queue.contains(&g.appid),
        alert: g.has_alert,
        dlc_of: None,
        stores: g.stores.clone(),
        year: String::new(),
        added_text: added_text(inp, g.wishlist_added),
    }
}

fn added_text(inp: &TonightInput, added: Option<NaiveDate>) -> String {
    added.map(|d| tr_with(inp.lang, "Added {}", &[&crate::i18n::day_phrase(inp.lang, d, inp.today.year(), crate::i18n::DatePrep::On)])).unwrap_or_default()
}

pub(super) fn radar_view(inp: &TonightInput) -> RadarView {
    let rows = wishlist_items(inp);
    let wish_count = rows.len();
    let next = rows.iter().find(|(i, _)| !i.out && i.days_until > 0).map(|(i, _)| (i.name.clone(), i.days_until));
    let count = tr_plural(inp.lang, wish_count as i64, "{} wishlisted game or DLC", "{} wishlisted games and DLC");
    let subtitle = if rows.is_empty() {
        tr(inp.lang, "No wishlisted games yet.")
    } else {
        match next {
            Some((name, days)) => tr_with(inp.lang, "{}; next out is {} in {}.", &[&count, &name, &tr_plural(inp.lang, i64::from(days), "{} day", "{} days")]),
            None => format!("{count}."),
        }
    };
    let release: Vec<String> = rows.iter().map(|(i, _)| i.appid.clone()).collect();
    let mut by_name: Vec<&RadarItem> = rows.iter().map(|(i, _)| i).collect();
    by_name.sort_by(|a, b| lower(&a.name).cmp(&lower(&b.name)).then_with(|| a.appid.cmp(&b.appid)));
    let mut by_added: Vec<&(RadarItem, Option<NaiveDate>)> = rows.iter().collect();
    by_added.sort_by(|a, b| match (a.1, b.1) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }.then_with(|| lower(&a.0.name).cmp(&lower(&b.0.name))));
    let orders = RadarOrders { release, name: by_name.iter().map(|i| i.appid.clone()).collect(), added: by_added.iter().map(|r| r.0.appid.clone()).collect() };
    RadarView { subtitle, total: wish_count as u32, items: rows.into_iter().map(|(i, _)| i).collect(), more: Vec::new(), orders }
}

pub(super) fn radar_item(inp: &TonightInput, e: &RadarEntry<'_>) -> RadarItem {
    let d = e.days;
    let date = date_at(inp.today, d as f64);
    RadarItem {
        appid: e.appid.to_string(),
        name: e.name.to_string(),
        glow: e.glow.clone(),
        date: date.to_string(),
        day_of_month: date.day(),
        month: crate::i18n::month_short(inp.lang, date),
        out: d <= 0,
        days_until: d as i32,
        when: match d {
            0 => tr(inp.lang, "Out today"),
            -1 => tr(inp.lang, "Out yesterday"),
            d if d < -RADAR_LOOKBACK_DAYS => tr(inp.lang, "Out now"),
            d if d < 0 => tr_plural(inp.lang, -d, "Out {} day ago", "Out {} days ago"),
            1 => tr(inp.lang, "Tomorrow"),
            d => tr_plural(inp.lang, d, "In {} day", "In {} days"),
        },
        line: e.line.clone(),
        in_up_next: e.in_up_next,
        alert: e.alert,
        dlc_of: e.dlc_of.clone(),
        stores: e.stores.to_vec(),
        year: if date.year() == inp.today.year() { String::new() } else { date.year().to_string() },
        added_text: added_text(inp, e.added),
    }
}

pub(super) fn lately_view(inp: &TonightInput) -> Vec<LatelyItem> {
    let ws = week_start(inp);
    let this_week: Vec<&str> =
        inp.day_games.range(ws..=inp.today).flat_map(|(_, games)| games.iter().map(|(name, _)| name.as_str())).collect();
    let mut rows: Vec<&ViewGame> =
        inp.games.iter().filter(|g| g.hours_last_14_days > 0.0 && !this_week.contains(&g.name.as_str())).collect();
    rows.sort_by(|a, b| b.hours_last_14_days.total_cmp(&a.hours_last_14_days).then_with(|| a.name.cmp(&b.name)));
    rows.into_iter()
        .take(MORE_LIMIT)
        .map(|g| LatelyItem { appid: g.appid.clone(), name: g.name.clone(), hours_label: tr_with(inp.lang, "{} in 2 weeks", &[&fh(g.hours_last_14_days)]) })
        .collect()
}

pub(super) fn streak(inp: &TonightInput) -> Option<StreakView> {
    if !inp.goals_on {
        return None;
    }
    let mut days = inp.day_hours.clone();
    *days.entry(inp.today).or_insert(0.0) += live_hours(inp);
    let nights = crate::titles::current_streak(&days, inp.today);
    (nights >= 2).then(|| StreakView { nights, label: tr_plural(inp.lang, i64::from(nights), "{} day in a row", "{} days in a row") })
}
