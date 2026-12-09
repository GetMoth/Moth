//! Epic's "has anything changed?" check: the last library state token and when the last full fetch
//! happened. See src-tauri/README.md "Epic library paging and the state token".

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use moth_core::game_kind::StoreMeta;
use moth_core::stores::Store;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::fetch::EpicEndpoints;
use crate::repo::OwnedGame;

pub const MAX_AGE_DAYS: i64 = 7;

/// What a finished sync does to the stored token.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TokenChange {
    #[default]
    Keep,
    Set(String),
    Clear,
}

pub struct EpicRead {
    pub games: HashMap<String, OwnedGame>,
    pub meta: HashMap<String, StoreMeta>,
    pub token: TokenChange,
    pub skipped: bool,
    /// appName to catalogItemId when the library was read in full; `None` when the reload was skipped.
    pub app_names: Option<HashMap<String, String>>,
}

fn load(conn: &Connection, store_account: &str) -> Result<Option<(String, String)>> {
    Ok(conn.query_row("SELECT state_token, fetched_at FROM epic_state WHERE store_account = ?1", [store_account], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

pub fn apply(conn: &Connection, store_account: &str, change: &TokenChange, now: DateTime<Utc>) -> Result<()> {
    match change {
        TokenChange::Keep => {}
        TokenChange::Set(token) => {
            conn.execute(
                "INSERT INTO epic_state (store_account, state_token, fetched_at) VALUES (?1, ?2, ?3) ON CONFLICT(store_account) DO UPDATE SET state_token = excluded.state_token, fetched_at = excluded.fetched_at",
                params![store_account, token, now.to_rfc3339()],
            )?;
        }
        TokenChange::Clear => {
            conn.execute("DELETE FROM epic_state WHERE store_account = ?1", [store_account])?;
        }
    }
    Ok(())
}

pub fn clear_all(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM epic_state", [])?;
    Ok(())
}

fn fresh_token(conn: &Connection, store_account: &str, now: DateTime<Utc>) -> Result<Option<String>> {
    let Some((token, at)) = load(conn, store_account)? else { return Ok(None) };
    let Ok(at) = DateTime::parse_from_rfc3339(&at) else { return Ok(None) };
    let age = now.signed_duration_since(at.with_timezone(&Utc));
    Ok((age >= Duration::zero() && age < Duration::days(MAX_AGE_DAYS)).then_some(token))
}

fn stored_epic_games(conn: &Connection, store_account: &str, wine_prefix: Option<&str>) -> Result<HashMap<String, OwnedGame>> {
    let installed = crate::fetch::epic_installed_ids(wine_prefix);
    let mut games: HashMap<String, OwnedGame> = crate::repo::load_owned_games(conn, store_account)?.into_iter().filter(|(appid, _)| Store::of(appid) == Store::Epic).collect();
    for (appid, game) in &mut games {
        game.installed = installed.as_ref().map(|set| set.contains(appid.trim_start_matches("epic:")));
    }
    Ok(games)
}

/// Skips the fetch only when a stored token is under a week old, the stored library is not empty and
/// Epic clearly says the token is still valid; every other outcome is a full fetch.
pub fn read(conn: &Connection, store_account: &str, auth: &Value, wine_prefix: Option<&str>, ep: &EpicEndpoints, now: DateTime<Utc>, gate: &crate::sync_control::Gate) -> Result<EpicRead> {
    if let Some(token) = fresh_token(conn, store_account, now)? {
        if crate::fetch::epic_state_token_valid(ep, auth, &token) {
            let games = stored_epic_games(conn, store_account, wine_prefix)?;
            if !games.is_empty() {
                log::info!("Epic: unchanged, skipped reload.");
                return Ok(EpicRead { games, meta: HashMap::new(), token: TokenChange::Keep, skipped: true, app_names: None });
            }
        }
    }
    let known: HashMap<String, String> = crate::repo::load_owned_games(conn, store_account)?.into_iter().filter(|(appid, g)| Store::of(appid) == Store::Epic && !g.name.is_empty()).map(|(appid, g)| (appid, g.name)).collect();
    let fetched = crate::fetch::fetch_epic_library_keeping(ep, auth, wine_prefix, &known, gate)?;
    let token = if fetched.unconfirmed.is_empty() { fetched.state_token.map_or(TokenChange::Clear, TokenChange::Set) } else { TokenChange::Clear };
    let meta = fetched.games.iter().filter(|(appid, _)| !fetched.unconfirmed.contains(*appid)).map(|(appid, g)| (appid.clone(), g.meta.clone())).collect();
    let games = fetched.games.into_iter().map(|(appid, g)| (appid, OwnedGame { name: g.name, playtime_minutes: 0, installed: g.installed })).collect();
    Ok(EpicRead { games, meta, token, skipped: false, app_names: Some(fetched.app_names) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ACCT: &str = "acct";

    fn db() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-epic-sync-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.sqlite3", rand_name()));
        (dir, crate::db::open(&path).unwrap())
    }

    fn rand_name() -> String {
        format!("{:?}", std::time::SystemTime::now()).replace(|c: char| !c.is_ascii_alphanumeric(), "")
    }

    fn stub(status_answer: (u16, &'static str)) -> crate::stub_http::Stub {
        crate::stub_http::serve(move |target| {
            if target.contains("/stateToken/") {
                (status_answer.0, status_answer.1.to_string())
            } else if target.starts_with("/catalog/") {
                (200, "{}".to_string())
            } else {
                (200, json!({"records": [{"catalogItemId": "new1"}], "responseMetadata": {"stateToken": "fresh"}}).to_string())
            }
        })
    }

    fn ep(s: &crate::stub_http::Stub) -> EpicEndpoints {
        EpicEndpoints { library: s.base.clone(), catalog: s.base.clone() }
    }

    fn seed(conn: &mut Connection, token_at: DateTime<Utc>) {
        let games = HashMap::from([
            ("epic:old1".to_string(), OwnedGame { name: "Old".into(), playtime_minutes: 0, installed: None }),
            ("100".to_string(), OwnedGame { name: "Steam".into(), playtime_minutes: 5, installed: None }),
        ]);
        crate::repo::replace_owned_games(conn, ACCT, &games).unwrap();
        apply(conn, ACCT, &TokenChange::Set("OLDTOKEN".into()), token_at).unwrap();
    }

    fn run(conn: &Connection, s: &crate::stub_http::Stub, now: DateTime<Utc>) -> EpicRead {
        read(conn, ACCT, &json!({"access_token": "t"}), None, &ep(s), now, &crate::sync_control::Gate::default()).unwrap()
    }

    #[test]
    fn a_full_fetch_keeps_the_stored_name_of_an_id_the_catalog_does_not_name() {
        let (_dir, conn) = db();
        let games = HashMap::from([("epic:new1".to_string(), OwnedGame { name: "Real Name".into(), playtime_minutes: 0, installed: None })]);
        crate::repo::replace_owned_games(&conn, ACCT, &games).unwrap();
        let s = stub((200, r#"{"status":"INVALID"}"#));
        let got = run(&conn, &s, Utc::now());
        assert!(!got.skipped);
        assert_eq!(got.games["epic:new1"].name, "Real Name");
    }

    #[test]
    fn a_failed_catalog_batch_keeps_names_leaves_the_token_cleared_so_the_next_sync_reads_again() {
        let (_dir, conn) = db();
        let games = HashMap::from([("epic:new1".to_string(), OwnedGame { name: "Real Name".into(), playtime_minutes: 0, installed: None })]);
        crate::repo::replace_owned_games(&conn, ACCT, &games).unwrap();
        let s = crate::stub_http::serve(|target| if target.starts_with("/catalog/") { (500, String::new()) } else { (200, json!({"records": [{"catalogItemId": "new1"}], "responseMetadata": {"stateToken": "fresh"}}).to_string()) });
        let got = run(&conn, &s, Utc::now());
        assert_eq!(got.games["epic:new1"].name, "Real Name");
        assert_eq!(got.token, TokenChange::Clear);
        assert!(got.meta.is_empty());
    }

    #[test]
    fn a_valid_token_asks_status_once_and_returns_the_stored_games() {
        let (_d, mut conn) = db();
        let now = Utc::now();
        seed(&mut conn, now - Duration::days(1));
        let s = stub((200, r#"{"valid": true}"#));
        let got = run(&conn, &s, now);
        assert!(got.skipped && got.token == TokenChange::Keep);
        assert_eq!(got.games.keys().collect::<Vec<_>>(), ["epic:old1"]);
        assert_eq!((s.count("/stateToken/OLDTOKEN/status"), s.count("/library/api/public/items")), (1, 0));
    }

    #[test]
    fn an_invalid_garbage_or_failing_status_answer_does_a_full_fetch() {
        for answer in [(200, r#"{"valid": false}"#), (200, "not json"), (200, r#"{"x":1}"#), (404, ""), (500, "")] {
            let (_d, mut conn) = db();
            let now = Utc::now();
            seed(&mut conn, now - Duration::days(1));
            let s = stub(answer);
            let got = run(&conn, &s, now);
            assert!(!got.skipped, "{answer:?}");
            assert_eq!(got.games.keys().collect::<Vec<_>>(), ["epic:new1"]);
            assert_eq!(got.token, TokenChange::Set("fresh".into()));
            assert_eq!(s.count("/library/api/public/items"), 1);
        }
    }

    #[test]
    fn a_token_older_than_a_week_never_asks_and_fetches_in_full() {
        let (_d, mut conn) = db();
        let now = Utc::now();
        seed(&mut conn, now - Duration::days(8));
        let s = stub((200, r#"{"valid": true}"#));
        assert!(!run(&conn, &s, now).skipped);
        assert_eq!((s.count("/stateToken/"), s.count("/library/api/public/items")), (0, 1));
    }

    #[test]
    fn no_stored_token_or_no_stored_games_fetches_in_full() {
        let (_d, conn) = db();
        let s = stub((200, r#"{"valid": true}"#));
        assert!(!run(&conn, &s, Utc::now()).skipped);
        assert_eq!(s.count("/stateToken/"), 0);
        apply(&conn, ACCT, &TokenChange::Set("T".into()), Utc::now()).unwrap();
        assert!(!run(&conn, &s, Utc::now()).skipped);
        assert_eq!(s.count("/stateToken/T/status"), 1);
    }

    #[test]
    fn a_full_fetch_without_a_token_clears_the_stored_one_and_clear_all_empties_the_table() {
        let (_d, conn) = db();
        apply(&conn, ACCT, &TokenChange::Set("T".into()), Utc::now()).unwrap();
        apply(&conn, ACCT, &TokenChange::Clear, Utc::now()).unwrap();
        assert!(load(&conn, ACCT).unwrap().is_none());
        apply(&conn, ACCT, &TokenChange::Set("T".into()), Utc::now()).unwrap();
        clear_all(&conn).unwrap();
        assert!(load(&conn, ACCT).unwrap().is_none());
    }
}
