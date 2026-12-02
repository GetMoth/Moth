//! Stores whose answer Moth could not read: a changed page or list shape, not a network or sign-in problem.
//! `stores_unreadable.json` in the data folder maps a store id to the app version that saw it; it is per
//! device and never synced. A sync skips a store marked by the running version, a newer version tries
//! again, and a good sync clears the mark. The unofficial connectors keep the same rule in `broken_in`.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Map, Value};

pub const FILE: &str = "stores_unreadable.json";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The error a store read returns when its answer can't be read. Its text is for logs; only its type
/// classifies the failure.
#[derive(Debug)]
pub struct UnreadableAnswer(pub String);

impl fmt::Display for UnreadableAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UnreadableAnswer {}

/// An `anyhow` error carrying an `UnreadableAnswer`.
pub fn error(text: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(UnreadableAnswer(text.into()))
}

/// A `moth_core::store_answer` verdict as an error: a changed answer is an `UnreadableAnswer`; a store's
/// own error object is an ordinary failed refresh.
pub fn from_answer(unread: moth_core::store_answer::Unread) -> anyhow::Error {
    if unread.is_changed() { error(unread.log_text()) } else { anyhow::anyhow!(unread.log_text()) }
}

pub fn is_unreadable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<UnreadableAnswer>().is_some()
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

fn load(data_dir: &Path) -> Map<String, Value> {
    let file = path(data_dir);
    if !file.is_file() {
        return Map::new();
    }
    crate::json_io::read_json(&file).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn save(data_dir: &Path, marks: Map<String, Value>) -> Result<()> {
    let file = path(data_dir);
    if marks.is_empty() {
        if file.is_file() {
            std::fs::remove_file(&file)?;
        }
        return Ok(());
    }
    crate::json_io::write_json(&file, &Value::Object(marks))
}

/// Notes that `version` could not read `store`'s answer.
pub fn mark(data_dir: &Path, store: &str, version: &str) -> Result<()> {
    let mut marks = load(data_dir);
    marks.insert(store.to_string(), Value::String(version.to_string()));
    save(data_dir, marks)
}

/// Whether `version` marked `store`; a mark from another version doesn't count.
pub fn marked_in(data_dir: &Path, store: &str, version: &str) -> bool {
    load(data_dir).get(store).and_then(Value::as_str) == Some(version)
}

/// Whether the running version marked `store`: then Moth makes no call to it until an update.
pub fn marked_now(data_dir: &Path, store: &str) -> bool {
    marked_in(data_dir, store, APP_VERSION)
}

pub fn clear(data_dir: &Path, store: &str) -> Result<()> {
    let mut marks = load(data_dir);
    if marks.remove(store).is_some() {
        save(data_dir, marks)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_counts_only_for_its_version_and_clearing_removes_the_file() {
        let dir = std::env::temp_dir().join(format!("moth-unreadable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!marked_now(&dir, "gog"));
        mark(&dir, "gog", APP_VERSION).unwrap();
        mark(&dir, "steam", "0.0.1").unwrap();
        assert!(marked_now(&dir, "gog") && !marked_now(&dir, "steam") && marked_in(&dir, "steam", "0.0.1"));
        assert!(is_unreadable(&error("GOG sent a library page Moth could not read")));
        assert!(!is_unreadable(&anyhow::anyhow!("GOG sent a library page Moth could not read")), "only the type classifies");
        clear(&dir, "gog").unwrap();
        clear(&dir, "steam").unwrap();
        assert!(!dir.join(FILE).exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
