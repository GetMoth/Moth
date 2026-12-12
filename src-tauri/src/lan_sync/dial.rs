use super::*;

use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use anyhow::{Context, Result};
use moth_core::events::chunk::SyncKey;
use moth_core::events::frame::{Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN};
use moth_core::events::lan::{parse_hello, peer_forgot_us, UNANSWERED};
use rusqlite::Connection;
use serde_json::json;

use crate::device_sync::{finish, random_bytes, Report};
use crate::session_events;

/// The connecting side: one exchange with a peer that holds the same key.
pub fn connect(conn: &Connection, key: &SyncKey, addr: SocketAddr) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=lan role=dial");
    let result = connect_one(conn, key, addr);
    crate::device_sync::log_pass("lan-dial", &result, started);
    result
}

fn connect_one(conn: &Connection, key: &SyncKey, addr: SocketAddr) -> Result<Report> {
    let stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    let mut wire = Wire::new(stream, key, [0u8; CHALLENGE_LEN], Direction::ToServer)?;
    let mut challenge = [0u8; CHALLENGE_LEN];
    wire.fill(&mut challenge)?;
    wire.challenge = challenge;
    let (_pass, own) = open_pass(conn)?;
    let mut report = Report::default();

    let nonce = random_bytes::<CLIENT_NONCE_LEN>();
    wire.send(&hello_with_live(conn, &own, Some(&nonce))?, &[])?;
    wire.bind(nonce);
    let exchanged = (|| -> Result<Option<String>> {
        let (reply, _) = wire.receive().context(UNANSWERED)?;
        let hello = parse_hello(&reply, &own).map_err(|e| anyhow::anyhow!(e))?;
        if crate::sync_peers::is_forgotten(conn, &hello.device) || peer_forgot_us(&own, &hello.held) {
            return Ok(None);
        }
        crate::sync_peers::note_level(conn, &hello.device, hello.sync);
        let own = leave_shared_id(conn, own.clone(), &hello)?;
        crate::peer_live::heard(&hello.device, hello.live.clone());
        offer(conn, key, &mut wire, &held_by_device(conn)?, &hello, &mut report)?;
        gather(conn, key, &mut wire, &own, &mut report)?;
        Ok(Some(hello.device))
    })();
    finish(conn, &report)?;
    if let Some(peer) = exchanged? {
        crate::sync_peers::note_reached(conn, &peer, &held_by_device(conn)?);
    }
    Ok(report)
}

/// How long the phone's background look waits for a peer: it runs inside a short Android job, and a computer
/// that is off should cost seconds, not a sync's patience.
const ASK_LIMITS: Limits = Limits { step: Duration::from_secs(5), hello: Duration::from_secs(5), total: Duration::from_secs(10) };

/// Asks one saved peer only what it is recording: one sealed hello each way (`Hello::probe`), no events, no
/// pass. What it says goes to `peer_live` like any hello. Each address the name resolves to is tried in turn.
pub fn ask_live(conn: &Connection, key: &SyncKey, entry: &str) -> Result<()> {
    let addrs = resolve_all(entry)?;
    let mut last = None;
    for addr in &addrs {
        match ask_live_at(conn, key, *addr, ASK_LIMITS) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("resolve_all returns at least one address"))
}

fn ask_live_at(conn: &Connection, key: &SyncKey, addr: SocketAddr, limits: Limits) -> Result<()> {
    let stream = TcpStream::connect_timeout(&addr, limits.step)?;
    let mut wire = Wire::within(stream, key, [0u8; CHALLENGE_LEN], Direction::ToServer, limits)?;
    let mut challenge = [0u8; CHALLENGE_LEN];
    wire.fill(&mut challenge)?;
    wire.challenge = challenge;
    let own = session_events::device_id(conn)?;
    let nonce = random_bytes::<CLIENT_NONCE_LEN>();
    let mut hello = hello_with_live(conn, &own, Some(&nonce))?;
    hello["probe"] = json!(true);
    wire.send(&hello, &[])?;
    wire.bind(nonce);
    let (reply, _) = wire.receive_hello(limits.hello).context(UNANSWERED)?;
    let hello = parse_hello(&reply, &own).map_err(|e| anyhow::anyhow!(e))?;
    if !crate::sync_peers::is_forgotten(conn, &hello.device) && !peer_forgot_us(&own, &hello.held) {
        crate::peer_live::heard(&hello.device, hello.live);
    }
    Ok(())
}
