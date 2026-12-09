//! The art folder's file naming, all in one place. Everything is flat in `data_dir/art/`, named
//! `{key}_{kind}.{ext}` where the key comes only from `sanitize_art_key` (so no name can leave the
//! folder) and the kind is one of `moth_core::covers::ArtKind`. Beside them: `{key}_cover.miss`,
//! `{key}_lutris.miss`, `{key}_sgdb.miss` and `{key}_hero.miss` (empty files whose modification time is the failed attempt), `.part`
//! temp files renamed into place, and `{key}_try{n}.{ext}` (lutris.net) and `{key}_sgdbtry{n}.{ext}` (SteamGridDB) thumbnails for the search
//! dialog, one set per source so the two tabs never share a slot.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use moth_core::covers::{sanitize_art_key, ArtKind};

use crate::commands::ART_EXTENSIONS;

const SECS_PER_DAY: u64 = 86_400;
/// The search dialog offers this many pictures.
pub const PICKER_SLOTS: usize = 6;

/// Which source a `.miss` marker belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MissKind {
    Store,
    Lutris,
    Sgdb,
    Hero,
    /// The picture a store connector named (`connector_art`).
    Connector,
}

impl MissKind {
    fn suffix(self) -> &'static str {
        match self {
            MissKind::Store => "cover",
            MissKind::Lutris => "lutris",
            MissKind::Sgdb => "sgdb",
            MissKind::Hero => "hero",
            MissKind::Connector => "store",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArtFile {
    pub kind: ArtKind,
    pub name: String,
    pub modified: SystemTime,
}

/// Every art file in the folder, read in one pass: the cover map and the planner need many games.
#[derive(Default, Debug)]
pub struct ArtIndex {
    files: HashMap<String, Vec<ArtFile>>,
    misses: HashMap<(String, MissKind), SystemTime>,
}

fn split_name(name: &str) -> Option<(&str, &str, &str)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let (key, suffix) = stem.rsplit_once('_')?;
    Some((key, suffix, ext))
}

fn miss_kind_of(suffix: &str) -> Option<MissKind> {
    [MissKind::Store, MissKind::Lutris, MissKind::Sgdb, MissKind::Hero, MissKind::Connector].into_iter().find(|m| m.suffix() == suffix)
}

impl ArtIndex {
    pub fn scan(art_dir: &Path) -> ArtIndex {
        let mut index = ArtIndex::default();
        let Ok(entries) = std::fs::read_dir(art_dir) else { return index };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let Some(name) = entry.file_name().to_str().map(String::from) else { continue };
            if !meta.is_file() {
                continue;
            }
            index.add(&name, meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        }
        index
    }

    fn add(&mut self, name: &str, len: u64, modified: SystemTime) {
        let Some((key, suffix, ext)) = split_name(name) else { return };
        if ext == "miss" {
            if let Some(kind) = miss_kind_of(suffix) {
                self.misses.insert((key.to_string(), kind), modified);
            }
        } else if len > 0 && ART_EXTENSIONS.contains(&ext) {
            if let Some(kind) = ArtKind::from_suffix(suffix) {
                self.files.entry(key.to_string()).or_default().push(ArtFile { kind, name: name.to_string(), modified });
            }
        }
    }

    pub fn file(&self, key: &str, kind: ArtKind) -> Option<&ArtFile> {
        self.files.get(key)?.iter().find(|f| f.kind == kind)
    }

    pub fn kinds(&self, key: &str) -> Vec<ArtKind> {
        self.files.get(key).map(|v| v.iter().map(|f| f.kind).collect()).unwrap_or_default()
    }

    /// The file that wins for this game, if any.
    pub fn best(&self, key: &str) -> Option<&ArtFile> {
        let kind = moth_core::covers::resolve(&self.kinds(key))?;
        self.file(key, kind)
    }

    pub fn miss(&self, key: &str, kind: MissKind) -> Option<SystemTime> {
        self.misses.get(&(key.to_string(), kind)).copied()
    }
}

/// Whole days since `then`, never negative.
pub fn days_since(then: SystemTime, now: SystemTime) -> u32 {
    let secs = now.duration_since(then).map(|d| d.as_secs()).unwrap_or(0);
    (secs / SECS_PER_DAY).min(u32::MAX as u64) as u32
}

pub fn path_for(art_dir: &Path, key: &str, kind: ArtKind, ext: &str) -> PathBuf {
    art_dir.join(format!("{key}_{}.{ext}", kind.suffix()))
}

fn miss_path(art_dir: &Path, key: &str, kind: MissKind) -> PathBuf {
    art_dir.join(format!("{key}_{}.miss", kind.suffix()))
}

pub fn mark_miss(art_dir: &Path, key: &str, kind: MissKind) {
    let path = miss_path(art_dir, key, kind);
    std::fs::remove_file(&path).ok();
    std::fs::write(&path, []).ok();
}

pub fn clear_miss(art_dir: &Path, key: &str, kind: MissKind) {
    std::fs::remove_file(miss_path(art_dir, key, kind)).ok();
}

/// Forgets every game's miss marker of one source, so the next run asks again.
pub fn clear_all_misses(art_dir: &Path, kind: MissKind) {
    let tail = format!("_{}.miss", kind.suffix());
    let Ok(entries) = std::fs::read_dir(art_dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(|n| n.ends_with(&tail)) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// Writes `bytes` beside the target and renames it into place, so a reader never sees half a file.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = dest.with_extension(format!("{}.part", dest.extension().and_then(|e| e.to_str()).unwrap_or("tmp")));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest).inspect_err(|_| {
        std::fs::remove_file(&tmp).ok();
    })
}

/// Removes one art file and, when there was one, its smaller copies.
fn remove_art(art_dir: &Path, key: &str, kind: ArtKind, ext: &str) {
    let path = path_for(art_dir, key, kind, ext);
    if std::fs::remove_file(&path).is_ok() {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            forget_thumbs(art_dir, name);
        }
    }
}

/// Removes every file of `kind` for `key` (any extension).
pub fn remove_kind(art_dir: &Path, key: &str, kind: ArtKind) {
    for e in ART_EXTENSIONS {
        remove_art(art_dir, key, kind, e);
    }
}

/// Stores `bytes` as the one file of this kind (replacing any other extension of it).
pub fn store_kind(art_dir: &Path, key: &str, kind: ArtKind, ext: &str, bytes: &[u8]) -> bool {
    if !ART_EXTENSIONS.contains(&ext) || write_atomic(&path_for(art_dir, key, kind, ext), bytes).is_err() {
        return false;
    }
    for other in ART_EXTENSIONS.iter().filter(|e| **e != ext) {
        remove_art(art_dir, key, kind, other);
    }
    true
}

/// Smaller copies of covers (`art_thumbs`) live in this folder inside the art folder, named
/// `{original}-{length}-{modified ms}-w{width}.{jpg|png}`. A cover that changes gets new names, so an
/// old copy is never served; `clear_stale_thumbs` removes the copies whose original changed or went.
pub const THUMBS_DIR: &str = "thumbs";

pub fn thumbs_dir(art_dir: &Path) -> PathBuf {
    art_dir.join(THUMBS_DIR)
}

/// The length and modification time (ms) a thumbnail name records for its original.
pub fn thumb_stamp(meta: &std::fs::Metadata) -> (u64, u128) {
    let ms = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    (meta.len(), ms)
}

/// The thumbnail's file name without its extension.
pub fn thumb_stem(name: &str, stamp: (u64, u128), width: u32) -> String {
    format!("{name}-{}-{}-w{width}", stamp.0, stamp.1)
}

/// The original's name and stamp that a thumbnail file name carries.
fn parse_thumb(file: &str) -> Option<(&str, (u64, u128))> {
    let (stem, ext) = file.rsplit_once('.')?;
    if !matches!(ext, "jpg" | "png") {
        return None;
    }
    let mut parts = stem.rsplitn(4, '-');
    parts.next()?.strip_prefix('w')?.parse::<u32>().ok()?;
    let ms = parts.next()?.parse().ok()?;
    let len = parts.next()?.parse().ok()?;
    Some((parts.next()?, (len, ms)))
}

/// Removes every smaller copy of `name`, whatever its width or stamp; `keep` (a stamp) is spared.
pub fn forget_thumbs_except(art_dir: &Path, name: &str, keep: Option<(u64, u128)>) {
    let Ok(entries) = std::fs::read_dir(thumbs_dir(art_dir)) else { return };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some((of, stamp)) = file.to_str().and_then(parse_thumb) else { continue };
        if of == name && keep != Some(stamp) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// Removes every smaller copy of `name`.
pub fn forget_thumbs(art_dir: &Path, name: &str) {
    forget_thumbs_except(art_dir, name, None);
}

/// Removes the smaller copies whose original is gone or has changed, and temp files older than
/// `PART_MIN_AGE_SECS`; anything else in the folder is left alone.
pub fn clear_stale_thumbs(art_dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(thumbs_dir(art_dir)) else { return };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let stale = if file.ends_with(".part") {
            entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| now.duration_since(t).ok()).is_some_and(|d| d.as_secs() >= PART_MIN_AGE_SECS)
        } else if let Some((name, stamp)) = parse_thumb(file) {
            std::fs::metadata(art_dir.join(name)).map_or(true, |m| thumb_stamp(&m) != stamp)
        } else {
            false
        };
        if stale {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// The key for an appid, or `None` when the appid cannot safely become a file name.
pub fn key_of(appid: &str) -> Option<String> {
    sanitize_art_key(appid)
}

/// The sources of the "Choose from search" dialog; each has its own thumbnail slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PickerSource {
    Lutris,
    Sgdb,
}

const PICKER_SOURCES: [PickerSource; 2] = [PickerSource::Lutris, PickerSource::Sgdb];

impl PickerSource {
    fn try_prefix(self) -> &'static str {
        match self {
            PickerSource::Lutris => "try",
            PickerSource::Sgdb => "sgdbtry",
        }
    }
}

/// The source whose thumbnail a file-name suffix such as `try3` or `sgdbtry3` is.
fn try_source(suffix: &str) -> Option<PickerSource> {
    PICKER_SOURCES.into_iter().find(|s| suffix.strip_prefix(s.try_prefix()).is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit())))
}

fn try_path(art_dir: &Path, key: &str, source: PickerSource, slot: usize, ext: &str) -> PathBuf {
    art_dir.join(format!("{key}_{}{slot}.{ext}", source.try_prefix()))
}

pub fn store_try(art_dir: &Path, key: &str, source: PickerSource, slot: usize, ext: &str, bytes: &[u8]) -> Option<String> {
    if slot >= PICKER_SLOTS || !ART_EXTENSIONS.contains(&ext) {
        return None;
    }
    let path = try_path(art_dir, key, source, slot, ext);
    write_atomic(&path, bytes).ok()?;
    for other in ART_EXTENSIONS.iter().filter(|e| **e != ext) {
        std::fs::remove_file(try_path(art_dir, key, source, slot, other)).ok();
    }
    path.file_name().and_then(|n| n.to_str()).map(String::from)
}

pub fn read_try(art_dir: &Path, key: &str, source: PickerSource, slot: usize) -> Option<(String, Vec<u8>)> {
    if slot >= PICKER_SLOTS {
        return None;
    }
    ["jpg", "png", "webp"].into_iter().find_map(|ext| std::fs::read(try_path(art_dir, key, source, slot, ext)).ok().map(|b| (ext.to_string(), b)))
}

/// Which search of each game and source may still write thumbnails: the newest one.
#[derive(Clone, Default)]
pub struct CoverSearches(std::sync::Arc<std::sync::Mutex<HashMap<(String, PickerSource), u64>>>);

pub struct SearchTicket {
    searches: CoverSearches,
    key: String,
    source: PickerSource,
    generation: u64,
}

impl CoverSearches {
    fn bump(&self, art_dir: &Path, key: &str, sources: &[PickerSource]) -> u64 {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut generation = 0;
        for &source in sources {
            let next = map.get(&(key.to_string(), source)).copied().unwrap_or(0) + 1;
            map.insert((key.to_string(), source), next);
            generation = next;
        }
        clear_tries(art_dir, Some(key), if let [only] = sources { Some(*only) } else { None }, 0, SystemTime::now());
        generation
    }

    /// Starts a search for `key` in one source: every earlier search of that game in that source is
    /// superseded and its thumbnails go; the other source's stay.
    pub fn begin(&self, art_dir: &Path, key: &str, source: PickerSource) -> SearchTicket {
        let generation = self.bump(art_dir, key, &[source]);
        SearchTicket { searches: self.clone(), key: key.to_string(), source, generation }
    }

    /// Supersedes every search of `key` in both sources (an in-flight one stops at its next check) and removes the thumbnails.
    pub fn cancel(&self, art_dir: &Path, key: &str) {
        self.bump(art_dir, key, &PICKER_SOURCES);
    }
}

impl SearchTicket {
    fn current(&self, map: &HashMap<(String, PickerSource), u64>) -> bool {
        map.get(&(self.key.clone(), self.source)) == Some(&self.generation)
    }

    pub fn is_current(&self) -> bool {
        self.current(&self.searches.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// `store_try`, but only while no newer search has started and no wipe is running (checked and written under one lock).
    pub fn store(&self, wiping: &crate::wiping::Wiping, art_dir: &Path, slot: usize, ext: &str, bytes: &[u8]) -> Option<String> {
        let map = self.searches.0.lock().unwrap_or_else(|e| e.into_inner());
        if !self.current(&map) || wiping.active() {
            return None;
        }
        store_try(art_dir, &self.key, self.source, slot, ext, bytes)
    }
}

/// Deletes the search thumbnails of one game (and optionally one source), or (with `older_than_secs`) every game's old ones.
pub fn clear_tries(art_dir: &Path, key: Option<&str>, source: Option<PickerSource>, older_than_secs: u64, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(art_dir) else { return };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(String::from) else { continue };
        let Some((owner, suffix, _)) = split_name(&name) else { continue };
        let Some(found) = try_source(suffix) else { continue };
        let old_enough = entry.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| now.duration_since(t).map(|d| d.as_secs()).unwrap_or(0) >= older_than_secs);
        if key.is_none_or(|k| k == owner) && source.is_none_or(|s| s == found) && old_enough {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// A `.part` file this young may still be being written by a download in progress.
pub const PART_MIN_AGE_SECS: u64 = 5 * 60;

/// Removes leftover `.part` files (a crash between write and rename) older than
/// `PART_MIN_AGE_SECS`; a file whose age is unknown is kept.
pub fn clear_parts(art_dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(art_dir) else { return };
    for entry in entries.flatten() {
        let is_part = entry.file_name().to_str().is_some_and(|n| n.ends_with(".part"));
        let old = entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| now.duration_since(t).ok()).is_some_and(|d| d.as_secs() >= PART_MIN_AGE_SECS);
        if is_part && old {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-cover-files-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_index_reads_kinds_misses_and_ignores_everything_else() {
        let dir = scratch("index");
        for name in ["gog_5_cover.jpg", "gog_5_wide.png", "gog_5_custom.webp", "10_portrait.jpg", "gog_5_cover.miss", "10_lutris.miss", "10_try0.jpg", "10_cover.jpg.part", "notes.txt", "x_cover.gif"] {
            std::fs::write(dir.join(name), [1]).unwrap();
        }
        std::fs::write(dir.join("empty_portrait.jpg"), []).unwrap();
        let index = ArtIndex::scan(&dir);
        let mut kinds = index.kinds("gog_5");
        kinds.sort_by_key(|k| k.suffix());
        assert_eq!(kinds, [ArtKind::Cover, ArtKind::Custom, ArtKind::Wide]);
        assert_eq!(index.best("gog_5").map(|f| f.name.as_str()), Some("gog_5_custom.webp"));
        assert_eq!(index.best("10").map(|f| f.name.as_str()), Some("10_portrait.jpg"));
        assert!(index.best("empty").is_none(), "a zero-byte file is not art");
        assert!(index.miss("gog_5", MissKind::Store).is_some() && index.miss("10", MissKind::Lutris).is_some());
        assert!(index.miss("10", MissKind::Store).is_none());
        assert!(index.best("x").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn marking_a_miss_again_restarts_the_wait() {
        let dir = scratch("remark");
        mark_miss(&dir, "10", MissKind::Store);
        let old = SystemTime::now() - std::time::Duration::from_secs(40 * SECS_PER_DAY);
        std::fs::File::options().write(true).open(miss_path(&dir, "10", MissKind::Store)).unwrap().set_modified(old).unwrap();
        mark_miss(&dir, "10", MissKind::Store);
        let then = ArtIndex::scan(&dir).miss("10", MissKind::Store).unwrap();
        assert_eq!(days_since(then, SystemTime::now()), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn storing_a_kind_replaces_its_other_extensions_atomically() {
        let dir = scratch("store");
        assert!(store_kind(&dir, "10", ArtKind::Cover, "jpg", b"one"));
        assert!(store_kind(&dir, "10", ArtKind::Cover, "png", b"two"));
        assert!(!dir.join("10_cover.jpg").exists());
        assert_eq!(std::fs::read(dir.join("10_cover.png")).unwrap(), b"two");
        assert!(!store_kind(&dir, "10", ArtKind::Cover, "exe", b"x"));
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        remove_kind(&dir, "10", ArtKind::Cover);
        assert!(!dir.join("10_cover.png").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    const L: PickerSource = PickerSource::Lutris;
    const G: PickerSource = PickerSource::Sgdb;

    #[test]
    fn picker_thumbnails_are_slot_limited_and_swept() {
        let dir = scratch("tries");
        assert!(store_try(&dir, "10", L, 0, "jpg", b"a").is_some());
        assert!(store_try(&dir, "10", L, 5, "png", b"b").is_some());
        assert!(store_try(&dir, "11", L, 1, "jpg", b"c").is_some());
        assert!(store_try(&dir, "10", L, PICKER_SLOTS, "jpg", b"d").is_none());
        assert_eq!(read_try(&dir, "10", L, 5), Some(("png".to_string(), b"b".to_vec())));
        assert!(read_try(&dir, "10", L, 99).is_none());
        let now = SystemTime::now();
        clear_tries(&dir, Some("10"), None, 0, now);
        assert!(read_try(&dir, "10", L, 0).is_none() && read_try(&dir, "11", L, 1).is_some());
        clear_tries(&dir, None, None, 3600, now);
        assert!(read_try(&dir, "11", L, 1).is_some(), "a fresh thumbnail survives the sweep");
        clear_tries(&dir, None, None, 0, now + std::time::Duration::from_secs(10));
        assert!(read_try(&dir, "11", L, 1).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn each_source_has_its_own_slots_and_sweeps() {
        let dir = scratch("sources");
        store_try(&dir, "10", L, 0, "jpg", b"lutris").unwrap();
        store_try(&dir, "10", G, 0, "png", b"sgdb").unwrap();
        assert_eq!(read_try(&dir, "10", L, 0), Some(("jpg".to_string(), b"lutris".to_vec())));
        assert_eq!(read_try(&dir, "10", G, 0), Some(("png".to_string(), b"sgdb".to_vec())));
        let now = SystemTime::now();
        clear_tries(&dir, Some("10"), Some(G), 0, now);
        assert!(read_try(&dir, "10", G, 0).is_none() && read_try(&dir, "10", L, 0).is_some());
        store_try(&dir, "10", G, 1, "jpg", b"sgdb").unwrap();
        clear_tries(&dir, None, None, 0, now + std::time::Duration::from_secs(10));
        assert!(read_try(&dir, "10", L, 0).is_none() && read_try(&dir, "10", G, 1).is_none(), "the old-file sweep takes both sources");
        let index_dir = scratch("sources-index");
        std::fs::write(index_dir.join("10_sgdbtry0.jpg"), [1]).unwrap();
        assert!(ArtIndex::scan(&index_dir).best("10").is_none(), "a thumbnail is never a game's art");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&index_dir).ok();
    }

    #[test]
    fn a_slot_holds_one_file_and_a_superseded_search_stores_nothing() {
        let dir = scratch("gen");
        let wiping = crate::wiping::Wiping::default();
        store_try(&dir, "10", L, 1, "jpg", b"old").unwrap();
        store_try(&dir, "10", L, 1, "png", b"new").unwrap();
        assert!(!dir.join("10_try1.jpg").exists());
        assert_eq!(read_try(&dir, "10", L, 1), Some(("png".to_string(), b"new".to_vec())));
        let searches = CoverSearches::default();
        let first = searches.begin(&dir, "10", L);
        assert!(first.store(&wiping, &dir, 0, "jpg", b"a").is_some());
        let sgdb = searches.begin(&dir, "10", G);
        assert!(first.is_current() && read_try(&dir, "10", L, 0).is_some(), "the other source's search leaves this one alone");
        let second = searches.begin(&dir, "10", L);
        assert!(read_try(&dir, "10", L, 0).is_none(), "the new search cleared the old thumbnails");
        assert!(!first.is_current() && second.is_current() && sgdb.is_current());
        assert!(first.store(&wiping, &dir, 0, "jpg", b"stale").is_none());
        assert!(read_try(&dir, "10", L, 0).is_none());
        let other = searches.begin(&dir, "11", L);
        assert!(second.is_current() && other.store(&wiping, &dir, 0, "jpg", b"b").is_some());
        wiping.begin();
        assert!(other.store(&wiping, &dir, 1, "jpg", b"c").is_none(), "nothing is written while Moth deletes its data");
        assert!(read_try(&dir, "11", L, 1).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_part_files_older_than_five_minutes_are_removed() {
        let dir = scratch("parts");
        std::fs::write(dir.join("10_cover.jpg.part"), b"x").unwrap();
        std::fs::write(dir.join("10_cover.jpg"), b"x").unwrap();
        let now = SystemTime::now();
        clear_parts(&dir, now);
        assert!(dir.join("10_cover.jpg.part").exists(), "a download in progress is left alone");
        clear_parts(&dir, now + std::time::Duration::from_secs(PART_MIN_AGE_SECS - 5));
        assert!(dir.join("10_cover.jpg.part").exists());
        clear_parts(&dir, now + std::time::Duration::from_secs(PART_MIN_AGE_SECS + 5));
        assert!(!dir.join("10_cover.jpg.part").exists() && dir.join("10_cover.jpg").exists());
        clear_parts(&dir, now - std::time::Duration::from_secs(3600));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn days_are_whole_and_never_negative() {
        let now = SystemTime::now();
        assert_eq!(days_since(now + std::time::Duration::from_secs(5), now), 0);
        assert_eq!(days_since(now - std::time::Duration::from_secs(SECS_PER_DAY * 3 + 5), now), 3);
    }
}
