use super::SourceConnector;
use crate::commands::AppState;
use crate::unofficial_connectors::{Ctx, Failure};
use crate::wiping::Wiping;
use moth_core::unofficial::Connector;
use rusqlite::Connection;
use std::path::Path;
use tauri::AppHandle;

/// Xbox Live through a Microsoft sign-in (G5): the browser sign-in, then the same sync rules as PlayStation.
pub(super) struct XboxLive;

impl SourceConnector for XboxLive {
    fn connector(&self) -> Connector {
        Connector::XboxLive
    }

    fn sign_in(&self, state: &AppState, wiping: &Wiping, _pasted: &str) -> Result<String, String> {
        crate::xbox_live::browser_sign_in(&crate::xbox_live::XboxNet::live(), state, wiping)
    }

    fn connect(&self, conn: &mut Connection, state: &AppState, wiping: &Wiping, _app: &AppHandle, refresh: &str) -> Result<u32, String> {
        crate::xbox_live::connect(conn, &state.data_dir, wiping, &crate::xbox_live::XboxNet::live(), refresh)
    }

    fn sync(&self, conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
        crate::xbox_live::sync(conn, data_dir, ctx)
    }
}
