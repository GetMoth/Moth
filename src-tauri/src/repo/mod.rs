mod library;
mod notifications;
mod prefs;
mod prices;
mod profile;
mod sessions;
mod settings;
mod stores;

pub use library::*;
pub use notifications::*;
pub use prefs::*;
pub use prices::*;
pub use profile::*;
pub use sessions::*;
pub use settings::*;
pub use stores::*;

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::Path;

    use rusqlite::Connection;

    use super::*;

    pub fn mem_conn() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    pub fn add_manual(conn: &Connection, appid: &str, start: &str, end: &str, minutes: f64) {
        append_session(conn, &NewSession { appid, start, end, minutes, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: None }).unwrap();
    }
}
