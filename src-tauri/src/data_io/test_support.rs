use rusqlite::Connection;
use std::path::Path;

use crate::{repo, views};

pub(super) fn db() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

pub(super) fn today() -> &'static str {
    "2026-10-14"
}

pub(super) fn played(conn: &Connection) -> std::collections::HashMap<String, f64> {
    let user = repo::current_user(conn).unwrap();
    let prefs = repo::load_prefs(conn, &user).unwrap();
    let tmp = std::env::temp_dir().join(format!("moth-dataio-played-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let sessions = repo::load_sessions(conn).unwrap();
    let cards = views::compute_games(conn, &tmp, None, &sessions, &prefs).unwrap();
    std::fs::remove_dir_all(&tmp).ok();
    cards.into_iter().map(|c| (c.appid, c.played_hours)).collect()
}
