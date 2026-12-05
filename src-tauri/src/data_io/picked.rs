use super::MAX_IMPORT_BYTES;
use moth_core::data_io::decode_text;
use moth_core::i18n::Lang;
use tauri::AppHandle;
use tauri_plugin_dialog::FilePath;
use tauri_plugin_fs::{FsExt, OpenOptions};

/// The refusal of a file over the size cap, in `lang`.
pub fn too_large(lang: Lang) -> String {
    let mb = (MAX_IMPORT_BYTES / (1024 * 1024)).to_string();
    moth_core::i18n::tr_with(lang, "That file is over {} MB; Moth reads files up to {} MB.", &[&mb, &mb])
}

/// A file error from reading an import (English, so it can be classified first) in `lang`.
pub fn localized(lang: Lang, english: &str) -> String {
    if english == too_large(Lang::English) {
        too_large(lang)
    } else {
        moth_core::i18n::tr(lang, english)
    }
}

/// Reads text from `reader`, refusing anything over the size cap (one byte past it is enough to know).
pub fn read_text_capped_from(reader: impl std::io::Read) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    reader.take(MAX_IMPORT_BYTES + 1).read_to_end(&mut bytes).map_err(|_| moth_core::i18n::i18n_key("That file could not be read.").to_string())?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(too_large(Lang::English));
    }
    Ok(decode_text(&bytes))
}

/// Reads a file the system picker returned (a path, or an Android `content://` URI) as text, capped.
pub fn read_picked_text(app: &AppHandle, picked: &FilePath) -> Result<String, String> {
    let file = app.fs().open(picked.clone(), OpenOptions::new().read(true).to_owned()).map_err(|_| moth_core::i18n::i18n_key("That file could not be opened.").to_string())?;
    read_text_capped_from(file)
}

/// What to call a picked file in a message: the full path on a PC, its name on the phone.
pub fn picked_label(picked: &FilePath) -> String {
    match picked {
        FilePath::Path(p) if !cfg!(target_os = "android") => p.display().to_string(),
        FilePath::Path(p) => name_or_generic(&p.to_string_lossy()),
        FilePath::Url(u) => name_or_generic(u.as_str()),
    }
}

pub(super) fn name_or_generic(raw: &str) -> String {
    moth_core::data_copy::picked_display_name(raw).unwrap_or_else(|| moth_core::data_copy::GENERIC_FILE_NAME.to_string())
}

/// The provider's own display name for a phone `content://` file, when it has one.
pub(super) fn provider_name(app: &AppHandle, picked: &FilePath) -> Option<String> {
    #[cfg(target_os = "android")]
    if let FilePath::Url(u) = picked {
        use tauri::Manager;
        return app.path().file_name(u.as_str()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    }
    let _ = (app, picked);
    None
}

/// `picked_label`, but on a phone the provider's own display name wins over parsing the URI.
pub fn picked_label_for(app: &AppHandle, picked: &FilePath) -> String {
    provider_name(app, picked).unwrap_or_else(|| picked_label(picked))
}

#[cfg(any(target_os = "android", test))]
fn old_tail_left(meta: Option<(bool, u64)>, expected: u64) -> bool {
    matches!(meta, Some((true, len)) if len > expected)
}

/// Writes to the place the system picker returned. A PC path is created and truncated; a phone's
/// `content://` URI is opened for writing and truncated.
pub fn write_picked(app: &AppHandle, picked: FilePath, bytes: &[u8]) -> Result<(), String> {
    let saved = |e: std::io::Error| format!("could not save: {e}");
    #[cfg(target_os = "android")]
    {
        use std::io::Write;
        let (mut file, truncated) = match app.fs().open(picked.clone(), OpenOptions::new().write(true).truncate(true).to_owned()) {
            Ok(file) => (file, true),
            Err(_) => {
                let file = app.fs().open(picked, OpenOptions::new().write(true).to_owned()).map_err(saved)?;
                let truncated = file.set_len(bytes.len() as u64).is_ok();
                (file, truncated)
            }
        };
        if !truncated {
            let meta = file.metadata().ok();
            if old_tail_left(meta.as_ref().map(|m| (m.is_file(), m.len())), bytes.len() as u64) {
                return Err("could not save: the old file could not be replaced".into());
            }
        }
        file.write_all(bytes).map_err(saved)?;
        file.flush().map_err(saved)?;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        let path = picked.into_path().map_err(|e| e.to_string())?;
        super::replace::replace_file(&path, bytes).map_err(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_regular_file_after_a_failed_truncate_is_an_old_tail() {
        assert!(super::old_tail_left(Some((true, 10)), 5));
        assert!(!super::old_tail_left(Some((true, 5)), 5));
        assert!(!super::old_tail_left(Some((false, 10)), 5));
        assert!(!super::old_tail_left(None, 5));
    }

    #[test]
    fn the_reader_stops_one_byte_past_the_cap() {
        use std::io::Read;
        let over = std::io::repeat(b'a');
        assert!(read_text_capped_from(over).unwrap_err().contains("up to 64 MB"));
        let exactly = std::io::repeat(b'a').take(MAX_IMPORT_BYTES);
        assert_eq!(read_text_capped_from(exactly).unwrap().len() as u64, MAX_IMPORT_BYTES);
        assert_eq!(read_text_capped_from(&b"Name\nA\n"[..]).unwrap(), "Name\nA\n");
    }

    #[test]
    fn a_reader_that_fails_is_a_readable_error() {
        struct Broken;
        impl std::io::Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("gone"))
            }
        }
        assert_eq!(read_text_capped_from(Broken).unwrap_err(), "That file could not be read.");
    }

    #[test]
    fn a_pc_path_is_shown_in_full_and_a_content_uri_by_name() {
        assert_eq!(picked_label(&FilePath::Path("/home/me/a.csv".into())), "/home/me/a.csv");
        let uri = FilePath::Url("content://com.android.externalstorage.documents/document/primary%3ADownload%2Fa.csv".parse().unwrap());
        assert_eq!(picked_label(&uri), "a.csv");
    }
}
