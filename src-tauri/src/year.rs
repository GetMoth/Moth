//! Loads what the Year screen needs and hands it to `moth_core::year_view`.
//! Session times are converted one by one with the system zone, so a session
//! lands on the local day and hour that were in force when it happened.

use crate::ipc::IpcResult;
use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use chrono::{Local, NaiveDate, NaiveDateTime};
use rusqlite::Connection;
use tauri::State;

use moth_core::stores::store_of;
use moth_core::devices::store_default_device;
use moth_core::placement::{self, DeltaStatus};
use moth_core::year_view::{self, Acquired, LiveSession, UntrackedIn, UntrackedState, YearGame, YearInput, YearQuery, YearSession, YearView};

use crate::commands::AppState;
use crate::library::World;
use crate::repo::{self, SessionRow};

fn local_time(stamp: &str) -> NaiveDateTime {
    crate::dateutil::parse_dt(stamp).with_timezone(&Local).naive_local()
}

fn primary_of(world: &World, appid: &str) -> String {
    world.group_of(appid).map_or_else(|| appid.to_string(), |g| g.primary.clone())
}

fn year_session(world: &World, row: &SessionRow) -> YearSession {
    let appid = primary_of(world, &row.appid);
    let device = row.device.clone().unwrap_or_else(|| store_default_device(store_of(&row.appid)).to_string());
    YearSession {
        id: row.id,
        appid,
        start: local_time(&row.start),
        end: row.end.as_deref().map(local_time),
        minutes: row.minutes.unwrap_or(0.0),
        kind: row.kind.clone(),
        source: row.source.clone(),
        device,
        store: store_of(&row.appid).to_string(),
        edited: row.edited,
        recovered: row.recovered,
        clock_off: row.clock_off.clone(),
    }
}

fn finished_on(members: &[&crate::views::GameCard]) -> Option<NaiveDate> {
    members.iter().filter_map(|c| c.completed_at.as_deref()).filter_map(|d| NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok()).min()
}

fn release_year(world: &World, members: &[String]) -> Option<i32> {
    members.iter().filter_map(|a| world.release.get(a)).find_map(|e| moth_core::planner::parse_steam_release_date(&e.date)).map(|d| chrono::Datelike::year(&d))
}

fn stores_of(members: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in members {
        let s = store_of(m).to_string();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

fn tags_of(members: &[&crate::views::GameCard]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in members.iter().flat_map(|c| c.derived_tags.iter().chain(&c.manual_tags)) {
        if t != "stalled" && !out.contains(t) {
            out.push(t.clone());
        }
    }
    out
}

pub(crate) fn year_games(world: &World, acquired: &HashMap<String, Acquired>) -> Vec<YearGame> {
    world
        .groups
        .iter()
        .filter_map(|g| {
            let members: Vec<_> = g.members.iter().filter_map(|a| world.card(a)).collect();
            let primary = world.card(&g.primary)?;
            (primary.ownership != "wishlist" && crate::library::group_counts(members.iter().copied())).then(|| {
                let finished_on = finished_on(&members);
                let (dropped, set_aside, endless) = (members.iter().any(|c| c.dropped), moth_core::world::group_set_aside(&members), members.iter().any(|c| c.endless));
                let lifetime_hours: f64 = crate::views::group_played_hours(&members);
                YearGame {
                    appid: g.primary.clone(),
                    name: primary.name.clone(),
                    genres: primary.genres.clone(),
                    endless,
                    finished_on,
                    finished_before_moth: finished_on.is_some() && members.iter().any(|c| c.finished_before_moth),
                    set_aside,
                    dropped,
                    lifetime_hours,
                    hours_left: primary.prediction.as_ref().map(|p| p.left),
                    playing: finished_on.is_none() && !dropped && !set_aside && !endless && lifetime_hours > 0.0,
                    stores: stores_of(&g.members),
                    hltb_main: members.iter().find_map(|c| c.hltb_main),
                    release_year: release_year(world, &g.members),
                    acquired: year_view::combine_acquired(g.members.iter().filter_map(|m| acquired.get(m).copied())),
                    tags: tags_of(&members),
                }
            })
        })
        .collect()
}

/// Store-hours differences, pending and answered, on the games' primary copies.
fn untracked(conn: &Connection, world: &World) -> Result<Vec<UntrackedIn>> {
    Ok(crate::placement::delta_entries_in(conn, &world.sessions)?
        .into_iter()
        .filter(|e| world.counts_as_game(&e.delta.appid))
        .map(|e| UntrackedIn {
            id: e.delta.id(),
            group: placement::group_key(&e.delta.account, e.delta.from_at, e.delta.to_at),
            appid: primary_of(world, &e.delta.appid),
            store: e.delta.store.clone(),
            minutes: e.delta.minutes,
            from: e.delta.from_at,
            to: e.delta.to_at,
            state: match e.status {
                DeltaStatus::Pending => UntrackedState::Pending,
                DeltaStatus::Placed => UntrackedState::Placed(e.days.len()),
                DeltaStatus::NotPlay => UntrackedState::NotPlay,
            },
        })
        .collect())
}

/// The session being recorded now, so Year counts it before it is saved.
fn live_session(world: &World) -> Option<LiveSession> {
    let live = world.live.as_ref().filter(|l| world.counts_as_game(&l.appid))?;
    let store = store_of(&live.appid);
    Some(LiveSession {
        appid: primary_of(world, &live.appid),
        start: live.start.with_timezone(&Local).naive_local(),
        elapsed_minutes: live.played_secs(chrono::Utc::now()) / 60.0,
        device: store_default_device(store).to_string(),
        store: store.to_string(),
    })
}

fn acquired_by_copy(conn: &Connection) -> Result<HashMap<String, Acquired>> {
    let mut out = HashMap::new();
    let decisions = crate::arrivals::load_decisions(conn)?;
    for account in repo::current_shown_buckets(conn)? {
        out.extend(year_view::acquisitions(&repo::load_snapshots(conn, &account)?, &decisions));
    }
    Ok(out)
}

pub fn input(conn: &Connection, world: &World, query: YearQuery) -> Result<YearInput> {
    input_with(conn, world, query, true)
}

fn input_with(conn: &Connection, world: &World, query: YearQuery, with_untracked: bool) -> Result<YearInput> {
    let profile = repo::load_profile(conn)?;
    let mut counts: HashMap<&str, bool> = HashMap::new();
    Ok(YearInput {
        lang: repo::language(conn),
        today: world.today(),
        query,
        week_starts_sunday: world.prefs.week_start == "sunday",
        goals_on: world.toggles.get("goals_and_streaks").copied().unwrap_or(false),
        goal_hours: world.prefs.hours_per_week,
        display_name: profile.display_name.clone(),
        avatar_url: None,
        tracking_since: NaiveDate::parse_from_str(&profile.tracking_since, "%Y-%m-%d").ok(),
        sessions: world.sessions.iter().filter(|r| *counts.entry(&r.appid).or_insert_with(|| world.counts_as_game(&r.appid))).map(|r| year_session(world, r)).collect(),
        games: year_games(world, &acquired_by_copy(conn)?),
        untracked: if with_untracked { untracked(conn, world)? } else { Vec::new() },
        live: live_session(world),
    })
}

pub fn build_view(conn: &Connection, data_dir: &Path, query: YearQuery) -> Result<YearView> {
    let world = World::shared(conn, data_dir)?;
    let mut input = input(conn, &world, query)?;
    input.avatar_url = crate::avatar::url(data_dir);
    let mut view = year_view::build(&input);
    crate::rewind::annotate_year(conn, &world, input, &mut view)?;
    Ok(view)
}

pub fn build_nights(conn: &Connection, data_dir: &Path, week: i64) -> Result<year_view::NightsView> {
    let world = World::shared(conn, data_dir)?;
    Ok(year_view::build_nights(&input(conn, &world, YearQuery { week, ..YearQuery::default() })?))
}

/// Sessions Year left out because their times aren't real, by source.
pub fn undated_counts(conn: &Connection) -> Result<HashMap<String, usize>> {
    let mut out = HashMap::new();
    for s in repo::load_sessions(conn)?.iter().filter(|s| s.source.as_deref() == Some("imported")) {
        *out.entry("imported".to_string()).or_insert(0) += usize::from(s.minutes.is_some());
    }
    Ok(out)
}

#[tauri::command(async)]
pub fn get_year_view(state: State<AppState>, query: Option<YearQuery>) -> IpcResult<YearView> {
    let conn = state.open_read()?;
    Ok(build_view(&conn, &state.data_dir, query.unwrap_or_default()).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn get_nights_view(state: State<AppState>, week: Option<i64>) -> IpcResult<year_view::NightsView> {
    let conn = state.open_read()?;
    Ok(build_nights(&conn, &state.data_dir, week.unwrap_or(0)).map_err(|e| e.to_string())?)
}

pub fn build_day(conn: &Connection, data_dir: &Path, date: NaiveDate) -> Result<year_view::DayLog> {
    let world = World::shared(conn, data_dir)?;
    Ok(year_view::build_day(&input_with(conn, &world, YearQuery::default(), false)?, date))
}

/// One day's sessions (`YYYY-MM-DD`), for the sheet a Stats › Day by day dot opens.
#[tauri::command(async)]
pub fn get_day_sessions(state: State<AppState>, date: String) -> IpcResult<year_view::DayLog> {
    let day = NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(|_| moth_core::i18n::i18n_key("That day isn't a date Moth can read."))?;
    let conn = state.open_read()?;
    Ok(build_day(&conn, &state.data_dir, day).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-year-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    #[test]
    fn a_day_with_no_play_reads_as_an_empty_day() {
        let (dir, conn) = scratch();
        let day = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let log = build_day(&conn, &dir, day).unwrap();
        assert_eq!((log.date.as_str(), log.items.len()), ("2026-09-03", 0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_database_builds_the_year_view() {
        let (dir, conn) = scratch();
        let v = build_view(&conn, &dir, YearQuery::default()).unwrap();
        assert!(!v.window.has_data);
        assert_eq!(v.card.identity.name, "You");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_nights_slice_is_seven_days_ending_today() {
        let (dir, conn) = scratch();
        let nights = build_nights(&conn, &dir, 0).unwrap();
        let year = build_view(&conn, &dir, YearQuery::default()).unwrap();
        assert_eq!(nights.sessions.week.columns.len(), 7);
        assert_eq!(nights.sessions.week.columns[6].date, chrono::Local::now().date_naive().to_string());
        assert_eq!(nights.top.len(), year.sessions.week.palette.len());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_of_one_game_add_up_and_imported_rows_stay_out() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1145360", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:9", "Hades").unwrap();
        let now = chrono::Local::now();
        let at = |mins: i64| (now - chrono::Duration::minutes(mins)).to_rfc3339();
        let put = |appid: &str, start: String, source: &str| {
            let new = repo::NewSession { appid, start: &start, end: &start, minutes: 30.0, source: Some(source), edited: false, kind: repo::KIND_MANUAL, device: None };
            repo::append_session(&conn, &new).unwrap();
        };
        put("1145360", at(300), "manual");
        put("gog:9", at(200), "manual");
        put("1145360", at(100), "imported");
        let v = build_view(&conn, &dir, YearQuery::default()).unwrap();
        assert_eq!(v.card.stats[2].value, "1", "one game across both stores");
        assert_eq!(v.card.stats[1].value, "2", "the imported row has no real time");
        assert_eq!(undated_counts(&conn).unwrap()["imported"], 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn store_hours_show_as_untracked_rows_until_placed_then_as_info() {
        let (dir, conn) = scratch();
        let uuid = repo::current_user(&conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        let today = chrono::Local::now().date_naive();
        for (at, minutes) in [(today - chrono::Duration::days(6), 0), (today, 120)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, ?2)", rusqlite::params![at.to_string(), minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, '100', ?2)", rusqlite::params![at.to_string(), minutes]).unwrap();
        }
        let rows = build_view(&conn, &dir, YearQuery::default()).unwrap().sessions.untracked;
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].status, rows[0].action.as_deref()), (year_view::UntrackedStatus::Pending, Some("Choose the days")));
        let pending = crate::placement::Loaded::load(&conn).unwrap().pending();
        assert_eq!(rows[0].group, placement::group_key(&pending[0].account, pending[0].from_at, pending[0].to_at));

        let days = vec![moth_core::placement::PlacementDayInput { date: (today - chrono::Duration::days(3)).to_string(), start_time: "10:00".into(), minutes: 120 }];
        crate::placement::place(&conn, &pending[0].id(), days).unwrap();
        let rows = build_view(&conn, &dir, YearQuery::default()).unwrap().sessions.untracked;
        assert_eq!(rows.iter().map(|r| (r.status, r.action.is_none())).collect::<Vec<_>>(), [(year_view::UntrackedStatus::Placed, true)]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_soundtrack_copy_does_not_hide_its_game_but_a_group_of_only_not_games_stays_out() {
        for (kinds, counted) in [(["game", "soundtrack"], "1"), (["soundtrack", "dlc"], "0")] {
            let (dir, conn) = scratch();
            crate::game_kinds::tests::mixed_group(&conn, kinds);
            let start = (chrono::Local::now() - chrono::Duration::hours(3)).to_rfc3339();
            for appid in ["1145360", "gog:9"] {
                let new = repo::NewSession { appid, start: &start, end: &start, minutes: 30.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None };
                repo::append_session(&conn, &new).unwrap();
            }
            let v = build_view(&conn, &dir, YearQuery::default()).unwrap();
            assert_eq!(v.card.stats[2].value, counted, "{kinds:?}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }
}
