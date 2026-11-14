use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use moth_core::covers::{store_art_id, ArtKind};

use crate::cover_files::{key_of, remove_kind, store_kind, ArtIndex, MissKind};

const MAX_ICON_BYTES: usize = 400 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct IconSummary {
    pub stored: usize,
    pub pruned: usize,
}

fn usable(png: &[u8]) -> bool {
    png.len() <= MAX_ICON_BYTES && png.starts_with(&PNG_SIGNATURE)
}

/// Gives every game mapped to a phone app its launcher icon as art when it has no real picture.
/// `icon_of` asks the phone for one package's icon as a PNG.
pub fn fill_icons(art_dir: &Path, mapped: &BTreeMap<String, String>, icon_of: &dyn Fn(&str) -> Option<Vec<u8>>) -> IconSummary {
    let index = ArtIndex::scan(art_dir);
    let mut summary = IconSummary::default();
    let mut seen = BTreeSet::new();
    for (package, appid) in mapped {
        let Some(key) = key_of(appid) else { continue };
        if !seen.insert(key.clone()) {
            continue;
        }
        let kinds = index.kinds(&key);
        if kinds.iter().any(|k| *k != ArtKind::Icon) {
            if kinds.contains(&ArtKind::Icon) {
                remove_kind(art_dir, &key, ArtKind::Icon);
                summary.pruned += 1;
            }
            continue;
        }
        if !kinds.is_empty() || (store_art_id(appid).is_some() && index.miss(&key, MissKind::Store).is_none()) {
            continue;
        }
        let Some(png) = icon_of(package).filter(|p| usable(p)) else { continue };
        if store_kind(art_dir, &key, ArtKind::Icon, "png", &png) {
            summary.stored += 1;
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-phone-art-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn png() -> Vec<u8> {
        let mut b = PNG_SIGNATURE.to_vec();
        b.extend_from_slice(b"rest");
        b
    }

    fn mapped(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
        rows.iter().map(|(p, a)| (p.to_string(), a.to_string())).collect()
    }

    #[test]
    fn a_local_game_without_art_gets_its_icon_and_a_second_run_asks_the_phone_for_nothing() {
        let dir = scratch("local");
        let asked = Cell::new(0);
        let icon = |_: &str| {
            asked.set(asked.get() + 1);
            Some(png())
        };
        let rows = mapped(&[("com.YoStarEN.HBR", "local:heavenburnsred")]);
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary { stored: 1, pruned: 0 });
        assert!(dir.join("local_heavenburnsred_icon.png").is_file());
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary::default());
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn real_art_is_never_overwritten_and_replaces_the_icon_when_it_arrives() {
        let dir = scratch("real");
        let icon = |_: &str| Some(png());
        let rows = mapped(&[("a.b", "local:x"), ("c.d", "local:y")]);
        std::fs::write(dir.join("local_x_custom.jpg"), b"mine").unwrap();
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary { stored: 1, pruned: 0 });
        assert!(!dir.join("local_x_icon.png").exists());
        std::fs::write(dir.join("local_y_cover.jpg"), b"store").unwrap();
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary { stored: 0, pruned: 1 });
        assert!(!dir.join("local_y_icon.png").exists());
        assert!(dir.join("local_y_cover.jpg").is_file());
    }

    #[test]
    fn a_steam_game_waits_for_its_store_cover_and_gets_an_icon_only_after_the_store_said_no() {
        let dir = scratch("steam");
        let icon = |_: &str| Some(png());
        let rows = mapped(&[("com.ProjectMoon.LimbusCompany", "1973530")]);
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary::default());
        crate::cover_files::mark_miss(&dir, "1973530", MissKind::Store);
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary { stored: 1, pruned: 0 });
        assert!(dir.join("1973530_icon.png").is_file());
    }

    #[test]
    fn a_missing_or_unusable_icon_stores_nothing() {
        let dir = scratch("bad");
        let rows = mapped(&[("a.b", "local:x"), ("c.d", "local:y")]);
        let icon = |p: &str| if p == "a.b" { None } else { Some(b"<html>".to_vec()) };
        assert_eq!(fill_icons(&dir, &rows, &icon), IconSummary::default());
        let big = |_: &str| Some([PNG_SIGNATURE.to_vec(), vec![0; MAX_ICON_BYTES]].concat());
        assert_eq!(fill_icons(&dir, &rows, &big), IconSummary::default());
    }

    #[test]
    fn two_packages_for_one_game_store_one_icon() {
        let dir = scratch("two");
        let rows = mapped(&[("a.one", "local:x"), ("a.two", "local:x")]);
        assert_eq!(fill_icons(&dir, &rows, &|_| Some(png())).stored, 1);
    }

    #[test]
    fn an_unsafe_appid_is_skipped() {
        let dir = scratch("unsafe");
        assert_eq!(fill_icons(&dir, &mapped(&[("a.b", "../x")]), &|_| Some(png())), IconSummary::default());
    }
}
