use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

use crate::prefs::Prefs;
use crate::repo::{self, SessionRow};

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// The system zone itself, so each timestamp is bucketed by the offset in
/// force at that moment (DST-correct), not today's.
pub fn local_tz() -> chrono::Local {
    chrono::Local
}

/// A wall-clock time in the system zone, at the offset in force on that day.
pub fn local_stamp(local: chrono::NaiveDateTime) -> Result<chrono::DateTime<chrono::FixedOffset>, String> {
    moth_core::dateutil::resolve_local(local, |t| chrono::TimeZone::from_local_datetime(&chrono::Local, t).map(|d| d.fixed_offset()))
}

pub use moth_core::game_rows::{build_cards, estimate_game, group_played_hours, CardsInput, GameCard, OwnedEntry};

pub(crate) fn merged_owned(conn: &Connection, steam_id: Option<&str>) -> Result<HashMap<String, OwnedEntry>> {
    let mut out: HashMap<String, OwnedEntry> = repo::load_shared_only_games(conn)?
        .into_iter()
        .chain(repo::load_local_games(conn)?.into_iter().map(|(appid, name)| (appid, (name, 0))))
        .map(|(appid, (name, minutes))| (appid, OwnedEntry { name, playtime_minutes: minutes, installed_source: None, installed_folder: None, family_shared: false, imported_hours: 0.0 }))
        .collect();
    for bucket in repo::shown_buckets(conn, steam_id)? {
        let shared = repo::load_family_shared(conn, &bucket)?;
        for (appid, g) in repo::load_owned_games(conn, &bucket)? {
            let family_shared = shared.contains(&appid);
            out.insert(appid, OwnedEntry { name: g.name, playtime_minutes: g.playtime_minutes, installed_source: None, installed_folder: None, family_shared, imported_hours: 0.0 });
        }
    }
    for (appid, row) in crate::installed_store::load_installed(conn)? {
        if let Some(entry) = out.get_mut(&appid) {
            entry.installed_folder = row.path.as_deref().map(moth_core::installed::folders::label);
            entry.installed_source = Some(row.source);
        }
    }
    let user = repo::current_user(conn)?;
    for (appid, hours) in crate::imported_hours::load_spreadsheet(conn, &user)? {
        if let Some(entry) = out.get_mut(&appid) {
            entry.imported_hours = hours;
        }
    }
    Ok(out)
}

pub fn compute_games(
    conn: &Connection,
    data_dir: &Path,
    steam_id: Option<&str>,
    all_sessions: &[SessionRow],
    prefs: &Prefs,
) -> Result<Vec<GameCard>> {
    compute_games_in(conn, data_dir, steam_id, all_sessions, prefs, today(), local_tz())
}

/// `compute_games` for a given today and zone: a "played day" is the day in `tz`, not the stored stamp's.
pub fn compute_games_in<Tz: chrono::TimeZone + Copy>(
    conn: &Connection,
    data_dir: &Path,
    steam_id: Option<&str>,
    all_sessions: &[SessionRow],
    prefs: &Prefs,
    today: NaiveDate,
    tz: Tz,
) -> Result<Vec<GameCard>> {
    let owned = merged_owned(conn, steam_id)?;
    let names: HashMap<String, String> = owned.iter().map(|(a, o)| (a.clone(), o.name.clone())).collect();
    let mut session_hours: HashMap<String, f64> = HashMap::new();
    let mut phone_hours: HashMap<String, f64> = HashMap::new();
    let mut session_counts: HashMap<String, usize> = HashMap::new();
    for s in all_sessions {
        *session_hours.entry(s.appid.clone()).or_insert(0.0) += s.minutes.unwrap_or(0.0) / 60.0;
        if moth_core::devices::is_phone_play(s.device.as_deref(), s.kind == repo::KIND_UNTRACKED) {
            *phone_hours.entry(s.appid.clone()).or_insert(0.0) += s.minutes.unwrap_or(0.0) / 60.0;
        }
        *session_counts.entry(s.appid.clone()).or_insert(0) += 1;
    }
    for (appid, hours) in crate::imported_hours::load_phone_baseline(conn, &repo::current_user(conn)?)? {
        *session_hours.entry(appid.clone()).or_insert(0.0) += hours;
        *phone_hours.entry(appid).or_insert(0.0) += hours;
    }
    let input = CardsInput {
        kinds: crate::game_kinds::states(conn, prefs, &names)?,
        hltb: repo::load_hltb_times(conn)?,
        achievements: crate::bridge::read_achievements(data_dir).unwrap_or_default(),
        genres: crate::bridge::read_genres(data_dir).unwrap_or_default(),
        release_dates: crate::bridge::read_release_dates(data_dir).unwrap_or_default(),
        sessions: all_sessions.iter().filter_map(|s| s.try_domain_in(&tz)).collect(),
        owned,
        session_hours,
        phone_hours,
        session_counts,
        lang: repo::language(conn),
    };
    Ok(build_cards(input, prefs, today, tz))
}

const WATCH_STALE_SECONDS: i64 = 45;

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LiveStatus {
    /// The watcher is polling (its heartbeat is fresh).
    pub alive: bool,
    pub open_sessions: Vec<LiveSession>,
    pub live: Option<LiveView>,
    /// A game a paired device is recording right now, when this device is not recording that game itself.
    pub elsewhere: Option<LiveElsewhere>,
    pub detection_paused_until: Option<String>,
}

/// A paired device's live game, as Tonight shows it on the other device.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LiveElsewhere {
    pub appid: String,
    pub name: String,
    pub start: String,
    /// The device's own name, such as "Mira's PC".
    pub device: String,
}

/// Stop and save's answer: the status, and the token that undoes it.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LiveStopped {
    #[serde(flatten)]
    #[cfg_attr(test, ts(flatten))]
    pub status: LiveStatus,
    pub undo: Option<String>,
}

/// The one live session, as Tonight, the header pill and the tray show it.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LiveView {
    pub appid: String,
    pub name: String,
    pub start: String,
    /// "detected", "launched" (Moth started it) or "timer".
    pub source: String,
    pub paused: bool,
    pub played_secs: f64,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LiveSession {
    pub appid: String,
    pub name: String,
    pub start: String,
}

/// A heartbeat counts when it reads as a time, is not older than the stale limit and is not from the future
/// (beyond a little clock skew).
fn watcher_alive(updated_at: &str, now: chrono::DateTime<chrono::Utc>) -> bool {
    let Some(at) = crate::dateutil::try_parse_dt(updated_at) else { return false };
    let age = (now - at.with_timezone(&chrono::Utc)).num_seconds();
    (-WATCHER_CLOCK_SKEW_SECONDS..=WATCH_STALE_SECONDS).contains(&age)
}

const WATCHER_CLOCK_SKEW_SECONDS: i64 = 30;

pub fn live_status(conn: &Connection, data_dir: &Path) -> Result<LiveStatus> {
    let alive = crate::bridge::read_watch_status(data_dir)?.is_some_and(|status| watcher_alive(&status.updated_at, chrono::Utc::now()));
    let state = crate::live::read_state(conn)?;
    let now = chrono::Utc::now();
    let live = state.live.as_ref().map(|l| -> Result<LiveView> {
        Ok(LiveView {
            appid: l.appid.clone(),
            name: repo::game_name(conn, &l.appid)?,
            start: l.start.to_rfc3339(),
            source: serde_json::to_value(l.source)?.as_str().unwrap_or_default().to_string(),
            paused: l.paused_at.is_some(),
            played_secs: l.played_secs(now),
        })
    });
    let live = live.transpose()?;
    let open_sessions = live.iter().map(|l| LiveSession { appid: l.appid.clone(), name: l.name.clone(), start: l.start.clone() }).collect();
    let elsewhere = crate::peer_live::elsewhere(live.as_ref().map(|l| l.appid.as_str())).map(|seen| {
        let device = crate::sync_peers::peer_names(conn).ok().and_then(|names| names.get(&seen.device).cloned()).unwrap_or_else(|| "another device".to_string());
        LiveElsewhere { appid: seen.live.appid, name: seen.live.name, start: seen.live.start, device }
    });
    Ok(LiveStatus {
        alive,
        open_sessions,
        live,
        elsewhere,
        detection_paused_until: state.detection_paused_until.filter(|u| *u > now).map(|u| u.to_rfc3339()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn owned(name: &str, minutes: i64) -> repo::OwnedGame {
        repo::OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None }
    }

    fn library_with_three_accounts() -> Connection {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        for (account, appid, name, minutes) in [("7656", "10", "Steam Game", 60), ("itch:4242", "itch:1", "Itch Game", 0), ("xbox:2533", "xbox:1001", "Xbox Game", 600)] {
            let games = [(appid.to_string(), owned(name, minutes))].into();
            repo::replace_owned_games(&conn, account, &games).unwrap();
        }
        conn
    }

    #[test]
    fn merged_owned_includes_every_connected_account_and_only_those() {
        let conn = library_with_three_accounts();
        let ids = |conn: &Connection| {
            let mut ids: Vec<String> = merged_owned(conn, Some("7656")).unwrap().into_keys().collect();
            ids.sort();
            ids
        };
        assert_eq!(ids(&conn), ["10"], "rows of an account that was never linked are not shown");
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Itch, "4242").unwrap();
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        assert_eq!(ids(&conn), ["10", "itch:1", "xbox:1001"]);
        let merged = merged_owned(&conn, Some("7656")).unwrap();
        assert_eq!((merged["xbox:1001"].playtime_minutes, merged["itch:1"].playtime_minutes), (600, 0));
        crate::key_connector::disconnect(std::path::Path::new("/nonexistent-moth-test"), &conn, moth_core::stores::Store::Itch).unwrap();
        assert_eq!(ids(&conn), ["10", "xbox:1001"], "disconnecting hides the library but deletes no row");
        assert_eq!(repo::load_owned_games(&conn, "itch:4242").unwrap().len(), 1);
        assert_eq!(merged_owned(&conn, None).unwrap().len(), 1, "Xbox alone, with no Steam account");
    }

    #[test]
    fn a_game_the_scan_found_is_installed_with_its_source_and_others_are_not() {
        let conn = library_with_three_accounts();
        crate::installed_store::mark_manual(&conn, "10", Some("/g"), "t").unwrap();
        let merged = merged_owned(&conn, Some("7656")).unwrap();
        assert_eq!(merged["10"].installed_source.as_deref(), Some("manual"));
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        assert_eq!(merged_owned(&conn, Some("7656")).unwrap()["xbox:1001"].installed_source, None);
    }

    #[test]
    fn imported_hours_still_never_stack_on_a_key_stores_total() {
        let conn = library_with_three_accounts();
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Itch, "4242").unwrap();
        let user = repo::current_user(&conn).unwrap();
        for appid in ["xbox:1001", "itch:1"] {
            crate::imported_hours::upsert(&conn, &user, &crate::imported_hours::ImportedRow { appid: appid.into(), hours: 5.0, ..Default::default() }).unwrap();
        }
        let merged = merged_owned(&conn, None).unwrap();
        let hours = |appid: &str| moth_core::data_io::played_hours(merged[appid].playtime_minutes, 1.0, merged[appid].imported_hours, 0.0);
        assert_eq!(hours("xbox:1001"), 10.0, "the store's 600 minutes replace Moth's 1h and the imported 5h");
        assert_eq!(hours("itch:1"), 6.0, "itch.io reports no hours, so Moth's 1h and the imported 5h add");
    }

    #[test]
    fn live_status_serializes_to_the_shape_the_header_pill_reads() {
        let status = LiveStatus {
            alive: true,
            open_sessions: vec![LiveSession { appid: "1030300".into(), name: "Hollow Knight: Silksong".into(), start: "2026-09-26T19:08:00+02:00".into() }],
            live: None,
            elsewhere: None,
            detection_paused_until: None,
        };
        let v = serde_json::to_value(status).unwrap();
        assert_eq!(v["alive"], true);
        assert_eq!(v["open_sessions"], json!([{"appid": "1030300", "name": "Hollow Knight: Silksong", "start": "2026-09-26T19:08:00+02:00"}]));
    }

    fn night_owl_cards(tz: chrono::FixedOffset) -> Vec<GameCard> {
        let dir = std::env::temp_dir().join(format!("moth-views-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::replace_owned_games(&conn, "7656", &[("10".to_string(), owned("Night Game", 60))].into()).unwrap();
        let new = repo::NewSession { appid: "10", start: "2026-10-17T02:00:00+00:00", end: "2026-10-17T03:00:00+00:00", minutes: 60.0, source: Some("watcher"), edited: false, kind: repo::KIND_AUTO, device: None };
        repo::append_session(&conn, &new).unwrap();
        let mut prefs = repo::load_prefs(&conn, &repo::current_user(&conn).unwrap()).unwrap();
        prefs.set_aside.insert("10".into(), "2026-10-16".into());
        let rows = repo::load_sessions(&conn).unwrap();
        let today = crate::dateutil::parse_date("2026-10-16");
        let cards = compute_games_in(&conn, &dir, Some("7656"), &rows, &prefs, today, tz).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        cards
    }

    #[test]
    fn a_game_played_at_9pm_in_utc_minus_5_and_set_aside_that_night_is_set_aside() {
        let cards = night_owl_cards(chrono::FixedOffset::west_opt(5 * 3600).unwrap());
        assert_eq!(cards[0].last_played.as_deref(), Some("2026-10-16"), "the evening it was played, not the UTC day");
        assert!(cards[0].set_aside);
        assert_eq!(cards[0].state, "stalled");
    }

    #[test]
    fn the_same_session_read_in_utc_is_a_day_later_which_is_why_the_zone_matters() {
        let cards = night_owl_cards(chrono::FixedOffset::east_opt(0).unwrap());
        assert_eq!(cards[0].last_played.as_deref(), Some("2026-10-17"));
        assert!(!cards[0].set_aside);
    }


    #[test]
    fn a_heartbeat_that_is_unreadable_old_or_from_the_future_is_not_alive() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-17T12:00:00+00:00").unwrap().with_timezone(&chrono::Utc);
        assert!(watcher_alive("2026-10-17T11:59:59+00:00", now));
        assert!(watcher_alive("2026-10-17T13:59:50+02:00", now), "another offset, same instant");
        assert!(!watcher_alive("yesterday", now));
        assert!(!watcher_alive("", now));
        assert!(!watcher_alive("2026-10-17T11:00:00+00:00", now));
        assert!(!watcher_alive("2026-10-17T12:10:00+00:00", now), "a future time is not a live watcher");
    }

    #[test]
    fn a_device_with_only_shared_games_lists_them_and_an_owned_game_keeps_its_own_name_and_minutes() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO shared_games (appid, name) VALUES ('10', 'From Peer'), ('20', 'Twenty')", []).unwrap();
        let merged = merged_owned(&conn, None).unwrap();
        assert_eq!(merged["20"].name, "Twenty");
        assert_eq!(merged["20"].playtime_minutes, 0);
        repo::replace_owned_games(&conn, "7656", &[("10".to_string(), owned("Mine", 60))].into()).unwrap();
        let merged = merged_owned(&conn, Some("7656")).unwrap();
        assert_eq!((merged["10"].name.as_str(), merged["10"].playtime_minutes), ("Mine", 60));
        assert!(merged.contains_key("20"));
    }

    #[test]
    fn a_pc_and_a_phone_with_the_same_sessions_show_the_same_total_for_a_store_game_and_a_catalog_only_game() {
        let tz = chrono::FixedOffset::east_opt(0).unwrap();
        let today = crate::dateutil::parse_date("2026-10-20");
        let sessions = |conn: &Connection| {
            for (day, device) in [(1, "PC"), (2, "Phone"), (3, "Phone"), (4, "Phone"), (5, "Phone"), (6, "Phone")] {
                let (start, end) = (format!("2026-10-1{day}T10:00:00+00:00"), format!("2026-10-1{day}T10:06:00+00:00"));
                let minutes = 6.0;
                let new = repo::NewSession { appid: "1973530", start: &start, end: &end, minutes, source: Some("android_usage"), edited: false, kind: repo::KIND_AUTO, device: Some(device) };
                repo::append_session(conn, &new).unwrap();
            }
        };
        let totals = |conn: &Connection, dir: &std::path::Path, account: Option<&str>| {
            let prefs = repo::load_prefs(conn, &repo::current_user(conn).unwrap()).unwrap();
            let rows = repo::load_sessions(conn).unwrap();
            let cards = compute_games_in(conn, dir, account, &rows, &prefs, today, tz).unwrap();
            cards.iter().map(|c| (c.appid.clone(), (c.played_hours * 60.0).round() as i64)).collect::<std::collections::BTreeMap<_, _>>()
        };
        let dir = std::env::temp_dir().join(format!("moth-views-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let pc = crate::db::open(&dir.join("pc.sqlite3")).unwrap();
        repo::replace_owned_games(&pc, "7656", &[("1973530".to_string(), owned("Limbus Company", 102))].into()).unwrap();
        sessions(&pc);
        let phone = crate::db::open(&dir.join("phone.sqlite3")).unwrap();
        for (appid, name, minutes) in pc.prepare("SELECT appid, name, minutes FROM shared_games").unwrap().query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).unwrap().map(Result::unwrap) {
            phone.execute("INSERT INTO shared_games (appid, name, minutes) VALUES (?1, ?2, ?3)", rusqlite::params![appid, name, minutes]).unwrap();
        }
        sessions(&phone);
        let on_pc = totals(&pc, &dir, Some("7656"));
        let on_phone = totals(&phone, &dir, None);
        assert_eq!(on_pc, on_phone, "the same sessions give the same total on both devices");
        assert_eq!(on_pc["1973530"], 102 + 30, "the store's lifetime hours plus the phone's recorded play; a PC session the store already counted is not added twice");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_phones_before_moth_baseline_counts_once_for_a_store_game_and_a_catalog_only_game() {
        let tz = chrono::FixedOffset::east_opt(0).unwrap();
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let user = repo::current_user(&conn).unwrap();
        repo::replace_owned_games(&conn, "7656", &[("1973530".to_string(), owned("Limbus Company", 120))].into()).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:hbr', 'Heaven Burns Red')", []).unwrap();
        for (appid, start, end) in [("1973530", "2026-10-11T10:00:00+00:00", "2026-10-11T11:00:00+00:00"), ("local:hbr", "2026-10-12T10:00:00+00:00", "2026-10-12T11:00:00+00:00")] {
            repo::append_session(&conn, &repo::NewSession { appid, start, end, minutes: 60.0, source: Some("android_usage"), edited: false, kind: repo::KIND_AUTO, device: Some("Phone") }).unwrap();
            crate::imported_hours::upsert(&conn, &user, &crate::imported_hours::ImportedRow { appid: appid.into(), hours: 20.0, source: crate::imported_hours::PHONE_SOURCE.into(), imported_at: "2026-11-06".into() }).unwrap();
        }
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        let rows = repo::load_sessions(&conn).unwrap();
        let dir = std::env::temp_dir();
        let cards = compute_games_in(&conn, &dir, Some("7656"), &rows, &prefs, crate::dateutil::parse_date("2026-10-20"), tz).unwrap();
        let hours = |appid: &str| cards.iter().find(|c| c.appid == appid).map(|c| c.played_hours).unwrap();
        assert_eq!(hours("1973530"), 2.0 + 1.0 + 20.0, "store total, the recorded phone hour and the baseline");
        assert_eq!(hours("local:hbr"), 1.0 + 20.0, "recorded plus baseline, counted once");
    }
}
