use std::path::Path;

use anyhow::Result;
use chrono::NaiveDate;
use moth_core::finish_release::{follow_releases, DateMoved};
use rusqlite::{params, Connection};

use crate::repo;

/// The day Steam gives `appid` in `release_dates.json`, when its text is a calendar date.
pub fn release_day(data_dir: &Path, appid: &str) -> Option<NaiveDate> {
    let dates = crate::json_io::read_json(&data_dir.join("release_dates.json")).ok()?;
    moth_core::planner::parse_steam_release_date(dates.get(appid)?.get("date")?.as_str()?)
}

/// The release of a DLC Steam lists, from `dlc_releases.json`, when it has a calendar date.
pub fn dlc_day(data_dir: &Path, appid: &str) -> Option<NaiveDate> {
    let dlc = crate::json_io::read_json(&data_dir.join("dlc_releases.json")).ok()?;
    moth_core::planner::parse_steam_release_date(dlc.get(appid)?.get("date")?.as_str()?)
}

/// Every DLC in `dlc_releases.json` that has a calendar date.
pub fn dlc_releases(data_dir: &Path) -> Vec<moth_core::finish_release::DlcRelease> {
    let Ok(doc) = crate::json_io::read_json(&data_dir.join("dlc_releases.json")) else { return Vec::new() };
    let Some(map) = doc.as_object() else { return Vec::new() };
    let mut rows: Vec<_> = map
        .iter()
        .filter_map(|(id, e)| {
            let day = moth_core::planner::parse_steam_release_date(e.get("date")?.as_str()?)?;
            Some(moth_core::finish_release::DlcRelease { appid: id.clone(), name: e.get("name")?.as_str()?.to_string(), parent_appid: e.get("parent")?.as_str()?.to_string(), day })
        })
        .collect();
    rows.sort_by(|a, b| a.appid.cmp(&b.appid));
    rows
}

pub fn is_dlc(data_dir: &Path, appid: &str) -> bool {
    crate::json_io::read_json(&data_dir.join("dlc_releases.json")).ok().is_some_and(|d| d.get(appid).is_some())
}

/// A finish-by date that moved with its release and has not been cleared yet.
pub fn moved_notices(conn: &Connection, uuid: &str) -> Result<Vec<DateMoved>> {
    let mut stmt = conn.prepare("SELECT appid, release_appid, from_day, to_day FROM plan_due_moved WHERE uuid = ?1 ORDER BY appid")?;
    let rows = stmt.query_map(params![uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
    let day = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    Ok(rows.filter_map(|r| r.ok()).filter_map(|(appid, release_appid, from, to)| Some(DateMoved { appid, release_appid, from: day(&from)?, to: day(&to)? })).collect())
}

pub fn clear_moved(conn: &Connection, uuid: &str, appid: &str) -> Result<()> {
    conn.execute("DELETE FROM plan_due_moved WHERE uuid = ?1 AND appid = ?2", params![uuid, appid])?;
    Ok(())
}

/// Runs after the daily release-date fetch: moves each linked finish-by date to its release's day and notes the move.
pub fn follow(conn: &Connection, data_dir: &Path, today: NaiveDate) -> Result<usize> {
    let uuid = repo::current_user(conn)?;
    let mut prefs = repo::load_prefs(conn, &uuid)?;
    if prefs.plan_due_release.is_empty() {
        return Ok(0);
    }
    let before = prefs.clone();
    let moved = follow_releases(&mut prefs, today, &|release_appid| release_day(data_dir, release_appid).or_else(|| dlc_day(data_dir, release_appid)), &|id| is_dlc(data_dir, id));
    if prefs.plan_due != before.plan_due || prefs.plan_due_release != before.plan_due_release {
        crate::db::write(conn, |c| -> Result<()> {
            repo::save_prefs(c, &uuid, &prefs)?;
            for m in &moved {
                let (from, to) = (m.from.to_string(), m.to.to_string());
                // A second move before the first was seen keeps the day the person last saw.
                let seen_from: Option<String> = c.query_row("SELECT from_day FROM plan_due_moved WHERE uuid = ?1 AND appid = ?2", params![uuid, m.appid], |r| r.get(0)).ok();
                c.execute(
                    "INSERT OR REPLACE INTO plan_due_moved (uuid, appid, release_appid, from_day, to_day) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![uuid, m.appid, m.release_appid, seen_from.unwrap_or(from), to],
                )?;
            }
            Ok(())
        })?;
    }
    Ok(moved.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::schema_v20::NEW_TABLES).unwrap();
        c
    }

    #[test]
    fn a_moved_date_is_kept_until_cleared_and_keeps_the_first_day_the_person_saw() {
        let c = conn();
        c.execute("INSERT INTO plan_due_moved VALUES ('u', '1', '900', '2027-03-12', '2027-04-02')", []).unwrap();
        let got = moved_notices(&c, "u").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].to.to_string(), "2027-04-02");
        clear_moved(&c, "u", "1").unwrap();
        assert!(moved_notices(&c, "u").unwrap().is_empty());
    }

    #[test]
    fn release_day_reads_steams_text_and_ignores_the_rest() {
        let dir = std::env::temp_dir().join(format!("moth-finish-release-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("release_dates.json"), r#"{"900":{"date":"Mar 12, 2027","coming_soon":true},"901":{"date":"Q1 2027","coming_soon":true}}"#).unwrap();
        assert_eq!(release_day(&dir, "900").map(|d| d.to_string()), Some("2027-03-12".into()));
        assert_eq!(release_day(&dir, "901"), None);
        assert_eq!(release_day(&dir, "902"), None);
    }
}
