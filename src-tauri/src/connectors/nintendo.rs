use super::SourceConnector;
use crate::commands::AppState;
use crate::unofficial_connectors::{connect_nintendo, sync_nintendo, Ctx, Failure, NintendoLogin};
use crate::wiping::Wiping;
use moth_core::unofficial::Connector;
use rusqlite::Connection;
use std::path::Path;
use tauri::{AppHandle, Manager};

pub(super) struct Nintendo;

impl SourceConnector for Nintendo {
    fn connector(&self) -> Connector {
        Connector::Nintendo
    }

    fn connect(&self, conn: &mut Connection, state: &AppState, wiping: &Wiping, app: &AppHandle, pasted: &str) -> Result<u32, String> {
        connect_nintendo(conn, &state.data_dir, wiping, &app.state::<NintendoLogin>(), pasted)
    }

    fn sync(&self, conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
        sync_nintendo(conn, data_dir, ctx)
    }
}
