//! Playnite cover fallback: after a Playnite import, a game that has no picture of any kind takes the
//! cover its export names. The path is read relative to the folder the export was picked from (or its
//! `library/files` and `files` folders), must resolve inside that folder once links are followed, and the
//! file is checked like any picked cover before it is stored. See PLAYNITE_IMPORT_SPEC.md.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use moth_core::art_image::{check, MAX_PICKED_BYTES};
use moth_core::covers::ArtKind;
use moth_core::data_io::{name_key, CoverHint, KnownGame};

use crate::cover_files::{key_of, store_kind, ArtIndex};

fn bases(export_dir: &Path) -> [PathBuf; 3] {
    [export_dir.to_path_buf(), export_dir.join("library").join("files"), export_dir.join("files")]
}

/// The bytes of `relative` under one of the export's folders, or `None` when it is missing, not a plain
/// file, outside the folder, or larger than a picked cover may be.
fn read_inside(export_dir: &Path, relative: &str) -> Option<Vec<u8>> {
    for base in bases(export_dir) {
        let Ok(root) = base.canonicalize() else { continue };
        let Ok(found) = base.join(relative).canonicalize() else { continue };
        if !found.starts_with(&root) || !found.is_file() {
            continue;
        }
        let mut bytes = Vec::new();
        if std::fs::File::open(&found).ok()?.take(MAX_PICKED_BYTES as u64 + 1).read_to_end(&mut bytes).is_ok() && bytes.len() <= MAX_PICKED_BYTES {
            return Some(bytes);
        }
    }
    None
}

/// Stores a cover for each hinted game that has no picture yet; returns how many were stored.
pub fn apply(art_dir: &Path, export_dir: &Path, known: &[KnownGame], hints: &[CoverHint]) -> u32 {
    let mut stored = 0;
    let index = ArtIndex::scan(art_dir);
    let mut by_name: HashMap<String, &str> = HashMap::new();
    for g in known {
        by_name.entry(name_key(&g.name)).or_insert(&g.appid);
    }
    for hint in hints {
        let Some(key) = by_name.get(&name_key(&hint.name)).and_then(|appid| key_of(appid)) else { continue };
        if index.best(&key).is_some() {
            continue;
        }
        let Some(bytes) = read_inside(export_dir, &hint.path) else { continue };
        let Ok(probe) = check(&bytes, MAX_PICKED_BYTES) else { continue };
        if std::fs::create_dir_all(art_dir).is_ok() && store_kind(art_dir, &key, ArtKind::Cover, probe.ext, &bytes) {
            stored += 1;
        }
    }
    stored
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::art_image::samples;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-pc-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn known(name: &str, appid: &str) -> Vec<KnownGame> {
        vec![KnownGame { appid: appid.into(), name: name.into(), store_reports: false }]
    }

    fn hint(name: &str, path: &str) -> Vec<CoverHint> {
        vec![CoverHint { name: name.into(), path: path.into() }]
    }

    #[test]
    fn a_cover_under_library_files_is_stored_for_the_game_without_one() {
        let root = scratch("ok");
        let files = root.join("export").join("library").join("files").join("abc");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("c.png"), samples::png(600, 900)).unwrap();
        let art = root.join("art");
        let n = apply(&art, &root.join("export"), &known("Hades", "local:hades"), &hint("hades", "abc/c.png"));
        assert_eq!(n, 1);
        assert!(ArtIndex::scan(&art).file(&key_of("local:hades").unwrap(), ArtKind::Cover).is_some());
        assert_eq!(apply(&art, &root.join("export"), &known("Hades", "local:hades"), &hint("Hades", "abc/c.png")), 0, "a game that has a picture keeps it");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_name_two_games_share_gives_its_cover_to_the_first_one_listed() {
        let root = scratch("first");
        let export = root.join("export");
        std::fs::create_dir_all(&export).unwrap();
        std::fs::write(export.join("c.png"), samples::png(600, 900)).unwrap();
        let art = root.join("art");
        let mut games = known("Hades", "local:hades");
        games.extend(known("HADES!", "local:hades-2"));
        assert_eq!(apply(&art, &export, &games, &hint("hades", "c.png")), 1);
        let index = ArtIndex::scan(&art);
        assert!(index.file(&key_of("local:hades").unwrap(), ArtKind::Cover).is_some());
        assert!(index.file(&key_of("local:hades-2").unwrap(), ArtKind::Cover).is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_path_that_leaves_the_folder_or_a_file_that_is_not_a_picture_is_ignored() {
        let root = scratch("bad");
        let export = root.join("export");
        std::fs::create_dir_all(&export).unwrap();
        std::fs::write(root.join("secret.png"), samples::png(600, 900)).unwrap();
        std::fs::write(export.join("notes.png"), b"not a picture").unwrap();
        let art = root.join("art");
        let k = known("Hades", "local:hades");
        assert_eq!(apply(&art, &export, &k, &hint("Hades", "../secret.png")), 0);
        assert_eq!(apply(&art, &export, &k, &hint("Hades", "notes.png")), 0);
        assert_eq!(apply(&art, &export, &k, &hint("Hades", "missing.png")), 0);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret.png"), export.join("link.png")).unwrap();
            assert_eq!(apply(&art, &export, &k, &hint("Hades", "link.png")), 0, "a link out of the folder is not followed");
        }
        std::fs::remove_dir_all(&root).ok();
    }
}
