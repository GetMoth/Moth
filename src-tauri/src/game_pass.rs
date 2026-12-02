//! Game Pass "leaving soon" (G1): reads Microsoft's public "Leaving soon" lists once a day into
//! `game_pass_leaving.json`, for the card's "Leaves Game Pass on …" note. Only while a copy is marked
//! Game Pass. The answers are read by `moth_core::game_pass`. See src-tauri/README.md "Game Pass leaving soon".

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use moth_core::game_pass::{self, LeavingList, LeavingTitle};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::sync_control::Gate;

pub const LISTS: &str = "https://catalog.gamepass.com";
pub const PRODUCTS: &str = "https://displaycatalog.mp.microsoft.com";
const FILE: &str = "game_pass_leaving.json";
/// The key `fetch::note_failure` keeps the failures under.
const FAILURE_KEY: &str = "leaving_soon";
/// Time between two requests in one read.
const PACE: Duration = Duration::from_secs(1);
/// An answer larger than this is refused.
const MAX_BYTES: usize = 8 << 20;
/// The switch `updates::remote_off` reads, so Moth can pause the read remotely.
pub const CONNECTOR: &str = "gamepass";

/// Whether any copy is marked as a Game Pass copy.
fn has_game_pass_copy(conn: &Connection) -> Result<bool> {
    let user = crate::repo::current_user(conn)?;
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM prefs_ownership WHERE uuid = ?1 AND kind = 'game_pass')", [&user], |r| r.get(0))?)
}

/// The last read of the lists, when there is one.
pub fn load(data_dir: &Path) -> Option<LeavingList> {
    let doc = crate::json_io::read_json(&data_dir.join(FILE)).ok()?;
    serde_json::from_value(doc.get("list")?.clone()).ok()
}

fn get(client: &reqwest::blocking::Client, url: &str) -> Result<String> {
    let resp = client.get(url).timeout(Duration::from_secs(20)).send().map_err(crate::fetch::scrub)?;
    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {}", resp.status()));
    }
    if resp.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err(anyhow!("answer too large"));
    }
    body_capped(resp)
}

/// An answer's text, read at most one byte past `MAX_BYTES`.
fn body_capped(reader: impl Read) -> Result<String> {
    let mut body = Vec::new();
    reader.take(MAX_BYTES as u64 + 1).read_to_end(&mut body).map_err(|_| anyhow!("the answer could not be read"))?;
    if body.len() > MAX_BYTES {
        return Err(anyhow!("answer too large"));
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Both lists, then their products' titles and end dates.
fn read_lists(lists: &str, products: &str, pace: Duration, gate: &Gate) -> Result<Vec<LeavingTitle>> {
    let client = crate::fetch::http_client();
    let mut ids: Vec<String> = Vec::new();
    for (n, list) in game_pass::LEAVING_SOON_LISTS.iter().enumerate() {
        gate.check().map_err(|_| anyhow!("stopped"))?;
        if n > 0 {
            std::thread::sleep(pace);
        }
        for id in game_pass::parse_list(&get(&client, &game_pass::list_url(lists, list))?).map_err(|e| anyhow!(e))? {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut titles = Vec::new();
    for batch in ids.chunks(game_pass::BATCH) {
        gate.check().map_err(|_| anyhow!("stopped"))?;
        std::thread::sleep(pace);
        let mut found = game_pass::parse_products(&get(&client, &game_pass::products_url(products, batch))?).map_err(|e| anyhow!(e))?;
        found.retain(|t| batch.contains(&t.product_id));
        titles.extend(found);
    }
    Ok(titles)
}

/// Reads the lists when a copy is marked Game Pass, the read isn't paused remotely, today's read hasn't
/// happened and no failure is waiting (1, 2, 4, then 7 days, as `fetch::note_failure`). `Ok(None)` when
/// nothing was due; otherwise how many titles the lists hold.
pub fn refresh(conn: &Connection, data_dir: &Path, gate: &Gate) -> Result<Option<usize>> {
    if crate::repo::connector_off(conn, CONNECTOR) || !has_game_pass_copy(conn)? {
        return Ok(None);
    }
    refresh_at(LISTS, PRODUCTS, PACE, chrono::Local::now().date_naive(), data_dir, gate)
}

fn refresh_at(lists: &str, products: &str, pace: Duration, today: NaiveDate, data_dir: &Path, gate: &Gate) -> Result<Option<usize>> {
    let path = data_dir.join(FILE);
    let mut doc = crate::json_io::read_json(&path)?.as_object().cloned().unwrap_or_default();
    let mut failures = doc.get("failures").and_then(Value::as_object).cloned().unwrap_or_default();
    let read_today = doc.get("list").and_then(|l| l.get("listed_on")).and_then(Value::as_str) == Some(today.to_string().as_str());
    let waiting = crate::fetch::waiting_until(&failures, FAILURE_KEY).is_some_and(|day| day > today.to_string());
    if read_today || waiting {
        return Ok(None);
    }
    let read = read_lists(lists, products, pace, gate);
    if gate.check().is_err() || gate.wiping() {
        return Ok(None);
    }
    let out = match read {
        Ok(titles) => {
            let count = titles.len();
            doc.insert("list".into(), serde_json::to_value(LeavingList { listed_on: today, titles })?);
            crate::fetch::clear_failure(&mut failures, FAILURE_KEY);
            Ok(Some(count))
        }
        Err(e) => {
            crate::fetch::note_failure(&mut failures, FAILURE_KEY, today);
            Err(e)
        }
    };
    doc.insert("failures".into(), json!(failures));
    crate::json_io::write_json(&path, &Value::Object(doc))?;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRODUCTS_ANSWER: &str = include_str!("../../moth-core/testdata/game_pass_products.json");

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-gamepass-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn answer(target: &str) -> (u16, String) {
        if target.contains("/sigls/v2") && target.contains(game_pass::LEAVING_SOON_LISTS[0]) {
            (200, r#"[{"siglId": "cc7fc951", "title": "Leaving soon"}, {"id": "9NBLGGH4R315"}, {"id": "9P4KMR76PLLQ"}]"#.into())
        } else if target.contains("/sigls/v2") {
            (200, r#"[{"siglId": "393f05bf", "title": "Leaving soon"}, {"id": "9NBLGGH4R315"}]"#.into())
        } else if target.contains("/v7.0/products") {
            (200, PRODUCTS_ANSWER.into())
        } else {
            (404, String::new())
        }
    }

    #[test]
    fn reads_both_lists_once_a_day_and_keeps_titles_and_end_days() {
        let d = dir("run");
        let stub = crate::stub_http::serve(answer);
        let run = |today: &str| refresh_at(&stub.base, &stub.base, Duration::ZERO, day(today), &d, &Gate::default()).unwrap();
        assert_eq!(run("2026-11-04"), Some(2), "the products asked for, not the extra ones in the answer");
        assert_eq!(stub.count("/v7.0/products?bigIds=9NBLGGH4R315,9P4KMR76PLLQ&market=US"), 1, "each product once across both lists");
        let list = load(&d).unwrap();
        assert_eq!(list.listed_on, day("2026-11-04"));
        assert_eq!(game_pass::leaves_on(&["Hades"], &list, day("2026-11-10")), Some(day("2026-11-15")));
        assert_eq!(run("2026-11-04"), None, "same day: nothing is asked");
        assert_eq!(stub.count("/sigls/v2"), 2);
        assert_eq!(run("2026-11-05"), Some(2));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_failure_keeps_the_last_list_and_waits() {
        let d = dir("fail");
        let good = crate::stub_http::serve(answer);
        refresh_at(&good.base, &good.base, Duration::ZERO, day("2026-11-04"), &d, &Gate::default()).unwrap();
        let bad = crate::stub_http::serve(|_| (500, String::new()));
        assert!(refresh_at(&bad.base, &bad.base, Duration::ZERO, day("2026-11-05"), &d, &Gate::default()).is_err());
        assert_eq!(load(&d).unwrap().listed_on, day("2026-11-04"), "the earlier read stays");
        assert_eq!(refresh_at(&bad.base, &bad.base, Duration::ZERO, day("2026-11-05"), &d, &Gate::default()).unwrap(), None, "waits a day");
        assert_eq!(bad.count("/sigls/v2"), 1);
        let html = crate::stub_http::serve(|_| (200, "<html>".into()));
        assert!(refresh_at(&html.base, &html.base, Duration::ZERO, day("2026-11-06"), &d, &Gate::default()).is_err(), "an answer of another shape is a failure");
        assert_eq!(refresh_at(&good.base, &good.base, Duration::ZERO, day("2026-11-07"), &d, &Gate::default()).unwrap(), None, "the second failure waits two days");
        assert_eq!(refresh_at(&good.base, &good.base, Duration::ZERO, day("2026-11-08"), &d, &Gate::default()).unwrap(), Some(2));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn an_answer_is_read_up_to_the_cap_and_an_endless_one_is_not_read_to_its_end() {
        let cap = MAX_BYTES as u64;
        assert_eq!(body_capped(std::io::repeat(b'a').take(cap)).unwrap().len() as u64, cap);
        assert!(body_capped(std::io::repeat(b'a').take(cap + 1)).is_err());
        assert!(body_capped(std::io::repeat(b'a')).is_err(), "no length given: still stops one byte past the cap");
    }

    #[test]
    fn only_a_game_pass_copy_starts_a_read() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        assert!(!has_game_pass_copy(&conn).unwrap());
        let user = crate::repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO prefs_ownership (uuid, appid, kind) VALUES (?1, 'xbox:1', 'borrowed')", [&user]).unwrap();
        assert!(!has_game_pass_copy(&conn).unwrap());
        conn.execute("INSERT INTO prefs_ownership (uuid, appid, kind) VALUES (?1, 'xbox:2', 'game_pass')", [&user]).unwrap();
        assert!(has_game_pass_copy(&conn).unwrap());
    }
}
