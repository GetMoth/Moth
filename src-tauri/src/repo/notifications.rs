
use anyhow::Result;
use rusqlite::{params, Connection};
use uuid::Uuid;

/// Needs-you items the user dismissed (`inbox_dismissed`), by key.
pub fn load_inbox_dismissed(conn: &Connection, uuid: &str) -> Result<std::collections::BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT key FROM inbox_dismissed WHERE uuid = ?1")?;
    let keys = stmt.query_map(params![uuid], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(keys)
}

pub fn dismiss_inbox_item(conn: &Connection, uuid: &str, key: &str, at: &str) -> Result<()> {
    crate::db::write(conn, |conn| {
        crate::set_events::put(conn, uuid, "inbox_dismissed", &[key], Some(serde_json::Value::from(at)))?;
        Ok(())
    })
}

/// `dismiss_inbox_item` for many keys with one read of what the log holds.
pub fn dismiss_inbox_items(conn: &Connection, uuid: &str, keys: &[String], at: &str) -> Result<()> {
    crate::db::write(conn, |conn| {
        let edits = keys.iter().map(|k| ("inbox_dismissed", vec![k.clone()], Some(serde_json::Value::from(at)))).collect();
        crate::set_events::put_many(conn, uuid, edits)?;
        Ok(())
    })
}

pub fn notification_exists(conn: &Connection, uuid: &str, kind: &str) -> Result<bool> {
    let count: i64 = conn.query_row("SELECT count(*) FROM notification_log WHERE uuid = ?1 AND kind = ?2", params![uuid, kind], |r| r.get(0))?;
    Ok(count > 0)
}

pub fn push_notification(conn: &Connection, uuid: &str, kind: &str, title: &str, body: &str, created_at: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO notification_log (id, uuid, kind, title, body, created_at, read) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![Uuid::new_v4().to_string(), uuid, kind, title, body, created_at],
    )?;
    Ok(())
}
