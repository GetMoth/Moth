use std::collections::HashSet;

use moth_core::unofficial::Connector;
use rusqlite::{params, Connection};

use super::bucket;
use crate::repo;

/// One read of a store's owned games without play time: the games, by appid with their names, and
/// whether the store gave its whole list.
pub(crate) struct LibraryRead<'a> {
    pub connector: Connector,
    pub account: &'a str,
    pub games: &'a [(String, String)],
    pub complete: bool,
}

/// Writes a library-only read to the connector's bucket inside the caller's transaction: new games
/// join with no play time, games already there keep theirs, and games missing from the list leave only
/// after a complete, non-empty one. Their sessions come from the watcher or the phone. Answers how many
/// games are new.
pub(crate) fn apply_library_in(tx: &Connection, read: &LibraryRead) -> anyhow::Result<u32> {
    let b = bucket(read.connector, read.account);
    let before = repo::owned_appids(tx, &b)?;
    let mut added = 0;
    {
        let mut insert = tx.prepare_cached("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, 0, NULL) ON CONFLICT(store_account, appid) DO NOTHING")?;
        for (appid, name) in read.games {
            added += insert.execute(params![b, appid, name])? as u32;
        }
    }
    if read.complete && !read.games.is_empty() {
        let listed: HashSet<&str> = read.games.iter().map(|(a, _)| a.as_str()).collect();
        for a in before.iter().filter(|a| !listed.contains(a.as_str())) {
            tx.execute("DELETE FROM owned_games WHERE store_account = ?1 AND appid = ?2", params![b, a])?;
        }
    }
    repo::mirror_shared_games(tx, &b, &before)?;
    Ok(added)
}
