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
const MAX_ROWS: usize = 200_000;

const SQL: &str = "SELECT lr.releaseKey, \
    (SELECT json_extract(gp.value, '$.title') FROM GamePieces gp JOIN GamePieceTypes gt ON gt.id = gp.gamePieceTypeId WHERE gp.releaseKey = lr.releaseKey AND gt.type LIKE '%title' LIMIT 1), \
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
        std::fs::create_dir_all(&dir).ok()?;
        Some(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies the database and its `-wal` and `-shm` beside it, so writes Galaxy has not folded in yet are seen.
fn copy_db(db: &Path, into: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(db).ok()?;
    if !meta.is_file() || meta.len() > MAX_DB_BYTES {
        return None;
    }
    let target = into.join("galaxy.db");
    std::fs::copy(db, &target).ok()?;
    for suffix in ["-wal", "-shm"] {
        let mut from = db.as_os_str().to_owned();
        from.push(suffix);
        let mut to = target.as_os_str().to_owned();
        to.push(suffix);
        if Path::new(&from).is_file() {
            let _ = std::fs::copy(&from, &to);
        }
    }
    Some(target)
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
    Some(galaxy::owned_games(&rows_of(&conn)?))
}

/// What Galaxy holds for GOG and Epic, in the shape of the Heroic library so the sync takes either.
pub fn read(paths: &PathEnv) -> HeroicLibrary {
    let mut out = HeroicLibrary::default();
    for db in locations(paths).galaxy_dbs {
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

fn richer(galaxy: HashMap<String, OwnedGame>, heroic: HashMap<String, OwnedGame>) -> (HashMap<String, OwnedGame>, LocalSource) {
    match (galaxy.len(), heroic.len()) {
        (0, 0) => (HashMap::new(), LocalSource::None),
        (g, h) if g >= h => (galaxy, LocalSource::Galaxy),
        _ => (heroic, LocalSource::Heroic),
    }
}

/// Per store, the source that found more games wins (Galaxy on a tie, it carries hours).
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
             INSERT INTO GamePieceTypes VALUES (1, 'originalTitle'), (2, 'title');
             INSERT INTO LibraryReleases VALUES (1,1,'gog_10'), (2,1,'epic_AAA'), (3,1,'steam_5'), (4,1,'gog_11'), (5,1,'epic_BBB');
             INSERT INTO LicensedReleases VALUES (1,1), (2,1), (3,1), (4,1), (5,0);
             INSERT INTO ReleaseProperties VALUES ('gog_10',0,1,'10'), ('epic_AAA',-1,-1,'A'), ('gog_11',1,1,'11');
             INSERT INTO UserReleaseProperties VALUES (1,'gog_10',0,1);
             INSERT INTO GamePieces VALUES ('gog_10',2,1,'{\"title\":\"Witcher 3\"}',0), ('epic_AAA',2,1,'{\"title\":\"Fortnite\"}',0), ('gog_11',2,1,'{\"title\":\"Witcher DLC\"}',0), ('epic_BBB',2,1,'{\"title\":\"Pass\"}',0);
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
}
