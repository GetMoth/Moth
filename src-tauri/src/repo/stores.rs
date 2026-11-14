
use anyhow::Result;
use rusqlite::{params, Connection};

use super::*;

/// The `store_account` buckets of the linked itch.io and Xbox accounts. Steam's is `linked_steam_id`;
/// a disconnected store's rows stay in the database but are not listed here, so they are not shown.
pub fn key_store_buckets(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT platform, external_id FROM linked_accounts WHERE platform IN ('itch', 'xbox') ORDER BY platform")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter_map(|(platform, id)| Some(moth_core::api_key::bucket(moth_core::api_key::key_store(&platform)?, &id))).collect())
}

/// Where GOG and Epic games live while no Steam account is linked; a sync moves them under the SteamID once there is one.
pub const CLOUD_BUCKET: &str = "cloud";

/// Moves the no-Steam bucket's games and snapshots under the SteamID; rows the Steam bucket already has win.
pub fn adopt_cloud_bucket(conn: &Connection, steam_id: &str) -> Result<()> {
    for table in ["owned_games", "library_snapshots", "library_snapshot_games", "store_deltas"] {
        conn.execute(&format!("UPDATE OR IGNORE {table} SET store_account = ?1 WHERE store_account = ?2"), params![steam_id, CLOUD_BUCKET])?;
        conn.execute(&format!("DELETE FROM {table} WHERE store_account = ?1"), [CLOUD_BUCKET])?;
    }
    Ok(())
}

/// Disconnecting Steam: the GOG and Epic games filed under the SteamID move to the no-Steam bucket, which is
/// what the Library shows from then on. Rows the bucket already has win. A snapshot day the games move to gets its header row in the no-Steam bucket (the totals are recounted from the moved games); the answers about store hours (`store_deltas`) follow their games both ways.
pub fn release_cloud_games(conn: &Connection, steam_id: &str) -> Result<()> {
    for table in ["owned_games", "library_snapshot_games", "store_deltas"] {
        let own = "store_account = ?2 AND (appid LIKE 'gog:%' OR appid LIKE 'epic:%')";
        conn.execute(&format!("UPDATE OR IGNORE {table} SET store_account = ?1 WHERE {own}"), params![CLOUD_BUCKET, steam_id])?;
        conn.execute(&format!("DELETE FROM {table} WHERE {own}"), params![CLOUD_BUCKET, steam_id])?;
    }
    conn.execute(
        "INSERT OR REPLACE INTO library_snapshots (store_account, at, total_minutes) \
         SELECT store_account, at, SUM(minutes) FROM library_snapshot_games WHERE store_account = ?1 GROUP BY at",
        [CLOUD_BUCKET],
    )?;
    Ok(())
}

/// Every `store_account` whose games the app shows: the Steam account (or, with none, the GOG/Epic bucket), then the key-connected ones.
pub fn shown_buckets(conn: &Connection, steam_id: Option<&str>) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![steam_id.unwrap_or(CLOUD_BUCKET).to_string()];
    out.extend(key_store_buckets(conn)?);
    // PlayStation and Switch (Phase 15c/d): only while experimental connectors are on.
    out.extend(crate::unofficial_connectors::buckets(conn)?);
    Ok(out)
}

/// `shown_buckets` for the linked Steam account as the database has it now.
pub fn current_shown_buckets(conn: &Connection) -> Result<Vec<String>> {
    shown_buckets(conn, linked_steam_id(conn)?.as_deref())
}
