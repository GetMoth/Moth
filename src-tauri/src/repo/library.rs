use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::{GameRead, Snapshot};

use super::*;

#[derive(Clone)]
pub struct OwnedGame {
    pub name: String,
    pub playtime_minutes: i64,
    pub installed: Option<bool>,
}

pub fn load_owned_games(conn: &Connection, store_account: &str) -> Result<HashMap<String, OwnedGame>> {
    let mut stmt = conn.prepare("SELECT appid, name, playtime_minutes, installed FROM owned_games WHERE store_account = ?1")?;
    let mut out = HashMap::new();
    for row in stmt.query_map([store_account], |r| {
        Ok((r.get::<_, String>(0)?, OwnedGame { name: r.get(1)?, playtime_minutes: r.get(2)?, installed: r.get(3)? }))
    })? {
        let (appid, g) = row?;
        out.insert(appid, g);
    }
    Ok(out)
}

/// The appids of one account's rows that came only from Steam's files on this PC (family-shared games).
pub fn load_family_shared(conn: &Connection, store_account: &str) -> Result<std::collections::HashSet<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM owned_games WHERE store_account = ?1 AND family_shared = 1")?;
    let out = stmt.query_map([store_account], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(out)
}

/// Marks exactly `ids` as family-shared for one account and clears the mark on every other row.
pub fn set_family_shared(conn: &Connection, store_account: &str, ids: &std::collections::HashSet<String>) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute("UPDATE owned_games SET family_shared = 0 WHERE store_account = ?1 AND family_shared <> 0", [store_account])?;
        let mut mark = tx.prepare_cached("UPDATE owned_games SET family_shared = 1 WHERE store_account = ?1 AND appid = ?2")?;
        for id in ids {
            mark.execute(params![store_account, id])?;
        }
        Ok(())
    })
}

pub fn replace_owned_games(conn: &Connection, store_account: &str, games: &HashMap<String, OwnedGame>) -> Result<()> {
    crate::db::write(conn, |tx| {
        let before = owned_appids(tx, store_account)?;
        tx.execute("DELETE FROM owned_games WHERE store_account = ?1", [store_account])?;
        let mut insert = tx.prepare_cached("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (appid, g) in games {
            insert.execute(params![store_account, appid, g.name, g.playtime_minutes, g.installed])?;
        }
        drop(insert);
        mirror_shared_games(tx, store_account, &before)
    })
}

pub(crate) fn owned_appids(conn: &Connection, store_account: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM owned_games WHERE store_account = ?1")?;
    let out = stmt.query_map([store_account], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

/// Keeps `shared_games` (the synced list of owned games) in step with one store account after its `owned_games` rows changed: its current games are written by name with the store's lifetime minutes (the largest any account holds; never lowered, since lifetime play only grows and a lower value would fight the larger one other devices keep), and a game it held before (`before`) that no account owns any more leaves the list. Rows adopted from other devices are never touched.
pub(crate) fn mirror_shared_games(conn: &Connection, store_account: &str, before: &[String]) -> Result<()> {
    conn.execute(
        "INSERT INTO shared_games (appid, name, minutes) SELECT appid, name, (SELECT MAX(o2.playtime_minutes) FROM owned_games o2 WHERE o2.appid = owned_games.appid) FROM owned_games WHERE store_account = ?1 AND name <> '' \
         ON CONFLICT(appid) DO UPDATE SET name = excluded.name, minutes = MAX(shared_games.minutes, excluded.minutes)",
        [store_account],
    )?;
    let mut gone = conn.prepare_cached("DELETE FROM shared_games WHERE appid = ?1 AND NOT EXISTS (SELECT 1 FROM owned_games WHERE appid = ?1)")?;
    for appid in before {
        gone.execute([appid])?;
    }
    Ok(())
}

/// One game of a snapshot: the minutes the app holds for it and whether they are booked as a reading (the read carried them, or the game counts as unplayed).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapshotRow {
    pub minutes: i64,
    pub measured: bool,
}

/// One snapshot per store_account per day. It lists the games a store was actually read for (`measured`
/// says whether the read carried a game's minutes): the same day's rows of those games are replaced with
/// the time of this read (an unmeasured listing never replaces a measured row of the same day, and a game's first measured listing, when it is a 0, is not replaced by a later same-day reading with minutes, so the play in between is offered at the next read), other games' rows stay, and a read that listed nothing writes nothing.
pub fn record_snapshot_read(conn: &Connection, store_account: &str, at: &str, per_game: &HashMap<String, SnapshotRow>, read_at: chrono::DateTime<chrono::Utc>) -> Result<()> {
    if per_game.is_empty() {
        return Ok(());
    }
    let read_at = read_at.to_rfc3339();
    crate::db::write(conn, |tx| {
        let mut held_stmt = tx.prepare_cached("SELECT EXISTS(SELECT 1 FROM library_snapshot_games WHERE store_account = ?1 AND at = ?2 AND appid = ?3 AND measured = 1)")?;
        let mut first_zero_stmt = tx.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM library_snapshot_games g WHERE g.store_account = ?1 AND g.at = ?2 AND g.appid = ?3 AND g.measured = 1 AND g.minutes = 0
             AND NOT EXISTS (SELECT 1 FROM library_snapshot_games e WHERE e.store_account = g.store_account AND e.appid = g.appid AND e.measured = 1 AND e.at < g.at))",
        )?;
        let mut delete = tx.prepare_cached("DELETE FROM library_snapshot_games WHERE store_account = ?1 AND at = ?2 AND appid = ?3")?;
        let mut insert = tx.prepare_cached("INSERT INTO library_snapshot_games (store_account, at, appid, minutes, read_at, measured) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
        for (appid, row) in per_game {
            if !row.measured {
                let held: bool = held_stmt.query_row(params![store_account, at, appid], |r| r.get(0))?;
                if held {
                    continue;
                }
            }
            if row.measured && row.minutes > 0 {
                let first_zero: bool = first_zero_stmt.query_row(params![store_account, at, appid], |r| r.get(0))?;
                if first_zero {
                    continue;
                }
            }
            delete.execute(params![store_account, at, appid])?;
            insert.execute(params![store_account, at, appid, row.minutes, read_at, row.measured])?;
        }
        drop((held_stmt, first_zero_stmt, delete, insert));
        let total: i64 = tx.query_row("SELECT COALESCE(SUM(minutes), 0) FROM library_snapshot_games WHERE store_account = ?1 AND at = ?2", params![store_account, at], |r| r.get(0))?;
        tx.execute("DELETE FROM library_snapshots WHERE store_account = ?1 AND at = ?2", params![store_account, at])?;
        tx.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES (?1, ?2, ?3)", params![store_account, at, total])?;
        Ok(())
    })
}

/// A snapshot of readings whose time is not known, as the file held before step 13.
#[cfg(test)]
pub fn record_snapshot(conn: &Connection, store_account: &str, at: &str, per_game: &HashMap<String, i64>) -> Result<()> {
    record_snapshot_read(conn, store_account, at, &per_game.iter().map(|(a, m)| (a.clone(), SnapshotRow { minutes: *m, measured: true })).collect(), chrono::Utc::now())?;
    if !per_game.is_empty() {
        conn.execute("UPDATE library_snapshot_games SET read_at = NULL WHERE store_account = ?1 AND at = ?2", params![store_account, at])?;
    }
    Ok(())
}

fn snapshot_games(conn: &Connection, store_account: &str, at: &str) -> Result<(HashMap<String, i64>, HashMap<String, GameRead>)> {
    let mut stmt = conn.prepare_cached("SELECT appid, minutes, read_at, measured FROM library_snapshot_games WHERE store_account = ?1 AND at = ?2")?;
    let rows = stmt
        .query_map(params![store_account, at], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, bool>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut games = HashMap::new();
    let mut reads = HashMap::new();
    for (appid, minutes, read_at, measured) in rows {
        let at = read_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&chrono::Utc));
        if at.is_some() || !measured {
            reads.insert(appid.clone(), GameRead { at, measured });
        }
        games.insert(appid, minutes);
    }
    Ok((games, reads))
}

pub fn game_known(conn: &Connection, appid: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM owned_games WHERE appid = ?1) + (SELECT count(*) FROM local_games WHERE appid = ?1) + (SELECT count(*) FROM shared_games WHERE appid = ?1)",
        [appid],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// The games other devices own that no store account on this device holds: `shared_games` rows whose appid is in no `owned_games` row, each with its name and the store's lifetime minutes as the owning device last read them.
pub fn load_shared_only_games(conn: &Connection) -> Result<HashMap<String, (String, i64)>> {
    let mut stmt = conn.prepare("SELECT appid, name, minutes FROM shared_games WHERE appid NOT IN (SELECT appid FROM owned_games)")?;
    let out = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, String>(1)?, r.get::<_, i64>(2)?))))?.collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(out)
}

pub fn load_local_games(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, name FROM local_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn load_snapshots(conn: &Connection, store_account: &str) -> Result<Vec<Snapshot>> {
    let mut stmt = conn.prepare("SELECT at, total_minutes FROM library_snapshots WHERE store_account = ?1 ORDER BY at")?;
    let rows: Vec<(String, i64)> = stmt.query_map([store_account], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;

    let mut out = Vec::new();
    for (at, total_minutes) in rows {
        let (games, reads) = snapshot_games(conn, store_account, &at)?;
        if let Some(at) = crate::dateutil::try_parse_date(&at) {
            out.push(Snapshot { at, total_minutes, games, reads });
        }
    }
    Ok(out)
}

/// The first day each game appears in the bucket's snapshots. Walks the games of the bucket through `library_snapshot_games_first_listing` (one seek per game and per `measured` value), so the cost follows the number of games, not the number of snapshot days.
pub fn first_seen_days(conn: &Connection, store_account: &str) -> Result<HashMap<String, chrono::NaiveDate>> {
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE games(appid) AS (
             SELECT MIN(appid) FROM library_snapshot_games WHERE store_account = ?1
             UNION ALL
             SELECT (SELECT MIN(appid) FROM library_snapshot_games WHERE store_account = ?1 AND appid > games.appid) FROM games WHERE appid IS NOT NULL
         )
         SELECT appid, MIN(COALESCE(unmeasured, measured), COALESCE(measured, unmeasured)) FROM (
             SELECT appid,
                 (SELECT MIN(at) FROM library_snapshot_games WHERE store_account = ?1 AND appid = games.appid AND measured = 0) AS unmeasured,
                 (SELECT MIN(at) FROM library_snapshot_games WHERE store_account = ?1 AND appid = games.appid AND measured = 1) AS measured
             FROM games WHERE appid IS NOT NULL
         )",
    )?;
    let rows: Vec<(String, String)> = stmt.query_map([store_account], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(appid, at)| crate::dateutil::try_parse_date(&at).map(|day| (appid, day))).collect())
}

fn edge_snapshot(conn: &Connection, store_account: &str, newest: bool) -> Result<Option<(String, chrono::NaiveDate, i64)>> {
    let sql = format!("SELECT at, total_minutes FROM library_snapshots WHERE store_account = ?1 ORDER BY at {}", if newest { "DESC" } else { "ASC" });
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([store_account])?;
    while let Some(row) = rows.next()? {
        let at: String = row.get(0)?;
        if let Some(day) = crate::dateutil::try_parse_date(&at) {
            return Ok(Some((at, day, row.get(1)?)));
        }
    }
    Ok(None)
}

/// Each game's first measured listing in the bucket: appid, day, read time (None for a row from before step 13) and minutes.
pub struct FirstRead {
    pub appid: String,
    pub day: chrono::NaiveDate,
    pub read_at: Option<chrono::DateTime<chrono::Utc>>,
    pub minutes: i64,
}

pub fn first_measured_listings(conn: &Connection, store_account: &str) -> Result<Vec<FirstRead>> {
    let mut stmt = conn.prepare_cached("SELECT appid, MIN(at), minutes, read_at FROM library_snapshot_games WHERE store_account = ?1 AND measured = 1 GROUP BY appid")?;
    let rows = stmt
        .query_map([store_account], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<String>>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(appid, at, minutes, read_at)| {
            let day = crate::dateutil::try_parse_date(&at)?;
            let read = read_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&chrono::Utc));
            Some(FirstRead { appid, day, read_at: read, minutes })
        })
        .collect())
}

/// A snapshot's day and, when the read carried one, its time.
pub type ReadMoment = (chrono::NaiveDate, Option<chrono::DateTime<chrono::Utc>>);

/// Each game's latest measured listing in the bucket. A kept first 0 that a later same-day read has since raised (the app holds more minutes than the row) is not the latest read: the read after it is not recorded, so there is no known cut.
pub fn last_measured_listings(conn: &Connection, store_account: &str) -> Result<Vec<(String, ReadMoment)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.appid, MAX(g.at), g.read_at, g.minutes, COALESCE(o.playtime_minutes, 0) FROM library_snapshot_games g
         LEFT JOIN owned_games o ON o.store_account = g.store_account AND o.appid = g.appid
         WHERE g.store_account = ?1 AND g.measured = 1 GROUP BY g.appid",
    )?;
    let rows = stmt
        .query_map([store_account], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter(|(_, _, _, listed, held)| *listed > 0 || *held == 0)
        .filter_map(|(appid, at, read_at, _, _)| {
            let day = crate::dateutil::try_parse_date(&at)?;
            let read = read_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&chrono::Utc));
            Some((appid, (day, read)))
        })
        .collect())
}

pub fn first_snapshot_day(conn: &Connection, store_account: &str) -> Result<Option<chrono::NaiveDate>> {
    Ok(edge_snapshot(conn, store_account, false)?.map(|(_, day, _)| day))
}

pub fn last_snapshot_day(conn: &Connection, store_account: &str) -> Result<Option<chrono::NaiveDate>> {
    Ok(edge_snapshot(conn, store_account, true)?.map(|(_, day, _)| day))
}

pub use moth_core::game_rows::HltbEstimate;

pub fn load_hltb_times(conn: &Connection) -> Result<HashMap<String, HltbEstimate>> {
    let mut stmt = conn.prepare("SELECT appid, main_hours, main_extra_hours, completionist_hours, needs_review, source FROM hltb_times")?;
    let mut out = HashMap::new();
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            HltbEstimate { main: r.get(1)?, extra: r.get(2)?, full: r.get(3)?, needs_review: r.get(4)?, source: TimeSource::from_key(r.get::<_, Option<String>>(5)?.as_deref()) },
        ))
    })? {
        let (appid, e) = row?;
        out.insert(appid, e);
    }
    Ok(out)
}

pub use moth_core::estimate::TimeSource;

pub fn upsert_hltb_time(conn: &Connection, appid: &str, main_hours: Option<f64>, main_extra_hours: Option<f64>, completionist_hours: Option<f64>, needs_review: bool) -> Result<()> {
    upsert_time(conn, appid, [main_hours, main_extra_hours, completionist_hours], needs_review, TimeSource::Hltb)
}

/// One game's three lengths (main, main + extras, everything) and where they came from. HowLongToBeat
/// is stored as no source, the way every row before sources were kept reads.
pub fn upsert_time(conn: &Connection, appid: &str, [main, extra, full]: [Option<f64>; 3], needs_review: bool, source: TimeSource) -> Result<()> {
    let stored = (source != TimeSource::Hltb).then_some(source.key());
    conn.prepare_cached(
        "INSERT INTO hltb_times (appid, main_hours, main_extra_hours, completionist_hours, needs_review, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(appid) DO UPDATE SET main_hours = excluded.main_hours, main_extra_hours = excluded.main_extra_hours, completionist_hours = excluded.completionist_hours, needs_review = excluded.needs_review, source = excluded.source",
    )?
    .execute(params![appid, main, extra, full, needs_review, stored])?;
    Ok(())
}

pub fn remove_local_games(conn: &Connection, appids: &[String]) -> Result<()> {
    for appid in appids {
        drop_local_game(conn, appid)?;
        crate::installed_store::forget_game(conn, appid)?;
    }
    Ok(())
}

pub(crate) fn synced_game(appid: &str) -> bool {
    !appid.starts_with("emu:") && !appid.contains(moth_core::events::sets::KEY_SEPARATOR)
}

/// Removes one game's name, through the log when other devices see it. Answers how many rows it removed.
pub fn drop_local_game(conn: &Connection, appid: &str) -> Result<usize> {
    let held = conn.query_row("SELECT count(*) FROM local_games WHERE appid = ?1", [appid], |r| r.get::<_, i64>(0))? as usize;
    if synced_game(appid) {
        crate::set_events::put(conn, &crate::repo::current_user(conn)?, "local_games", &[appid], None)?;
    } else {
        conn.execute("DELETE FROM local_games WHERE appid = ?1", [appid])?;
    }
    Ok(held)
}

/// Gives a game that already has a name a new one.
pub fn rename_local_game(conn: &Connection, appid: &str, name: &str) -> Result<()> {
    if synced_game(appid) && crate::set_events::hidden_aliases(conn)?.contains(appid) {
        return Ok(());
    }
    if synced_game(appid) {
        crate::set_events::put(conn, &crate::repo::current_user(conn)?, "local_games", &[appid], Some(serde_json::Value::from(name)))?;
    } else {
        conn.execute("UPDATE local_games SET name = ?2 WHERE appid = ?1", params![appid, name])?;
    }
    Ok(())
}

pub fn load_exe_paths(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, path FROM exe_paths")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn set_exe_path(conn: &Connection, appid: &str, path: &str) -> Result<()> {
    conn.prepare_cached("INSERT INTO exe_paths (appid, path) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET path = excluded.path")?.execute(params![appid, path])?;
    Ok(())
}

pub fn load_game_dirs(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, directory FROM game_dirs")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn set_game_dir(conn: &Connection, appid: &str, directory: &str) -> Result<()> {
    conn.prepare_cached("INSERT INTO game_dirs (appid, directory) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET directory = excluded.directory")?.execute(params![appid, directory])?;
    Ok(())
}

/// A game with a row of its own, as opposed to an alias the merge folded away.
pub(super) fn game_exists(conn: &Connection, appid: &str) -> bool {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM local_games WHERE appid = ?1 UNION ALL SELECT 1 FROM owned_games WHERE appid = ?1 UNION ALL SELECT 1 FROM shared_games WHERE appid = ?1)", [appid], |r| r.get::<_, bool>(0)).unwrap_or(false)
}

pub fn sync_discovered_games(conn: &Connection, games: &[crate::launchers::DiscoveredGame]) -> Result<()> {
    crate::db::write(conn, |tx| {
        let identities = load_identities(tx)?;
        let mut asked = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for game in games {
            if !seen.insert(game.appid.as_str()) {
                continue;
            }
            match identities.get(&game.appid).filter(|c| **c != game.appid && !game_exists(tx, &game.appid)) {
                Some(canonical) => keep_alias_launcher(tx, canonical, game)?,
                None => register_discovered(tx, game, &mut asked)?,
            }
        }
        crate::choice::launcher::settle(tx, &asked)?;
        Ok(())
    })
}

pub(super) fn keep_alias_launcher(conn: &Connection, canonical: &str, game: &crate::launchers::DiscoveredGame) -> Result<()> {
    let Some(via) = &game.installed_via else { return Ok(()) };
    if installed_via(conn, canonical)?.is_none() {
        set_installed_via(conn, canonical, via)?;
    }
    Ok(())
}

/// Any namespace, not just local: a store sync may never run (an unconnected GOG/Epic
/// account still has launcher-installed games), and this name is only a fallback --
/// insert_local_game is DO NOTHING and merged_owned lets store-owned names win.
pub(super) fn register_discovered(conn: &Connection, game: &crate::launchers::DiscoveredGame, asked: &mut Vec<String>) -> Result<()> {
    use crate::choice::launcher::{sync, Place};
    insert_local_game(conn, &game.appid, &game.name)?;
    if let Some(exe) = &game.executable {
        sync(conn, &game.appid, Place::Exe, exe, asked)?;
    } else if let Some(dir) = &game.directory {
        sync(conn, &game.appid, Place::Dir, dir, asked)?;
    }
    if let Some(via) = &game.installed_via {
        set_installed_via(conn, &game.appid, via)?;
    }
    Ok(())
}

pub(super) fn set_installed_via(conn: &Connection, appid: &str, via: &moth_core::launch::InstalledVia) -> Result<()> {
    use moth_core::launch::InstalledVia;
    let (launcher, launch_ref, runner) = match via {
        InstalledVia::Lutris(slug) => ("lutris", slug.as_str(), None),
        InstalledVia::Heroic { runner, app_name } => ("heroic", app_name.as_str(), Some(runner.as_str())),
    };
    conn.execute(
        "INSERT INTO game_launchers (appid, launcher, launch_ref, runner) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(appid) DO UPDATE SET launcher = excluded.launcher, launch_ref = excluded.launch_ref, runner = excluded.runner
         WHERE launcher IS NOT excluded.launcher OR launch_ref IS NOT excluded.launch_ref OR runner IS NOT excluded.runner",
        params![appid, launcher, launch_ref, runner],
    )?;
    Ok(())
}

/// A game's display name from any store or local registration, else its appid.
pub fn game_name(conn: &Connection, appid: &str) -> Result<String> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM owned_games WHERE appid = ?1 UNION ALL SELECT name FROM local_games WHERE appid = ?1 UNION ALL SELECT name FROM shared_games WHERE appid = ?1 LIMIT 1",
            [appid],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name.unwrap_or_else(|| appid.to_string()))
}

pub fn is_detectable(conn: &Connection, appid: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM exe_paths WHERE appid = ?1) + (SELECT count(*) FROM game_dirs WHERE appid = ?1)",
        [appid],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

pub fn installed_via(conn: &Connection, appid: &str) -> Result<Option<moth_core::launch::InstalledVia>> {
    use moth_core::launch::InstalledVia;
    let row = conn
        .query_row("SELECT launcher, launch_ref, runner FROM game_launchers WHERE appid = ?1", [appid], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
        })
        .optional()?;
    Ok(row.and_then(|(launcher, launch_ref, runner)| match launcher.as_str() {
        "lutris" => Some(InstalledVia::Lutris(launch_ref)),
        "heroic" => Some(InstalledVia::Heroic { runner: runner.unwrap_or_else(|| "legendary".into()), app_name: launch_ref }),
        _ => None,
    }))
}

pub fn insert_local_game(conn: &Connection, appid: &str, name: &str) -> Result<()> {
    insert_local_games(conn, &[(appid.to_string(), name.to_string())])
}

/// Names games that have no name yet (one that has a name keeps it). The rows other devices should see go through
/// the log in one pass; emulator games and keys the log cannot carry stay in the table alone.
pub fn insert_local_games(conn: &Connection, games: &[(String, String)]) -> Result<()> {
    insert_local_names(conn, games, Names::Chosen)
}

/// Like `insert_local_games` for names that are only a guess (a bare id): another device's real name replaces them.
pub fn insert_guessed_local_games(conn: &Connection, games: &[(String, String)]) -> Result<()> {
    insert_local_names(conn, games, Names::Guessed)
}

/// Guessed names for games that have sessions: when the log's latest entry is a removal the row goes into the table anyway, so the sessions keep a card.
pub fn insert_guessed_local_games_with_sessions(conn: &Connection, games: &[(String, String)]) -> Result<()> {
    insert_local_names(conn, games, Names::GuessedWithSessions)
}

#[derive(PartialEq)]
enum Names {
    Chosen,
    Guessed,
    GuessedWithSessions,
}

fn insert_local_names(conn: &Connection, games: &[(String, String)], how: Names) -> Result<()> {
    let mut edits: Vec<crate::set_events::Edit> = Vec::new();
    let aliases = crate::set_events::hidden_aliases(conn)?;
    for (appid, name) in games {
        if aliases.contains(appid) {
            continue;
        }
        let named: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM local_games WHERE appid = ?1)", [appid], |r| r.get(0))?;
        if named || edits.iter().any(|(_, parts, _)| parts[0] == *appid) {
            continue;
        }
        if synced_game(appid) {
            edits.push(("local_games", vec![appid.clone()], Some(serde_json::Value::from(name.as_str()))));
        } else {
            conn.execute("INSERT INTO local_games (appid, name) VALUES (?1, ?2) ON CONFLICT(appid) DO NOTHING", params![appid, name])?;
        }
    }
    if !edits.is_empty() {
        let user = crate::repo::current_user(conn)?;
        if how == Names::Chosen {
            crate::set_events::put_many(conn, &user, edits)?;
        } else {
            let names: Vec<(String, serde_json::Value)> = edits.iter().filter_map(|(_, parts, v)| Some((parts[0].clone(), v.clone()?))).collect();
            crate::set_events::put_many_unchosen(conn, &user, edits)?;
            for (appid, name) in names.into_iter().filter(|_| how == Names::GuessedWithSessions) {
                let key = moth_core::events::sets::pref_key("local_games", std::slice::from_ref(&appid));
                let latest = crate::session_events::latest_rows(conn, &key)?;
                let removed = latest.iter().filter(|(k, ..)| *k == key).all(|(_, _, _, v)| v.is_null());
                if let (true, Some(name)) = (removed, name.as_str()) {
                    conn.execute("INSERT INTO local_games (appid, name) VALUES (?1, ?2) ON CONFLICT(appid) DO NOTHING", params![appid, name])?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::*;

    #[test]
    fn first_seen_days_match_the_plain_grouping_over_both_measured_values_and_two_accounts() {
        let conn = mem_conn();
        for g in 0..40 {
            for d in 0..30 {
                let account = if g % 5 == 0 { "other" } else { "acct" };
                let measured = i64::from(!(d < g % 7));
                if d >= g % 11 {
                    conn.execute(
                        "INSERT INTO library_snapshot_games (store_account, at, appid, minutes, measured) VALUES (?1, ?2, ?3, 0, ?4)",
                        params![account, format!("2026-08-{:02}", d + 1), format!("a{g}"), measured],
                    )
                    .unwrap();
                }
            }
        }
        for account in ["acct", "other", "none"] {
            let mut want: HashMap<String, chrono::NaiveDate> = HashMap::new();
            let mut stmt = conn.prepare("SELECT appid, MIN(at) FROM library_snapshot_games WHERE store_account = ?1 GROUP BY appid").unwrap();
            for row in stmt.query_map([account], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap() {
                let (appid, at) = row.unwrap();
                want.insert(appid, crate::dateutil::try_parse_date(&at).unwrap());
            }
            assert_eq!(first_seen_days(&conn, account).unwrap(), want, "{account}");
        }
        assert_eq!(first_seen_days(&conn, "acct").unwrap().len(), 32);
    }

    #[test]
    fn an_unmeasured_listing_never_replaces_a_measured_row_of_the_same_day() {
        let conn = mem_conn();
        let at = |h| chrono::DateTime::parse_from_rfc3339(&format!("2026-08-01T{h}:00:00+00:00")).unwrap().with_timezone(&chrono::Utc);
        let row = |minutes, measured| [("gog:5".to_string(), SnapshotRow { minutes, measured })].into();
        record_snapshot_read(&conn, "acct", "2026-08-01", &row(100, true), at("10")).unwrap();
        record_snapshot_read(&conn, "acct", "2026-08-01", &row(100, false), at("16")).unwrap();
        let snap = &load_snapshots(&conn, "acct").unwrap()[0];
        assert_eq!((snap.read("gog:5").measured, snap.read("gog:5").at), (true, Some(at("10"))));
        record_snapshot_read(&conn, "acct", "2026-08-01", &row(130, true), at("20")).unwrap();
        let snap = &load_snapshots(&conn, "acct").unwrap()[0];
        assert_eq!((snap.games["gog:5"], snap.read("gog:5").at), (130, Some(at("20"))), "a later measured read replaces it");
    }

    #[test]
    fn a_first_measured_zero_is_kept_against_a_later_same_day_reading_but_a_later_zero_or_other_day_is_not() {
        let conn = mem_conn();
        let at = |h| chrono::DateTime::parse_from_rfc3339(&format!("2026-08-01T{h}:00:00+00:00")).unwrap().with_timezone(&chrono::Utc);
        let row = |minutes| [("570".to_string(), SnapshotRow { minutes, measured: true })].into();
        record_snapshot_read(&conn, "acct", "2026-08-01", &row(0), at("12")).unwrap();
        record_snapshot_read(&conn, "acct", "2026-08-01", &row(180), at("18")).unwrap();
        let snap = &load_snapshots(&conn, "acct").unwrap()[0];
        assert_eq!((snap.games["570"], snap.read("570").at), (0, Some(at("12"))), "the play in between is offered at the next read");
        record_snapshot_read(&conn, "acct", "2026-08-02", &row(0), at("12")).unwrap();
        record_snapshot_read(&conn, "acct", "2026-08-02", &row(60), at("18")).unwrap();
        let snaps = load_snapshots(&conn, "acct").unwrap();
        assert_eq!(snaps[1].games["570"], 60, "a zero that is not the game's first measured listing is replaced");
    }

    #[test]
    fn a_games_base_is_its_own_first_measured_listing_even_when_the_buckets_first_snapshot_lacks_it() {
        let conn = mem_conn();
        let at = chrono::Utc::now();
        let row = |m, measured| SnapshotRow { minutes: m, measured };
        record_snapshot_read(&conn, "acct", "2026-10-01", &[("gog:1".to_string(), row(40, true))].into(), at).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-10", &[("570".to_string(), row(0, false)), ("gog:1".to_string(), row(60, true))].into(), at).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-11", &[("570".to_string(), row(6000, true))].into(), at).unwrap();
        let mut firsts = first_measured_listings(&conn, "acct").unwrap();
        firsts.sort_by(|a, b| a.appid.cmp(&b.appid));
        let seen: Vec<(String, String, i64)> = firsts.iter().map(|f| (f.appid.clone(), f.day.to_string(), f.minutes)).collect();
        assert_eq!(seen, [("570".to_string(), "2026-10-11".to_string(), 6000), ("gog:1".to_string(), "2026-10-01".to_string(), 40)], "the unmeasured listing on the 10th is not a base");
        assert!(firsts.iter().all(|f| f.read_at.is_some()));
    }

    #[test]
    fn a_games_latest_measured_listing_skips_unmeasured_reads() {
        let conn = mem_conn();
        let at = chrono::Utc::now();
        let row = |m, measured| SnapshotRow { minutes: m, measured };
        record_snapshot_read(&conn, "acct", "2026-10-01", &[("570".to_string(), row(40, true))].into(), at).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-05", &[("570".to_string(), row(60, true))].into(), at).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-09", &[("570".to_string(), row(0, false))].into(), at).unwrap();
        let lasts = last_measured_listings(&conn, "acct").unwrap();
        assert_eq!(lasts.len(), 1);
        assert_eq!((lasts[0].0.as_str(), (lasts[0].1).0.to_string(), (lasts[0].1).1.is_some()), ("570", "2026-10-05".to_string(), true));
    }

    #[test]
    fn a_kept_first_zero_that_a_later_read_raised_is_not_the_latest_read() {
        let conn = mem_conn();
        let (morning, evening) = (chrono::DateTime::parse_from_rfc3339("2026-10-01T10:00:00+00:00").unwrap().with_timezone(&chrono::Utc), chrono::DateTime::parse_from_rfc3339("2026-10-01T18:00:00+00:00").unwrap().with_timezone(&chrono::Utc));
        let row = |m| [("570".to_string(), SnapshotRow { minutes: m, measured: true })].into();
        let owned = |m| HashMap::from([("570".to_string(), OwnedGame { name: "A".to_string(), playtime_minutes: m, installed: None })]);
        replace_owned_games(&conn, "acct", &owned(0)).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-01", &row(0), morning).unwrap();
        assert_eq!(last_measured_listings(&conn, "acct").unwrap().len(), 1, "an unplayed game's 0 is its latest read");
        replace_owned_games(&conn, "acct", &owned(180)).unwrap();
        record_snapshot_read(&conn, "acct", "2026-10-01", &row(180), evening).unwrap();
        assert!(last_measured_listings(&conn, "acct").unwrap().is_empty(), "the evening read was not recorded, so no read time is known");
        record_snapshot_read(&conn, "acct", "2026-10-02", &row(180), evening).unwrap();
        assert_eq!(last_measured_listings(&conn, "acct").unwrap()[0].1 .0.to_string(), "2026-10-02");
    }

    #[test]
    fn releasing_the_cloud_games_gives_the_cloud_bucket_its_own_snapshot_headers() {
        let conn = mem_conn();
        record_snapshot(&conn, "76561", "2026-08-01", &[("10".to_string(), 50), ("gog:1".to_string(), 40), ("epic:2".to_string(), 20)].into()).unwrap();
        crate::repo::release_cloud_games(&conn, "76561").unwrap();
        let cloud = load_snapshots(&conn, CLOUD_BUCKET).unwrap();
        assert_eq!((cloud.len(), cloud[0].total_minutes), (1, 60));
        assert_eq!(cloud[0].games.len(), 2);
    }

    #[test]
    fn owned_games_and_snapshot_round_trip() {
        let conn = mem_conn();
        let mut games = HashMap::new();
        games.insert("100".to_string(), OwnedGame { name: "Alpha".to_string(), playtime_minutes: 60, installed: None });
        replace_owned_games(&conn, "acct", &games).unwrap();
        assert_eq!(load_owned_games(&conn, "acct").unwrap().get("100").unwrap().name, "Alpha");

        let mut per_game = HashMap::new();
        per_game.insert("100".to_string(), 60i64);
        record_snapshot(&conn, "acct", "2026-01-01", &per_game).unwrap();
        let snaps = load_snapshots(&conn, "acct").unwrap();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].total_minutes, 60);
        assert_eq!(snaps[0].games.get("100"), Some(&60));
    }

    #[test]
    fn a_same_day_snapshot_keeps_the_rows_of_stores_not_read_again_and_an_empty_read_writes_nothing() {
        let conn = mem_conn();
        record_snapshot(&conn, "acct", "2026-01-01", &HashMap::new()).unwrap();
        assert!(load_snapshots(&conn, "acct").unwrap().is_empty());
        record_snapshot(&conn, "acct", "2026-01-01", &HashMap::from([("100".to_string(), 60), ("gog:1".to_string(), 30)])).unwrap();
        record_snapshot(&conn, "acct", "2026-01-01", &HashMap::from([("100".to_string(), 90)])).unwrap();
        let day = load_snapshots(&conn, "acct").unwrap().remove(0);
        assert_eq!((day.games.get("100"), day.games.get("gog:1"), day.total_minutes), (Some(&90), Some(&30), 120));
    }

    #[test]
    fn the_first_and_last_snapshot_come_without_loading_the_rest() {
        let conn = mem_conn();
        assert!(first_snapshot_day(&conn, "acct").unwrap().is_none() && last_snapshot_day(&conn, "acct").unwrap().is_none());
        for (day, minutes) in [("2026-03-01", 30i64), ("2026-01-01", 10), ("2026-02-01", 20)] {
            record_snapshot(&conn, "acct", day, &HashMap::from([("100".to_string(), minutes)])).unwrap();
        }
        let all = load_snapshots(&conn, "acct").unwrap();
        assert_eq!(first_snapshot_day(&conn, "acct").unwrap(), Some(all[0].at));
        assert_eq!(last_snapshot_day(&conn, "acct").unwrap(), Some(all[2].at));
    }

    #[test]
    fn exe_paths_and_game_dirs_round_trip() {
        let conn = mem_conn();
        set_exe_path(&conn, "100", "game.exe").unwrap();
        set_game_dir(&conn, "100", "/games/100").unwrap();
        assert_eq!(load_exe_paths(&conn).unwrap().get("100"), Some(&"game.exe".to_string()));
        assert_eq!(load_game_dirs(&conn).unwrap().get("100"), Some(&"/games/100".to_string()));
    }

    #[test]
    fn a_game_with_only_a_link_to_itself_is_still_registered_when_a_launcher_finds_it() {
        let conn = mem_conn();
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('local:foo', 'local:foo')", []).unwrap();
        let game = crate::launchers::DiscoveredGame { appid: "local:foo".into(), name: "Foo".into(), directory: Some("/games/foo".into()), executable: None, installed_via: None };
        sync_discovered_games(&conn, &[game]).unwrap();
        assert_eq!(load_local_games(&conn).unwrap().get("local:foo").map(String::as_str), Some("Foo"));
    }

    #[test]
    fn sync_discovered_games_names_every_namespace_not_just_local() {
        let conn = mem_conn();
        let games = vec![
            crate::launchers::DiscoveredGame {
                appid: "gog:1084933262".into(),
                name: "Core Keeper".into(),
                directory: Some("/games/heroic/CoreKeeper".into()),
                executable: None,
                installed_via: Some(moth_core::launch::InstalledVia::Heroic { runner: "gog".into(), app_name: "1084933262".into() }),
            },
            crate::launchers::DiscoveredGame {
                appid: "local:foo".into(),
                name: "Foo".into(),
                directory: Some("/games/foo".into()),
                executable: None,
                installed_via: None,
            },
        ];
        sync_discovered_games(&conn, &games).unwrap();
        assert_eq!(
            installed_via(&conn, "gog:1084933262").unwrap(),
            Some(moth_core::launch::InstalledVia::Heroic { runner: "gog".into(), app_name: "1084933262".into() })
        );
        assert_eq!(installed_via(&conn, "local:foo").unwrap(), None);
        let names = load_local_games(&conn).unwrap();
        assert_eq!(names.get("gog:1084933262").map(String::as_str), Some("Core Keeper"));
        assert_eq!(names.get("local:foo").map(String::as_str), Some("Foo"));
    }

    #[test]
    fn set_game_dir_leaves_another_appids_binding_alone() {
        let conn = mem_conn();
        set_game_dir(&conn, "local:foo", "/games/foo").unwrap();
        set_game_dir(&conn, "local:foo--1", "/games/foo").unwrap();
        let dirs = load_game_dirs(&conn).unwrap();
        assert_eq!(dirs.get("local:foo"), Some(&"/games/foo".to_string()), "a routine sync must not unbind another game");
        assert_eq!(dirs.get("local:foo--1"), Some(&"/games/foo".to_string()));
    }

    #[test]
    fn set_game_dir_is_idempotent_for_the_same_appid() {
        let conn = mem_conn();
        set_game_dir(&conn, "100", "/games/100").unwrap();
        set_game_dir(&conn, "100", "/games/100").unwrap();
        assert_eq!(load_game_dirs(&conn).unwrap().get("100"), Some(&"/games/100".to_string()));
    }

    #[test]
    fn hltb_times_round_trip_and_update() {
        let conn = mem_conn();
        upsert_hltb_time(&conn, "100", Some(10.0), Some(15.0), Some(25.0), false).unwrap();
        let est = load_hltb_times(&conn).unwrap().remove("100").unwrap();
        assert_eq!(est.main, Some(10.0));
        assert!(!est.needs_review);

        upsert_hltb_time(&conn, "100", Some(11.0), None, None, true).unwrap();
        let est = load_hltb_times(&conn).unwrap().remove("100").unwrap();
        assert_eq!(est.main, Some(11.0));
        assert!(est.needs_review);
    }

    fn shared(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT appid, name FROM shared_games ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }

    fn game(name: &str) -> OwnedGame {
        OwnedGame { name: name.into(), playtime_minutes: 0, installed: None }
    }

    #[test]
    fn replacing_a_store_mirrors_its_games_by_name_and_follows_a_rename() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        replace_owned_games(&conn, "a", &[("1".to_string(), game("One")), ("2".to_string(), game("Two"))].into()).unwrap();
        assert_eq!(shared(&conn), [("1".into(), "One".into()), ("2".into(), "Two".into())]);
        replace_owned_games(&conn, "a", &[("1".to_string(), game("One Renamed")), ("2".to_string(), game("Two"))].into()).unwrap();
        assert_eq!(shared(&conn)[0].1, "One Renamed");
    }

    #[test]
    fn a_game_the_store_drops_leaves_the_mirror_but_one_another_account_owns_stays() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        replace_owned_games(&conn, "a", &[("1".to_string(), game("One")), ("2".to_string(), game("Two"))].into()).unwrap();
        replace_owned_games(&conn, "b", &[("2".to_string(), game("Two"))].into()).unwrap();
        replace_owned_games(&conn, "a", &HashMap::new()).unwrap();
        assert_eq!(shared(&conn), [("2".into(), "Two".into())]);
    }

    #[test]
    fn a_row_adopted_from_another_device_survives_a_store_read_and_loses_to_an_owned_game() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO shared_games (appid, name) VALUES ('9', 'Peer Nine'), ('1', 'Peer One')", []).unwrap();
        replace_owned_games(&conn, "a", &[("1".to_string(), game("One"))].into()).unwrap();
        replace_owned_games(&conn, "a", &[("1".to_string(), game("One"))].into()).unwrap();
        assert_eq!(shared(&conn), [("1".into(), "One".into()), ("9".into(), "Peer Nine".into())]);
        let only = load_shared_only_games(&conn).unwrap();
        assert_eq!(only.keys().collect::<Vec<_>>(), ["9"]);
        assert!(game_known(&conn, "9").unwrap());
    }
}
