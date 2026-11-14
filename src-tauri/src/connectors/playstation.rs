use super::SourceConnector;
use crate::commands::AppState;
use crate::unofficial_connectors::{connect_psn, sync_psn, Ctx, Failure};
use crate::wiping::Wiping;
use moth_core::unofficial::Connector;
use rusqlite::Connection;
use std::path::Path;
use tauri::AppHandle;

pub(super) struct PlayStation;

impl SourceConnector for PlayStation {
    fn connector(&self) -> Connector {
        Connector::PlayStation
    }

    fn connect(&self, conn: &mut Connection, state: &AppState, wiping: &Wiping, _app: &AppHandle, pasted: &str) -> Result<u32, String> {
        connect_psn(conn, &state.data_dir, wiping, pasted)
    }

    fn sync(&self, conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
        sync_psn(conn, data_dir, ctx)
    }
}
