use std::collections::HashMap;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::prefs::Prefs;

pub struct Profile {
    pub uuid: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub tracking_since: String,
    pub linked_accounts: Vec<(String, String)>,
}

pub fn load_profile(conn: &Connection) -> Result<Profile> {
    let row = conn
        .query_row("SELECT uuid, display_name, avatar, tracking_since FROM profiles ORDER BY rowid LIMIT 1", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?))
        })
        .optional()
        .context("reading the profile")?;

    let (uuid, display_name, avatar, tracking_since) = row.context("this database has no profile row; opening it should have created one")?;

    let mut stmt = conn.prepare("SELECT platform, external_id FROM linked_accounts WHERE uuid = ?1")?;
    let linked_accounts: Vec<(String, String)> = stmt
        .query_map([&uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<_>>()?;

    Ok(Profile { uuid, display_name, avatar, tracking_since, linked_accounts })
}

/// The profile row and its prefs row, created when missing. Runs when a file is opened (see
/// src-tauri/README.md "Schema version"), never on a read.
pub(crate) fn ensure_identity_rows(conn: &Connection) -> Result<()> {
    let uuid: Option<String> = conn.query_row("SELECT uuid FROM profiles ORDER BY rowid LIMIT 1", [], |r| r.get(0)).optional()?;
    let uuid = match uuid {
        Some(uuid) => uuid,
        None => {
            let uuid = Uuid::new_v4().simple().to_string();
            let tracking_since = chrono::Local::now().date_naive().to_string();
            conn.execute("INSERT INTO profiles (uuid, display_name, avatar, tracking_since) VALUES (?1, NULL, NULL, ?2)", params![uuid, tracking_since])?;
            uuid
        }
    };
    let p = Prefs::default();
    conn.execute(
        "INSERT OR IGNORE INTO prefs (uuid, hours_per_week, goal, sort_order, plan_slots, onboarding_done, week_start) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![uuid, p.hours_per_week, p.goal, p.sort_order, p.plan_slots, p.onboarding_done, p.week_start],
    )?;
    Ok(())
}

pub fn current_user(conn: &Connection) -> Result<String> {
    let uuid = conn.query_row("SELECT uuid FROM profiles ORDER BY rowid LIMIT 1", [], |r| r.get::<_, String>(0)).optional().context("reading the profile")?;
    uuid.context("this database has no profile row; opening it should have created one")
}

pub fn update_profile_identity(conn: &Connection, uuid: &str, display_name: Option<&str>, avatar: Option<&str>) -> Result<()> {
    conn.execute("UPDATE profiles SET display_name = ?1, avatar = ?2 WHERE uuid = ?3", params![display_name, avatar, uuid])?;
    Ok(())
}

pub fn adopt_backup_profile(conn: &Connection, uuid: &str, tracking_since: Option<&str>, display_name: Option<&str>) -> Result<()> {
    let current = load_profile(conn)?;
    let earlier = tracking_since
        .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .filter(|d| chrono::NaiveDate::parse_from_str(&current.tracking_since, "%Y-%m-%d").is_ok_and(|now| *d < now));
    if let Some(date) = earlier {
        conn.execute("UPDATE profiles SET tracking_since = ?1 WHERE uuid = ?2", params![date.to_string(), uuid])?;
    }
    if current.display_name.is_none() {
        if let Ok(name) = display_name.map_or_else(|| Err(()), |n| moth_core::profile::check_name(moth_core::i18n::Lang::default(), n).map_err(|_| ())) {
            conn.execute("UPDATE profiles SET display_name = ?1 WHERE uuid = ?2 AND display_name IS NULL", params![name, uuid])?;
        }
    }
    Ok(())
}

pub fn linked_steam_id(conn: &Connection) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT external_id FROM linked_accounts WHERE platform = 'steam' ORDER BY rowid LIMIT 1")?;
    let id: Option<String> = stmt.query_row([], |r| r.get(0)).optional()?;
    Ok(id)
}

/// appid -> canonical game id, for copies the user or a sync has linked.
pub fn load_identities(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, canonical_id FROM game_identity")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::*;

    #[test]
    fn current_user_with_no_profile_row_is_an_error_that_says_so() {
        let conn = mem_conn();
        conn.execute_batch("DELETE FROM profiles;").unwrap();
        let e = current_user(&conn).unwrap_err();
        assert!(format!("{e:#}").contains("no profile row"), "{e:#}");
    }

    #[test]
    fn a_profile_read_error_is_an_error_and_never_a_second_profile() {
        let conn = mem_conn();
        conn.execute_batch("DELETE FROM profiles; INSERT INTO profiles (uuid, tracking_since) VALUES (x'0102', '2026-01-01');").unwrap();
        assert!(load_profile(&conn).is_err());
        assert!(current_user(&conn).is_err());
        let n: i64 = conn.query_row("SELECT count(*) FROM profiles", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn the_first_profile_is_created_once_and_the_oldest_row_wins() {
        let conn = mem_conn();
        let first = load_profile(&conn).unwrap().uuid;
        assert_eq!(load_profile(&conn).unwrap().uuid, first);
        conn.execute("INSERT INTO profiles (uuid, tracking_since) VALUES ('0000', '2026-01-01')", []).unwrap();
        assert_eq!(current_user(&conn).unwrap(), first);
    }

    #[test]
    fn linked_steam_id_reports_a_database_error_instead_of_not_connected() {
        let conn = mem_conn();
        assert_eq!(linked_steam_id(&conn).unwrap(), None);
        let uuid = current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', x'01')", [&uuid]).unwrap();
        assert!(linked_steam_id(&conn).is_err());
        conn.execute("DROP TABLE linked_accounts", []).unwrap();
        assert!(linked_steam_id(&conn).is_err());
    }

    #[test]
    fn load_profile_creates_once_and_persists_uuid() {
        let conn = mem_conn();
        let p1 = load_profile(&conn).unwrap();
        let p2 = load_profile(&conn).unwrap();
        assert_eq!(p1.uuid, p2.uuid);
        assert_eq!(current_user(&conn).unwrap(), p1.uuid);
    }
}
