use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use chrono::{NaiveDate, Timelike};
use rusqlite::Connection;
use serde::Serialize;

use moth_core::copies::CopyGroup;
use moth_core::library_ops;
use moth_core::glow::PullStatus;
use moth_core::stores::store_of;
use moth_core::tonight_view::{self, LiveIn, TonightInput, TonightView, ViewGame};
use moth_core::year_view::{self, OwnedSince};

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

struct SessionFacts {
    day_hours: BTreeMap<NaiveDate, f64>,
    day_games: BTreeMap<NaiveDate, Vec<(String, f64)>>,
    per_game: HashMap<String, (f64, u32)>,
    last_14: HashMap<String, f64>,
    played_today: HashSet<String>,
    total_hours: f64,
}

fn session_facts(sessions: &[SessionRow], row_of: &HashMap<String, String>, today: NaiveDate, tz: impl chrono::TimeZone) -> SessionFacts {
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
        let appid = row_of.get(&s.appid).unwrap_or(&s.appid);
        *f.day_hours.entry(day).or_default() += hours;
        *by_day_game.entry((day, appid.as_str())).or_default() += hours;
        let e = f.per_game.entry(appid.clone()).or_default();
        e.0 += hours;
        e.1 += 1;
        f.total_hours += hours;
        if day == today {
            f.played_today.insert(appid.clone());
        }
        if (today - day).num_days() < 14 {
            *f.last_14.entry(appid.clone()).or_default() += hours;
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
    owned: &'a HashMap<String, OwnedSince>,
}

struct Row<'a> {
    appid: String,
    members: Vec<&'a GameCard>,
}

fn plan_rows<'a>(cards: &'a [GameCard], groups: &[CopyGroup], queued: &[(usize, String)], live: Option<&str>) -> Vec<Row<'a>> {
    let by_id: HashMap<&str, &GameCard> = cards.iter().map(|c| (c.appid.as_str(), c)).collect();
    let group_of: HashMap<&str, usize> = groups.iter().enumerate().flat_map(|(i, g)| g.members.iter().map(move |m| (m.as_str(), i))).collect();
    let mut seen = HashSet::new();
    cards
        .iter()
        .filter_map(|c| group_of.get(c.appid.as_str()).copied())
        .filter(|g| seen.insert(*g))
        .map(|g| {
            let ids = &groups[g].members;
            let running = live.filter(|l| ids.iter().any(|m| m == l)).map(str::to_string);
            let appid = running.or_else(|| queued.iter().find(|(q, _)| *q == g).map(|(_, a)| a.clone())).unwrap_or_else(|| ids[0].clone());
            Row { appid, members: ids.iter().filter_map(|m| by_id.get(m.as_str()).copied()).collect() }
        })
        .collect()
}

fn view_game(row: &Row, ctx: &ViewCtx, queued: bool) -> ViewGame {
    let ViewCtx { prefs, facts, today, installs_known, owned } = *ctx;
    let members = &row.members;
    let primary = members[0];
    let own = members.iter().copied().find(|c| c.appid == row.appid).unwrap_or(primary);
    let ids: Vec<String> = members.iter().map(|c| c.appid.clone()).collect();
    let wishlist = primary.ownership == "wishlist";
    let status = if members.iter().any(|c| c.dropped) {
        PullStatus::Dropped
    } else if members.iter().any(|c| c.completed_at.is_some()) {
        PullStatus::Finished
    } else if moth_core::world::group_set_aside(members) {
        PullStatus::SetAside
    } else {
        PullStatus::Other
    };
    let endless = members.iter().any(|c| c.endless);
    let playing = status == PullStatus::Other && members.iter().any(|c| c.state == "playing");
    let (played_hours, estimate) = moth_core::world::merged_progress(members);
    let per = facts.per_game.get(&row.appid).copied();
    ViewGame {
        appid: row.appid.clone(),
        name: primary.name.clone(),
        store: store_of(&row.appid).to_string(),
        played_hours,
        session_count: members.iter().map(|c| c.session_count as u32).sum(),
        endless,
        wishlist,
        stores: if wishlist { vec![store_of(&row.appid).to_string()] } else { Vec::new() },
        wishlist_added: prefs.wishlist_added.get(&row.appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
        estimate,
        days_quiet: moth_core::world::days_quiet(members, today),
        hours_last_14_days: facts.last_14.get(&row.appid).copied().unwrap_or(0.0),
        status,
        usual_session_hours: per.filter(|(_, n)| *n > 0).map(|(h, n)| h / n as f64),
        played_today: facts.played_today.contains(&row.appid),
        release_in_days: own.release_status.days_until,
        hltb_main: moth_core::world::lengths_of(members)[0],
        has_alert: members.iter().any(|c| c.wishlist_alert),
        pinned_lane: library_ops::pin_of(prefs, &ids),
        due: library_ops::due_of(prefs, &ids),
        installed: installs_known.then(|| members.iter().any(|c| c.installed)),
        hidden: members.iter().any(|c| c.hidden),
        playing,
        owned_since: members.iter().filter_map(|c| owned.get(&c.appid).copied()).min_by_key(|o| (o.date, !o.before)),
        pick_candidate: !wishlist && !members.iter().any(|c| c.hidden) && (queued || playing || endless),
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

fn owned_by_copy(conn: &Connection) -> Result<HashMap<String, OwnedSince>> {
    let mut out = HashMap::new();
    let decisions = crate::arrivals::load_decisions(conn)?;
    for account in repo::current_shown_buckets(conn)? {
        let first_seen = repo::first_seen_days(conn, &account)?;
        out.extend(year_view::owned_since(first_seen.iter().map(|(appid, at)| (appid.as_str(), *at)), &decisions));
    }
    Ok(out)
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

    let groups = crate::library::build_groups(&cards, &identities);
    let queued_games = moth_core::world::queued_games(&prefs.selected, &groups, &cards);
    let rows = plan_rows(&cards, &groups, &queued_games, live.as_ref().map(|l| l.appid.as_str()));
    let row_of: HashMap<String, String> = rows.iter().flat_map(|r| r.members.iter().map(|c| (c.appid.clone(), r.appid.clone()))).collect();
    let as_row = |appid: &str| row_of.get(appid).cloned().unwrap_or_else(|| appid.to_string());
    let queue: Vec<String> = queued_games.iter().map(|(_, a)| as_row(a)).collect();
    let queued: HashSet<&str> = queue.iter().map(String::as_str).collect();
    let facts = session_facts(&sessions, &row_of, today, tz);

    let last_played_appid = rows
        .iter()
        .filter(|r| r.members[0].ownership != "wishlist" && !r.members.iter().any(|c| c.hidden))
        .filter_map(|r| r.members.iter().filter_map(|c| c.last_played.as_ref()).max().map(|d| (d, &r.appid)))
        .max()
        .map(|(_, a)| a.clone());

    let owned = owned_by_copy(conn)?;
    let ctx = ViewCtx { prefs: &prefs, facts: &facts, today, installs_known: cards.iter().any(|c| c.installed), owned: &owned };
    let games: Vec<ViewGame> = rows.iter().map(|r| view_game(r, &ctx, queued.contains(r.appid.as_str()))).collect();

    let elsewhere_raw_appid = crate::peer_live::elsewhere(live.as_ref().map(|l| l.appid.as_str())).map(|e| e.live.appid);
    let elsewhere_appid = elsewhere_raw_appid.as_deref().map(as_row);
    let name_of = |appid: &str| cards.iter().find(|c| c.appid == appid && c.ownership != "wishlist").map(|c| c.name.clone());
    let dlc = crate::dlc_releases::upcoming(data_dir, &name_of, &|id| all_ids.contains(id), today)?;
    let goals = goal_inputs(data_dir, &cards, &rows, &sessions, &prefs, &queue, live.as_ref(), chrono::Local);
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
        elsewhere_raw_appid,
        day_hours: facts.day_hours,
        day_games: facts.day_games,
        total_session_hours: facts.total_hours,
        session_count: sessions.len(),
        last_played_appid,
        reminders: prefs.plan_reminders.iter().map(|(day, a)| (day.clone(), as_row(a))).collect(),
        chosen_label: crate::times_up::chosen_label(data_dir, chrono::Local::now().naive_local()),
        goals,
        recent_hours_per_week,
    })
}

pub fn copy_groups(conn: &Connection, data_dir: &Path, prefs: &Prefs) -> Result<Vec<CopyGroup>> {
    let cards = views::compute_games(conn, data_dir, repo::linked_steam_id(conn)?.as_deref(), &repo::load_sessions(conn)?, prefs)?;
    Ok(crate::library::build_groups(&cards, &repo::load_identities(conn)?))
}

pub fn members_of(groups: &[CopyGroup], appid: &str) -> Vec<String> {
    groups.iter().find(|g| g.members.iter().any(|m| m == appid)).map_or_else(|| vec![appid.to_string()], |g| g.members.clone())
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
    data_dir: &Path,
    cards: &[GameCard],
    rows: &[Row],
    sessions: &[SessionRow],
    prefs: &Prefs,
    queue: &[String],
    live: Option<&LiveIn>,
    tz: impl chrono::TimeZone,
) -> Vec<moth_core::tonight_view::GoalIn> {
    use moth_core::goal::{GameGoal, Play};
    if prefs.game_goals.is_empty() {
        return Vec::new();
    }
    let dlc = crate::finish_release::dlc_releases(data_dir);
    let mut out = Vec::new();
    let mut holders: Vec<&String> = prefs.game_goals.keys().collect();
    holders.sort();
    let mut seen = HashSet::new();
    for holder in holders {
        let Some(row) = rows.iter().find(|r| r.members.iter().any(|c| c.appid == *holder)) else { continue };
        if row.members[0].ownership == "wishlist" || !seen.insert(row.appid.as_str()) {
            continue;
        }
        let members: Vec<String> = row.members.iter().map(|c| c.appid.clone()).collect();
        let Some(goal) = library_ops::held(&prefs.game_goals, &members).and_then(|b| GameGoal::from_body(b)) else { continue };
        let lengths = moth_core::world::goal_lengths(&row.members);
        let length_hours = moth_core::goal::saved_length_hours(lengths, goal.length);
        let goal = GameGoal { length: moth_core::goal::effective_length(lengths, goal.length), ..goal };
        let plays = sessions
            .iter()
            .filter(|s| members.contains(&s.appid))
            .map(|s| Play { day: crate::dateutil::parse_dt(&s.start).with_timezone(&tz).date_naive(), hours: s.minutes.unwrap_or(0.0) / 60.0 })
            .collect();
        let release_name = library_ops::held(&prefs.plan_due_release, &members).and_then(|r| cards.iter().find(|c| c.appid == *r).map(|c| c.name.clone()).or_else(|| dlc.iter().find(|d| d.appid == *r).map(|d| d.name.clone())));
        out.push(moth_core::tonight_view::GoalIn {
            appid: row.appid.clone(),
            name: row.members[0].name.clone(),
            goal,
            target: library_ops::due_of(prefs, &members),
            release_name,
            length_hours,
            plays,
            live_hours: live.filter(|l| members.contains(&l.appid)).map_or(0.0, |l| l.played_secs / 3600.0),
            first_in_queue: queue.first().is_some_and(|q| members.contains(q)),
        });
    }
    out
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
pub fn queue_add_toast(conn: &Connection, appid: &str, members: &[String]) -> String {
    let name = name_of(conn, appid);
    let installed = crate::installed_store::load_installed(conn).unwrap_or_default();
    if installed.is_empty() || members.iter().any(|m| installed.contains_key(m)) {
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
        assert_eq!(queue_add_toast(&conn, "gog:2", &["gog:2".into()]), "Celeste added to the queue.");
        crate::installed_store::mark_manual(&conn, "1", None, "t").unwrap();
        assert_eq!(queue_add_toast(&conn, "1", &["1".into()]), "Hades added to the queue.");
        assert_eq!(queue_add_toast(&conn, "gog:2", &["gog:2".into()]), "Celeste added to the queue. Not installed yet. Install it from GOG first.");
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
        assert_eq!(input.games.iter().map(|g| g.played_hours).collect::<Vec<_>>(), [2.0]);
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
        prefs.selected = vec!["gog:9".into(), "1145360".into()];
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().queue, ["1145360"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_queued_copies_are_one_row_merged_like_the_library() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        repo::insert_local_game(&conn, "local:other", "Other").unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        repo::append_session(&conn, &repo::NewSession { appid: "1145360", start: &now, end: &now, minutes: 60.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
        crate::installed_store::mark_manual(&conn, "1145360", None, "t").unwrap();
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.selected = vec!["gog:9".into(), "local:other".into(), "1145360".into()];
        prefs.manual_times.insert("1145360".into(), 30.0);
        prefs.plan_reminders.insert("2027-01-01".into(), "1145360".into());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let input = tonight_input(&conn, &dir).unwrap();
        assert_eq!(input.queue, ["gog:9", "local:other"]);
        assert_eq!(input.games.len(), 2);
        let row = input.games.iter().find(|g| g.appid == "gog:9").unwrap();
        assert_eq!((row.session_count, row.hours_last_14_days, row.played_today, row.days_quiet), (1, 1.0, true, Some(0)));
        assert_eq!((row.installed, row.hltb_main, row.pick_candidate), (Some(true), Some(30.0), true));
        assert_eq!(input.last_played_appid.as_deref(), Some("gog:9"));
        assert_eq!(input.reminders["2027-01-01"], "gog:9");
        assert_eq!(input.day_games.values().flatten().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["gog:9"]);
        prefs.dropped.insert("1145360".into(), "2026-10-01".into());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let input = tonight_input(&conn, &dir).unwrap();
        assert_eq!(input.queue, ["local:other"]);
        assert!(input.games.iter().any(|g| g.name == "Hades" && g.status == PullStatus::Dropped));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_goal_in_plan_uses_a_typed_main_story_time() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "local:solo", "Solo").unwrap();
        conn.execute("INSERT INTO hltb_times (appid, main_hours) VALUES ('local:solo', 22.0)", []).unwrap();
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.manual_times.insert("local:solo".into(), 7.0);
        prefs.game_goals.insert("local:solo".into(), moth_core::goal::GameGoal { mode: moth_core::goal::Mode::FinishRun, length: moth_core::goal::Length::Main, start_day: chrono::Utc::now().date_naive() }.to_body());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().goals[0].length_hours, Some(7.0));
        conn.execute("UPDATE hltb_times SET main_extra_hours = 31.0 WHERE appid = 'local:solo'", []).unwrap();
        prefs.game_goals.insert("local:solo".into(), moth_core::goal::GameGoal { mode: moth_core::goal::Mode::FinishRun, length: moth_core::goal::Length::Extras, start_day: chrono::Utc::now().date_naive() }.to_body());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(tonight_input(&conn, &dir).unwrap().goals[0].length_hours, Some(31.0));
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
    fn plan_reads_a_pin_date_and_goal_from_any_copy_of_a_queued_game() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        let members = members_of(&copy_groups(&conn, &dir, &prefs).unwrap(), "gog:9");
        let (primary, other) = (members[0].clone(), members[1].clone());
        for (queued, holder) in [(&other, &primary), (&primary, &other)] {
            prefs.selected = vec![queued.clone()];
            prefs.plan_pins = [(holder.clone(), 1)].into();
            prefs.plan_due = [(holder.clone(), "2027-01-05".to_string())].into();
            prefs.plan_due_release = [(holder.clone(), primary.clone())].into();
            prefs.game_goals = [(holder.clone(), moth_core::goal::GameGoal { mode: moth_core::goal::Mode::FinishRun, length: moth_core::goal::Length::Main, start_day: chrono::Utc::now().date_naive() }.to_body())].into();
            repo::save_prefs(&conn, &user, &prefs).unwrap();
            let input = tonight_input(&conn, &dir).unwrap();
            let row = input.games.iter().find(|g| g.appid == *queued).unwrap();
            assert_eq!((row.pinned_lane, row.due), (Some(1), NaiveDate::from_ymd_opt(2027, 1, 5)));
            assert_eq!(input.goals.len(), 1);
            assert_eq!((&input.goals[0].appid, input.goals[0].target, input.goals[0].release_name.is_some()), (queued, row.due, true));
        }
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
    fn owned_since_is_the_first_sync_that_listed_the_game_and_the_first_sync_is_a_baseline() {
        let dir = std::env::temp_dir().join(format!("moth-tonight-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        for (at, ids) in [("2026-03-03", vec!["1"]), ("2026-05-20", vec!["1", "2"]), ("2026-06-09", vec!["1", "2"])] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, 0)", [at]).unwrap();
            for id in ids {
                conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, ?2, 0)", [at, id]).unwrap();
            }
        }
        let owned = owned_by_copy(&conn).unwrap();
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert_eq!(owned["1"], OwnedSince { date: day(3, 3), before: true });
        assert_eq!(owned["2"], OwnedSince { date: day(5, 20), before: false });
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
