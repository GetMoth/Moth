//! Experimental connectors (Phase 15b–d): PlayStation (15c) and Nintendo Switch (15d) play time
//! through services Sony and Nintendo haven't published. Unofficial and experimental, and said so
//! everywhere (`moth_core::unofficial`):
//! - behind the Settings switch "Use experimental connectors", off by default; while it's off their
//!   rows still show in Settings (connecting one turns the switch on), but their games don't show and nothing syncs;
//! - each of GOG, Epic, PlayStation and Nintendo also has its own device-local off switch
//!   (`connector_off_<id>`): off means no call to that service, no background fetch, and a row that
//!   says "Turned off"; tokens, games and hours stay;
//! - the sign-in token is kept in the keychain or Android Keystore (`secrets`, with an owner-only file fallback on desktop) and sent
//!   only to its company; Disconnect deletes it and keeps the games and hours;
//! - when the service changes shape, the row says "Can't read the game list" and nothing is tried again until
//!   a newer Moth is running (`broken_in`); a problem saving on this computer is only retried.
//!
//! See src-tauri/README.md "Experimental connectors".

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// A connected connector syncs by itself when its last sync is older than this.
const SYNC_EVERY_HOURS: i64 = 12;
/// Syncs in a row answered "not found" or "bad request" before the service counts as changed.
const CHANGED_AFTER: u32 = 3;

mod state;
mod net;
mod locks;
mod lifetime;
mod library;
mod psn;
mod nintendo;
mod pass;
mod commands;

pub use state::*;
pub use net::*;
pub use locks::*;
pub(crate) use lifetime::*;
pub(crate) use library::*;
pub use psn::*;
pub use nintendo::*;
pub use pass::*;
pub use commands::*;

#[cfg(test)]
mod tests;
