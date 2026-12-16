use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use moth_core::licence::{self, Access, Licence};
use moth_core::theme_pack::{self, PackContents, PackError};

const DIR: &str = "theme_packs";
const EXT: &str = "moththeme";

fn valid_id(theme: &str) -> bool {
    !theme.is_empty() && theme.len() <= 40 && theme.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn file(data_dir: &Path, theme: &str) -> Option<PathBuf> {
    valid_id(theme).then(|| data_dir.join(DIR).join(format!("{theme}.{EXT}")))
}

fn key_for<'a>(licences: &'a [Licence], theme: &str, today: NaiveDate) -> Option<&'a str> {
    match licence::access(licences, theme, today) {
        Access::Owned | Access::Ending(_) => licence::newest(licences, theme, today).and_then(|l| l.pack_key(theme)),
        _ => None,
    }
}

#[cfg(not(test))]
fn pack_public() -> [u8; 32] {
    theme_pack::PUBLIC_KEY
}

#[cfg(test)]
pub(crate) const TEST_PACK_SEED: [u8; 32] = [5; 32];

#[cfg(test)]
fn pack_public() -> [u8; 32] {
    moth_core::licence::public_key(&TEST_PACK_SEED)
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    BadTheme,
    NoKey,
    Pack(PackError),
    Write,
}

pub fn import(data_dir: &Path, licences: &[Licence], theme: &str, bytes: &[u8], today: NaiveDate) -> Result<(), ImportError> {
    let path = file(data_dir, theme).ok_or(ImportError::BadTheme)?;
    let key = key_for(licences, theme, today).ok_or(ImportError::NoKey)?;
    theme_pack::open(bytes, theme, key, &pack_public()).map_err(ImportError::Pack)?;
    std::fs::create_dir_all(path.parent().ok_or(ImportError::Write)?).map_err(|_| ImportError::Write)?;
    crate::cover_files::write_atomic(&path, bytes).map_err(|_| ImportError::Write)
}

/// The pack's contents for a theme the licences cover today; None when there is no pack, no cover or the file no longer opens.
pub fn load(data_dir: &Path, licences: &[Licence], theme: &str, today: NaiveDate) -> Option<PackContents> {
    opened(data_dir, licences, theme, today).ok()
}

fn opened(data_dir: &Path, licences: &[Licence], theme: &str, today: NaiveDate) -> Result<PackContents, PackError> {
    let key = key_for(licences, theme, today).ok_or(PackError::BadKey)?;
    let bytes = file(data_dir, theme).and_then(|p| std::fs::read(p).ok()).ok_or(PackError::NotAPack)?;
    theme_pack::open(&bytes, theme, key, &pack_public())
}

pub fn present(data_dir: &Path, theme: &str) -> bool {
    file(data_dir, theme).is_some_and(|p| p.is_file())
}

/// Whether a covered theme's pack is usable, so a held key whose pack is missing or will not open is shown, never silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum PackStatus {
    /// Stored and opens with the held key.
    Ready,
    /// No pack file yet: the download has not happened or failed (it is retried).
    Missing,
    /// A file is there but does not open with the held key (damaged, or sealed with another key).
    Refused,
    /// A format-1 pack from before signed packs; Moth downloads the new one by itself.
    Outdated,
    /// A pack in a newer format than this app reads: Moth needs an update.
    Newer,
    /// The pack is not signed by Moth, or the file was changed after signing.
    Unverified,
}

pub fn status(data_dir: &Path, licences: &[Licence], theme: &str, today: NaiveDate) -> PackStatus {
    if !present(data_dir, theme) {
        return PackStatus::Missing;
    }
    match opened(data_dir, licences, theme, today) {
        Ok(_) => PackStatus::Ready,
        Err(PackError::Outdated) => PackStatus::Outdated,
        Err(PackError::Newer) => PackStatus::Newer,
        Err(PackError::Unverified) => PackStatus::Unverified,
        Err(_) => PackStatus::Refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use moth_core::licence::{pack_licence, PackKey};

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn key() -> String {
        URL_SAFE_NO_PAD.encode([9u8; 32])
    }

    fn held(theme: &str) -> Vec<Licence> {
        vec![pack_licence("l1", "me", vec![theme.into()], vec![PackKey { theme: theme.into(), key: key() }], day("2026-11-01"))]
    }

    fn pack(theme: &str) -> Vec<u8> {
        let c = PackContents { theme: theme.into(), css: ".a{}".into(), spec: serde_json::json!({}), images: vec![], effect: None };
        theme_pack::seal(&c, &key(), &[3; 24], &TEST_PACK_SEED).unwrap()
    }

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-packs-{}", std::process::id())).join(format!("{:?}", std::thread::current().id()).replace(|c: char| !c.is_alphanumeric(), ""));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_pack_for_a_held_theme_is_stored_and_read_back() {
        let d = dir();
        let today = day("2026-11-14");
        assert!(import(&d, &held("void"), "void", &pack("void"), today).is_ok());
        assert!(present(&d, "void"));
        assert_eq!(load(&d, &held("void"), "void", today).unwrap().css, ".a{}");
    }

    #[test]
    fn nothing_opens_without_a_licence_and_a_theme_name_cannot_leave_the_folder() {
        let d = dir();
        let today = day("2026-11-14");
        assert_eq!(import(&d, &[], "void", &pack("void"), today), Err(ImportError::NoKey));
        assert_eq!(import(&d, &held("../x"), "../x", &pack("../x"), today), Err(ImportError::BadTheme));
        assert_eq!(import(&d, &held("void"), "void", b"junk", today), Err(ImportError::Pack(PackError::NotAPack)));
        assert_eq!(import(&d, &held("void"), "void", &pack("arctic"), today), Err(ImportError::Pack(PackError::Wrong)));
        assert!(!present(&d, "void"));
    }

    #[test]
    fn a_stored_pack_stays_shut_once_the_licence_no_longer_covers_the_theme() {
        let d = dir();
        let today = day("2026-11-14");
        import(&d, &held("void"), "void", &pack("void"), today).unwrap();
        assert!(load(&d, &[], "void", today).is_none());
        assert!(load(&d, &held("arctic"), "void", today).is_none());
    }

    #[test]
    fn a_held_theme_reports_whether_its_pack_is_missing_refused_or_ready() {
        let d = dir();
        let today = day("2026-11-14");
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Missing);
        import(&d, &held("void"), "void", &pack("void"), today).unwrap();
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Ready);
        let mut tampered = pack("void");
        tampered[20] ^= 1;
        std::fs::write(file(&d, "void").unwrap(), &tampered).unwrap();
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Unverified);
        std::fs::write(file(&d, "void").unwrap(), b"MOTH-PACK-1\nan-unsigned-pack-from-0.1.4").unwrap();
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Outdated);
        std::fs::write(file(&d, "void").unwrap(), b"MOTH-PACK-3\nfrom-a-later-moth").unwrap();
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Newer);
        let other = PackContents { theme: "void".into(), css: ".a{}".into(), spec: serde_json::json!({}), images: vec![], effect: None };
        std::fs::write(file(&d, "void").unwrap(), theme_pack::seal(&other, &URL_SAFE_NO_PAD.encode([8u8; 32]), &[3; 24], &TEST_PACK_SEED).unwrap()).unwrap();
        assert_eq!(status(&d, &held("void"), "void", today), PackStatus::Refused);
    }

    #[test]
    fn the_pack_folder_is_theme_packs_inside_the_data_folder_that_holds_the_database() {
        let d = std::path::Path::new("/x/files/data");
        assert_eq!(file(d, "void").unwrap(), std::path::Path::new("/x/files/data/theme_packs/void.moththeme"));
    }
}
