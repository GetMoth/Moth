use super::SourceConnector;
use crate::commands::AppState;
use crate::unofficial_connectors::{Ctx, Failure};
use crate::wiping::Wiping;
use moth_core::unofficial::Connector;
use rusqlite::Connection;
use std::path::Path;
use tauri::AppHandle;

/// The EA app (G9): the token pasted from EA's page, then the same sync rules as PlayStation.
pub(super) struct Ea;

impl SourceConnector for Ea {
    fn connector(&self) -> Connector {
        Connector::Ea
    }

    fn connect(&self, conn: &mut Connection, state: &AppState, wiping: &Wiping, _app: &AppHandle, pasted: &str) -> Result<u32, String> {
        crate::ea::connect(conn, &state.data_dir, wiping, moth_core::ea::GRAPHQL_URL, pasted, chrono::Utc::now())
    }

    fn sync(&self, conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
        crate::ea::sync(conn, data_dir, ctx)
    }
}
