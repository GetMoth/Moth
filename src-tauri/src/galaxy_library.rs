//! GOG Galaxy's database as a local library for GOG and Epic, read with no sign-in. Galaxy keeps the
//! titles and play time of every store it is connected to in `galaxy-2.0.db`; Moth copies the file with
//! its write-ahead log into a scratch folder, opens the copy read-only, and selects only the library
//! tables. `ProductAuthorizations`, `ExternalAccounts` and every other table are never selected. See
//! src-tauri/README.md "GOG Galaxy as a local library".

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use moth_core::installed::galaxy::{self, GalaxyGame, GalaxyRow, GalaxyStore};
use moth_core::installed::locations::{locations, PathEnv};
use rusqlite::{Connection, OpenFlags};

use crate::heroic_library::HeroicLibrary;
use crate::repo::OwnedGame;

const MAX_DB_BYTES: u64 = 2 << 30;
const MAX_WAL_BYTES: u64 = 256 << 20;
const MAX_ROWS: usize = 200_000;

const SQL: &str = "SELECT lr.releaseKey, \
    (SELECT json_extract(gp.value, '$.title') FROM GamePieces gp JOIN GamePieceTypes gt ON gt.id = gp.gamePieceTypeId WHERE gp.releaseKey = lr.releaseKey AND gt.type IN ('title', 'originalTitle') ORDER BY (gt.type = 'title') DESC, gp.languageId LIMIT 1), \
    (SELECT MAX(minutesInGame) FROM GameTimes gt WHERE gt.releaseKey = lr.releaseKey), \
    (SELECT MAX(isOwned) FROM LicensedReleases l WHERE l.libraryId = lr.id), \
    (SELECT MAX(isHidden) FROM UserReleaseProperties u WHERE u.releaseKey = lr.releaseKey), \
    (SELECT MAX(isVisibleInLibrary) FROM ReleaseProperties rp WHERE rp.releaseKey = lr.releaseKey), \
    (SELECT MAX(isDlc) FROM ReleaseProperties rp WHERE rp.releaseKey = lr.releaseKey) \
    FROM LibraryReleases lr WHERE lr.releaseKey LIKE 'gog\\_%' ESCAPE '\\' OR lr.releaseKey LIKE 'epic\\_%' ESCAPE '\\'";

/// A scratch folder removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Option<Self> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.subsec_nanos();
        let dir = std::env::temp_dir().join(format!("moth-galaxy-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).ok()?;
        Some(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Removes scratch folders an earlier crash left behind (they hold a copy of Galaxy's database).
fn sweep_stale() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > std::time::Duration::from_secs(3600));
        if old && e.file_name().to_string_lossy().starts_with("moth-galaxy-") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Copies the database, then its `-wal`, beside each other so writes Galaxy has not folded in yet are
/// seen. The `-shm` is not copied: SQLite rebuilds it from the log. If either file changed while
/// copying, the copy is taken once more; a second change gives up.
fn copy_db(db: &Path, into: &Path) -> Option<PathBuf> {
    let target = into.join("galaxy.db");
    let wal = beside(db, "-wal");
    for _ in 0..2 {
        let before = (stamp(db)?, stamp(&wal));
        if !std::fs::metadata(db).ok()?.is_file() || before.0 .0 > MAX_DB_BYTES || before.1.is_some_and(|w| w.0 > MAX_WAL_BYTES) {
            return None;
        }
        std::fs::copy(db, &target).ok()?;
        let _ = std::fs::remove_file(beside(&target, "-wal"));
        if before.1.is_some() {
            std::fs::copy(&wal, beside(&target, "-wal")).ok()?;
        }
        if before == (stamp(db)?, stamp(&wal)) {
            return Some(target);
        }
    }
    None
}

/// The tables the query reads must be real tables: a planted view of the same name would run its own SQL.
fn has_library_tables(conn: &Connection) -> bool {
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('LibraryReleases','LicensedReleases','ReleaseProperties','UserReleaseProperties','GamePieces','GamePieceTypes','GameTimes')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    n == 7
}

fn rows_of(conn: &Connection) -> Option<Vec<GalaxyRow>> {
    let mut stmt = conn.prepare(SQL).ok()?;
    let rows = stmt
        .query_map([], |r| {
            Ok(GalaxyRow { release_key: r.get(0)?, title: r.get(1).ok().flatten(), minutes: r.get(2).ok().flatten(), is_owned: r.get(3).ok().flatten(), is_hidden: r.get(4).ok().flatten(), is_visible: r.get(5).ok().flatten(), is_dlc: r.get(6).ok().flatten() })
        })
        .ok()?
        .flatten()
        .take(MAX_ROWS)
        .collect();
    Some(rows)
}

/// The GOG and Epic games of one Galaxy database, or `None` when it can't be read as Galaxy's.
pub fn read_db(db: &Path) -> Option<Vec<GalaxyGame>> {
    let scratch = Scratch::new()?;
    let copy = copy_db(db, &scratch.0)?;
    let conn = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    conn.pragma_update(None, "trusted_schema", false).ok()?;
    if !has_library_tables(&conn) {
        return None;
    }
    Some(galaxy::owned_games(&rows_of(&conn)?))
}

/// What Galaxy holds for GOG and Epic, in the shape of the Heroic library so the sync takes either.
pub fn read(paths: &PathEnv) -> HeroicLibrary {
    let mut out = HeroicLibrary::default();
    let dbs = locations(paths).galaxy_dbs;
    if !dbs.is_empty() {
        sweep_stale();
    }
    for db in dbs {
        let Some(games) = read_db(Path::new(&db)) else { continue };
        for g in games {
            let (prefix, target) = match g.store {
                GalaxyStore::Gog => ("gog", &mut out.gog),
                GalaxyStore::Epic => ("epic", &mut out.epic),
            };
            let minutes = g.minutes.map_or(0, |m| i64::try_from(m).unwrap_or(0));
            let row = target.entry(format!("{prefix}:{}", g.id)).or_insert(OwnedGame { name: g.title, playtime_minutes: 0, installed: None });
            row.playtime_minutes = row.playtime_minutes.max(minutes);
        }
    }
    out
}

/// Where a store's local games came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalSource {
    Galaxy,
    Heroic,
    None,
}

fn richer(mut galaxy: HashMap<String, OwnedGame>, heroic: HashMap<String, OwnedGame>) -> (HashMap<String, OwnedGame>, LocalSource) {
    let source = match (galaxy.len(), heroic.len()) {
        (0, 0) => return (HashMap::new(), LocalSource::None),
        (g, h) if g >= h => LocalSource::Galaxy,
        _ => LocalSource::Heroic,
    };
    for (id, game) in heroic {
        match galaxy.get_mut(&id) {
            Some(existing) => {
                existing.playtime_minutes = existing.playtime_minutes.max(game.playtime_minutes);
                if existing.name.trim().is_empty() && !game.name.trim().is_empty() {
                    existing.name = game.name;
                }
                if existing.installed != Some(true) && game.installed.is_some() {
                    existing.installed = game.installed;
                }
            }
            None => {
                galaxy.insert(id, game);
            }
        }
    }
    (galaxy, source)
}

/// Merges Galaxy and Heroic per store (highest hours win per game), naming the larger source (Galaxy on a tie).
pub fn merged(galaxy: HeroicLibrary, heroic: HeroicLibrary) -> (HeroicLibrary, LocalSource, LocalSource) {
    let (gog, gog_source) = richer(galaxy.gog, heroic.gog);
    let (epic, epic_source) = richer(galaxy.epic, heroic.epic);
    (HeroicLibrary { gog, epic }, gog_source, epic_source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(dir: &Path) -> PathBuf {
        let path = dir.join("galaxy-2.0.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE LibraryReleases(id INTEGER PRIMARY KEY, userId INTEGER, releaseKey TEXT);
             CREATE TABLE LicensedReleases(libraryId INTEGER, isOwned INTEGER);
             CREATE TABLE ReleaseProperties(releaseKey TEXT, isDlc INTEGER, isVisibleInLibrary INTEGER, gameId TEXT);
             CREATE TABLE UserReleaseProperties(userId INTEGER, releaseKey TEXT, isHidden INTEGER, hasTagsFetched INTEGER);
             CREATE TABLE GamePieceTypes(id INTEGER PRIMARY KEY, type TEXT);
             CREATE TABLE GamePieces(releaseKey TEXT, gamePieceTypeId INTEGER, userId INTEGER, value TEXT, languageId INTEGER);
             CREATE TABLE GameTimes(userId INTEGER, releaseKey TEXT, minutesInGame INTEGER);
             CREATE TABLE ProductAuthorizations(clientSecret TEXT);
             INSERT INTO GamePieceTypes VALUES (1, 'originalTitle'), (2, 'title'), (3, 'sortingTitle');
             INSERT INTO LibraryReleases VALUES (1,1,'gog_10'), (2,1,'epic_AAA'), (3,1,'steam_5'), (4,1,'gog_11'), (5,1,'epic_BBB');
             INSERT INTO LicensedReleases VALUES (1,1), (2,1), (3,1), (4,1), (5,0);
             INSERT INTO ReleaseProperties VALUES ('gog_10',0,1,'10'), ('epic_AAA',-1,-1,'A'), ('gog_11',1,1,'11');
             INSERT INTO UserReleaseProperties VALUES (1,'gog_10',0,1);
             INSERT INTO GamePieces VALUES ('gog_10',3,1,'{\"title\":\"witcher 3, the\"}',0), ('gog_10',2,1,'{\"title\":\"Witcher 3\"}',0), ('epic_AAA',2,1,'{\"title\":\"Fortnite\"}',0), ('gog_11',2,1,'{\"title\":\"Witcher DLC\"}',0), ('epic_BBB',2,1,'{\"title\":\"Pass\"}',0);
             INSERT INTO GameTimes VALUES (1,'gog_10',600), (1,'epic_AAA',30);
             INSERT INTO ProductAuthorizations VALUES ('secret');",
        )
        .unwrap();
        path
    }

    #[test]
    fn reads_owned_gog_and_epic_with_minutes_from_a_copy_and_leaves_the_original_alone() {
        let scratch = Scratch::new().unwrap();
        let db = fixture(&scratch.0);
        let before = std::fs::metadata(&db).unwrap().len();
        let games = read_db(&db).unwrap();
        let titles: Vec<(&str, Option<u64>)> = games.iter().map(|g| (g.title.as_str(), g.minutes)).collect();
        assert_eq!(titles, [("Fortnite", Some(30)), ("Witcher 3", Some(600))]);
        assert_eq!(std::fs::metadata(&db).unwrap().len(), before);
        assert!(read_db(&scratch.0.join("missing.db")).is_none());
    }

    #[test]
    fn a_view_standing_in_for_a_library_table_is_refused() {
        let scratch = Scratch::new().unwrap();
        let db = fixture(&scratch.0);
        let c = Connection::open(&db).unwrap();
        c.execute_batch("DROP TABLE GameTimes; CREATE VIEW GameTimes AS SELECT 1 AS userId, 'gog_10' AS releaseKey, 5 AS minutesInGame;").unwrap();
        drop(c);
        assert!(read_db(&db).is_none());
    }

    #[test]
    fn a_file_that_is_not_galaxys_gives_nothing() {
        let scratch = Scratch::new().unwrap();
        let junk = scratch.0.join("junk.db");
        std::fs::write(&junk, b"not sqlite at all").unwrap();
        assert!(read_db(&junk).is_none());
    }

    #[test]
    fn the_source_with_more_games_wins_per_store() {
        let game = |n: &str| OwnedGame { name: n.into(), playtime_minutes: 0, installed: None };
        let g = HeroicLibrary { gog: HashMap::from([("gog:1".into(), game("a"))]), epic: HashMap::new() };
        let h = HeroicLibrary { gog: HashMap::new(), epic: HashMap::from([("epic:x".into(), game("b"))]) };
        let (lib, gog, epic) = merged(g, h);
        assert_eq!((gog, epic), (LocalSource::Galaxy, LocalSource::Heroic));
        assert_eq!((lib.gog.len(), lib.epic.len()), (1, 1));
        let (_, a, b) = merged(HeroicLibrary::default(), HeroicLibrary::default());
        assert_eq!((a, b), (LocalSource::None, LocalSource::None));
    }

    #[test]
    fn merges_galaxy_and_heroic_per_game_with_highest_hours_winning() {
        let game = |n: &str, m: i64| OwnedGame { name: n.into(), playtime_minutes: m, installed: None };
        let g = HeroicLibrary {
            gog: HashMap::from([
                ("gog:1".into(), game("Witcher 3", 600)),
                ("gog:2".into(), game("Cyberpunk", 120)),
                ("gog:3".into(), game("Galaxy Only", 30)),
            ]),
            epic: HashMap::from([("epic:a".into(), game("Hades", 400))]),
        };
        let h = HeroicLibrary {
            gog: HashMap::from([
                ("gog:1".into(), game("Witcher 3", 200)),
                ("gog:2".into(), game("Cyberpunk", 300)),
                ("gog:4".into(), game("Heroic Only", 45)),
            ]),
            epic: HashMap::from([
                ("epic:a".into(), game("Hades", 100)),
                ("epic:b".into(), game("Control", 50)),
            ]),
        };
        let (lib, gog, epic) = merged(g, h);
        assert_eq!((gog, epic), (LocalSource::Galaxy, LocalSource::Heroic));
        assert_eq!(lib.gog.len(), 4);
        assert_eq!(lib.gog["gog:1"].playtime_minutes, 600);
        assert_eq!(lib.gog["gog:2"].playtime_minutes, 300);
        assert_eq!(lib.gog["gog:3"].playtime_minutes, 30);
        assert_eq!(lib.gog["gog:4"].playtime_minutes, 45);
        assert_eq!(lib.epic.len(), 2);
        assert_eq!(lib.epic["epic:a"].playtime_minutes, 400);
        assert_eq!(lib.epic["epic:b"].playtime_minutes, 50);
    }
}
