use anyhow::Result;
use moth_core::events::chunk::SyncKey;
use moth_core::events::DeviceId;
use moth_core::sync_failure::{SyncReason, SyncStep};
use rusqlite::{Connection, OptionalExtension};

const OUT_KEY: &str = "sync_out";

/// Where the export position is kept: one per key, so adopting another code starts a full export under it.
pub(crate) fn out_key(base: &str, key: &SyncKey) -> String {
    format!("{base}:{}", key.fingerprint())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub exported: usize,
    pub imported: usize,
    pub rejected: usize,
    pub failed: usize,
    pub applied: usize,
    pub paused: usize,
    pub held: usize,
    pub trouble: Vec<Trouble>,
}

/// One device's chunk or changes that a pass could not take, kept so the screen can say which step it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub device: String,
}

impl Report {
    pub(crate) fn note(&mut self, step: SyncStep, reason: SyncReason, device: &DeviceId) {
        let device = moth_core::events::sessions::owner_of(device.as_str()).to_string();
        let trouble = Trouble { step, reason, device };
        if !self.trouble.contains(&trouble) {
            self.trouble.push(trouble);
        }
    }
}

/// An error that says which step of a pass it ended; shows as the error it wraps.
#[derive(Debug)]
pub(crate) struct StepError {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub device: Option<String>,
    source: anyhow::Error,
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.source)
    }
}

impl std::error::Error for StepError {}

pub(crate) fn at<T>(result: Result<T>, step: SyncStep, reason: SyncReason, device: Option<&DeviceId>) -> Result<T> {
    result.map_err(|source| anyhow::Error::new(StepError { step, reason, device: device.map(|d| moth_core::events::sessions::owner_of(d.as_str()).to_string()), source }))
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).expect("the operating system has no random numbers to give");
    out
}

pub(super) fn install_number(conn: &Connection, key: &str) -> Option<i64> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [key], |r| r.get(0)).optional().ok()?;
    text?.parse().ok()
}

pub(super) fn set_install_number(conn: &Connection, key: &str, value: i64) {
    let _ = conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![key, value.to_string()]);
}

mod key;
mod files;
mod export;
mod own_id;
mod import;
mod unreadable;
mod pass;
mod folder;
mod folder_pair;
mod resend;
mod settings;

pub use key::*;
pub(crate) use files::*;
pub(crate) use export::*;
pub(crate) use own_id::*;
pub(crate) use import::*;
use unreadable::*;
pub use pass::*;
pub use folder::*;
pub use folder_pair::*;
pub(crate) use resend::*;
pub use settings::*;

#[cfg(test)]
#[path = "../sync/adversarial_tests.rs"]
mod adversarial_tests;

#[cfg(test)]
mod tests;
