//! Loads everything the Library and the game card need from storage and hands
//! it to `moth-core`. The rules (status, search text, ranks, the card's
//! numbers and copy) and the builders over the loaded data live there
//! (`moth_core::world`); this module only gathers and groups.

use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, Local, Timelike, Utc};
use rusqlite::{Connection, OpenFlags};

use moth_core::game_card::SessionKind;
use moth_core::world::{FirstListing, LastRead, WorldData, WorldParts, WorldSession};

use crate::repo::{self, SessionRow};

pub use moth_core::world::{achievement_list, achievement_points, add_game_view, build_groups, card_sessions_page, card_view, group_counts, last_unlocked, library_shelves, library_view, log_session_view, store_mismatches, swap_view, up_next_toast};

/// `WorldData` plus the stored session rows it was built from, in the same order.
pub struct World {
    data: WorldData,
    pub sessions: Vec<SessionRow>,
    pub timer_starts: HashSet<String>,
}

impl Deref for World {
    type Target = WorldData;

    fn deref(&self) -> &WorldData {
        &self.data
    }
}

#[cfg(test)]
impl std::ops::DerefMut for World {
    fn deref_mut(&mut self) -> &mut WorldData {
        &mut self.data
    }
}

impl World {
    pub fn load(conn: &Connection, data_dir: &Path) -> Result<World> {
        let user = repo::current_user(conn)?;
        let steam_id = repo::linked_steam_id(conn)?;
        let sessions = repo::load_sessions(conn)?;
        let prefs = repo::load_prefs(conn, &user)?;
        let cards = crate::views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, &prefs)?;
        let identities = repo::load_identities(conn)?;
        let groups = build_groups(&cards, &identities);
        let timer_starts = repo::timer_starts(conn)?;
        let now: DateTime<Local> = Local::now();
        let toggles = repo::load_settings_toggles(conn, &user)?;
        let placements = if toggles.get("check_store_hours").copied().unwrap_or(false) { crate::placement::pending_and_left_out_in(conn, &sessions)? } else { Default::default() };
        let lang = repo::language(conn);
        let idle_minutes = if cfg!(target_os = "android") { None } else { repo::load_settings_values(conn, &user)?.get("idle_minutes").and_then(|m| m.parse().ok()) };
        let data = WorldData::new(WorldParts {
            lang,
            idle_minutes,
            live: crate::live::read_state(conn)?.live,
            now: now.naive_local(),
            now_utc: Utc::now(),
            toggles: toggles.clone(),
            release: crate::bridge::read_release_dates(data_dir)?,
            store_details: crate::bridge::read_store_details(data_dir)?,
            game_tags: crate::game_tags::read(data_dir).unwrap_or_default(),
            first_listings: first_listings(conn)?,
            last_reads: last_reads(conn)?,
            pending_placements: placements.0,
            left_out_minutes: placements.1,
            removed_play: removed_world_sessions(conn)?,
            date_moved: crate::finish_release::moved_notices(conn, data_dir, &user)?,
            dlc_releases: crate::finish_release::dlc_releases(data_dir),
            game_pass_leaving: crate::game_pass::load(data_dir),
            hltb_problem: crate::hltb_status::current_problem(data_dir),
            phone_paired: crate::phone_usage::mapped_packages(conn)?.into_values().collect(),
            sessions: sessions.iter().map(|s| world_session(s, Local, &timer_starts)).collect(),
            prefs,
            cards,
            groups,
        });
        Ok(World { data, sessions, timer_starts })
    }

    /// `load`, kept while nothing it reads has changed; see src-tauri/README.md, "Cached World".
    pub fn shared(conn: &Connection, data_dir: &Path) -> Result<Arc<World>> {
        let db = conn.path().filter(|p| !p.is_empty()).map(PathBuf::from);
        let (Some(db), Some(files), true) = (db, settled_files(data_dir), conn.is_autocommit()) else {
            return Ok(Arc::new(World::load(conn, data_dir)?));
        };
        let key = {
            let mut slot = WORLD_CACHE.lock().unwrap_or_else(|p| p.into_inner());
            match held_or_key(&mut slot, &db, data_dir, files) {
                Ok(Held::Hit(world)) => return Ok(world),
                Ok(Held::Miss(key)) => Some(key),
                Err(e) => {
                    log::warn!("world cache: could not read the database's change count, so the World is read fresh: {e}");
                    None
                }
            }
        };
        let world = Arc::new(World::load(conn, data_dir)?);
        if let (Some(key), Some(cached)) = (key, WORLD_CACHE.lock().unwrap_or_else(|p| p.into_inner()).as_mut().filter(|c| c.db == db)) {
            cached.held = Some((key, world.clone()));
        }
        Ok(world)
    }

    /// The sessions of these copies, in the order `sessions` holds them.
    pub fn sessions_of<'a>(&'a self, ids: &'a [String]) -> impl Iterator<Item = &'a SessionRow> {
        self.data.session_positions(ids).into_iter().map(|i| &self.sessions[i])
    }
}

struct CachedWorld {
    db: PathBuf,
    db_id: Option<(u64, u64)>,
    watch: Connection,
    held: Option<(WorldKey, Arc<World>)>,
}

#[derive(PartialEq)]
struct WorldKey {
    dir: PathBuf,
    data_version: i64,
    files: Vec<(std::ffi::OsString, SystemTime, u64)>,
    minute: i64,
}

static WORLD_CACHE: Mutex<Option<CachedWorld>> = Mutex::new(None);

enum Held {
    Hit(Arc<World>),
    Miss(WorldKey),
}

fn held_or_key(slot: &mut Option<CachedWorld>, db: &Path, dir: &Path, files: Vec<(std::ffi::OsString, SystemTime, u64)>) -> rusqlite::Result<Held> {
    let db_id = file_id(db);
    if slot.as_ref().is_none_or(|c| c.db != db || c.db_id != db_id) {
        *slot = None;
        let watch = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        *slot = Some(CachedWorld { db: db.to_path_buf(), db_id, watch, held: None });
    }
    let cached = slot.as_mut().expect("set above");
    let key = WorldKey { dir: dir.to_path_buf(), data_version: cached.watch.query_row("PRAGMA data_version", [], |r| r.get(0))?, files, minute: Local::now().naive_local().and_utc().timestamp() / 60 };
    Ok(match &cached.held {
        Some((held, world)) if *held == key => Held::Hit(world.clone()),
        _ => Held::Miss(key),
    })
}

const SETTLED: Duration = Duration::from_secs(2);

/// Drops the cached World and closes its read of the database file, before the file is deleted.
pub fn forget_shared() {
    *WORLD_CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Every file in the data folder but the database's own, by name, change time and size; `None` while one changed too lately to tell apart from a next change.
fn settled_files(dir: &Path) -> Option<Vec<(std::ffi::OsString, SystemTime, u64)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with("moth.sqlite3") || text == "watch_status.json" || text.starts_with(".watch_status.json.") {
            continue;
        }
        let meta = entry.metadata().ok()?;
        if !meta.is_file() {
            continue;
        }
        let at = meta.modified().ok()?;
        if at.elapsed().ok()? <= SETTLED {
            return None;
        }
        out.push((name, at, meta.len()));
    }
    out.sort();
    Some(out)
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn file_id(_path: &Path) -> Option<(u64, u64)> {
    None
}

fn world_session(s: &SessionRow, tz: impl chrono::TimeZone, timer_starts: &HashSet<String>) -> WorldSession {
    let start = crate::dateutil::parse_dt(&s.start).with_timezone(&tz);
    let kind = if s.kind != repo::KIND_AUTO || s.source.as_deref() == Some("manual") {
        SessionKind::Logged
    } else if timer_starts.contains(&s.start) {
        SessionKind::Timer
    } else {
        SessionKind::Recorded
    };
    WorldSession { id: s.id, appid: s.appid.clone(), edited: s.edited, recovered: s.recovered, clock_off: s.clock_off.clone(), minutes: s.minutes.unwrap_or(0.0), device: s.device.clone(), kind, day: start.date_naive(), hour: start.hour(), minute: start.minute() }
}

fn removed_world_sessions(conn: &Connection) -> Result<Vec<WorldSession>> {
    Ok(crate::placement::load_removed(conn, &Local)?
        .into_iter()
        .map(|s| {
            let start = s.start.with_timezone(&Local);
            WorldSession { id: 0, appid: s.appid, edited: false, recovered: false, clock_off: None, minutes: s.minutes, device: None, kind: SessionKind::Recorded, day: start.date_naive(), hour: start.hour(), minute: start.minute() }
        })
        .collect())
}

fn last_reads(conn: &Connection) -> Result<HashMap<String, LastRead>> {
    Ok(crate::placement::last_measured_reads(conn)?.into_iter().map(|(appid, (day, at))| (appid, LastRead { day, at: at.map(|t| t.with_timezone(&Local).naive_local()) })).collect())
}

fn first_listings(conn: &Connection) -> Result<HashMap<String, FirstListing>> {
    let mut out: HashMap<String, FirstListing> = HashMap::new();
    for bucket in repo::current_shown_buckets(conn)? {
        for first in repo::first_measured_listings(conn, &bucket)? {
            let at = first.read_at.map(|t| t.with_timezone(&Local).naive_local());
            let listing = FirstListing { day: first.day, at, minutes: first.minutes };
            if out.get(&first.appid).is_none_or(|held| listing.day < held.day) {
                out.insert(first.appid, listing);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_session_lands_on_the_day_of_the_zone_it_is_converted_with() {
        let row = |start: &str| SessionRow { id: 1, appid: "a".into(), start: start.into(), end: None, minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        let winter = row("2026-03-28T22:30:00+00:00");
        let (cet, cest) = (chrono::FixedOffset::east_opt(3600).unwrap(), chrono::FixedOffset::east_opt(7200).unwrap());
        assert_eq!(world_session(&winter, cet, &HashSet::new()).day, d(3, 28));
        assert_eq!(world_session(&winter, cest, &HashSet::new()).day, d(3, 29));
        assert_eq!(world_session(&winter, chrono::Local, &HashSet::new()).day, crate::dateutil::parse_dt(&winter.start).with_timezone(&chrono::Local).date_naive());
    }

    use super::*;
    use chrono::NaiveDate;
    use moth_core::status::Status;
    use moth_core::world::build_games;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-library-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    fn session(conn: &Connection, appid: &str, start: &str, minutes: f64) {
        let end = crate::dateutil::parse_dt(start) + chrono::Duration::seconds((minutes * 60.0) as i64);
        let new = repo::NewSession { appid, start, end: &end.to_rfc3339(), minutes, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: Some("Steam Deck") };
        repo::append_session(conn, &new).unwrap();
    }

    #[test]
    fn the_shared_world_is_kept_until_the_database_or_a_data_file_changes() {
        let (dir, conn) = scratch();
        let held = || (0..20).any(|_| Arc::ptr_eq(&World::shared(&conn, &dir).unwrap(), &World::shared(&conn, &dir).unwrap()));
        assert!(held(), "an unchanged database answers the same World");
        let other = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        other.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Alpha')", []).unwrap();
        assert!(World::shared(&conn, &dir).unwrap().card("local:a").is_some(), "a write on another connection is seen at once");
        let tags = dir.join(crate::game_tags::FILE);
        std::fs::write(&tags, r#"{"local:a": {"genres": ["Puzzle"]}}"#).unwrap();
        assert!(!held(), "a data file that just changed is read again every time");
        std::fs::File::options().write(true).open(&tags).unwrap().set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
        assert!(held());
        let (fresh_dir, fresh) = scratch();
        assert!(World::shared(&fresh, &fresh_dir).unwrap().card("local:a").is_none(), "another database never gets this one's World");
        let mut in_write = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let tx = in_write.transaction().unwrap();
        tx.execute("INSERT INTO local_games (appid, name) VALUES ('local:b', 'Beta')", []).unwrap();
        assert!(World::shared(&tx, &dir).unwrap().card("local:b").is_some(), "inside a write the World is read fresh");
        drop(tx);
        assert!(World::shared(&conn, &dir).unwrap().card("local:b").is_none(), "a write that rolled back leaves nothing behind");
        for d in [dir, fresh_dir] {
            std::fs::remove_dir_all(&d).ok();
        }
    }

    #[test]
    fn rewriting_watch_status_keeps_the_cached_world() {
        let (dir, conn) = scratch();
        let kept = (0..20).any(|i| {
            let before = World::shared(&conn, &dir).unwrap();
            std::fs::write(dir.join("watch_status.json"), format!(r#"{{"updated_at":"2026-12-17T22:00:{i:02}Z","pid":1,"open_sessions":[]}}"#)).unwrap();
            Arc::ptr_eq(&before, &World::shared(&conn, &dir).unwrap())
        });
        assert_eq!(settled_files(&dir), Some(vec![]));
        assert!(kept, "rewriting watch_status.json keeps the cached World");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_database_builds_both_views() {
        let (dir, conn) = scratch();
        let w = World::load(&conn, &dir).unwrap();
        let v = library_view(&w);
        assert_eq!((v.total, v.tiles.len()), (0, 0));
        assert!(card_view(&w, "nope").is_none());
        assert!(swap_view(&w).candidates.is_empty());
        assert!(log_session_view(&w).games.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_shelves_are_built_from_the_same_world_as_the_library() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1145360", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:9", "Hades").unwrap();
        repo::insert_local_game(&conn, "local:celeste", "Celeste").unwrap();
        let now = chrono::Local::now().fixed_offset();
        session(&conn, "1145360", &(now - chrono::Duration::days(1)).to_rfc3339(), 60.0);
        let w = World::load(&conn, &dir).unwrap();
        let shelves = library_shelves(&w);
        assert_eq!(shelves.all_count, library_view(&w).total);
        let recent = shelves.shelves.iter().find(|s| s.key == "recent").unwrap();
        assert_eq!(recent.covers.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Hades"], "two copies are one cover");
        assert!(shelves.shelves.iter().all(|s| !s.covers.is_empty()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_across_stores_are_one_game_with_summed_hours() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1145360", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:9", "Hades").unwrap();
        repo::insert_local_game(&conn, "local:celeste", "Celeste").unwrap();
        let now = chrono::Local::now().fixed_offset();
        session(&conn, "1145360", &(now - chrono::Duration::days(2)).to_rfc3339(), 120.0);
        session(&conn, "gog:9", &(now - chrono::Duration::days(1)).to_rfc3339(), 60.0);
        let w = World::load(&conn, &dir).unwrap();
        let v = library_view(&w);
        assert_eq!(v.total, 2);
        let hades = v.tiles.iter().find(|t| t.name == "Hades").unwrap();
        assert_eq!((hades.appid.as_str(), hades.copies, hades.stores.clone()), ("1145360", 2, vec!["Steam".to_string(), "GOG".to_string()]));
        assert_eq!(hades.played_hours, 3.0);
        let card = card_view(&w, "gog:9").unwrap();
        assert_eq!(card.appid, "1145360");
        assert_eq!(card.header.copies.unwrap().label, "2 copies · Steam, GOG");
        let sessions = card.sessions.unwrap();
        assert_eq!(sessions.count, 2);
        assert_eq!(sessions.recent[0].device, "Steam Deck");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_game_pass_copy_on_the_leaving_soon_list_says_when_it_leaves() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "Hades").unwrap();
        repo::insert_local_game(&conn, "xbox:2", "Celeste").unwrap();
        let today = chrono::Local::now().date_naive();
        let list = moth_core::game_pass::LeavingList { listed_on: today, titles: vec![moth_core::game_pass::LeavingTitle { product_id: "9NBLGGH4R315".into(), title: "Hades - Windows".into(), ends: vec![today + chrono::Duration::days(3)] }] };
        std::fs::write(dir.join("game_pass_leaving.json"), serde_json::json!({ "list": list }).to_string()).unwrap();
        let note = |appid: &str| card_view(&World::load(&conn, &dir).unwrap(), appid).unwrap().details.ownership_note.map(|n| n.text);
        assert_eq!(note("xbox:1"), None, "an owned copy: the list says nothing about it");
        let user = repo::current_user(&conn).unwrap();
        for appid in ["xbox:1", "xbox:2"] {
            conn.execute("INSERT INTO prefs_ownership (uuid, appid, kind) VALUES (?1, ?2, 'game_pass')", [user.as_str(), appid]).unwrap();
        }
        assert!(note("xbox:1").unwrap().starts_with("Leaves Game Pass on "));
        assert_eq!(note("xbox:2"), None, "not on the list");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_game_is_installed_when_any_copy_is_and_the_card_names_the_folder_not_the_path() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1145360", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:9", "Hades").unwrap();
        repo::insert_local_game(&conn, "local:celeste", "Celeste").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        assert!(library_view(&w).tiles.iter().all(|t| !t.installed), "nothing scanned yet");
        assert_eq!(card_view(&w, "1145360").unwrap().details.install_line.as_deref(), Some("Not installed"));
        crate::installed_store::mark_manual(&conn, "gog:9", Some("/home/mira/Games/Hades"), "t").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let v = library_view(&w);
        let tile = |n: &str| v.tiles.iter().find(|t| t.name == n).unwrap();
        assert_eq!((tile("Hades").installed, tile("Hades").installed_label.as_deref()), (true, Some("Installed · Added by hand")));
        assert!(!tile("Celeste").installed);
        assert_eq!(tile("Hades").ranks.suggested, 0, "the installed game is lifted above the one that is not");
        assert_eq!(v.installed.count, 1);
        let line = card_view(&w, "1145360").unwrap().details.install_line.unwrap();
        assert_eq!(line, "Installed · Added by hand · Hades");
        assert!(!line.contains("/home"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn adding_a_game_to_up_next_notes_when_it_is_not_installed_only_once_installs_are_known() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:2", "Celeste").unwrap();
        let toast = |conn: &Connection, id: &str, name: &str| up_next_toast(&World::load(conn, &dir).unwrap(), id, name);
        assert_eq!(toast(&conn, "1", "Hades"), "Hades added to the queue.", "nothing scanned: no note");
        crate::installed_store::mark_manual(&conn, "1", None, "t").unwrap();
        assert_eq!(toast(&conn, "1", "Hades"), "Hades added to the queue.");
        assert_eq!(toast(&conn, "gog:2", "Celeste"), "Celeste added to the queue. Not installed yet. Install it from GOG first.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_status_change_follows_every_copy_and_shows_in_both_views() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:1", "Hades").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        crate::library_ops::set_status(&mut prefs, &w.members("gog:1"), Status::Dropped, "2026-10-14");
        let user = repo::current_user(&conn).unwrap();
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let tile = library_view(&w).tiles.into_iter().next().unwrap();
        assert_eq!((tile.status, tile.glow.pull), (Status::Dropped, 0.0));
        assert_eq!(card_view(&w, "1").unwrap().header.status_label, "Dropped");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_finish_from_before_moth_still_reads_finished_everywhere_but_the_year_input_flags_it() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "gog:1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let user = repo::current_user(&conn).unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        for id in ["gog:1", "2"] {
            crate::library_ops::set_status(&mut prefs, &w.members(id), Status::Finished, "2026-10-14");
        }
        crate::library_ops::set_finished_before_moth(&mut prefs, &w.members("gog:1"), true);
        repo::save_prefs(&conn, &user, &prefs).unwrap();

        let w = World::load(&conn, &dir).unwrap();
        let (hades, celeste) = (card_view(&w, "1").unwrap(), card_view(&w, "2").unwrap());
        assert_eq!((hades.header.status, hades.actions.finished_before_moth), (Status::Finished, Some(true)));
        assert_eq!((celeste.header.status, celeste.actions.finished_before_moth), (Status::Finished, Some(false)));
        assert!(library_view(&w).tiles.iter().all(|t| t.status == Status::Finished));
        let years = crate::year::year_games(&w, &std::collections::HashMap::new());
        let flagged: Vec<(&str, bool)> = years.iter().map(|g| (g.name.as_str(), g.finished_before_moth)).collect();
        assert_eq!(flagged.len(), 2);
        assert!(flagged.contains(&("Hades", true)) && flagged.contains(&("Celeste", false)));

        let mut prefs = w.prefs.clone();
        crate::library_ops::set_status(&mut prefs, &w.members("1"), Status::Playing, "2026-10-15");
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let w = World::load(&conn, &dir).unwrap();
        assert_eq!(card_view(&w, "1").unwrap().actions.finished_before_moth, None);
        assert!(w.prefs.finished_before_moth.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn up_next_orders_games_and_skips_ones_that_cannot_be_shown() {
        let (dir, conn) = scratch();
        for (id, name) in [("1", "A"), ("2", "B"), ("3", "C")] {
            repo::insert_local_game(&conn, id, name).unwrap();
        }
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.selected = vec!["3".into(), "2".into(), "1".into()];
        prefs.dropped.insert("2".into(), "2026-10-01".into());
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let v = library_view(&World::load(&conn, &dir).unwrap());
        let pos = |n: &str| v.tiles.iter().find(|t| t.name == n).unwrap().up_next;
        assert_eq!((pos("C"), pos("B"), pos("A")), (Some(1), None, Some(2)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_store_hours_check_covers_every_store_that_reports_playtime() {
        let (dir, conn) = scratch();
        for (id, name) in [("1", "A"), ("xbox:1", "B"), ("gog:1", "C"), ("itch:1", "D")] {
            repo::insert_local_game(&conn, id, name).unwrap();
        }
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 600;
        }
        w.first_listings = HashMap::from([("other".to_string(), FirstListing { day: d(1, 1), at: None, minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        let stores: Vec<String> = w.cards.iter().filter(|c| !store_mismatches(&w, &w.members(&c.appid)).is_empty()).map(|c| c.appid.clone()).collect();
        assert_eq!(stores, vec!["1", "xbox:1"]);
        let m = &store_mismatches(&w, &w.members("xbox:1"))[0];
        assert_eq!((m.store.as_str(), m.store_hours), ("Xbox", 10.0));
        w.prefs.recon_ignored.insert("xbox:1:Xbox".into(), 600);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_games_hours_start_from_its_own_first_listing_not_the_accounts_first_snapshot() {
        let (dir, conn) = scratch();
        for (id, name) in [("1", "A"), ("xbox:1", "B")] {
            repo::insert_local_game(&conn, id, name).unwrap();
        }
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 600;
        }
        w.first_listings = HashMap::from([("1".to_string(), FirstListing { day: d(1, 1), at: None, minutes: 0 }), ("xbox:1".to_string(), FirstListing { day: d(3, 1), at: None, minutes: 600 })]);
        w.toggles.insert("check_store_hours".into(), true);
        let stores: Vec<String> = w.cards.iter().filter(|c| !store_mismatches(&w, &w.members(&c.appid)).is_empty()).map(|c| c.appid.clone()).collect();
        assert_eq!(stores, vec!["1"], "Xbox's hours before Moth saw it are its own first listing, not a mismatch");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn play_recorded_before_a_games_first_read_is_already_in_that_reading() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = |start: &str, end: &str, minutes: f64| SessionRow { id: 0, appid: "xbox:1".into(), start: start.into(), end: Some(end.into()), minutes: Some(minutes), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row("2026-11-02T18:00:00+00:00", "2026-11-02T20:30:00+00:00", 150.0), row("2026-11-02T23:00:00+00:00", "2026-11-02T23:30:00+00:00", 30.0)]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 180;
        }
        let read = chrono::DateTime::parse_from_rfc3339("2026-11-02T22:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: read.date(), at: Some(read), minutes: 150 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "150 in the first reading plus the 30 played after it equals the store's 180");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn play_recorded_before_a_first_reading_of_zero_is_not_in_that_reading() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2026-11-02T18:00:00+00:00".into(), end: Some("2026-11-02T20:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 120;
        }
        let read = chrono::DateTime::parse_from_rfc3339("2026-11-03T09:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: read.date(), at: Some(read), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the 120 played before a zero reading are all the store's 120");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn play_the_person_removed_still_counts_in_the_store_hours_check() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let (start, end) = (chrono::Local::now() - chrono::Duration::hours(3), chrono::Local::now() - chrono::Duration::hours(1));
        conn.execute("INSERT INTO removed_play (appid, start, end, minutes) VALUES ('xbox:1', ?1, ?2, 120)", [start.to_rfc3339(), end.to_rfc3339()]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 120;
        }
        let day = (start - chrono::Duration::days(1)).date_naive();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day, at: None, minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the store's 120 are the removed session's 120");
        for c in &mut w.cards {
            c.store_minutes = 60;
        }
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "a removed session the store only partly counted never makes Moth higher than the store");
        for c in &mut w.cards {
            c.store_minutes = 120;
        }
        let w_removed = std::mem::take(&mut w.removed_play);
        assert!(!store_mismatches(&w, &w.members("xbox:1")).is_empty(), "without it the card would ask to fix up");
        w.removed_play = w_removed;
        for c in &mut w.cards {
            c.store_minutes = 60;
        }
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the store's 60 are all of the removed session it counted");
        for c in &mut w.cards {
            c.store_minutes = 120;
            c.hour_fix = 2.0;
        }
        w.removed_play.clear();
        assert_eq!(store_mismatches(&w, &w.members("xbox:1")).len(), 1, "the hours the person set on the game are not Moth's count, so they never close the card");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn play_after_the_stores_last_read_is_not_held_against_the_stores_figure() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = |start: &str, end: &str, minutes: f64| SessionRow { id: 0, appid: "xbox:1".into(), start: start.into(), end: Some(end.into()), minutes: Some(minutes), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row("2026-11-02T18:00:00+00:00", "2026-11-02T20:00:00+00:00", 120.0), row("2026-11-02T22:00:00+00:00", "2026-11-02T23:00:00+00:00", 60.0)]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 120;
        }
        let local = |t: &str| chrono::DateTime::parse_from_rfc3339(t).unwrap().with_timezone(&Local).naive_local();
        let first = local("2026-11-01T09:00:00+00:00");
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: first.date(), at: Some(first), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(!store_mismatches(&w, &w.members("xbox:1")).is_empty(), "with no read after them both sessions count, 180 against the store's 120");
        w.last_reads = HashMap::from([("xbox:1".to_string(), LastRead { day: local("2026-11-02T21:00:00+00:00").date(), at: Some(local("2026-11-02T21:00:00+00:00")) })]);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the hour played after the store's last read is not in the store's 120 yet");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_store_hours_card_while_a_session_spans_the_stores_read() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2026-11-02T20:00:00+00:00".into(), end: Some("2026-11-02T22:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 60;
        }
        let local = |t: &str| chrono::DateTime::parse_from_rfc3339(t).unwrap().with_timezone(&Local).naive_local();
        let first = local("2026-11-01T09:00:00+00:00");
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: first.date(), at: Some(first), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        let read = |t: &str| HashMap::from([("xbox:1".to_string(), LastRead { day: local(t).date(), at: Some(local(t)) })]);
        w.last_reads = read("2026-11-02T21:00:00+00:00");
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the read fell inside the session, so the store's 60 minutes are half of it");
        w.last_reads = read("2026-11-02T22:30:00+00:00");
        assert_eq!(store_mismatches(&w, &w.members("xbox:1")).len(), 1, "a read after the session ended is checked again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_kept_excess_and_open_questions_reach_the_store_mismatch() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2026-11-02T18:00:00+00:00".into(), end: Some("2026-11-02T20:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 60;
        }
        let first = chrono::DateTime::parse_from_rfc3339("2026-11-01T09:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: first.date(), at: Some(first), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert_eq!(store_mismatches(&w, &w.members("xbox:1"))[0].diff_hours, -1.0, "Moth counts an hour more than the store");
        w.prefs.recon_ignored.insert(moth_core::recon::excess_ignore_key("xbox:1", "Xbox"), 60);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the kept hour stays quiet");
        for c in &mut w.cards {
            c.store_minutes = 30;
        }
        assert_eq!(store_mismatches(&w, &w.members("xbox:1")).len(), 1, "Moth's excess grew to 1.5 hours");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_questions_hold_the_stores_extra_hours_only_for_their_own_game() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2026-11-02T18:00:00+00:00".into(), end: Some("2026-11-02T20:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 300;
        }
        let first = chrono::DateTime::parse_from_rfc3339("2026-11-01T09:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: first.date(), at: Some(first), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(!store_mismatches(&w, &w.members("xbox:1"))[0].held, "no open question, so Add is offered");
        w.pending_placements.insert("xbox:1".to_string());
        assert!(store_mismatches(&w, &w.members("xbox:1"))[0].held, "an open question holds Add");
        w.pending_placements = ["other".to_string()].into();
        assert!(!store_mismatches(&w, &w.members("xbox:1"))[0].held, "another game's question does not");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hours_answered_not_play_are_explained_and_the_card_closes_without_an_add_offer() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2026-11-02T18:00:00+00:00".into(), end: Some("2026-11-02T20:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 300;
        }
        let first = chrono::DateTime::parse_from_rfc3339("2026-11-01T09:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: first.date(), at: Some(first), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert_eq!(store_mismatches(&w, &w.members("xbox:1")).len(), 1);
        w.left_out_minutes.insert("xbox:1".to_string(), 180.0);
        assert!(store_mismatches(&w, &w.members("xbox:1")).is_empty(), "the answered hours are explained");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn play_from_before_the_lag_window_of_a_first_zero_reading_is_not_in_that_reading() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "xbox:1", "B").unwrap();
        let row = SessionRow { id: 0, appid: "xbox:1".into(), start: "2021-03-01T18:00:00+00:00".into(), end: Some("2021-03-01T20:00:00+00:00".into()), minutes: Some(120.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(&conn, &[row]).unwrap();
        let mut w = World::load(&conn, &dir).unwrap();
        for c in &mut w.cards {
            c.store_minutes = 120;
        }
        let read = chrono::DateTime::parse_from_rfc3339("2026-11-03T09:00:00+00:00").unwrap().with_timezone(&Local).naive_local();
        w.first_listings = HashMap::from([("xbox:1".to_string(), FirstListing { day: read.date(), at: Some(read), minutes: 0 })]);
        w.toggles.insert("check_store_hours".into(), true);
        assert!(!store_mismatches(&w, &w.members("xbox:1")).is_empty(), "an old hand-logged session is Moth's, not the store's, so the hours differ");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn last_unlocked_is_the_last_day_the_count_rose() {
        assert_eq!(last_unlocked(&[(d(8, 1), 1), (d(8, 5), 1), (d(8, 9), 3), (d(8, 12), 3)]), Some(d(8, 9)));
        assert_eq!(last_unlocked(&[(d(8, 1), 0)]), None);
        assert_eq!(last_unlocked(&[]), None);
    }

    #[test]
    fn a_group_is_a_not_game_only_when_every_copy_is() {
        for (kinds, counts) in [(["game", "soundtrack"], true), (["soundtrack", "game"], true), (["soundtrack", "dlc"], false)] {
            let (dir, conn) = scratch();
            crate::game_kinds::tests::mixed_group(&conn, kinds);
            let w = World::load(&conn, &dir).unwrap();
            assert_eq!(w.counts_as_game("1145360"), counts, "{kinds:?}");
            assert_eq!(w.counts_as_game("gog:9"), counts, "{kinds:?}");
            let games = build_games(&w);
            assert_eq!(games.len(), 1);
            assert_eq!(games[0].not_game, !counts, "{kinds:?}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }
}
