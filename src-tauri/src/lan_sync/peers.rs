use super::*;

use std::net::{SocketAddr, ToSocketAddrs};

use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OptionalExtension};

pub(crate) fn resolve_all(text: &str) -> Result<Vec<SocketAddr>> {
    let bare = text.strip_prefix('[').and_then(|r| r.strip_suffix(']')).unwrap_or(text);
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, PORT)]);
    }
    let with_port = if text.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) { text.to_string() } else { format!("{text}:{PORT}") };
    let addrs: Vec<SocketAddr> = with_port.to_socket_addrs()?.collect();
    ensure!(!addrs.is_empty(), "no address for {text}");
    Ok(addrs)
}

pub(super) fn install_value(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM install WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub fn peers(conn: &Connection) -> Result<Vec<String>> {
    Ok(install_value(conn, PEERS_KEY)?.map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default())
}

/// Every entry must be one line that resolves to an address; nothing is saved from a list that fails.
pub fn check_peers(list: &[String]) -> Result<()> {
    for entry in list {
        ensure!(!entry.contains(['\n', '\r']), "bad address");
        resolve_all(entry).with_context(|| format!("{entry} is not an address"))?;
    }
    Ok(())
}

pub fn set_peers(conn: &Connection, list: &[String]) -> Result<()> {
    check_peers(list)?;
    store_peers(conn, list)
}

pub(crate) fn store_peers(conn: &Connection, list: &[String]) -> Result<()> {
    if list.is_empty() {
        conn.execute("DELETE FROM install WHERE key = ?1", [PEERS_KEY])?;
    } else {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![PEERS_KEY, list.join("\n")])?;
    }
    Ok(())
}

pub fn set_listening(conn: &Connection, on: bool) -> Result<()> {
    if on {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, '1')", [LAN_KEY])?;
    } else {
        conn.execute("DELETE FROM install WHERE key = ?1", [LAN_KEY])?;
    }
    Ok(())
}

pub fn listening(conn: &Connection) -> Result<bool> {
    Ok(install_value(conn, LAN_KEY)?.is_some())
}
