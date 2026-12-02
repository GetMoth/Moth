//! One file per experimental store. A store implements `SourceConnector`: how to connect and how to
//! sync. The shared parts (the one-at-a-time lock, `Claim`, failure counting and backoff, the
//! `Wiping` check, the Settings row, the commands) stay in `unofficial_connectors`. Its pure half
//! (names, copy, bucket prefix) is one row in `moth_core::unofficial::SPECS`.
//!
//! Adding a store: add a `Spec` row, add a file here with a `SourceConnector` impl, list it in
//! `registry()`, then add the id to the lists a test guards (`connector_off_key`, `secrets::KEPT_IN_KEYCHAIN` as `<id>_auth.json`, `delete_all::is_moth_entry`).

mod ea;
mod nintendo;
mod playstation;
mod xbox_live;

use crate::commands::AppState;
use crate::unofficial_connectors::{Ctx, Failure};
use crate::wiping::Wiping;
use moth_core::unofficial::Connector;
use rusqlite::Connection;
use std::path::Path;
use tauri::AppHandle;

pub(crate) trait SourceConnector: Sync {
    /// The pure half's handle (`Connector::from_id` finds the same row).
    fn connector(&self) -> Connector;

    /// What `connect` is given: what the person pasted, or for a store whose sign-in comes back to Moth
    /// by itself (Xbox's Microsoft sign-in in the browser) what that sign-in gave. It runs before the
    /// one-at-a-time lock is taken, so waiting on the browser never holds up another connector or Delete all.
    fn sign_in(&self, _state: &AppState, _wiping: &Wiping, pasted: &str) -> Result<String, String> {
        Ok(pasted.to_string())
    }

    /// Signs in with what the person pasted and does the first fetch; returns the games found.
    fn connect(&self, conn: &mut Connection, state: &AppState, wiping: &Wiping, app: &AppHandle, pasted: &str) -> Result<u32, String>;

    /// One background or manual fetch; returns the number of new items.
    fn sync(&self, conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure>;
}

static PLAYSTATION: playstation::PlayStation = playstation::PlayStation;
static NINTENDO: nintendo::Nintendo = nintendo::Nintendo;
static XBOX_LIVE: xbox_live::XboxLive = xbox_live::XboxLive;
static EA: ea::Ea = ea::Ea;

pub(crate) fn registry() -> [&'static dyn SourceConnector; 4] {
    [&PLAYSTATION, &NINTENDO, &XBOX_LIVE, &EA]
}

pub(crate) fn of(c: Connector) -> &'static dyn SourceConnector {
    registry().into_iter().find(|s| s.connector() == c).expect("every Spec has a SourceConnector (checked by a test)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_store_has_one_connector_and_the_other_way_round() {
        let specs: Vec<_> = Connector::all().collect();
        let impls: Vec<_> = registry().iter().map(|s| s.connector()).collect();
        assert_eq!(specs, impls);
    }
}
