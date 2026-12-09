use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use chrono::{NaiveDate, Timelike};
use rusqlite::Connection;
use serde::Serialize;

use moth_core::glow::PullStatus;
use moth_core::stores::store_of;
use moth_core::tonight_view::{self, LiveIn, TonightInput, TonightView, ViewGame};

use crate::prefs::Prefs;
use crate::repo::{self, SessionRow};
use crate::views::{self, GameCard};

/// A Tonight change: the fresh view plus the token that undoes it.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct TonightChange {
    pub view: TonightView,
    /// What the toast says.
    pub toast: String,
    /// Empty when nothing changed: no toast, nothing to undo.
    pub undo: String,
}

/// In Up next and worth showing there.
pub fn queue_shown(g: &GameCard) -> bool {
    !g.hidden && !g.not_game && g.completed_at.is_none() && !g.dropped && !g.set_aside && g.ownership != "wishlist"
}

pub fn shown_queue_ids(games: &[GameCard]) -> HashSet<String> {
    games.iter().filter(|g| queue_shown(g)).map(|g| g.appid.clone()).collect()
}

struct SessionFacts {
    day_hours: BTreeMap<NaiveDate, f64>,
    day_games: BTreeMap<NaiveDate, Vec<(String, f64)>>,
    per_game: HashMap<String, (f64, u32)>,
    last_14: HashMap<String, f64>,
    played_today: HashSet<String>,
    total_hours: f64,
}

fn session_facts(sessions: &[SessionRow], today: NaiveDate, tz: impl chrono::TimeZone) -> SessionFacts {
    let mut f = SessionFacts {
        day_hours: BTreeMap::new(),
        day_games: BTreeMap::new(),
        per_game: HashMap::new(),
        last_14: HashMap::new(),
        played_today: HashSet::new(),
        total_hours: 0.0,
    };
    let mut by_day_game: BTreeMap<(NaiveDate, &str), f64> = BTreeMap::new();
    for s in sessions {
        let hours = s.minutes.unwrap_or(0.0) / 60.0;
        let day = crate::dateutil::parse_dt(&s.start).with_timezone(&tz).date_naive();
        *f.day_hours.entry(day).or_default() += hours;
        *by_day_game.entry((day, s.appid.as_str())).or_default() += hours;
        let e = f.per_game.entry(s.appid.clone()).or_default();
        e.0 += hours;
        e.1 += 1;
        f.total_hours += hours;
        if day == today {
            f.played_today.insert(s.appid.clone());
        }
        if (today - day).num_days() < 14 {
            *f.last_14.entry(s.appid.clone()).or_default() += hours;
        }
    }
    for ((day, appid), h) in by_day_game {
        f.day_games.entry(day).or_default().push((appid.to_string(), h));
    }
    f
}

struct ViewCtx<'a> {
    prefs: &'a Prefs,
    facts: &'a SessionFacts,
    today: NaiveDate,
    /// The scan has found at least one installed game, so "not installed" means something.
    installs_known: bool,
}

fn view_game(g: &GameCard, ctx: &ViewCtx, queued: bool) -> ViewGame {
    let ViewCtx { prefs, facts, today, installs_known } = *ctx;
    let wishlist = g.ownership == "wishlist";
    let status = if g.completed_at.is_some() {
        PullStatus::Finished
    } else if g.dropped {
        PullStatus::Dropped
    } else if g.set_aside {
        PullStatus::SetAside
    } else {
        PullStatus::Other
    };
    let per = facts.per_game.get(&g.appid).copied();
    ViewGame {
        appid: g.appid.clone(),
        name: g.name.clone(),
        store: store_of(&g.appid).to_string(),
        played_hours: g.played_hours,
        session_count: g.session_count as u32,
        endless: g.endless,
        wishlist,
        stores: if wishlist { vec![store_of(&g.appid).to_string()] } else { Vec::new() },
        wishlist_added: prefs.wishlist_added.get(&g.appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
        estimate: g.prediction.clone(),
        days_quiet: g.last_played.as_deref().map(|d| (today - crate::dateutil::parse_date(d)).num_days()),
        hours_last_14_days: facts.last_14.get(&g.appid).copied().unwrap_or(0.0),
        status,
        usual_session_hours: per.filter(|(_, n)| *n > 0).map(|(h, n)| h / n as f64),
        played_today: facts.played_today.contains(&g.appid),
        release_in_days: g.release_status.days_until,
        hltb_main: g.hltb_main,
        has_alert: g.wishlist_alert,
        pinned_lane: prefs.plan_pins.get(&g.appid).and_then(|l| usize::try_from(*l).ok()),
        due: prefs.plan_due.get(&g.appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
        installed: installs_known.then_some(g.installed),
        pick_candidate: !wishlist && !g.hidden && !g.not_game && (queued || g.state == "playing" || g.endless),
    }
}

fn merge_copies(games: &mut [ViewGame], cards: &[GameCard], identities: &HashMap<String, String>) {
    let by_id: HashMap<&str, &GameCard> = cards.iter().map(|c| (c.appid.as_str(), c)).collect();
    let at: HashMap<String, usize> = games.iter().enumerate().map(|(i, g)| (g.appid.clone(), i)).collect();
    for group in crate::library::build_groups(cards, identities).into_iter().filter(|g| g.members.len() > 1) {
        let members: Vec<&GameCard> = group.members.iter().filter_map(|m| by_id.get(m.as_str()).copied()).collect();
        let (played, estimate) = moth_core::world::merged_progress(&members);
        for c in members {
            if let Some(&i) = at.get(&c.appid) {
                games[i].played_hours = played;
                games[i].estimate = estimate.clone();
            }
        }
    }
}

/// Not-games and their sessions stay in the database but are not Tonight's business.
/// Decided per game (all its store copies), so one soundtrack copy cannot hide the game.
fn games_only(cards: Vec<GameCard>, sessions: Vec<SessionRow>, identities: &HashMap<String, String>) -> (Vec<GameCard>, Vec<SessionRow>) {
    let by_id: HashMap<&str, &GameCard> = cards.iter().map(|c| (c.appid.as_str(), c)).collect();
    let skipped: HashSet<String> = crate::library::build_groups(&cards, identities)
        .into_iter()
        .filter(|g| !crate::library::group_counts(g.members.iter().filter_map(|m| by_id.get(m.as_str()).copied())))
        .flat_map(|g| g.members)
        .collect();
    drop(by_id);
    (cards.into_iter().filter(|c| !skipped.contains(&c.appid)).collect(), sessions.into_iter().filter(|s| !skipped.contains(&s.appid)).collect())
}

pub fn build_view(conn: &Connection, data_dir: &Path) -> Result<TonightView> {
    Ok(tonight_view::build(&tonight_input(conn, data_dir)?))
}

/// The plan at another pace and games at once. Reads only; nothing is saved.
pub fn preview_plan(conn: &Connection, data_dir: &Path, hours: f64, lanes: u32) -> Result<tonight_view::PlanView> {
    let mut inp = tonight_input(conn, data_dir)?;
    inp.goal_hours = clamp_goal(hours);
    inp.lanes = i64::from(lanes).clamp(1, crate::prefs::MAX_PLAN_LANES) as usize;
    Ok(tonight_view::build(&inp).plan)
}

pub fn coming_up(conn: &Connection, data_dir: &Path) -> Result<tonight_view::ComingUpView> {
    Ok(tonight_view::coming_up_view(&tonight_input(conn, data_dir)?))
}

pub(crate) fn tonight_input(conn: &Connection, data_dir: &Path) -> Result<TonightInput> {
    let user = repo::current_user(conn)?;
    let steam_id = repo::linked_steam_id(conn)?;
    let sessions = repo::load_sessions(conn)?;
    let prefs = repo::load_prefs(conn, &user)?;
    let cards = views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, &prefs)?;
    let all_ids: HashSet<String> = cards.iter().map(|c| c.appid.clone()).collect();
    let identities = repo::load_identities(conn)?;
    let (cards, sessions) = games_only(cards, sessions, &identities);
    let shown_ids: HashSet<&str> = cards.iter().map(|c| c.appid.as_str()).collect();
    let goals_on = repo::load_settings_toggles(conn, &user)?.get("goals_and_streaks").copied().unwrap_or(false);
    let live_state = crate::live::read_state(conn)?;

    let now = chrono::Local::now();
    let (today, tz) = (now.date_naive(), chrono::Local);
    let facts = session_facts(&sessions, today, tz);

    let live = live_state.live.as_ref().filter(|l| shown_ids.contains(l.appid.as_str()) || !all_ids.contains(&l.appid)).map(|l| LiveIn {
        appid: l.appid.clone(),
        paused: l.paused_at.is_some(),
        started_clock: format!("{:02}:{:02}", l.start.with_timezone(&tz).hour(), l.start.with_timezone(&tz).minute()),
        source_label: match l.source {
            moth_core::live::LiveSource::Timer => "Manual".to_string(),
            moth_core::live::LiveSource::Detected | moth_core::live::LiveSource::Launched => store_of(&l.appid).to_string(),
        },
        played_secs: l.played_secs(chrono::Utc::now()),
    });

    let shown = shown_queue_ids(&cards);
    let selected = prefs.selected.iter().filter(|a| shown.contains(*a)).cloned().collect();
    let live_appid = live.as_ref().map(|l| l.appid.as_str());
    let queue = under_live_copy(selected, live_appid, &cards, &identities);
    let queued: HashSet<&str> = queue.iter().map(String::as_str).collect();

    let last_played_appid = cards
        .iter()
        .filter(|g| g.ownership != "wishlist" && !g.hidden)
        .filter_map(|g| g.last_played.as_ref().map(|d| (d, &g.appid)))
        .max()
        .map(|(_, a)| a.clone());

    let ctx = ViewCtx { prefs: &prefs, facts: &facts, today, installs_known: cards.iter().any(|c| c.installed) };
    let mut games: Vec<ViewGame> = cards.iter().map(|g| view_game(g, &ctx, queued.contains(g.appid.as_str()))).collect();
    merge_copies(&mut games, &cards, &identities);
    keep_plan_of_queued_copy(&mut games, live_appid, &cards, &identities);

    let elsewhere_appid = crate::peer_live::elsewhere(live.as_ref().map(|l| l.appid.as_str())).map(|e| e.live.appid);
    let name_of = |appid: &str| cards.iter().find(|c| c.appid == appid && c.ownership != "wishlist").map(|c| c.name.clone());
    let dlc = crate::dlc_releases::upcoming(data_dir, &name_of, &|id| all_ids.contains(id), today)?;
    let goals = goal_inputs(conn, data_dir, &cards, &sessions, &prefs, &queue, live.as_ref(), chrono::Local)?;
    let recent_hours_per_week = recent_hours_per_week(&facts.day_hours, today);
    Ok(TonightInput {
        lang: repo::language(conn),
        dlc,
        today,
        hour: now.hour(),
        minute: now.minute(),
        goals_on,
        goal_hours: prefs.hours_per_week,
        lanes: prefs.plan_slots.clamp(1, crate::prefs::MAX_PLAN_LANES) as usize,
        week_starts_sunday: prefs.week_start == "sunday",
        games,
        queue,
        live,
        elsewhere_appid,
        day_hours: facts.day_hours,
        day_games: facts.day_games,
        total_session_hours: facts.total_hours,
        session_count: sessions.len(),
        last_played_appid,
        reminders: prefs.plan_reminders.clone(),
        chosen_label: crate::times_up::chosen_label(data_dir, chrono::Local::now().naive_local()),
        goals,
        recent_hours_per_week,
    })
}

fn under_live_copy(mut queue: Vec<String>, live: Option<&str>, cards: &[GameCard], identities: &HashMap<String, String>) -> Vec<String> {
    let Some(live) = live else { return queue };
    let Some(group) = crate::library::build_groups(cards, identities).into_iter().find(|g| g.members.iter().any(|m| m == live)) else { return queue };
    for appid in &mut queue {
        if group.members.contains(appid) {
            *appid = live.to_string();
        }
    }
    let mut seen = HashSet::new();
    queue.retain(|a| seen.insert(a.clone()));
    queue
}

fn keep_plan_of_queued_copy(games: &mut [ViewGame], live: Option<&str>, cards: &[GameCard], identities: &HashMap<String, String>) {
    let Some(live) = live else { return };
    let Some(group) = crate::library::build_groups(cards, identities).into_iter().find(|g| g.members.iter().any(|m| m == live)) else { return };
    let copies = || games.iter().filter(|g| group.members.contains(&g.appid));
    let (lane, due) = (copies().find_map(|g| g.pinned_lane), copies().find_map(|g| g.due));
    if let Some(game) = games.iter_mut().find(|g| g.appid == live) {
        game.pinned_lane = game.pinned_lane.or(lane);
        game.due = game.due.or(due);
    }
}

pub fn queue_as_shown(conn: &Connection, data_dir: &Path, prefs: &mut Prefs, appid: &str) -> Result<()> {
    if crate::live::read_state(conn)?.live.is_none_or(|l| l.appid != appid) {
        return Ok(());
    }
    let cards = views::compute_games(conn, data_dir, repo::linked_steam_id(conn)?.as_deref(), &repo::load_sessions(conn)?, prefs)?;
    prefs.selected = under_live_copy(std::mem::take(&mut prefs.selected), Some(appid), &cards, &repo::load_identities(conn)?);
    Ok(())
}

pub fn edit_copies(conn: &Connection, data_dir: &Path, prefs: &Prefs, appid: &str, holds: impl Fn(&Prefs, &str) -> bool) -> Result<(String, Vec<String>)> {
    let mut copies = vec![appid.to_string()];
    if crate::live::read_state(conn)?.live.is_some_and(|l| l.appid == appid) {
        let cards = views::compute_games(conn, data_dir, repo::linked_steam_id(conn)?.as_deref(), &repo::load_sessions(conn)?, prefs)?;
        if let Some(group) = crate::library::build_groups(&cards, &repo::load_identities(conn)?).into_iter().find(|g| g.members.iter().any(|m| m == appid)) {
            let mut others: Vec<String> = group.members.into_iter().filter(|m| m != appid).collect();
            others.sort_by_key(|m| prefs.selected.iter().position(|s| s == m).unwrap_or(usize::MAX));
            copies.extend(others);
        }
    }
    let target = copies.iter().find(|c| holds(prefs, c)).or_else(|| copies.iter().find(|c| prefs.selected.contains(c))).unwrap_or(&copies[0]).clone();
    copies.retain(|c| *c != target);
    Ok((target, copies))
}

/// Hours a week over the four weeks before today, all games.
fn recent_hours_per_week(day_hours: &BTreeMap<NaiveDate, f64>, today: NaiveDate) -> f64 {
    let from = today - chrono::Duration::days(27);
    day_hours.range(from..=today).map(|(_, h)| h).sum::<f64>() / 4.0
}

/// The goals the person made (stored ones only; an old Finish by date is not a goal here), each with its
/// own sessions across every store copy of the game.
#[allow(clippy::too_many_arguments)]
fn goal_inputs(
    conn: &Connection,
    data_dir: &Path,
    cards: &[GameCard],
    sessions: &[SessionRow],
    prefs: &Prefs,
    queue: &[String],
    live: Option<&LiveIn>,
    tz: impl chrono::TimeZone,
) -> Result<Vec<moth_core::tonight_view::GoalIn>> {
    use moth_core::goal::{GameGoal, Length, Play};
    if prefs.game_goals.is_empty() {
        return Ok(Vec::new());
    }
    let hltb = repo::load_hltb_times(conn)?;
    let dlc = crate::finish_release::dlc_releases(data_dir);
    let groups = crate::library::build_groups(cards, &repo::load_identities(conn)?);
    let mut out = Vec::new();
    for (appid, body) in &prefs.game_goals {
        let Some(goal) = GameGoal::from_body(body) else { continue };
        let Some(card) = cards.iter().find(|c| c.appid == *appid && c.ownership != "wishlist") else { continue };
        let members: Vec<&str> = groups.iter().find(|g| g.members.contains(appid)).map_or(vec![appid.as_str()], |g| g.members.iter().map(String::as_str).collect());
        let est = members.iter().filter_map(|m| hltb.get(*m)).find(|e| e.main.is_some()).or_else(|| hltb.get(members[0]));
        let length_hours = est.and_then(|e| match goal.length {
            Length::Main => e.main,
            Length::Extras => e.extra,
            Length::Complete => e.full,
        });
        let plays = sessions
            .iter()
            .filter(|s| members.contains(&s.appid.as_str()))
            .map(|s| Play { day: crate::dateutil::parse_dt(&s.start).with_timezone(&tz).date_naive(), hours: s.minutes.unwrap_or(0.0) / 60.0 })
            .collect();
        let release_name = prefs.plan_due_release.get(appid).and_then(|r| cards.iter().find(|c| c.appid == *r).map(|c| c.name.clone()).or_else(|| dlc.iter().find(|d| d.appid == *r).map(|d| d.name.clone())));
        out.push(moth_core::tonight_view::GoalIn {
            appid: appid.clone(),
            name: card.name.clone(),
            goal,
            target: prefs.plan_due.get(appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
            release_name,
            length_hours,
            plays,
            live_hours: live.filter(|l| members.contains(&l.appid.as_str())).map_or(0.0, |l| l.played_secs / 3600.0),
            first_in_queue: queue.first().is_some_and(|q| members.contains(&q.as_str())),
        });
    }
    Ok(out)
}

/// A game's name for a toast.
pub fn name_of(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

/// Loads prefs, applies one change, saves, and answers with the new view, the
/// toast `mutate` returns and an undo token (the pattern every typed mutation here uses).
pub fn change(
    state: &crate::commands::AppState,
    undo: &crate::undo::UndoStore,
    mutate: impl FnOnce(&Connection, &mut Prefs) -> Result<String, String>,
) -> Result<TonightChange, String> {
    change_if(state, undo, |c, p| mutate(c, p).map(Some))
}

/// Like `change`, but `mutate` may answer `None` for "nothing to do": then nothing is saved, no undo
/// is pushed, and the answer carries the current view with an empty toast and an empty undo token.
pub fn change_if(
    state: &crate::commands::AppState,
    undo: &crate::undo::UndoStore,
    mutate: impl FnOnce(&Connection, &mut Prefs) -> Result<Option<String>, String>,
) -> Result<TonightChange, String> {
    let mut conn = state.open()?;
    let done = crate::db::write_msg(&conn, |c| {
        let user = repo::current_user(c).map_err(|e| e.to_string())?;
        let mut prefs = repo::load_prefs(c, &user).map_err(|e| e.to_string())?;
        let before = prefs.clone();
        let Some(toast) = mutate(c, &mut prefs)? else { return Ok(None) };
        repo::save_prefs(c, &user, &prefs).map_err(|e| e.to_string())?;
        Ok(Some((user, before, prefs, toast)))
    })?;
    let Some((user, before, prefs, toast)) = done else {
        let view = build_view(&conn, &state.data_dir).map_err(|e| e.to_string())?;
        return Ok(TonightChange { view, toast: String::new(), undo: String::new() });
    };
    let entry = crate::undo::UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(prefs) };
    let (view, token) = crate::undo::push_then_build(&mut conn, undo, entry, |c| build_view(c, &state.data_dir).map_err(|e| e.to_string()))?;
    Ok(TonightChange { view, toast, undo: token })
}

/// The toast for adding `appid` to Up next: the usual one, plus a gentle note when the scan has
/// found installs and this game isn't one of them.
pub fn queue_add_toast(conn: &Connection, appid: &str) -> String {
    let name = name_of(conn, appid);
    let installed = crate::installed_store::load_installed(conn).unwrap_or_default();
    if installed.is_empty() || installed.contains_key(appid) {
        return moth_core::toasts::up_next_set(crate::repo::language(conn), &name, true);
    }
    moth_core::toasts::up_next_not_installed(crate::repo::language(conn), &name, store_of(appid))
}

pub fn queue_add(prefs: &mut Prefs, appid: &str) {
    if !prefs.selected.iter().any(|a| a == appid) {
        prefs.selected.push(appid.to_string());
    }
    prefs.set_aside.remove(appid);
    prefs.dropped.remove(appid);
    prefs.completed.remove(appid);
    prefs.finished_before_moth.retain(|a| a != appid);
}

pub fn set_flag(list: &mut Vec<String>, appid: &str, on: bool) {
    list.retain(|a| a != appid);
    if on {
        list.push(appid.to_string());
    }
}

pub fn clamp_goal(hours: f64) -> f64 {
    hours.round().clamp(tonight_view::GOAL_MIN_HOURS, tonight_view::GOAL_MAX_HOURS)
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PlayResult {
    /// A store or launcher was asked to start it, or Moth started it itself.
    pub launched: bool,
    /// Moth started the game's program itself and is recording from now (Phase 14).
    pub started: bool,
    pub timer: bool,
    /// Asked once before starting a program the person picked by hand; nothing started yet.
    pub confirm: Option<crate::launcher::StartConfirm>,
    /// Why Moth couldn't start it, in one sentence; nothing started, no timer.
    pub problem: Option<String>,
    /// A Windows game on Linux without umu-launcher: the card that says how to get it (Phase 14c).
    pub umu: Option<moth_core::proton::UmuHelp>,
    /// What the toast says when something started or a timer runs.
    pub message: String,
    pub status: views::LiveStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_game_back_clears_what_took_it_out_of_the_queue() {
        let mut p = Prefs::default();
        p.dropped.insert("1".into(), "2026-10-01".into());
        p.completed.insert("1".into(), "2026-10-01".into());
        queue_add(&mut p, "1");
        queue_add(&mut p, "1");
        assert_eq!(p.selected, ["1"]);
        assert!(p.dropped.is_empty() && p.completed.is_empty());
    }

    #[test]
    fn the_queue_toast_notes_a_game_that_is_not_installed_once_the_scan_has_found_any() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:2", "Celeste").unwrap();
        assert_eq!(queue_add_toast(&conn, "gog:2"), "Celeste added to the queue.");
        crate::installed_store::mark_manual(&conn, "1", None, "t").unwrap();
        assert_eq!(queue_add_toast(&conn, "1"), "Hades added to the queue.");
        assert_eq!(queue_add_toast(&conn, "gog:2"), "Celeste added to the queue. Not installed yet. Install it from GOG first.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn goal_steps_stay_within_two_and_eighty() {
        assert_eq!(clamp_goal(1.0), 2.0);
        assert_eq!(clamp_goal(99.0), 80.0);
        assert_eq!(clamp_goal(14.4), 14.0);
    }

    #[test]
    fn a_plan_preview_uses_the_asked_pace_and_lanes_and_saves_nothing() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let user = repo::current_user(&conn).unwrap();
        let before = repo::load_prefs(&conn, &user).unwrap();
        let p = preview_plan(&conn, &dir, 30.4, 3).unwrap();
        assert_eq!((p.weekly_hours, p.lanes), (30.0, 3));
        let wide = preview_plan(&conn, &dir, 500.0, 99).unwrap();
        assert_eq!((wide.weekly_hours, wide.lanes), (80.0, crate::prefs::MAX_PLAN_LANES as u32));
        let after = repo::load_prefs(&conn, &user).unwrap();
        assert_eq!((after.hours_per_week, after.plan_slots), (before.hours_per_week, before.plan_slots));
        assert_eq!(build_view(&conn, &dir).unwrap().plan.weekly_hours, before.hours_per_week);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn plan_counts_a_games_hours_across_its_store_copies_like_the_library_does() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        for (appid, start) in [("1145360", "2026-10-01T10:00:00+00:00"), ("gog:9", "2026-10-02T10:00:00+00:00")] {
            repo::append_session(&conn, &repo::NewSession { appid, start, end: start, minutes: 60.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
        }
        let input = tonight_input(&conn, &dir).unwrap();
        assert_eq!(input.games.iter().map(|g| g.played_hours).collect::<Vec<_>>(), [2.0, 2.0]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_queued_copy_of_the_live_game_is_planned_once_under_the_live_copy() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.selected = vec!["gog:9".into()];
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().queue, ["gog:9"]);
        crate::live::with_state(&conn, |s| s.start_timer("1145360", chrono::Utc::now(), "t".into())).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().queue, ["1145360"]);
        let mut edited = prefs.clone();
        queue_as_shown(&conn, &dir, &mut edited, "1145360").unwrap();
        assert_eq!(edited.selected, ["1145360"], "removing or moving the live row reaches the queued copy");
        prefs.selected = vec!["gog:9".into(), "1145360".into()];
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().queue, ["1145360"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_goal_takes_its_length_from_the_first_copy_that_has_one() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        let user = repo::current_user(&conn).unwrap();
        let cards = views::compute_games(&conn, &dir, repo::linked_steam_id(&conn).unwrap().as_deref(), &[], &repo::load_prefs(&conn, &user).unwrap()).unwrap();
        let group = crate::library::build_groups(&cards, &repo::load_identities(&conn).unwrap()).remove(0);
        let (primary, other) = (group.members[0].clone(), group.members[1].clone());
        conn.execute("INSERT INTO hltb_times (appid, main_hours) VALUES (?1, 22.0)", [&other]).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.game_goals.insert(primary, moth_core::goal::GameGoal { mode: moth_core::goal::Mode::FinishRun, length: moth_core::goal::Length::Main, start_day: chrono::Utc::now().date_naive() }.to_body());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().goals[0].length_hours, Some(22.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn view_builds_from_an_empty_database() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let v = build_view(&conn, &dir).unwrap();
        assert_eq!(v.picks.slots.len(), 4);
        assert!(v.now.game.is_none());
        assert_eq!(v.week.tiles.len(), 7);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_group_leaves_tonight_only_when_every_copy_is_a_not_game() {
        for (kinds, kept) in [(["game", "soundtrack"], 2), (["soundtrack", "dlc"], 0)] {
            let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
            crate::game_kinds::tests::mixed_group(&conn, kinds);
            let prefs = repo::load_prefs(&conn, &repo::current_user(&conn).unwrap()).unwrap();
            let cards = views::compute_games(&conn, &dir, None, &[], &prefs).unwrap();
            let (cards, _) = games_only(cards, vec![], &repo::load_identities(&conn).unwrap());
            assert_eq!(cards.len(), kept, "{kinds:?}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }
}
