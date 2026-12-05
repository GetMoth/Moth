//! Import from Bottles and Faugus Launcher: finds their files in the places they keep them on
//! Linux (`moth_core::installed::locations`) and reads them read-only, capped like a picked file
//! (Bottles' YAML files at `bottles::MAX_FILE_BYTES`, checked before reading).
//! The parsing is `moth_core::library_import`; rationale in its README.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use moth_core::data_io::decode_text;
use moth_core::installed::locations::{locations, PathEnv};
use moth_core::library_import::bottles::{self, BottleFile, BottlesFiles, PlayTotal};
use rusqlite::{Connection, OpenFlags};

use crate::data_io::read_text_capped_from;

/// More bottles than this in one folder are not read; nobody keeps that many.
const MAX_BOTTLES: usize = 500;

fn path_env() -> PathEnv {
    let vars: BTreeMap<String, String> = PathEnv::VARS.iter().filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v))).collect();
    PathEnv { os: crate::commands::current_os(), home: std::env::var("HOME").ok().filter(|h| !h.is_empty()), vars }
}

/// Bottles' folder: the first of its known places that holds a `library.yml` or a `bottles` folder.
pub fn default_bottles() -> Option<PathBuf> {
    locations(&path_env()).bottles.into_iter().map(PathBuf::from).find(|p| p.join("library.yml").is_file() || p.join("bottles").is_dir())
}

/// Faugus Launcher's `games.json`: the first of its known places that exists.
pub fn default_faugus() -> Option<PathBuf> {
    locations(&path_env()).faugus.into_iter().map(PathBuf::from).find(|p| p.is_file())
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|_| moth_core::i18n::i18n_key("That file could not be opened.").to_string())?;
    read_text_capped_from(file)
}

/// Bottles' own play time, from `process_metrics.sqlite`. Missing or unreadable is no play time.
fn play_totals(base: &Path) -> Vec<PlayTotal> {
    let db = base.join("process_metrics.sqlite");
    if !db.is_file() {
        return Vec::new();
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let read = || -> rusqlite::Result<Vec<PlayTotal>> {
        let conn = Connection::open_with_flags(crate::installed_scan::sqlite_uri(&db), flags)?;
        let mut stmt = conn.prepare("SELECT bottle_name, program_name, total_seconds FROM playtime_totals")?;
        let rows = stmt.query_map([], |r| Ok(PlayTotal { bottle: r.get(0)?, program: r.get(1)?, seconds: r.get::<_, i64>(2)? as f64 }))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// A Bottles file's text, or `None` when it is over `bottles::MAX_FILE_BYTES`. Its size is checked
/// before anything is read, and the read stops one byte past the cap in case it grew meanwhile.
pub fn read_bottles_text(path: &Path) -> Result<Option<String>, String> {
    let file = std::fs::File::open(path).map_err(|_| moth_core::i18n::i18n_key("That file could not be opened.").to_string())?;
    if file.metadata().is_ok_and(|m| m.len() > bottles::MAX_FILE_BYTES) {
        return Ok(None);
    }
    read_bottles_from(file)
}

/// Reads at most one byte past `bottles::MAX_FILE_BYTES`; `None` when there was more than the cap.
pub fn read_bottles_from(reader: impl Read) -> Result<Option<String>, String> {
    let mut bytes = Vec::new();
    reader.take(bottles::MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|_| moth_core::i18n::i18n_key("That file could not be read.").to_string())?;
    Ok((bytes.len() as u64 <= bottles::MAX_FILE_BYTES).then(|| decode_text(&bytes)))
}

/// Everything Bottles keeps in its folder: the Library, each bottle's `bottle.yml` (a bottle
/// that cannot be opened is left out; one over the size cap is named, unread, for the report),
/// and the play time it counted.
pub fn read_bottles_folder(base: &Path) -> Result<BottlesFiles, String> {
    let library_path = base.join("library.yml");
    let library = if library_path.is_file() { read_bottles_text(&library_path)? } else { None };
    let library_too_large = library.is_none() && library_path.is_file();
    let mut folders: Vec<PathBuf> = std::fs::read_dir(base.join("bottles")).map(|dir| dir.flatten().map(|e| e.path()).filter(|p| p.join("bottle.yml").is_file()).collect()).unwrap_or_default();
    folders.sort();
    folders.truncate(MAX_BOTTLES);
    let (mut bottles, mut too_large) = (Vec::new(), Vec::new());
    for dir in &folders {
        let Some(folder) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        match read_bottles_text(&dir.join("bottle.yml")) {
            Ok(Some(text)) => bottles.push(BottleFile { folder, text }),
            Ok(None) => too_large.push(folder),
            Err(_) => {}
        }
    }
    Ok(BottlesFiles { library, bottles, play: play_totals(base), library_too_large, too_large })
}

/// A file picked for Bottles: its `library.yml` brings the bottles next to it; any other file is
/// read as one bottle's `bottle.yml`.
pub fn read_picked_bottles(path: &Path) -> Result<BottlesFiles, String> {
    if path.file_name().is_some_and(|n| n == "library.yml") {
        if let Some(base) = path.parent() {
            return read_bottles_folder(base);
        }
    }
    let folder = path.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(match read_bottles_text(path)? {
        Some(text) => single_bottles_file(text, folder),
        None => too_large_bottle(folder),
    })
}

/// A picked Bottles file that was over the size cap: one bottle, named for the report and unread.
pub fn too_large_bottle(folder: String) -> BottlesFiles {
    BottlesFiles { too_large: vec![folder], ..BottlesFiles::default() }
}

/// One Bottles file's text, as the Library or as one bottle.
pub fn single_bottles_file(text: String, folder: String) -> BottlesFiles {
    if bottles::is_library(&text) {
        BottlesFiles { library: Some(text), ..BottlesFiles::default() }
    } else {
        BottlesFiles { bottles: vec![BottleFile { folder, text }], ..BottlesFiles::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_a_bottles_folder_with_its_library_bottles_and_play_time() {
        let base = temp("bottles");
        std::fs::write(base.join("library.yml"), "a:\n  bottle:\n    name: Games\n  id: x1\n  name: Disco Elysium\n").unwrap();
        std::fs::create_dir_all(base.join("bottles/Games")).unwrap();
        std::fs::write(base.join("bottles/Games/bottle.yml"), "External_Programs:\n    p1:\n        id: p1\n        name: Hades\nName: Games\n").unwrap();
        std::fs::create_dir_all(base.join("bottles/Empty")).unwrap();
        let conn = Connection::open(base.join("process_metrics.sqlite")).unwrap();
        conn.execute_batch("CREATE TABLE playtime_totals (bottle_id TEXT, bottle_name TEXT, program_id TEXT, program_name TEXT, program_path TEXT, total_seconds INTEGER, sessions_count INTEGER, last_played INTEGER); INSERT INTO playtime_totals VALUES ('Games','Games','h','Hades','C:\\h.exe',7200,3,0);").unwrap();
        drop(conn);
        let files = read_bottles_folder(&base).unwrap();
        assert_eq!((files.library.is_some(), files.bottles.len(), files.play.len()), (true, 1, 1));
        let picked = read_picked_bottles(&base.join("library.yml")).unwrap();
        assert_eq!(picked, files);
        let one = read_picked_bottles(&base.join("bottles/Games/bottle.yml")).unwrap();
        assert_eq!((one.library, one.bottles[0].folder.as_str()), (None, "Games"));
        let parsed = bottles::parse(moth_core::i18n::Lang::English, &files).unwrap();
        let rows: Vec<_> = parsed.rows.iter().map(|r| (r.name.as_str(), r.hours)).collect();
        assert_eq!(rows, [("Hades", Some(2.0)), ("Disco Elysium", None)]);
        std::fs::remove_dir_all(&base).ok();
    }

    /// A valid bottle.yml of exactly `len` bytes: one program, padded with a comment line.
    fn bottle_of_len(name: &str, len: usize) -> String {
        let mut text = format!("External_Programs:\n    p:\n        id: p-{name}\n        name: {name}\nName: {name}\n#");
        text.push_str(&"x".repeat(len - text.len() - 1));
        text.push('\n');
        text
    }

    #[test]
    fn a_bottle_over_the_size_cap_is_named_unread_and_the_others_still_read() {
        let base = temp("bottles-cap");
        let cap = bottles::MAX_FILE_BYTES as usize;
        for (folder, len) in [("Huge", 2 * 1024 * 1024), ("Under", cap - 1), ("At", cap), ("Over", cap + 1), ("Small", 120)] {
            std::fs::create_dir_all(base.join("bottles").join(folder)).unwrap();
            std::fs::write(base.join("bottles").join(folder).join("bottle.yml"), bottle_of_len(folder, len)).unwrap();
        }
        let files = read_bottles_folder(&base).unwrap();
        let read: Vec<_> = files.bottles.iter().map(|b| (b.folder.as_str(), b.text.len())).collect();
        assert_eq!(read, [("At", cap), ("Small", 120), ("Under", cap - 1)]);
        assert_eq!(files.too_large, ["Huge", "Over"]);
        assert!(!files.library_too_large);
        let one = read_picked_bottles(&base.join("bottles/Huge/bottle.yml")).unwrap();
        assert_eq!((one.bottles.len(), one.too_large), (0, vec!["Huge".to_string()]));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_library_over_the_size_cap_is_flagged_and_the_bottles_still_read() {
        let base = temp("bottles-cap-library");
        std::fs::write(base.join("library.yml"), "#".repeat(2 * 1024 * 1024)).unwrap();
        std::fs::create_dir_all(base.join("bottles/Games")).unwrap();
        std::fs::write(base.join("bottles/Games/bottle.yml"), bottle_of_len("Hades", 200)).unwrap();
        let files = read_picked_bottles(&base.join("library.yml")).unwrap();
        assert_eq!((files.library, files.library_too_large, files.bottles.len()), (None, true, 1));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_read_stops_one_byte_past_the_cap_even_when_the_size_looked_fine() {
        let cap = bottles::MAX_FILE_BYTES;
        assert_eq!(read_bottles_from(std::io::repeat(b'#').take(cap)).unwrap().map(|t| t.len() as u64), Some(cap));
        assert_eq!(read_bottles_from(std::io::repeat(b'#').take(u64::MAX)).unwrap(), None, "an endless file is not read to its end");
    }

    #[test]
    fn a_folder_without_play_time_or_bottles_still_reads() {
        let base = temp("bottles-bare");
        std::fs::write(base.join("library.yml"), "{}\n").unwrap();
        std::fs::write(base.join("process_metrics.sqlite"), b"not a database").unwrap();
        let files = read_bottles_folder(&base).unwrap();
        assert!(files.bottles.is_empty() && files.play.is_empty() && files.library.is_some());
        std::fs::remove_dir_all(&base).ok();
    }
}
