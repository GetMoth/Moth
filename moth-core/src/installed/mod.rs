//! Installed-game detection, the pure half: parsers for each launcher's own install records, the
//! matcher that ties an install to an owned game, default locations per OS, folder validation and
//! the words Settings shows. Plain text in, plain data out; the impure scanner (src-tauri) reads
//! the files and the registry and hands the text here. See src-tauri/README.md "Installed games".

pub mod bottles;
pub mod copy;
pub mod epic;
pub mod faugus;
pub mod folders;
pub mod galaxy;
pub mod heroic;
pub mod itch;
pub mod launchers;
pub mod locations;
pub mod matcher;
pub mod programs;
pub mod registry;
pub mod steam_local;
pub mod steam_shortcuts;
pub mod vdf;
pub mod xbox;

#[cfg(test)]
mod fixture;

use serde::Serialize;

use crate::stores::Store;

/// Where an install was found. Declaration order is the order sources win a tie: the launcher that
/// knows the game best first, the guesses (folders, hand-added) last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Itch,
    Xbox,
    Heroic,
    Lutris,
    Bottles,
    Faugus,
    Folder,
    Manual,
}

impl Source {
    pub const ALL: [Source; 11] = [Source::Steam, Source::Epic, Source::Gog, Source::Itch, Source::Xbox, Source::Heroic, Source::Lutris, Source::Bottles, Source::Faugus, Source::Folder, Source::Manual];

    pub fn id(self) -> &'static str {
        match self {
            Source::Steam => "steam",
            Source::Epic => "epic",
            Source::Gog => "gog",
            Source::Itch => "itch",
            Source::Xbox => "xbox",
            Source::Heroic => "heroic",
            Source::Lutris => "lutris",
            Source::Bottles => "bottles",
            Source::Faugus => "faugus",
            Source::Folder => "folder",
            Source::Manual => "manual",
        }
    }

    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.iter().copied().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Epic => "Epic",
            Source::Gog => "GOG",
            Source::Itch => "itch.io",
            Source::Xbox => "Xbox",
            Source::Heroic => "Heroic",
            Source::Lutris => "Lutris",
            Source::Bottles => "Bottles",
            Source::Faugus => "Faugus Launcher",
            Source::Folder => "Game folders",
            Source::Manual => "Added by hand",
        }
    }
}

/// One install a launcher or a folder reported, before it is tied to an owned game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub source: Source,
    /// The store whose id namespace `ids` belong to; `None` for a folder known only by its name.
    pub store: Option<Store>,
    /// The store's own ids for the game, most trusted first (Epic reports two).
    pub ids: Vec<String>,
    pub name: String,
    pub path: Option<String>,
    /// The program that starts the game, as a bare file name inside `path`, when the record names one.
    pub exe: Option<String>,
}

impl Found {
    pub fn with_id(source: Source, store: Store, id: impl Into<String>, name: impl Into<String>, path: Option<String>) -> Found {
        Found { source, store: Some(store), ids: vec![id.into()], name: name.into(), path, exe: None }
    }

    pub fn named(source: Source, name: impl Into<String>, path: Option<String>) -> Found {
        Found { source, store: None, ids: vec![], name: name.into(), path, exe: None }
    }
}

/// A game Moth already knows, owned or hand-registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownGame {
    pub appid: String,
    pub name: String,
}

/// An install tied to a known game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub appid: String,
    pub source: Source,
    pub path: Option<String>,
    pub name: String,
    pub exe: Option<String>,
}

/// What a scan answers with, in numbers and words Rust wrote.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SourceCount {
    pub id: String,
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ScanOutcome {
    Done,
    AlreadyRunning,
    Stopped,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ScanSummary {
    pub outcome: ScanOutcome,
    /// Installs the scan saw, matched or not.
    pub found: u32,
    pub matched: u32,
    /// Names of installs that match no game in the Library (at most `copy::UNMATCHED_SHOWN`).
    pub unmatched: Vec<String>,
    pub sources: Vec<SourceCount>,
    pub took_ms: u32,
    /// "31 installed games found", or why nothing was scanned.
    pub line: String,
}
