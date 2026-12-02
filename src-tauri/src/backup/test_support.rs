use rusqlite::Connection;

use crate::repo;

pub(super) fn db() -> Connection {
    crate::db::open(std::path::Path::new(":memory:")).unwrap()
}

pub(super) fn add_session(conn: &Connection, appid: &str, start: &str) {
    repo::append_session(conn, &repo::NewSession { appid, start, end: start, minutes: 60.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
}
