use std::path::{Path, PathBuf};

use moth_core::unofficial::{self, Connector};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::Failure;
use crate::repo;

pub fn switch_on(conn: &Connection) -> bool {
    repo::current_user(conn).and_then(|u| repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(unofficial::TOGGLE_KEY).copied()).unwrap_or(false)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub account: Option<String>,
    pub connected: bool,
    pub last_sync: Option<String>,
    pub last_error: Option<String>,
    pub broken_in: Option<String>,
    /// Failed syncs in a row (a refused sign-in, an unreachable or limited service, a save that
    /// failed), and when the last one was; they space out automatic retries.
    pub fail_count: u32,
    pub last_fail: Option<String>,
    /// Whose account the sign-in is, when the service says (PlayStation's account id): a different
    /// account on reconnect starts fresh, the same one carries on.
    pub identity: Option<String>,
    /// Syncs in a row that were answered "not found" or "bad request": three of them mean the
    /// service moved or changed; one is a bad day.
    pub changed_count: u32,
    /// The service asked to be left alone until then (a 429's `Retry-After`).
    pub retry_at: Option<String>,
    /// The last recorded failure was a refused sign-in: the row reads "sign-in expired" in any language.
    pub sign_in_expired: bool,
}

pub fn load_row(conn: &Connection, c: Connector) -> rusqlite::Result<Row> {
    Ok(conn
        .query_row("SELECT account, connected, last_sync, last_error, broken_in, fail_count, last_fail, identity, changed_count, retry_at, sign_in_expired FROM unofficial_state WHERE connector = ?1", [c.id()], |r| {
            Ok(Row { account: r.get(0)?, connected: r.get(1)?, last_sync: r.get(2)?, last_error: r.get(3)?, broken_in: r.get(4)?, fail_count: r.get(5)?, last_fail: r.get(6)?, identity: r.get(7)?, changed_count: r.get(8)?, retry_at: r.get(9)?, sign_in_expired: r.get(10)? })
        })
        .optional()?
        .unwrap_or_default())
}

pub(crate) fn save_row(conn: &Connection, c: Connector, row: &Row) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO unofficial_state (connector, account, connected, last_sync, last_error, broken_in, fail_count, last_fail, identity, changed_count, retry_at, sign_in_expired) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(connector) DO UPDATE SET account = excluded.account, connected = excluded.connected, last_sync = excluded.last_sync, last_error = excluded.last_error, broken_in = excluded.broken_in, fail_count = excluded.fail_count, last_fail = excluded.last_fail, identity = excluded.identity, changed_count = excluded.changed_count, retry_at = excluded.retry_at, sign_in_expired = excluded.sign_in_expired",
        params![c.id(), row.account, row.connected, row.last_sync, row.last_error, row.broken_in, row.fail_count, row.last_fail, row.identity, row.changed_count, row.retry_at, row.sign_in_expired],
    )?;
    Ok(())
}

/// The `store_account` a connector's games are kept under.
pub(crate) fn bucket(c: Connector, account: &str) -> String {
    format!("{}:{account}", c.bucket_prefix())
}

/// The buckets the Library shows: only while the switch is on. A disconnected connector's games stay.
pub fn buckets(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    if !switch_on(conn) {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for c in Connector::all() {
        if let Some(account) = load_row(conn, c)?.account {
            out.push(bucket(c, &account));
        }
    }
    Ok(out)
}

pub(crate) fn auth_path(data_dir: &Path, c: Connector) -> PathBuf {
    data_dir.join(format!("{}_auth.json", c.id()))
}

/// The secret: PSN's refresh token, or Nintendo's session token and account id. Debug never shows it.
#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct Secret {
    pub(crate) token: String,
    #[serde(default)]
    pub(crate) user_id: String,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret").field("token", &"<hidden>").field("user_id", &self.user_id).finish()
    }
}

pub(crate) fn read_secret(data_dir: &Path, c: Connector) -> Result<Secret, Failure> {
    let gone = || Failure::SignIn("the token is gone".into());
    let bytes = crate::secrets::load(&auth_path(data_dir, c)).map_err(|e| Failure::Local(e.to_string()))?.ok_or_else(gone)?;
    serde_json::from_slice::<Secret>(&bytes).ok().filter(|s| !s.token.is_empty()).ok_or_else(gone)
}

pub(crate) fn save_secret(data_dir: &Path, c: Connector, secret: &Secret) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = auth_path(data_dir, c);
    crate::secrets::save(&path, &serde_json::to_vec(secret)?)
}
