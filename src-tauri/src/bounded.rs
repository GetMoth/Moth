//! Bounded reads of data from outside the process: a store's HTTP answer, a launcher's file. Each
//! reader names the cap it reads under (src-tauri/README.md "Read caps" lists them and where each
//! number comes from). Reading stops one byte past the cap, so an answer sent without a
//! `Content-Length`, or a file that grows while it is read, is never held whole; one over the cap
//! is an error that says so, and nothing is written from it.

use std::fmt;
use std::io::Read;
use std::path::Path;

use moth_core::i18n::{group, tr_with, Lang};

/// A whole store library, wishlist or launcher catalogue in one answer or file: the 64 MiB a library
/// import file may be (`data_io::MAX_IMPORT_BYTES`).
pub const LIBRARY: u64 = crate::data_io::MAX_IMPORT_BYTES;
/// A list page or catalogue batch (console titles, trophies, achievements, catalogue items), a web
/// page or its script: Game Pass's 8 MiB for Microsoft's catalogue lists (`game_pass::MAX_BYTES`).
pub const PAGE: u64 = 8 << 20;
/// One game's answer from a store API: Steam's `appdetails` and `release_check`'s 2 MiB.
pub const ANSWER: u64 = 2 << 20;
/// A search or lookup answer from a game-length service: IGDB's 1 MiB (`igdb::MAX_BYTES`).
pub const LOOKUP: u64 = 1 << 20;
/// A sign-in or token answer: Steam QR sign-in's 64 KiB (`steam_qr::MAX_BYTES`).
pub const SIGN_IN: u64 = 64 << 10;
/// An answer from Moth's own servers: the licence server's 16 KiB (`licence_net::MAX_ANSWER_BYTES`).
pub const OWN_SERVER: u64 = 16 << 10;
/// A launcher's install record (Heroic's `installed.json`, Epic's `LauncherInstalled.dat`): the
/// installed-games scan's 4 MiB for the same kind of file (`installed_scan::MAX_FILE_BYTES`).
pub const LAUNCHER_FILE: u64 = crate::installed_scan::MAX_FILE_BYTES;

/// Why an answer was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Longer than the cap (the cap, in bytes).
    TooLarge(u64),
    /// The connection or file failed partway.
    Unreadable,
    /// Read whole, but not JSON of the expected shape.
    NotJson,
}

/// A cap as people read it: "64 MB", "64 KB".
pub fn size_label(lang: Lang, cap: u64) -> String {
    if cap >= 1 << 20 {
        tr_with(lang, "{} MB", &[&group(lang, (cap >> 20) as i64)])
    } else {
        tr_with(lang, "{} KB", &[&group(lang, (cap >> 10).max(1) as i64)])
    }
}

impl Refused {
    pub fn sentence(self, lang: Lang) -> String {
        match self {
            Refused::TooLarge(cap) => tr_with(lang, "the answer is larger than {}", &[&size_label(lang, cap)]),
            Refused::Unreadable => "the answer could not be read".to_string(),
            Refused::NotJson => "error decoding response body".to_string(),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence(Lang::English))
    }
}

impl std::error::Error for Refused {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTooLarge {
    pub name: String,
    pub cap: u64,
}

impl FileTooLarge {
    pub fn sentence(&self, lang: Lang) -> String {
        tr_with(lang, "{} is larger than {}", &[&self.name, &size_label(lang, self.cap)])
    }
}

impl fmt::Display for FileTooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence(Lang::English))
    }
}

impl std::error::Error for FileTooLarge {}

pub fn reason_in(lang: Lang, e: &anyhow::Error) -> String {
    let outer = e.chain().next();
    if let Some(refused) = outer.and_then(|o| o.downcast_ref::<Refused>()) {
        return refused.sentence(lang);
    }
    let file = outer.and_then(|o| o.downcast_ref::<FileTooLarge>()).or_else(|| outer.and_then(|o| o.downcast_ref::<std::io::Error>()).and_then(|io| io.get_ref()).and_then(|inner| inner.downcast_ref::<FileTooLarge>()));
    file.map_or_else(|| e.to_string(), |f| f.sentence(lang))
}

/// At most `cap` bytes of `reader`; one more is `TooLarge`.
pub fn read(reader: impl Read, cap: u64) -> Result<Vec<u8>, Refused> {
    let mut bytes = Vec::new();
    reader.take(cap.saturating_add(1)).read_to_end(&mut bytes).map_err(|_| Refused::Unreadable)?;
    if bytes.len() as u64 > cap {
        return Err(Refused::TooLarge(cap));
    }
    Ok(bytes)
}

/// An HTTP answer's body: refused unread when its `Content-Length` is over the cap, else read as `read` does.
pub fn body(resp: reqwest::blocking::Response, cap: u64) -> Result<Vec<u8>, Refused> {
    if resp.content_length().is_some_and(|n| n > cap) {
        return Err(Refused::TooLarge(cap));
    }
    read(resp, cap)
}

/// The body as text (invalid UTF-8 replaced, as `Response::text` does for a UTF-8 answer).
pub fn text(resp: reqwest::blocking::Response, cap: u64) -> Result<String, Refused> {
    body(resp, cap).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The body parsed as JSON.
pub fn json<T: serde::de::DeserializeOwned>(resp: reqwest::blocking::Response, cap: u64) -> Result<T, Refused> {
    serde_json::from_slice(&body(resp, cap)?).map_err(|_| Refused::NotJson)
}

/// A file from outside Moth's data folder, at most `cap` bytes. Over the cap is a `FileTooLarge` error
/// naming the file and the cap; a missing file keeps its `NotFound`. Anything but a regular file (a
/// folder, a FIFO, a device) is refused unread, so it cannot block the read.
pub fn read_file(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let file = open_regular(path)?;
    read(file, cap).map_err(|e| match e {
        Refused::TooLarge(_) => {
            let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
            std::io::Error::new(std::io::ErrorKind::FileTooLarge, FileTooLarge { name, cap })
        }
        _ => unreadable(path),
    })
}

fn unreadable(path: &Path) -> std::io::Error {
    std::io::Error::other(format!("{} could not be read", path.display()))
}

/// Opened without waiting (`O_NONBLOCK`: a FIFO with no writer opens at once; `O_NOCTTY`: a terminal
/// never becomes Moth's) and checked on the open handle, so the type checked is the type of the file
/// read, even if the path was swapped in between.
#[cfg(unix)]
fn open_regular(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(unreadable(path));
    }
    Ok(file)
}

/// Windows has no FIFO to block an open: the type is checked by path, then the file opened, as before.
#[cfg(not(unix))]
fn open_regular(path: &Path) -> std::io::Result<std::fs::File> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(unreadable(path));
    }
    std::fs::File::open(path)
}

/// The first `len` bytes of a file from outside Moth's data folder (all of it when shorter), opened as `read_file`
/// opens it, so a FIFO or device is refused unread.
pub fn read_head(path: &Path, len: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path)?.take(len).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `len` bytes from `offset` of a file from outside Moth's data folder (fewer past its end), opened as `read_file` opens it.
pub fn read_at(path: &Path, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    let mut file = open_regular(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(len).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `read_file` as text, which must be UTF-8 (as `fs::read_to_string` requires).
pub fn read_file_text(path: &Path, cap: u64) -> std::io::Result<String> {
    String::from_utf8(read_file(path, cap)?).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_raw, Answer};

    #[test]
    fn a_reader_is_read_up_to_its_cap_and_refused_one_byte_past_it() {
        assert_eq!(read(std::io::repeat(b'a').take(10), 10).unwrap().len(), 10);
        assert_eq!(read(std::io::repeat(b'a').take(11), 10), Err(Refused::TooLarge(10)));
        assert_eq!(read(std::io::repeat(b'a'), 10), Err(Refused::TooLarge(10)), "an endless reader stops one byte past the cap");
        assert_eq!(read(std::io::empty(), 0).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn the_refusals_are_readable_sentences() {
        assert_eq!(Refused::TooLarge(LIBRARY).to_string(), "the answer is larger than 64 MB");
        assert_eq!(Refused::TooLarge(SIGN_IN).to_string(), "the answer is larger than 64 KB");
        assert_eq!(Refused::TooLarge(OWN_SERVER).to_string(), "the answer is larger than 16 KB");
        assert_eq!(Refused::Unreadable.to_string(), "the answer could not be read");
    }

    #[test]
    fn an_over_cap_failure_is_put_in_the_persons_language_and_any_other_reads_as_it_did() {
        assert_eq!(size_label(Lang::French, LIBRARY), "64 Mo");
        assert_eq!(size_label(Lang::French, SIGN_IN), "64 Ko");
        let answer = anyhow::Error::from(Refused::TooLarge(LIBRARY));
        assert_eq!(reason_in(Lang::English, &answer), "the answer is larger than 64 MB");
        assert_eq!(reason_in(Lang::French, &answer), tr_with(Lang::French, "the answer is larger than {}", &["64 Mo"]));
        let file = anyhow::Error::from(std::io::Error::new(std::io::ErrorKind::FileTooLarge, FileTooLarge { name: "installed.json".into(), cap: LAUNCHER_FILE }));
        assert_eq!(reason_in(Lang::English, &file), "installed.json is larger than 4 MB");
        assert_eq!(reason_in(Lang::French, &file), tr_with(Lang::French, "{} is larger than {}", &["installed.json", "4 Mo"]));
        let wrapped = anyhow::Error::from(Refused::TooLarge(LIBRARY)).context("GOG sent a library page Moth could not read");
        assert_eq!(reason_in(Lang::French, &wrapped), "GOG sent a library page Moth could not read");
        assert_eq!(reason_in(Lang::French, &anyhow::Error::from(Refused::NotJson)), "error decoding response body");
    }

    #[test]
    fn an_answer_at_the_cap_is_read_and_one_byte_more_is_refused() {
        let stub = serve_raw(|target| Answer::bytes(vec![b'7'; if target.contains("over") { 1025 } else { 1024 }], "application/json"));
        let get = |path: &str| reqwest::blocking::get(format!("{}/{path}", stub.base)).unwrap();
        assert_eq!(body(get("at"), 1024).unwrap().len(), 1024);
        assert_eq!(body(get("over"), 1024), Err(Refused::TooLarge(1024)));
        assert_eq!(text(get("at"), 1024).unwrap(), "7".repeat(1024));
        assert_eq!(json::<serde_json::Value>(get("over"), 1024), Err(Refused::TooLarge(1024)));
    }

    #[test]
    fn json_is_parsed_and_an_answer_that_is_not_json_says_so() {
        let stub = serve_raw(|target| Answer::bytes(if target.contains("bad") { b"<html>".to_vec() } else { br#"{"a":1}"#.to_vec() }, "application/json"));
        let get = |path: &str| reqwest::blocking::get(format!("{}/{path}", stub.base)).unwrap();
        assert_eq!(json::<serde_json::Value>(get("good"), SIGN_IN).unwrap(), serde_json::json!({"a": 1}));
        assert_eq!(json::<serde_json::Value>(get("bad"), SIGN_IN), Err(Refused::NotJson));
    }

    #[test]
    fn a_file_over_its_cap_is_an_error_naming_it_and_a_missing_one_stays_not_found() {
        let dir = std::env::temp_dir().join(format!("moth-bounded-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("installed.json");
        std::fs::write(&file, "x".repeat(100)).unwrap();
        assert_eq!(read_file_text(&file, 100).unwrap().len(), 100);
        let over = read_file(&file, 99).unwrap_err();
        assert_eq!((over.kind(), over.to_string()), (std::io::ErrorKind::FileTooLarge, "installed.json is larger than 1 KB".to_string()));
        assert_eq!(read_file(&dir.join("gone.json"), 99).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert_eq!(read_file_text(&file, 100).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_swapped_for_a_fifo_while_it_is_read_never_blocks_the_read() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("moth-bounded-swap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("record.json"), "{}").unwrap();
        assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe")).status().unwrap().success());
        let target = dir.join("installed.json");
        std::os::unix::fs::symlink("record.json", &target).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let swapper = {
            let (dir, done) = (dir.clone(), done.clone());
            std::thread::spawn(move || {
                for n in 0usize.. {
                    if done.load(Ordering::SeqCst) {
                        break;
                    }
                    let link = dir.join(format!("next-{n}"));
                    std::os::unix::fs::symlink(if n % 2 == 0 { "pipe" } else { "record.json" }, &link).unwrap();
                    std::fs::rename(&link, dir.join("installed.json")).unwrap();
                }
            })
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut read, mut refused) = (0, 0);
            for _ in 0..2000 {
                match read_file(&target, 100) {
                    Ok(bytes) => {
                        assert_eq!(bytes, b"{}");
                        read += 1;
                    }
                    Err(e) => {
                        assert_eq!(e.kind(), std::io::ErrorKind::Other, "{e}");
                        refused += 1;
                    }
                }
            }
            tx.send((read, refused)).ok();
        });
        let outcome = rx.recv_timeout(std::time::Duration::from_secs(60));
        done.store(true, Ordering::SeqCst);
        swapper.join().unwrap();
        if outcome.is_err() {
            // A reader stuck in `open`: give it a writer so the test process can end, then fail.
            let _ = std::fs::OpenOptions::new().write(true).open(dir.join("pipe"));
        }
        let (read, refused) = outcome.expect("a read blocked on the FIFO");
        assert_eq!(read + refused, 2000);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_folder_or_a_fifo_is_refused_unopened_instead_of_blocking() {
        let dir = std::env::temp_dir().join(format!("moth-bounded-fifo-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("installed.json")).unwrap();
        assert_eq!(read_file(&dir.join("installed.json"), 100).unwrap_err().kind(), std::io::ErrorKind::Other);
        #[cfg(unix)]
        {
            let fifo = dir.join("LauncherInstalled.dat");
            assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
            assert_eq!(read_file(&fifo, 100).unwrap_err().kind(), std::io::ErrorKind::Other, "no writer: opening it would block");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
