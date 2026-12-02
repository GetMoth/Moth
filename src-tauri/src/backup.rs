//! The Full backup: building it from the database and merging one back in.
//! Never reads `config.json` or the store login files, so no key or token can reach a backup.
//! See src-tauri/README.md "Import, export and delete".

use std::collections::BTreeMap;

use moth_core::data_io::BackupSession;
use moth_core::prefs::Prefs;
pub use moth_core::prefs_merge::{merge_prefs, sanitise_prefs, PrefsMerge};
use serde::{Deserialize, Serialize};

use crate::imported_hours::ImportedRow;

pub const FORMAT: &str = "moth-backup";
pub const VERSION: u32 = 1;
/// Settings that describe this device (`moth_core::device_settings`: 25 switches and 6 multi-choice values) belong to the
/// device, not the person: never exported, never restored. An old backup that still holds them restores without them.
fn is_device_setting(key: &str) -> bool {
    moth_core::device_settings::DEVICE_TOGGLES.contains(&key) || moth_core::device_settings::DEVICE_VALUES.contains(&key)
}
const MAX_CONFLICTS_SHOWN: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupProfile {
    pub display_name: Option<String>,
    pub tracking_since: Option<String>,
    /// A SteamID64 is public, so it is kept; the Web API key is not, and never is.
    pub steam_id: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupGame {
    pub appid: String,
    pub name: String,
}

/// One "Same game as" link: `appid` counts as the game `canonical_id` (itself, after "Not the same game").
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupIdentity {
    pub appid: String,
    pub canonical_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
    pub toggles: BTreeMap<String, bool>,
    pub values: BTreeMap<String, String>,
}

/// A store-hours answer, kept for the record; a restore does not replay them.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupDecision {
    pub store_account: String,
    pub appid: String,
    pub from_at: String,
    pub to_at: String,
    pub store: String,
    pub minutes: f64,
    pub status: String,
    pub placement: Option<String>,
    pub decided_at: String,
}

/// A finished Rewind kept on this computer, for the record; a restore does not replay them (they rebuild from the sessions).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSavedRewind {
    /// `month:2026-09` or `year:2026`
    pub scope_key: String,
    pub saved_at: String,
    pub view: serde_json::Value,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupDoc {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub note: String,
    pub profile: BackupProfile,
    pub games: Vec<BackupGame>,
    pub sessions: Vec<BackupSession>,
    pub imported_hours: Vec<ImportedRow>,
    pub prefs: Prefs,
    pub settings: BackupSettings,
    pub decisions: Vec<BackupDecision>,
    pub saved_rewinds: Vec<BackupSavedRewind>,
    pub game_identity: Vec<BackupIdentity>,
    pub ignored_processes: Vec<String>,
    pub choice_rules: Vec<BackupChoice>,
    pub dismissed_fills: Vec<String>,
    pub kept_sessions: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupChoice {
    pub kind: String,
    pub scope: String,
    pub choice: String,
}

mod build;
mod restore;
#[cfg(test)]
mod restore_tests;
mod steps;
#[cfg(test)]
mod test_support;

pub use build::*;
pub use restore::*;
pub use steps::{remove_choices, remove_dismissals, remove_ignored, remove_settings};
