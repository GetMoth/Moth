//! The database half of installed-game detection: which games are installed (and how Moth knows),
//! and the folders the person added. See src-tauri/README.md "Installed games".

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use moth_core::installed::{Install, KnownGame, Source};
use rusqlite::{params, Connection, OptionalExtension};

use crate::repo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRow {
    pub source: String,
    pub path: Option<String>,
    pub last_seen: String,
}

/// An install whose folder and its parent are both gone is kept this long after a scan last saw it (an unplugged
/// drive comes back); after that it is taken to be deleted by hand.
pub const ABSENT_KEEP_DAYS: i64 = 30;

fn long_unseen(last_seen: &str, now: &str) -> bool {
    let at = |t: &str| chrono::DateTime::parse_from_rfc3339(t).ok();
    matches!((at(last_seen), at(now)), (Some(seen), Some(now)) if (now - seen).num_days() >= ABSENT_KEEP_DAYS)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

impl Applied {
    pub fn any(&self) -> bool {
        self.added + self.removed + self.changed > 0
    }
}

/// Every game Moth knows by name: hand-registered ones and each store account's library.
pub fn known_games(conn: &Connection) -> Result<Vec<KnownGame>> {
    let mut stmt = conn.prepare("SELECT appid, name FROM local_games UNION SELECT appid, name FROM owned_games UNION SELECT appid, name FROM shared_games ORDER BY appid")?;
    let rows = stmt.query_map([], |r| Ok(KnownGame { appid: r.get(0)?, name: r.get(1)?, }))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn load_installed(conn: &Connection) -> Result<HashMap<String, InstalledRow>> {
    let mut stmt = conn.prepare("SELECT appid, source, path, last_seen FROM installed_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, InstalledRow { source: r.get(1)?, path: r.get(2)?, last_seen: r.get(3)? })))?.collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(rows)
}

/// Records one install. A scan finding (`by_hand` false) never takes over a hand-added row's source
/// or path, only notes it was seen; adding by hand always wins.
fn upsert(conn: &Connection, install: &Install, now: &str, by_hand: bool) -> Result<bool> {
    let before: Option<(String, Option<String>)> =
        conn.query_row("SELECT source, path FROM installed_games WHERE appid = ?1", [&install.appid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    write_install(conn, install, now, by_hand)?;
    Ok(before.is_none())
}

fn write_install(conn: &Connection, install: &Install, now: &str, by_hand: bool) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?4)
         ON CONFLICT(appid) DO UPDATE SET source = excluded.source, path = excluded.path, last_seen = excluded.last_seen WHERE ?5 OR installed_games.source <> 'manual'",
    )?
    .execute(params![install.appid, install.source.id(), install.path, now, by_hand])?;
    Ok(())
}

/// What a finished scan may take back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removable {
    /// Nothing: the scan could read nowhere, so it learned nothing.
    Nothing,
    /// Everything it did not see.
    Everything,
    /// Only what these sources showed before, and not what sits under a folder that could not be reached.
    Sources { sources: HashSet<Source>, keep_under: Vec<String>, confined: Vec<(Source, Vec<String>)> },
}

/// True when the folder that should hold `path` is there. An install whose own folder is gone while
/// its surroundings are gone too (an unplugged drive, an unmounted share) says nothing about uninstalling.
pub fn root_is_present(path: &str) -> bool {
    std::path::Path::new(path).parent().is_none_or(|dir| dir.is_dir())
}

impl Removable {
    fn allows(&self, row: &InstalledRow, now: &str) -> bool {
        match self {
            Removable::Nothing => false,
            Removable::Everything => true,
            Removable::Sources { sources, keep_under, confined } => {
                let Some(source) = Source::from_id(&row.source).filter(|s| sources.contains(s)) else { return false };
                let path = row.path.as_deref();
                let outside_known = confined.iter().any(|(s, roots)| *s == source && !path.is_some_and(|p| roots.iter().any(|r| under(p, r))));
                let on_absent_root = path.is_some_and(|p| !std::path::Path::new(p).exists() && !root_is_present(p)) && !long_unseen(&row.last_seen, now);
                !outside_known && !on_absent_root && !path.is_some_and(|p| keep_under.iter().any(|d| under(p, d)))
            }
        }
    }
}

/// Records a finished scan. Rows the scan did not see are removed (the game was uninstalled) unless
/// they were added by hand; `remove_stale` is false when the scan could read nowhere at all, so a
/// missing home folder or an unplugged drive never empties the list.
pub fn apply_scan(conn: &Connection, installs: &[Install], now: &str, remove_stale: bool) -> Result<Applied> {
    apply_scan_removing(conn, installs, now, &if remove_stale { Removable::Everything } else { Removable::Nothing })
}

pub fn apply_scan_removing(conn: &Connection, installs: &[Install], now: &str, removable: &Removable) -> Result<Applied> {
    crate::db::write(conn, |tx| {
    let mut applied = Applied::default();
    let before: HashMap<String, InstalledRow> = load_installed(tx)?;
    let mut written: HashSet<&str> = HashSet::new();
    for install in installs {
        let new = !before.contains_key(&install.appid) && !written.contains(install.appid.as_str());
        write_install(tx, install, now, false)?;
        written.insert(&install.appid);
        if new {
            applied.added += 1;
        } else if before.get(&install.appid).is_some_and(|b| b.source != Source::Manual.id() && (b.source != install.source.id() || b.path != install.path)) {
            applied.changed += 1;
        }
    }
    {
        let seen: HashSet<&str> = installs.iter().map(|i| i.appid.as_str()).collect();
        for (appid, row) in &before {
            if row.source != Source::Manual.id() && !seen.contains(appid.as_str()) && removable.allows(row, now) {
                tx.execute("DELETE FROM installed_games WHERE appid = ?1", [appid])?;
                applied.removed += 1;
            }
        }
    }
    Ok(applied)
    })
}

/// A game added by hand counts as installed for good; a scan never takes it back.
pub fn mark_manual(conn: &Connection, appid: &str, path: Option<&str>, now: &str) -> Result<()> {
    upsert(conn, &Install { appid: appid.to_string(), source: Source::Manual, path: path.map(String::from), name: String::new(), exe: None }, now, true)?;
    Ok(())
}

fn is_native_epic(i: &Install) -> bool {
    i.source == Source::Epic && i.exe.is_some() && i.path.is_some()
}

fn under(path: &str, dir: &str) -> bool {
    let (p, d) = (path.replace('\\', "/"), dir.replace('\\', "/"));
    p.strip_prefix(d.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'))
}

/// Records where a game lives so the watcher can tell when it runs. A game found in a game folder
/// gets its folder. A native-launcher Epic game (`hidden` is the appids Moth keeps out of the
/// Library, or `None` when that could not be read, which feeds none) gets its folder and, when the
/// program file is there, the exact program; Steam, Bottles and Faugus games get their folder (a game
/// started outside Moth is then noticed too). A game that already has a program or folder recorded
/// keeps it, unless Moth wrote it for this same install (it equals the install recorded last scan),
/// in which case it follows the install. For rows that `removable` allows removing, what Moth wrote
/// for a game that is no longer installed is removed again; `previous` is `installed_games` before
/// this scan.
pub fn feed_watcher(conn: &Connection, installs: &[Install], previous: &HashMap<String, InstalledRow>, hidden: Option<&HashSet<String>>, remove_stale: bool) -> Result<()> {
    let removable = if remove_stale { Removable::Everything } else { Removable::Nothing };
    feed_watcher_removing(conn, installs, previous, hidden, &removable, "")
}

pub fn feed_watcher_removing(
    conn: &Connection,
    installs: &[Install],
    previous: &HashMap<String, InstalledRow>,
    hidden: Option<&HashSet<String>>,
    removable: &Removable,
    now: &str,
) -> Result<()> {
    crate::db::write(conn, |conn| feed_watcher_in(conn, installs, previous, hidden, removable, now))
}

fn feed_watcher_in(
    conn: &Connection,
    installs: &[Install],
    previous: &HashMap<String, InstalledRow>,
    hidden: Option<&HashSet<String>>,
    removable: &Removable,
    now: &str,
) -> Result<()> {
    let exes = repo::load_exe_paths(conn)?;
    let dirs = repo::load_game_dirs(conn)?;
    for i in installs.iter().filter(|i| i.source == Source::Folder) {
        let Some(path) = &i.path else { continue };
        if !exes.contains_key(&i.appid) && !dirs.contains_key(&i.appid) {
            repo::set_game_dir(conn, &i.appid, path)?;
        }
    }
    let old_dir = |appid: &str| previous.get(appid).filter(|r| r.source == Source::Epic.id()).and_then(|r| r.path.clone());
    for i in installs.iter().filter(|i| matches!(i.source, Source::Steam | Source::Bottles | Source::Faugus)) {
        if matches!(i.source, Source::Bottles | Source::Faugus) && hidden.is_some_and(|h| h.contains(&i.appid)) {
            continue;
        }
        let Some(path) = &i.path else { continue };
        let ours = previous.get(&i.appid).filter(|r| r.source == i.source.id()).and_then(|r| r.path.as_ref());
        if !exes.contains_key(&i.appid) && dirs.get(&i.appid).is_none_or(|d| Some(d) == ours) {
            repo::set_game_dir(conn, &i.appid, path)?;
        }
    }
    for i in installs.iter().filter(|i| is_native_epic(i)) {
        let (Some(dir), Some(exe), Some(hidden)) = (&i.path, &i.exe, hidden) else { continue };
        if hidden.contains(&i.appid) {
            continue;
        }
        let ours = old_dir(&i.appid);
        if dirs.get(&i.appid).is_none_or(|d| Some(d) == ours.as_ref()) {
            repo::set_game_dir(conn, &i.appid, dir)?;
        }
        let program = std::path::Path::new(dir).join(exe);
        let mine = |existing: &String| ours.as_deref().is_some_and(|o| under(existing, o));
        if program.is_file() && exes.get(&i.appid).is_none_or(mine) {
            repo::set_exe_path(conn, &i.appid, &program.to_string_lossy())?;
        }
    }
    let present: HashSet<&str> = installs.iter().map(|i| i.appid.as_str()).collect();
    let tracked = |s: &str| s == Source::Epic.id() || s == Source::Steam.id() || s == Source::Bottles.id() || s == Source::Faugus.id();
    for (appid, row) in previous.iter().filter(|(a, r)| tracked(&r.source) && !present.contains(a.as_str()) && removable.allows(r, now)) {
        let Some(dir) = &row.path else { continue };
        if dirs.get(appid) == Some(dir) {
            conn.execute("DELETE FROM game_dirs WHERE appid = ?1", [appid])?;
        }
        if exes.get(appid).is_some_and(|e| under(e, dir)) {
            conn.execute("DELETE FROM exe_paths WHERE appid = ?1", [appid])?;
        }
    }
    Ok(())
}

pub fn list_folders(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT path FROM game_folders ORDER BY added_at, path")?;
    let rows = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

/// False when the folder (compared without regard to slashes or Windows case) is already listed.
pub fn add_folder(conn: &Connection, path: &str, now: &str) -> Result<bool> {
    if list_folders(conn)?.iter().any(|p| moth_core::installed::folders::same_folder(p, path)) {
        return Ok(false);
    }
    conn.execute("INSERT INTO game_folders (path, added_at) VALUES (?1, ?2)", params![path, now])?;
    Ok(true)
}

pub fn remove_folder(conn: &Connection, path: &str) -> Result<bool> {
    Ok(conn.execute("DELETE FROM game_folders WHERE path = ?1", [path])? > 0)
}

/// A game's program, folder and installed mark at one moment, for undoing an add that attached them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocationState {
    pub exe: Option<String>,
    pub dir: Option<String>,
    pub installed: Option<InstalledRow>,
}

pub fn location_state(conn: &Connection, appid: &str) -> Result<LocationState> {
    Ok(LocationState {
        exe: conn.query_row("SELECT path FROM exe_paths WHERE appid = ?1", [appid], |r| r.get(0)).optional()?,
        dir: conn.query_row("SELECT directory FROM game_dirs WHERE appid = ?1", [appid], |r| r.get(0)).optional()?,
        installed: conn.query_row("SELECT source, path, last_seen FROM installed_games WHERE appid = ?1", [appid], |r| Ok(InstalledRow { source: r.get(0)?, path: r.get(1)?, last_seen: r.get(2)? })).optional()?,
    })
}

/// Puts back what an add replaced, field by field, and only where the value is still the one the add wrote.
pub fn restore_location(conn: &Connection, appid: &str, before: &LocationState, after: &LocationState) -> Result<()> {
    let now = location_state(conn, appid)?;
    if now.exe == after.exe && before.exe != after.exe {
        match &before.exe {
            Some(p) => repo::set_exe_path(conn, appid, p)?,
            None => drop(conn.execute("DELETE FROM exe_paths WHERE appid = ?1", [appid])?),
        }
    }
    if now.dir == after.dir && before.dir != after.dir {
        match &before.dir {
            Some(d) => repo::set_game_dir(conn, appid, d)?,
            None => drop(conn.execute("DELETE FROM game_dirs WHERE appid = ?1", [appid])?),
        }
    }
    if now.installed == after.installed && before.installed != after.installed {
        match &before.installed {
            Some(row) => drop(conn.execute("UPDATE installed_games SET source = ?2, path = ?3 WHERE appid = ?1", params![appid, row.source, row.path])?),
            None => drop(conn.execute("DELETE FROM installed_games WHERE appid = ?1", [appid])?),
        }
    }
    Ok(())
}

/// Undoing a hand-added game: its install row, program and folder go with it.
pub fn forget_game(conn: &Connection, appid: &str) -> Result<()> {
    for sql in ["DELETE FROM installed_games WHERE appid = ?1", "DELETE FROM exe_paths WHERE appid = ?1", "DELETE FROM game_dirs WHERE appid = ?1"] {
        conn.execute(sql, [appid])?;
    }
    Ok(())
}

/// A game's `installed_games` row with every column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledFull {
    pub source: String,
    pub path: Option<String>,
    pub detected_at: String,
    pub last_seen: String,
}

/// What "Remove from installed" took away: the install row, the program and the folder, as they were.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Removed {
    pub installed: Option<InstalledFull>,
    pub exe: Option<String>,
    pub dir: Option<String>,
}

/// "Remove from installed": the game's install row, program and folder go in one write; answers what they were.
pub fn remove_game(conn: &Connection, appid: &str) -> Result<Removed> {
    crate::db::write(conn, |tx| {
        let installed = tx
            .query_row("SELECT source, path, detected_at, last_seen FROM installed_games WHERE appid = ?1", [appid], |r| Ok(InstalledFull { source: r.get(0)?, path: r.get(1)?, detected_at: r.get(2)?, last_seen: r.get(3)? }))
            .optional()?;
        let exe = tx.query_row("SELECT path FROM exe_paths WHERE appid = ?1", [appid], |r| r.get(0)).optional()?;
        let dir = tx.query_row("SELECT directory FROM game_dirs WHERE appid = ?1", [appid], |r| r.get(0)).optional()?;
        forget_game(tx, appid)?;
        Ok(Removed { installed, exe, dir })
    })
}

/// Undo of `remove_game`: each row comes back as it was, unless that slot was filled again since (a scan found the game,
/// or a program or folder was chosen); the newer one stays. Nothing could come back: `NothingToUndo`.
pub fn restore_removed(conn: &Connection, appid: &str, removed: &Removed) -> Result<()> {
    crate::db::write(conn, |tx| {
        let mut put = 0;
        if let Some(row) = &removed.installed {
            put += tx.execute(
                "INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(appid) DO NOTHING",
                params![appid, row.source, row.path, row.detected_at, row.last_seen],
            )?;
        }
        if let Some(exe) = &removed.exe {
            put += tx.execute("INSERT INTO exe_paths (appid, path) VALUES (?1, ?2) ON CONFLICT(appid) DO NOTHING", params![appid, exe])?;
        }
        if let Some(dir) = &removed.dir {
            put += tx.execute("INSERT INTO game_dirs (appid, directory) VALUES (?1, ?2) ON CONFLICT(appid) DO NOTHING", params![appid, dir])?;
        }
        if put == 0 && *removed != Removed::default() {
            return Err(crate::undo::NothingToUndo.into());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn install(appid: &str, source: Source, path: &str) -> Install {
        Install { appid: appid.into(), source, path: Some(path.into()), name: appid.into(), exe: None }
    }

    #[test]
    fn a_scan_adds_updates_and_keeps_detection_time() {
        let conn = db();
        let first = apply_scan(&conn, &[install("1", Source::Steam, "/a")], "t1", true).unwrap();
        assert_eq!(first, Applied { added: 1, removed: 0, changed: 0 });
        let second = apply_scan(&conn, &[install("1", Source::Steam, "/a")], "t2", true).unwrap();
        assert!(!second.any(), "the same scan twice changes nothing a view would show");
        let moved = apply_scan(&conn, &[install("1", Source::Steam, "/b")], "t3", true).unwrap();
        assert_eq!(moved.changed, 1);
        let (detected, seen): (String, String) = conn.query_row("SELECT detected_at, last_seen FROM installed_games WHERE appid = '1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((detected.as_str(), seen.as_str()), ("t1", "t3"));
    }

    #[test]
    fn a_game_found_twice_in_one_scan_counts_as_added_once_and_the_last_find_wins() {
        let conn = db();
        apply_scan(&conn, &[install("1", Source::Steam, "/a")], "t1", true).unwrap();
        let out = apply_scan(&conn, &[install("1", Source::Steam, "/a"), install("2", Source::Steam, "/b"), install("2", Source::Folder, "/c")], "t2", true).unwrap();
        assert_eq!(out, Applied { added: 1, removed: 0, changed: 0 });
        let rows = load_installed(&conn).unwrap();
        assert_eq!((rows["2"].source.as_str(), rows["2"].path.as_deref()), ("folder", Some("/c")));
    }

    #[test]
    fn games_the_scan_no_longer_sees_are_removed_but_hand_added_ones_stay() {
        let conn = db();
        apply_scan(&conn, &[install("1", Source::Steam, "/a"), install("2", Source::Gog, "/b")], "t1", true).unwrap();
        mark_manual(&conn, "local:x", Some("/x"), "t1").unwrap();
        let out = apply_scan(&conn, &[install("1", Source::Steam, "/a")], "t2", true).unwrap();
        assert_eq!(out.removed, 1);
        let kept = load_installed(&conn).unwrap();
        assert_eq!(kept.keys().cloned().collect::<std::collections::BTreeSet<_>>(), ["1".to_string(), "local:x".to_string()].into());
        assert_eq!(kept["local:x"].source, "manual");
    }

    #[test]
    fn a_scan_never_takes_over_a_hand_added_row() {
        let conn = db();
        mark_manual(&conn, "local:x", Some("/g/x/x.sh"), "t1").unwrap();
        let out = apply_scan(&conn, &[install("local:x", Source::Folder, "/g/x"), install("local:y", Source::Heroic, "/h/y")], "t2", true).unwrap();
        assert_eq!(out, Applied { added: 1, removed: 0, changed: 0 }, "nothing about the hand-added game changed");
        let rows = load_installed(&conn).unwrap();
        assert_eq!((rows["local:x"].source.as_str(), rows["local:x"].path.as_deref()), ("manual", Some("/g/x/x.sh")));
        mark_manual(&conn, "local:y", Some("/y/y.sh"), "t3").unwrap();
        assert_eq!(load_installed(&conn).unwrap()["local:y"].source, "manual", "adding by hand takes a scanned row over");
        assert_eq!(apply_scan(&conn, &[], "t4", true).unwrap().removed, 0);
    }

    #[test]
    fn an_install_on_a_missing_drive_is_kept_for_a_while_and_then_taken_as_deleted() {
        let conn = db();
        let gone = "/moth-test-no-such-drive/Games/Foo";
        apply_scan(&conn, &[install("1", Source::Steam, gone)], "2026-09-01T10:00:00Z", true).unwrap();
        let sources = Removable::Sources { sources: [Source::Steam].into(), keep_under: vec![], confined: vec![] };
        let soon = apply_scan_removing(&conn, &[], "2026-09-20T10:00:00Z", &sources).unwrap();
        assert_eq!(soon.removed, 0, "an unplugged drive comes back");
        let late = apply_scan_removing(&conn, &[], "2026-10-02T10:00:00Z", &sources).unwrap();
        assert_eq!(late.removed, 1, "unseen for {ABSENT_KEEP_DAYS} days: deleted by hand");
    }

    #[test]
    fn a_scan_that_could_read_nowhere_removes_nothing() {
        let conn = db();
        apply_scan(&conn, &[install("1", Source::Steam, "/a")], "t1", true).unwrap();
        let out = apply_scan(&conn, &[], "t2", false).unwrap();
        assert!(!out.any());
        assert_eq!(load_installed(&conn).unwrap().len(), 1);
    }

    #[test]
    fn known_games_cover_local_and_owned() {
        let conn = db();
        repo::insert_local_game(&conn, "local:a", "Alpha").unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', '10', 'Ten', 0)", []).unwrap();
        let names: Vec<String> = known_games(&conn).unwrap().into_iter().map(|g| g.name).collect();
        assert_eq!(names, ["Ten", "Alpha"]);
    }

    #[test]
    fn game_folders_add_once_and_remove() {
        let conn = db();
        assert!(add_folder(&conn, "/home/m/Games", "t1").unwrap());
        assert!(!add_folder(&conn, "/home/m/Games/", "t2").unwrap());
        assert!(add_folder(&conn, "/mnt/g", "t3").unwrap());
        assert_eq!(list_folders(&conn).unwrap(), ["/home/m/Games", "/mnt/g"]);
        assert!(remove_folder(&conn, "/home/m/Games").unwrap() && !remove_folder(&conn, "/home/m/Games").unwrap());
        assert_eq!(list_folders(&conn).unwrap(), ["/mnt/g"]);
    }

    #[test]
    fn folder_finds_feed_the_watcher_without_overriding_what_is_recorded() {
        let conn = db();
        repo::set_exe_path(&conn, "local:a", "/x/a.exe").unwrap();
        let installs = [install("local:a", Source::Folder, "/g/A"), install("local:b", Source::Folder, "/g/B"), install("7", Source::Steam, "/steam/7")];
        feed_watcher(&conn, &installs, &HashMap::new(), None, true).unwrap();
        let dirs = repo::load_game_dirs(&conn).unwrap();
        assert_eq!(dirs.get("local:b").map(String::as_str), Some("/g/B"));
        assert!(!dirs.contains_key("local:a"));
        assert_eq!(dirs.get("7").map(String::as_str), Some("/steam/7"));
    }

    #[test]
    fn forgetting_a_hand_added_game_clears_its_traces() {
        let conn = db();
        mark_manual(&conn, "local:x", Some("/x"), "t").unwrap();
        repo::set_game_dir(&conn, "local:x", "/x").unwrap();
        repo::set_exe_path(&conn, "local:x", "/x/run").unwrap();
        forget_game(&conn, "local:x").unwrap();
        assert!(load_installed(&conn).unwrap().is_empty() && repo::load_game_dirs(&conn).unwrap().is_empty() && repo::load_exe_paths(&conn).unwrap().is_empty());
    }

    fn rows_of(conn: &Connection, appid: &str) -> Removed {
        let installed = conn
            .query_row("SELECT source, path, detected_at, last_seen FROM installed_games WHERE appid = ?1", [appid], |r| Ok(InstalledFull { source: r.get(0)?, path: r.get(1)?, detected_at: r.get(2)?, last_seen: r.get(3)? }))
            .optional()
            .unwrap();
        let state = location_state(conn, appid).unwrap();
        Removed { installed, exe: state.exe, dir: state.dir }
    }

    #[test]
    fn removing_from_installed_then_undo_puts_the_hand_picked_program_and_folder_back_exactly() {
        let conn = db();
        mark_manual(&conn, "local:x", Some("/games/x"), "2026-10-01").unwrap();
        conn.execute("UPDATE installed_games SET last_seen = '2026-11-20' WHERE appid = 'local:x'", []).unwrap();
        repo::set_game_dir(&conn, "local:x", "/games/x").unwrap();
        repo::set_exe_path(&conn, "local:x", "/games/x/bin/run.sh").unwrap();
        repo::set_exe_path(&conn, "local:other", "/other/run").unwrap();
        let before = rows_of(&conn, "local:x");

        let removed = remove_game(&conn, "local:x").unwrap();
        assert_eq!(rows_of(&conn, "local:x"), Removed::default());
        assert_eq!(removed.exe.as_deref(), Some("/games/x/bin/run.sh"));
        assert_eq!(repo::load_exe_paths(&conn).unwrap().get("local:other").map(String::as_str), Some("/other/run"), "only this game's rows go");

        restore_removed(&conn, "local:x", &removed).unwrap();
        assert_eq!(rows_of(&conn, "local:x"), before);
        assert_eq!(removed, before);
        assert_eq!(before.installed.as_ref().map(|r| (r.detected_at.as_str(), r.last_seen.as_str())), Some(("2026-10-01", "2026-11-20")), "detected and last seen dates come back too");
    }

    #[test]
    fn undo_of_a_removal_keeps_what_was_set_again_since() {
        let conn = db();
        mark_manual(&conn, "local:x", Some("/games/x"), "t1").unwrap();
        repo::set_game_dir(&conn, "local:x", "/games/x").unwrap();
        repo::set_exe_path(&conn, "local:x", "/games/x/run").unwrap();
        let removed = remove_game(&conn, "local:x").unwrap();

        repo::set_exe_path(&conn, "local:x", "/new/run").unwrap();
        restore_removed(&conn, "local:x", &removed).unwrap();
        let Removed { installed, exe, dir } = rows_of(&conn, "local:x");
        assert!(installed.is_some());
        assert_eq!((exe.as_deref(), dir.as_deref()), (Some("/new/run"), Some("/games/x")), "the program chosen since stays; the folder comes back");

        let again = remove_game(&conn, "local:x").unwrap();
        mark_manual(&conn, "local:x", Some("/elsewhere"), "t2").unwrap();
        repo::set_exe_path(&conn, "local:x", "/elsewhere/run").unwrap();
        repo::set_game_dir(&conn, "local:x", "/elsewhere").unwrap();
        let err = restore_removed(&conn, "local:x", &again).unwrap_err();
        assert!(err.is::<crate::undo::NothingToUndo>());
        assert_eq!(location_state(&conn, "local:x").unwrap().exe.as_deref(), Some("/elsewhere/run"));
    }

    #[test]
    fn removing_a_game_with_nothing_listed_is_undone_without_complaint() {
        let conn = db();
        let removed = remove_game(&conn, "local:none").unwrap();
        assert_eq!(removed, Removed::default());
        restore_removed(&conn, "local:none", &removed).unwrap();
    }

    fn native(appid: &str, dir: &str, exe: &str) -> Install {
        Install { exe: Some(exe.into()), ..install(appid, Source::Epic, dir) }
    }

    fn row(dir: &str) -> InstalledRow {
        InstalledRow { source: "epic".into(), path: Some(dir.into()), last_seen: "t".into() }
    }

    fn game_dir(root: &std::path::Path) -> (String, String) {
        let dir = root.join("DeathStranding");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("DeathStranding.exe"), b"").unwrap();
        (dir.to_string_lossy().into_owned(), dir.join("DeathStranding.exe").to_string_lossy().into_owned())
    }

    #[test]
    fn a_native_epic_install_feeds_its_folder_and_program() {
        let root = std::env::temp_dir().join(format!("moth-feed-{}-a", std::process::id()));
        let (dir, exe) = game_dir(&root);
        let conn = db();
        let none = HashSet::new();
        feed_watcher(&conn, &[native("epic:ds", &dir, "DeathStranding.exe")], &HashMap::new(), Some(&none), true).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().get("epic:ds"), Some(&dir));
        assert_eq!(repo::load_exe_paths(&conn).unwrap().get("epic:ds"), Some(&exe));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_program_is_only_recorded_when_the_file_is_in_the_folder() {
        let root = std::env::temp_dir().join(format!("moth-feed-{}-b", std::process::id()));
        let (dir, _) = game_dir(&root);
        let conn = db();
        feed_watcher(&conn, &[native("epic:ds", &dir, "Other.exe")], &HashMap::new(), Some(&HashSet::new()), true).unwrap();
        assert!(repo::load_game_dirs(&conn).unwrap().contains_key("epic:ds") && repo::load_exe_paths(&conn).unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hidden_games_unreadable_hidden_lists_and_other_epic_installs_feed_nothing() {
        let root = std::env::temp_dir().join(format!("moth-feed-{}-c", std::process::id()));
        let (dir, _) = game_dir(&root);
        let conn = db();
        let hidden = HashSet::from(["epic:content".to_string()]);
        let installs = [native("epic:content", &dir, "DeathStranding.exe"), install("epic:manifest", Source::Epic, &dir)];
        feed_watcher(&conn, &installs, &HashMap::new(), Some(&hidden), true).unwrap();
        feed_watcher(&conn, &[native("epic:ds", &dir, "DeathStranding.exe")], &HashMap::new(), None, true).unwrap();
        assert!(repo::load_game_dirs(&conn).unwrap().is_empty() && repo::load_exe_paths(&conn).unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_the_person_recorded_is_kept_but_what_moth_recorded_follows_the_install() {
        let root = std::env::temp_dir().join(format!("moth-feed-{}-d", std::process::id()));
        let (dir, exe) = game_dir(&root);
        let conn = db();
        repo::set_game_dir(&conn, "epic:ds", "/mine").unwrap();
        feed_watcher(&conn, &[native("epic:ds", &dir, "DeathStranding.exe")], &HashMap::from([("epic:ds".to_string(), row("/old"))]), Some(&HashSet::new()), true).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().get("epic:ds").map(String::as_str), Some("/mine"));
        repo::set_game_dir(&conn, "epic:ds", "/old").unwrap();
        repo::set_exe_path(&conn, "epic:ds", "/old/DeathStranding.exe").unwrap();
        feed_watcher(&conn, &[native("epic:ds", &dir, "DeathStranding.exe")], &HashMap::from([("epic:ds".to_string(), row("/old"))]), Some(&HashSet::new()), true).unwrap();
        assert_eq!((repo::load_game_dirs(&conn).unwrap().get("epic:ds"), repo::load_exe_paths(&conn).unwrap().get("epic:ds")), (Some(&dir), Some(&exe)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn uninstalling_removes_what_moth_recorded_and_only_that() {
        let conn = db();
        repo::set_game_dir(&conn, "epic:ds", "/g/DS").unwrap();
        repo::set_exe_path(&conn, "epic:ds", "/g/DS/DeathStranding.exe").unwrap();
        repo::set_game_dir(&conn, "epic:kept", "/elsewhere").unwrap();
        let previous = HashMap::from([("epic:ds".to_string(), row("/g/DS")), ("epic:kept".to_string(), row("/g/K"))]);
        feed_watcher(&conn, &[], &previous, Some(&HashSet::new()), false).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().len(), 2, "a scan that read nothing removes nothing");
        feed_watcher(&conn, &[], &previous, Some(&HashSet::new()), true).unwrap();
        let dirs = repo::load_game_dirs(&conn).unwrap();
        assert!(!dirs.contains_key("epic:ds") && dirs.contains_key("epic:kept") && repo::load_exe_paths(&conn).unwrap().is_empty());
    }
    #[test]
    fn a_steam_install_feeds_the_watcher_its_folder_and_keeps_what_the_person_set() {
        let conn = db();
        let steam = |dir: &str| InstalledRow { source: "steam".into(), path: Some(dir.into()), last_seen: "t".into() };
        feed_watcher(&conn, &[install("230410", Source::Steam, "/s/Warframe"), install("7", Source::Steam, "/s/Mine")], &HashMap::new(), None, false).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().get("230410").map(String::as_str), Some("/s/Warframe"));
        repo::set_game_dir(&conn, "7", "/chosen").unwrap();
        feed_watcher(&conn, &[install("7", Source::Steam, "/s/Mine")], &HashMap::new(), None, false).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().get("7").map(String::as_str), Some("/chosen"));
        let previous = HashMap::from([("230410".to_string(), steam("/s/Warframe"))]);
        feed_watcher(&conn, &[install("230410", Source::Steam, "/t/Warframe")], &previous, None, false).unwrap();
        assert_eq!(repo::load_game_dirs(&conn).unwrap().get("230410").map(String::as_str), Some("/t/Warframe"));
        feed_watcher(&conn, &[], &HashMap::from([("230410".to_string(), steam("/t/Warframe"))]), None, true).unwrap();
        assert!(!repo::load_game_dirs(&conn).unwrap().contains_key("230410"));
    }

    #[test]
    fn bottles_and_faugus_installs_feed_watcher_folders_and_respect_hidden_and_manual_paths() {
        let root = std::env::temp_dir().join(format!("moth-feed-bf-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let alpha = root.join("Alpha").to_string_lossy().into_owned();
        let hidden_dir = root.join("Hidden").to_string_lossy().into_owned();
        let beta = root.join("Beta").to_string_lossy().into_owned();
        let mine = root.join("Mine").to_string_lossy().into_owned();
        let exe_dir = root.join("Exe").to_string_lossy().into_owned();

        let conn = db();
        let hidden = HashSet::from(["local:hidden-bottle".to_string()]);
        repo::set_game_dir(&conn, "local:manual-faugus", "/chosen").unwrap();
        repo::set_exe_path(&conn, "local:manual-exe", "/manual/game.exe").unwrap();
        let installs = [
            install("local:bottles-game", Source::Bottles, &alpha),
            install("local:hidden-bottle", Source::Bottles, &hidden_dir),
            install("local:faugus-game", Source::Faugus, &beta),
            install("local:manual-faugus", Source::Faugus, &mine),
            install("local:manual-exe", Source::Bottles, &exe_dir),
        ];
        feed_watcher(&conn, &installs, &HashMap::new(), Some(&hidden), true).unwrap();
        let dirs = repo::load_game_dirs(&conn).unwrap();
        assert_eq!(dirs.get("local:bottles-game"), Some(&alpha));
        assert_eq!(dirs.get("local:faugus-game"), Some(&beta));
        assert!(!dirs.contains_key("local:hidden-bottle"), "hidden installs must not feed watcher");
        assert_eq!(dirs.get("local:manual-faugus").map(String::as_str), Some("/chosen"), "manual game_dir stays");
        assert!(!dirs.contains_key("local:manual-exe"), "manual exe_path stays untouched");

        let prev = HashMap::from([
            ("local:bottles-game".to_string(), InstalledRow { source: "bottles".into(), path: Some(alpha.clone()), last_seen: "2026-10-01T00:00:00Z".into() }),
            ("local:faugus-game".to_string(), InstalledRow { source: "faugus".into(), path: Some(beta.clone()), last_seen: "2026-10-01T00:00:00Z".into() }),
        ]);
        // Only Bottles was scanned (no Epic): Bottles stale dir is removed, unread Faugus dir is kept.
        let bottles_only = Removable::Sources {
            sources: HashSet::from([Source::Bottles]),
            keep_under: vec![],
            confined: vec![],
        };
        feed_watcher_removing(&conn, &[], &prev, Some(&hidden), &bottles_only, "2026-10-01T01:00:00Z").unwrap();
        let mid = repo::load_game_dirs(&conn).unwrap();
        assert!(!mid.contains_key("local:bottles-game"), "uninstalled Bottles dir should clear even without Epic");
        assert_eq!(mid.get("local:faugus-game"), Some(&beta), "unread Faugus dir must stay");

        // Epic readable alone must NOT delete unread Faugus dir.
        let epic_only = Removable::Sources {
            sources: HashSet::from([Source::Epic]),
            keep_under: vec![],
            confined: vec![],
        };
        feed_watcher_removing(&conn, &[], &prev, Some(&hidden), &epic_only, "2026-10-01T01:00:00Z").unwrap();
        assert!(repo::load_game_dirs(&conn).unwrap().contains_key("local:faugus-game"), "Epic readability must not wipe Faugus dir");

        // Once Faugus is readable, its stale dir clears too.
        feed_watcher(&conn, &[], &prev, Some(&hidden), true).unwrap();
        let after = repo::load_game_dirs(&conn).unwrap();
        assert!(!after.contains_key("local:bottles-game") && !after.contains_key("local:faugus-game"));
        std::fs::remove_dir_all(&root).ok();
    }
}
