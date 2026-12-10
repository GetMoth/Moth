use crate::ipc::IpcResult;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use moth_core::events::chunk::{seal, SyncKey, MAX_CHUNK_BYTES, NONCE_LEN};
use moth_core::events::frame::{open_frame, seal_frame, Direction, CHALLENGE_LEN, CLIENT_NONCE_LEN, NO_NONCE};
use moth_core::sync_compat::SyncLevel;
use moth_core::events::lan::{fault_of, frame_limit, is_local_address, may_take, nonce_from_hex, nonce_to_hex, parse_hello, peer_forgot_us, peer_holds_more_of_ours, plan_offers, refusal_due, time_left, worth_opening, Fault, Hello, CONNECTION_WITHIN, FORGOTTEN, HELLO_WITHIN, MAX_CONNECTIONS, MAX_DEVICES, PROTOCOL, UNANSWERED};
use moth_core::events::DeviceId;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use tauri::Manager;

use crate::commands::AppState;
use crate::device_sync::{begin, finish, have_up_to, pending_events, random_bytes, take_chunk, Report, Taken};
use crate::session_events;

pub const PORT: u16 = 47210;
const TIMEOUT: Duration = Duration::from_secs(15);
const PEERS_KEY: &str = "sync_peers";
const LAN_KEY: &str = "sync_lan";
const EVERY: Duration = Duration::from_secs(60);
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_secs(1);
const WAKE_WITHIN: Duration = Duration::from_millis(500);
const STOP_WITHIN: Duration = Duration::from_secs(1);
const STOP_LOOK_EVERY: Duration = Duration::from_millis(5);
const BIND_RETRY_WITHIN: Duration = Duration::from_secs(2);
const BIND_RETRY_EVERY: Duration = Duration::from_millis(50);
/// A connection that fails faster than this was refused or lost rather than left unanswered, so one more try a moment later may succeed.
const QUICK_FAILURE: Duration = Duration::from_secs(3);
const RETRY_AFTER: Duration = Duration::from_secs(2);
const REFUSAL_SUMMARY_EVERY: Duration = Duration::from_secs(60);

/// How long one connection may take: the patience for a single read or write, the time a peer has to
/// deliver its hello, and the whole conversation.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) step: Duration,
    pub(crate) hello: Duration,
    pub(crate) total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { step: TIMEOUT, hello: HELLO_WITHIN, total: CONNECTION_WITHIN }
    }
}

pub(crate) struct Wire {
    stream: TcpStream,
    key: SyncKey,
    pub(crate) challenge: [u8; CHALLENGE_LEN],
    client: [u8; CLIENT_NONCE_LEN],
    sending: Direction,
    sent: u64,
    received: u64,
    started: Instant,
    budget: Duration,
    step: Duration,
    proved: bool,
}

impl Wire {
    pub(crate) fn new(stream: TcpStream, key: &SyncKey, challenge: [u8; CHALLENGE_LEN], sending: Direction) -> Result<Self> {
        Self::within(stream, key, challenge, sending, Limits::default())
    }

    pub(crate) fn within(stream: TcpStream, key: &SyncKey, challenge: [u8; CHALLENGE_LEN], sending: Direction, limits: Limits) -> Result<Self> {
        Ok(Self { stream, key: key.clone(), challenge, client: NO_NONCE, sending, sent: 0, received: 0, started: Instant::now(), budget: limits.total, step: limits.step, proved: false })
    }

    pub(crate) fn bind(&mut self, client: [u8; CLIENT_NONCE_LEN]) {
        self.client = client;
    }

    fn receiving(&self) -> Direction {
        match self.sending {
            Direction::ToServer => Direction::ToClient,
            Direction::ToClient => Direction::ToServer,
        }
    }

    /// Whether half the connection's time is gone.
    fn half_spent(&self) -> bool {
        self.started.elapsed() * 2 >= self.budget
    }

    fn patience(&self) -> Result<Duration> {
        time_left(self.budget, self.started.elapsed(), self.step).context("the connection took too long")
    }

    pub(crate) fn fill(&mut self, buf: &mut [u8]) -> Result<()> {
        let mut done = 0;
        while done < buf.len() {
            self.stream.set_read_timeout(Some(self.patience()?))?;
            match self.stream.read(&mut buf[done..]) {
                Ok(0) => anyhow::bail!("the other device closed the connection"),
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => anyhow::bail!("the connection took too long"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn put(&mut self, bytes: &[u8]) -> Result<()> {
        let mut done = 0;
        while done < bytes.len() {
            self.stream.set_write_timeout(Some(self.patience()?))?;
            match self.stream.write(&bytes[done..]) {
                Ok(0) => anyhow::bail!("the other device closed the connection"),
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => anyhow::bail!("the connection took too long"),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub(crate) fn send(&mut self, header: &Value, blob: &[u8]) -> Result<()> {
        let head = serde_json::to_vec(header)?;
        let mut payload = (head.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(&head);
        payload.extend_from_slice(blob);
        let frame = seal_frame(&self.key, random_bytes::<NONCE_LEN>(), &self.challenge, &self.client, self.sending, self.sent, &payload).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.sent += 1;
        self.put(&(frame.len() as u32).to_be_bytes())?;
        self.put(&frame)
    }

    /// The first frame is read under the hello's own, shorter deadline and size cap: it is the only one
    /// that arrives before the sender has shown it holds the key.
    pub(crate) fn receive_hello(&mut self, within: Duration) -> Result<(Value, Vec<u8>)> {
        let whole = self.budget;
        self.budget = within.min(whole);
        let first = self.receive();
        self.budget = whole;
        first
    }

    pub(crate) fn receive(&mut self) -> Result<(Value, Vec<u8>)> {
        let mut len = [0u8; 4];
        self.fill(&mut len)?;
        let len = u32::from_be_bytes(len) as usize;
        ensure!(len <= frame_limit(self.proved), "frame too big");
        let mut frame = vec![0u8; len];
        self.fill(&mut frame)?;
        let payload = open_frame(&self.key, &self.challenge, &self.client, self.receiving(), self.received, &frame).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.proved = true;
        self.received += 1;
        ensure!(payload.len() >= 4, "short message");
        let head_len = u32::from_be_bytes(payload[..4].try_into()?) as usize;
        ensure!(payload.len() >= 4 + head_len, "short message");
        let header = serde_json::from_slice(&payload[4..4 + head_len])?;
        Ok((header, payload[4 + head_len..].to_vec()))
    }
}

fn number(v: &Value, field: &str) -> Result<u64> {
    v.get(field).and_then(Value::as_u64).with_context(|| format!("missing {field}"))
}

/// The highest sequence number held of every device whose events are in the log.
fn held_by_device(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut stmt = conn.prepare("SELECT device, max(seq) FROM (SELECT device, seq FROM event_log UNION ALL SELECT device, seq FROM event_held) GROUP BY device")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn hello_of(conn: &Connection, own: &DeviceId, nonce: Option<&[u8; CLIENT_NONCE_LEN]>) -> Result<Value> {
    Ok(serde_json::to_value(Hello { proto: PROTOCOL, device: own.as_str().to_string(), nonce: nonce.map(nonce_to_hex).unwrap_or_default(), held: held_for_hello(conn)?, live: None, probe: false, sync: Some(SyncLevel::THIS_BUILD) })?)
}

/// The hello of a conversation that is going ahead: the same, plus the game this device is recording, so the peer can show it. Refusals never carry it.
fn hello_with_live(conn: &Connection, own: &DeviceId, nonce: Option<&[u8; CLIENT_NONCE_LEN]>) -> Result<Value> {
    let mut hello = hello_of(conn, own, nonce)?;
    if let Some(live) = crate::peer_live::own(conn).unwrap_or(None) {
        hello["live"] = serde_json::to_value(live)?;
    }
    Ok(hello)
}

/// What the hello claims to hold: forgotten devices and their pre-log streams count as fully held, so the peer does not resend them.
fn held_for_hello(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut held = held_by_device(conn)?;
    for id in crate::sync_peers::forgotten_ids(conn)? {
        held.insert(format!("origin-{id}"), FORGOTTEN);
        held.insert(id, FORGOTTEN);
    }
    Ok(held)
}

/// Seals what this device holds of `device` after `after` for the peer.
fn chunk_for(conn: &Connection, key: &SyncKey, device: &DeviceId, after: u64) -> Result<Option<(Value, Vec<u8>, usize)>> {
    let events = pending_events(conn, device, after)?;
    let Some(last) = events.last().map(|e| e.id.seq) else { return Ok(None) };
    let blob = seal(key, random_bytes::<NONCE_LEN>(), device, after + 1, last, &events).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Some((json!({"device": device.as_str(), "first": after + 1, "last": last}), blob, events.len())))
}

/// Sends the peer every device's events it lacks, this device's own and those relayed from others, then says it is done.
/// Each device's first chunk always goes; more follow until the peer is caught up, while the frames stay within
/// what any receiver's `gather` takes (`MAX_DEVICES`) and half the connection's time is left for the other way.
fn offer(conn: &Connection, key: &SyncKey, wire: &mut Wire, mine: &BTreeMap<String, u64>, hello: &Hello, report: &mut Report) -> Result<()> {
    let offers = plan_offers(mine, &hello.held, &hello.device);
    let mut frames = 0;
    for (n, (device, mut after)) in offers.iter().cloned().enumerate() {
        let Ok(device) = DeviceId::new(device) else { continue };
        while let Some((header, blob, count)) = chunk_for(conn, key, &device, after)? {
            let last = header.get("last").and_then(Value::as_u64).unwrap_or(after);
            wire.send(&header, &blob)?;
            frames += 1;
            log::debug!("chunk sent peer_of={} range={} events={count}", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(after + 1, last));
            report.exported += count;
            let others_left = offers.len() - n - 1;
            if last <= after || frames + others_left >= MAX_DEVICES || wire.half_spent() {
                break;
            }
            after = last;
        }
    }
    wire.send(&json!({"done": true}), &[])
}

fn take(conn: &Connection, key: &SyncKey, own: &DeviceId, header: &Value, blob: Vec<u8>, report: &mut Report) -> Result<()> {
    let device = DeviceId::new(header.get("device").and_then(Value::as_str).unwrap_or(""))?;
    if crate::device_sync::is_ours(conn, own, &device) {
        return Ok(());
    }
    ensure!(may_take(&device, own), "a chunk of a device that is not shared");
    if crate::sync_peers::is_forgotten(conn, device.as_str()) {
        return Ok(());
    }
    let (first, last) = (number(header, "first")?, number(header, "last")?);
    if blob.is_empty() || !worth_opening(have_up_to(conn, &device)?, first, last) {
        return Ok(());
    }
    ensure!(blob.len() <= MAX_CHUNK_BYTES, "chunk too big");
    let imported = match take_chunk(conn, key, &device, first, last, &blob, report)? {
        Taken::Imported(imported) => imported,
        Taken::Refused(why) => {
            crate::device_sync::record_refusal(first, last, &why);
            return Ok(());
        }
        Taken::Paused => return Ok(()),
    };
    if moth_core::events::sessions::owner_of(device.as_str()) != device.as_str() && imported.added > 0 {
        log::info!("pre-log history taken stream={} events={}", moth_core::diag_log::short_id(device.as_str()), imported.added);
    }
    report.imported += imported.added;
    Ok(())
}

/// Reads the peer's chunks up to its closing message.
fn gather(conn: &Connection, key: &SyncKey, wire: &mut Wire, own: &DeviceId, report: &mut Report) -> Result<()> {
    for _ in 0..=MAX_DEVICES {
        let (header, blob) = wire.receive()?;
        if header.get("done").and_then(Value::as_bool).unwrap_or(false) {
            report.applied += crate::device_sync::apply_pending_sets(conn)?;
            return Ok(());
        }
        take(conn, key, own, &header, blob, report)?;
    }
    anyhow::bail!("the other device sent too many chunks")
}

/// A peer that holds more of this device's own stream than this device does means another install writes
/// under this id (a copied data folder) or this one went back to an older file: the same case the folder
/// transport calls a shared id, so this install takes a new id and says so instead of failing the pass.
fn leave_shared_id(conn: &Connection, own: DeviceId, hello: &Hello) -> Result<DeviceId> {
    if !peer_holds_more_of_ours(&own, have_up_to(conn, &own)?, &hello.held) {
        return Ok(own);
    }
    crate::device_sync::switch_shared_id(conn, own)
}

fn open_pass(conn: &Connection) -> Result<(crate::device_sync::PassGuard, DeviceId)> {
    let pass = begin(conn)?;
    Ok((pass, session_events::device_id(conn)?))
}

/// The accepting side of one connection: sends a challenge, then answers a client that proves it holds
/// the key by sealing every message with it. Anything that does not open is dropped without a reply.
pub fn serve(conn: &Connection, key: &SyncKey, stream: TcpStream) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), None, None)
}

/// `serve`, also answering a cover request from the art folder `art`.
pub fn serve_in(conn: &Connection, key: &SyncKey, stream: TcpStream, art: &std::path::Path) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), Some(art), None)
}

/// `serve_in`, also answering a request for the optional service keys held in `data_dir` (`lan_keys`).
pub fn serve_in_with_keys(conn: &Connection, key: &SyncKey, stream: TcpStream, art: &std::path::Path, data_dir: &std::path::Path, wiping: &crate::wiping::Wiping) -> Result<Report> {
    serve_within(conn, key, stream, Limits::default(), Some(art), Some((data_dir, wiping)))
}

fn serve_within(conn: &Connection, key: &SyncKey, stream: TcpStream, limits: Limits, art: Option<&std::path::Path>, secrets: Option<(&std::path::Path, &crate::wiping::Wiping)>) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=lan role=accept");
    let result = serve_one(conn, key, stream, limits, art, secrets);
    crate::device_sync::log_pass("lan-accept", &result, started);
    result
}

fn serve_one(conn: &Connection, key: &SyncKey, stream: TcpStream, limits: Limits, art: Option<&std::path::Path>, secrets: Option<(&std::path::Path, &crate::wiping::Wiping)>) -> Result<Report> {
    let challenge = random_bytes::<CHALLENGE_LEN>();
    let mut wire = Wire::within(stream, key, challenge, Direction::ToClient, limits)?;
    wire.put(&challenge)?;
    let own = session_events::device_id(conn)?;

    let (first, first_blob) = wire.receive_hello(limits.hello)?;
    if crate::lan_dates::is_request(&first) {
        crate::lan_dates::answer(conn, &mut wire, &first, &first_blob, secrets.map(|s| s.0), secrets.map_or(&crate::wiping::Wiping::default(), |s| s.1))?;
        return Ok(Report::default());
    }
    if crate::lan_covers::is_request(&first) {
        crate::lan_covers::answer(conn, &mut wire, &first, art)?;
        return Ok(Report::default());
    }
    if crate::lan_keys::is_request(&first) {
        crate::lan_keys::answer(conn, &mut wire, &first, secrets.map(|s| s.0), secrets.map_or(&crate::wiping::Wiping::default(), |s| s.1))?;
        return Ok(Report::default());
    }
    let hello = match parse_hello(&first, &own) {
        Ok(hello) => hello,
        Err(refusal) => {
            if let Some(nonce) = first.get("nonce").and_then(Value::as_str).and_then(nonce_from_hex) {
                wire.bind(nonce);
                if let Ok(ours) = hello_of(conn, &own, None) {
                    let _ = wire.send(&ours, &[]);
                }
            }
            return Err(anyhow::anyhow!(refusal));
        }
    };
    let nonce = nonce_from_hex(&hello.nonce).context("the other device sent no nonce")?;
    wire.bind(nonce);
    if crate::sync_peers::is_forgotten(conn, &hello.device) || peer_forgot_us(&own, &hello.held) {
        wire.send(&hello_of(conn, &own, None)?, &[])?;
        return Ok(Report::default());
    }
    crate::sync_peers::note_level(conn, &hello.device, hello.sync);
    if hello.probe {
        // The phone's background look (`playing_elsewhere`): our hello with its live line, and nothing synced.
        crate::peer_live::heard(&hello.device, hello.live.clone());
        wire.send(&hello_with_live(conn, &own, None)?, &[])?;
        return Ok(Report::default());
    }
    let _pass = match begin(conn) {
        Ok(pass) => pass,
        Err(busy) => {
            if let Ok(ours) = hello_with_live(conn, &own, None) {
                let _ = wire.send(&ours, &[]);
            }
            return Err(busy);
        }
    };
    let own = leave_shared_id(conn, session_events::device_id(conn)?, &hello)?;
    crate::peer_live::heard(&hello.device, hello.live.clone());
    let mut report = Report::default();
    let exchanged = answer(conn, key, &mut wire, &own, &hello, &mut report);
    finish(conn, &report)?;
    exchanged?;
    crate::sync_peers::note_reached(conn, &hello.device, &held_by_device(conn)?);
    Ok(report)
}

fn answer(conn: &Connection, key: &SyncKey, wire: &mut Wire, own: &DeviceId, hello: &Hello, report: &mut Report) -> Result<()> {
    wire.send(&hello_with_live(conn, own, None)?, &[])?;
    gather(conn, key, wire, own, report)?;
    offer(conn, key, wire, &held_by_device(conn)?, hello, report)
}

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

fn install_value(conn: &Connection, key: &str) -> Result<Option<String>> {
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

/// Tries each address a peer's name resolves to until one answers.
fn reach(conn: &Connection, key: &SyncKey, entry: &str) -> Result<Report> {
    let addrs = resolve_all(entry)?;
    let mut last = None;
    let began = Instant::now();
    for attempt in 0..2 {
        for addr in &addrs {
            match connect(conn, key, *addr) {
                Ok(report) => return Ok(report),
                Err(e) => last = Some(e),
            }
        }
        let quick = began.elapsed() < QUICK_FAILURE;
        let transient = last.as_ref().is_some_and(|e| fault_of(&format!("{e:#}")) == Fault::Unreachable);
        if attempt == 1 || cfg!(test) || !(quick && transient) {
            break;
        }
        std::thread::sleep(RETRY_AFTER);
    }
    Err(last.expect("resolve_all returns at least one address").context(format!("{} address(es) tried", addrs.len())))
}

/// What one pass over the saved peers did, and which peers it could not finish with.
#[derive(Default)]
pub struct PeerPass {
    pub report: Report,
    pub failures: Vec<PeerFailure>,
}

pub struct PeerFailure {
    pub peer: String,
    pub fault: Fault,
    pub sentence: String,
}

fn refusal_key(peer: &str, fault: Fault) -> String {
    format!("lan_refused:{}:{peer}", fault.token())
}

/// Tells the person about a refusal at once, but at most once a day for the same peer and refusal;
/// a peer that is merely unreachable is left to the log, since it may only be off.
fn report_refusal(conn: &Connection, peer: &str, fault: Fault, now: i64) {
    if !fault.is_refusal() {
        return;
    }
    let key = refusal_key(peer, fault);
    let last = install_value(conn, &key).ok().flatten().and_then(|t| t.parse::<i64>().ok());
    if !refusal_due(last, now) {
        return;
    }
    let _ = conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![key, now.to_string()]);
    let sentence = fault.sentence(moth_core::i18n::Lang::English, peer);
    if fault == Fault::NoAnswer {
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::UnreadableChunk, Some(&sentence));
    } else {
        crate::problems::record(moth_core::problem_report::ProblemKind::Sync, &sentence, None);
    }
}

/// A saved peer that has not been reached for this long is worth a notice; a phone only syncs while Moth is open on it.
const SILENT_AFTER_SECS: i64 = 24 * 60 * 60;

/// The saved peers last heard from more than `SILENT_AFTER_SECS` before `now`, by name.
fn long_silent(peers: &[moth_core::sync_status::PeerFacts]) -> Vec<String> {
    peers.iter().filter(|p| p.last_seen_secs.is_some_and(|s| s > SILENT_AFTER_SECS)).map(|p| p.name.clone()).collect()
}

/// Raises the "Can't reach <device>" notice for every paired device not heard from in over a day, and clears it
/// once none is. A device that is merely off for an evening raises nothing.
fn note_long_silences(conn: &Connection) {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    let silent = crate::sync_peers::roster(conn, chrono::Utc::now().timestamp())
        .map(|r| long_silent(&r.peers))
        .unwrap_or_default();
    for name in &silent {
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, LanDeviceUnreachable, Some(name));
    }
    if silent.is_empty() {
        crate::problems::mark_fixed(LanDeviceUnreachable, None);
    }
}

/// One pass over every saved peer. A peer that is off or refuses is skipped and listed, and stops
/// nothing for the others; `stop` is asked between peers so a delete or the exit is not kept waiting.
pub fn sync_peers(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<PeerPass> {
    pass_over_peers(conn, key, stop, true)
}

/// The pass right after a pairing: the other device may not be listening yet, so a refusal is not a problem to report.
pub fn sync_peers_quietly(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<PeerPass> {
    pass_over_peers(conn, key, stop, false)
}

fn pass_over_peers(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool, report: bool) -> Result<PeerPass> {
    let mut total = PeerPass::default();
    for entry in peers(conn)? {
        if stop() {
            log::info!("peer pass stopped before {}", moth_core::diag_log::value(&entry));
            break;
        }
        match reach(conn, key, &entry) {
            Ok(r) => {
                total.report.exported += r.exported;
                total.report.imported += r.imported;
                total.report.rejected += r.rejected;
                total.report.failed += r.failed;
                total.report.applied += r.applied;
                total.report.paused += r.paused;
                total.report.trouble.extend(r.trouble);
            }
            Err(e) => {
                let text = format!("{e:#}");
                let fault = fault_of(&text);
                log::info!("peer not reached fault={} reason={}", fault.token(), moth_core::diag_log::value(&text));
                if report {
                    report_refusal(conn, &entry, fault, chrono::Utc::now().timestamp());
                }
                let sentence = fault.sentence(crate::repo::language(conn), &entry);
                total.failures.push(PeerFailure { peer: entry, fault, sentence });
            }
        }
    }
    if !stop() && total.failures.iter().any(|f| f.fault == Fault::Unreachable) {
        for (peer, r) in follow_moved(conn, key, &total.failures) {
            total.report.exported += r.exported;
            total.report.imported += r.imported;
            total.report.rejected += r.rejected;
            total.report.failed += r.failed;
            total.report.applied += r.applied;
            total.report.paused += r.paused;
            total.report.trouble.extend(r.trouble);
            total.failures.retain(|f| f.peer != peer);
        }
    }
    crate::device_sync::compact_if_due(conn, stop);
    Ok(total)
}

static LAST_FIND: Mutex<Option<Instant>> = Mutex::new(None);
const FIND_EVERY: Duration = Duration::from_secs(60);
const FIND_FOR: Duration = Duration::from_millis(2500);

/// A saved address that no longer answers may belong to a device the router moved: the devices announce themselves under a tag the
/// sync code makes, so this looks for the tag of the device each unreachable address was kept for and, when it answers somewhere new,
/// saves that address instead. Returns, per old address, what the pass with the device found. At most once a minute.
fn follow_moved(conn: &Connection, key: &SyncKey, failures: &[PeerFailure]) -> Vec<(String, Report)> {
    if cfg!(test) {
        return vec![];
    }
    {
        let mut last = LAST_FIND.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < FIND_EVERY) {
            return vec![];
        }
        *last = Some(Instant::now());
    }
    let lost: Vec<(String, String)> = failures.iter().filter(|f| f.fault == Fault::Unreachable).filter_map(|f| Some((f.peer.clone(), crate::sync_peers::address_owner(conn, &f.peer).ok()??))).collect();
    if lost.is_empty() {
        return vec![];
    }
    let seen = {
        let _lock = crate::pairing_app::hold_multicast();
        crate::lan_find::browse(FIND_FOR)
    };
    let mut done = vec![];
    for (old, owner) in lost {
        let wanted = crate::lan_find::tag(key, &owner);
        let known = resolve_all(&old).unwrap_or_default();
        for addr in seen.iter().filter(|(t, a)| *t == wanted && !known.contains(a)).map(|(_, a)| *a) {
            let Ok(report) = connect(conn, key, addr) else { continue };
            let new = addr.to_string();
            let list: Vec<String> = peers(conn).unwrap_or_default().into_iter().map(|p| if p == old { new.clone() } else { p }).collect();
            if store_peers(conn, &list).is_ok() && crate::sync_peers::move_address(conn, &old, &new, &owner).is_ok() {
                log::info!("peer found at a new address");
            }
            done.push((old.clone(), report));
            break;
        }
    }
    done
}

/// Saves the choice and the peer list together (nothing is saved when any peer is not an address) and
/// starts or stops the listener at once.
#[tauri::command]
pub async fn sync_lan_set(app: tauri::AppHandle, listen: bool, peers: Vec<String>) -> IpcResult<crate::device_sync::SyncView> {
    crate::writer::run(&app, "sync_lan_set", move |app| sync_lan_set_now(app, listen, peers)).await
}

pub fn sync_lan_set_now(app: &tauri::AppHandle, listen: bool, peers: Vec<String>) -> Result<crate::device_sync::SyncView, String> {
    use tauri::Manager;
    app.state::<crate::wiping::Wiping>().check()?;
    let state = app.state::<AppState>();
    let conn = state.open()?;
    check_peers(&peers).map_err(|e| format!("{e:#}"))?;
    crate::db::write_msg(&conn, |conn| {
        set_listening(conn, listen).map_err(|e| e.to_string())?;
        store_peers(conn, &peers).map_err(|e| e.to_string())
    })?;
    apply_listening(app, listen)?;
    crate::device_sync::view(&state)
}

/// One pass over the saved peers; `None` when there are none.
pub fn run_if_any(conn: &Connection, data_dir: &std::path::Path, stop: &dyn Fn() -> bool) -> Result<Option<PeerPass>> {
    if peers(conn)?.is_empty() {
        return Ok(None);
    }
    let key = crate::device_sync::load_or_create_key(&data_dir.join("sync_key"))?;
    sync_peers(conn, &key, stop).map(Some)
}

/// Connections dropped since the last summary line, so a scan of the port cannot flood the log.
#[derive(Default)]
struct Refusals {
    remote: u32,
    busy: u32,
    since: Option<Instant>,
}

impl Refusals {
    fn note(&mut self, why: &Refused, now: Instant) {
        self.since.get_or_insert(now);
        match why {
            Refused::Remote => self.remote += 1,
            Refused::Busy => self.busy += 1,
        }
    }

    fn summary(&mut self, now: Instant, every: Duration) -> Option<(u32, u32)> {
        let since = self.since?;
        if now.duration_since(since) < every {
            return None;
        }
        let out = (self.remote, self.busy);
        *self = Self::default();
        Some(out)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Refused {
    Remote,
    Busy,
}

/// One of the `MAX_CONNECTIONS` places; given back when the connection ends, however it ends.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Decides before anything is read: only a source on the local network, and only while a place is free.
fn admit(from: IpAddr, active: &Arc<AtomicUsize>) -> Result<Slot, Refused> {
    if !is_local_address(from) {
        return Err(Refused::Remote);
    }
    if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
        active.fetch_sub(1, Ordering::SeqCst);
        return Err(Refused::Busy);
    }
    Ok(Slot(active.clone()))
}

type SharedKey = Arc<Mutex<Option<(u64, SyncKey)>>>;

fn serve_connection(app: &tauri::AppHandle, keys: &SharedKey, stream: TcpStream) {
    let (Some(state), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<crate::wiping::Wiping>()) else { return };
    if wiping.active() {
        return;
    }
    if !state.open().ok().and_then(|c| listening(&c).ok()).unwrap_or(false) {
        return;
    }
    let result = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| {
        let generation = crate::device_sync::key_generation();
        let key = {
            let mut held = keys.lock().unwrap_or_else(|e| e.into_inner());
            if held.as_ref().is_none_or(|(g, _)| *g != generation) {
                anyhow::ensure!(!crate::secrets::background_paused(), "waiting for the keychain to be unlocked");
                *held = Some((generation, crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?));
            }
            held.as_ref().expect("loaded above").1.clone()
        };
        let served = serve_in_with_keys(&conn, &key, stream, &state.data_dir.join("art"), &state.data_dir, &wiping);
        tell_screens_of_peer_game(app, &conn);
        served
    });
    if let Err(e) = result {
        log::info!("connection dropped reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn accept_loop(app: tauri::AppHandle, listener: TcpListener) -> std::io::Result<Listening> {
    let (active, keys): (Arc<AtomicUsize>, SharedKey) = (Arc::default(), Arc::default());
    let mut refusals = Refusals::default();
    Listening::start(listener, "moth-lan-listen", move |stream, from| {
        match admit(from.ip(), &active) {
            Ok(slot) => {
                let (app, keys) = (app.clone(), keys.clone());
                let spawned = std::thread::Builder::new().name("moth-lan-serve".into()).spawn(move || {
                    let _slot = slot;
                    let Some(tasks) = crate::tasks::Tasks::of(&app) else { return };
                    let _work = match tasks.enter("lan_serve") {
                        Ok(work) => work,
                        Err(why) => {
                            log::info!("{}", moth_core::background::loop_line("lan_serve", &moth_core::background::LoopEvent::PassSkipped { reason: why.reason() }));
                            return;
                        }
                    };
                    if stream.set_nonblocking(false).is_ok() {
                        serve_connection(&app, &keys, stream);
                    }
                });
                if let Err(e) = spawned {
                    log::warn!("cannot serve a connection reason={}", moth_core::diag_log::value(&e.to_string()));
                }
            }
            Err(why) => refusals.note(&why, Instant::now()),
        }
        if let Some((remote, busy)) = refusals.summary(Instant::now(), REFUSAL_SUMMARY_EVERY) {
            log::info!("connections refused remote={remote} busy={busy}");
        }
    })
}

/// A blocking accept loop on its own thread. `stop` sets the flag and wakes the loop with a connection to the listener's own
/// address; the loop checks the flag after every accept, so that connection (or any other) ends it.
struct Listening {
    stop: Arc<AtomicBool>,
    wake: SocketAddr,
    thread: std::thread::JoinHandle<()>,
}

impl Listening {
    fn start(listener: TcpListener, name: &str, mut on_connection: impl FnMut(TcpStream, SocketAddr) + Send + 'static) -> std::io::Result<Listening> {
        let wake = wake_address(listener.local_addr()?);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name(name.into()).spawn(move || loop {
            let accepted = listener.accept();
            if flag.load(Ordering::SeqCst) {
                return;
            }
            match accepted {
                Ok((stream, from)) => on_connection(stream, from),
                Err(e) => {
                    log::warn!("accept failed reason={}", moth_core::diag_log::value(&e.to_string()));
                    std::thread::sleep(ACCEPT_ERROR_PAUSE);
                }
            }
        })?;
        Ok(Listening { stop, wake, thread })
    }

    /// Ends the loop; answers the listener back when it did not end within `STOP_WITHIN`: its thread then ends on its own
    /// and frees the port as it does, and it can be asked again.
    fn stop(self) -> Option<Listening> {
        self.stop.store(true, Ordering::SeqCst);
        let woke = TcpStream::connect_timeout(&self.wake, WAKE_WITHIN).map(drop);
        let deadline = Instant::now() + STOP_WITHIN;
        while !self.thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(STOP_LOOK_EVERY);
        }
        if !self.thread.is_finished() {
            log::warn!("listener did not stop within {STOP_WITHIN:?} wake={}", moth_core::diag_log::value(&format!("{woke:?}")));
            return Some(self);
        }
        let _ = self.thread.join();
        None
    }
}

/// Where the listener can be reached from this machine: its own port on loopback when it listens on every address.
fn wake_address(bound: SocketAddr) -> SocketAddr {
    let ip = match bound.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bound.port())
}

static ANNOUNCED: Mutex<Option<(crate::lan_find::Announcement, crate::pairing_app::MulticastHold)>> = Mutex::new(None);

/// Lets the paired devices find this one by its tag if its address changes. Best effort: without it they still use the saved address.
fn announce(app: &tauri::AppHandle) {
    if cfg!(test) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else { return };
    let made = (|| -> Result<_> {
        let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
        let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
        let own = session_events::device_id(&conn)?;
        let hold = crate::pairing_app::hold_multicast();
        let tag = crate::lan_find::tag(&key, moth_core::events::sessions::owner_of(own.as_str()));
        Ok(crate::lan_find::Announcement::start(PORT, &tag, &crate::pairing_app::lan_ips()).map(|a| (a, hold)))
    })();
    if let Ok(Some(held)) = made {
        *ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
    }
}

static LISTENER: Mutex<Option<Listening>> = Mutex::new(None);

/// A listener whose stop timed out; its thread holds the port until it ends.
static STOPPING: Mutex<Option<Listening>> = Mutex::new(None);

/// Binds `addr`. When a listener of ours is still stopping, it is asked to stop again and the bind is retried while
/// the port is in use, for at most `BIND_RETRY_WITHIN`; if it still fails, that listener is kept for the next try.
fn bind_freed(addr: SocketAddr, stopping: &Mutex<Option<Listening>>) -> std::io::Result<TcpListener> {
    let mut stopping = stopping.lock().unwrap_or_else(|e| e.into_inner());
    let Some(stuck) = stopping.take() else { return TcpListener::bind(addr) };
    let still = stuck.stop();
    let deadline = Instant::now() + BIND_RETRY_WITHIN;
    let bound = loop {
        match TcpListener::bind(addr) {
            Err(e) if e.kind() == ErrorKind::AddrInUse && Instant::now() < deadline => std::thread::sleep(BIND_RETRY_EVERY),
            other => break other,
        }
    };
    if bound.is_err() {
        *stopping = still;
    }
    bound
}

/// The address the listener is bound to, when it is running.
pub fn bound_address() -> Option<String> {
    LISTENER.lock().unwrap_or_else(|e| e.into_inner()).is_some().then(|| format!("0.0.0.0:{PORT}"))
}

/// Starts or stops the listener to match the person's choice; a listener already in the wanted state is left alone.
pub fn apply_listening(app: &tauri::AppHandle, on: bool) -> Result<(), String> {
    let mut slot = LISTENER.lock().unwrap_or_else(|e| e.into_inner());
    if !on {
        *ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(running) = slot.take() {
            match running.stop() {
                None => log::info!("listening stopped port={PORT}"),
                Some(stuck) => *STOPPING.lock().unwrap_or_else(|e| e.into_inner()) = Some(stuck),
            }
        }
        return Ok(());
    }
    if slot.is_some() {
        return Ok(());
    }
    let listener = bind_freed(SocketAddr::from(([0, 0, 0, 0], PORT)), &STOPPING).map_err(|e| {
        log::warn!("cannot listen port={PORT} reason={}", moth_core::diag_log::value(&e.to_string()));
        format!("Moth could not listen on port {PORT}: {e}")
    })?;
    let running = accept_loop(app.clone(), listener).map_err(|e| e.to_string())?;
    log::info!("listening port={PORT} scope=local_network");
    *slot = Some(running);
    announce(app);
    Ok(())
}

/// After the events: a phone asks the paired devices for the covers it lacks. Whatever happens here,
/// the pass above is already finished and nothing is reported.
fn cover_step(app: &tauri::AppHandle, data_dir: &std::path::Path, conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) {
    if !crate::lan_covers::ASKS_FOR_COVERS || stop() {
        return;
    }
    if crate::lan_covers::fetch_from_peers(conn, key, &data_dir.join("art"), stop) > 0 {
        use tauri::Emitter;
        app.emit(crate::events::COVERS_CHANGED, ()).ok();
    }
}

/// After the covers, at most every five minutes: swaps the optional service keys (IsThereAnyDeal, SteamGridDB, IGDB)
/// with the paired devices, each side giving the ones the other lacks, so they are typed once. Never an error.
fn key_step(app: &tauri::AppHandle, data_dir: &std::path::Path, conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) {
    use tauri::Manager;
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let Some(wiping) = app.try_state::<crate::wiping::Wiping>() else { return };
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let gained = crate::lan_keys::fetch_from_peers(conn, key, data_dir, &wiping, stop) + if stop() { 0 } else { crate::lan_dates::fetch_from_peers(conn, key, data_dir, &wiping, stop) };
    if stop() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if gained == 0 {
        return;
    }
    use tauri::Emitter;
    app.emit(crate::events::DATA_CHANGED, ()).ok();
    if let Some(gate) = app.try_state::<crate::sync_control::SyncControl>().map(|c| c.gate(&wiping)) {
        let data_dir = data_dir.to_path_buf();
        std::thread::spawn(move || {
            if let Ok(mut conn) = crate::db::open(&data_dir.join("moth.sqlite3")) {
                crate::itad_commands::refresh_in(&mut conn, &data_dir, &gate);
            }
        });
    }
}

/// Tells the open screens when a paired device's game appeared or ended (or its device was forgotten), so Tonight
/// shows it without waiting for a poll, and on a phone asks for a look at the "Playing … on …" lines (`playing_elsewhere`).
pub(crate) fn tell_screens_of_peer_game(app: &tauri::AppHandle, conn: &Connection) {
    if crate::peer_live::take_changed() {
        if let Ok(state) = crate::live::read_state(conn) {
            crate::live::notify_changed(Some(app), &state);
        }
        if crate::playing_elsewhere::on(conn) {
            crate::playing_elsewhere::look_soon();
        }
    }
}

static NUDGING: AtomicBool = AtomicBool::new(false);

/// This device's own game just started, stopped or paused: runs a pass over the saved peers right away, so the other device shows it within seconds instead of at the next minute's pass. One runs at a time, and a pass that finds the peer off says nothing.
pub fn nudge(app: &tauri::AppHandle) {
    if NUDGING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else {
        NUDGING.store(false, Ordering::SeqCst);
        return;
    };
    let app = app.clone();
    let spawned = tasks.spawn_job("lan_nudge", move |work| {
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                NUDGING.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done;
        let outcome = (|| -> Result<()> {
            let state = app.try_state::<AppState>().context("no app state")?;
            if crate::secrets::background_paused() {
                return Ok(());
            }
            let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
            if peers(&conn)?.is_empty() {
                return Ok(());
            }
            let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
            sync_peers_quietly(&conn, &key, &|| work.cancelled())?;
            tell_screens_of_peer_game(&app, &conn);
            Ok(())
        })();
        if let Err(e) = outcome {
            log::debug!("live nudge pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    });
    if !spawned {
        NUDGING.store(false, Ordering::SeqCst);
    }
}

static LAST_FOCUS: Mutex<Option<Instant>> = Mutex::new(None);

/// The window came to the front: a pass over the saved peers, so what changed meanwhile shows without waiting for the minute. At most every twenty seconds.
pub fn nudge_on_focus(app: &tauri::AppHandle) {
    {
        let mut last = LAST_FOCUS.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return;
        }
        *last = Some(Instant::now());
    }
    nudge(app);
}

/// Starts the listener if this device was set to accept connections, and the pass over saved peers.
pub fn start(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if state.open().ok().and_then(|c| listening(&c).ok()).unwrap_or(false) {
            let _ = apply_listening(app, true);
        }
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let stopper = app.clone();
    tasks.add_service(crate::tasks::Service {
        name: "lan_listener",
        pause: Box::new(|_| true),
        resume: Box::new(|| {}),
        shutdown: Box::new(move |_| apply_listening(&stopper, false).is_ok()),
    });
    let app = app.clone();
    tasks.spawn_loop("lan_peers", EVERY, EVERY, move |work| {
        let Some(state) = app.try_state::<AppState>() else { return };
        if crate::secrets::background_paused() {
            log::debug!("peer pass skipped: the keychain was locked a short while ago");
            return;
        }
        let outcome = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| {
            if peers(&conn)?.is_empty() {
                return Ok(());
            }
            let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
            let pass = sync_peers(&conn, &key, &|| work.cancelled());
            tell_screens_of_peer_game(&app, &conn);
            pass?;
            note_long_silences(&conn);
            cover_step(&app, &state.data_dir, &conn, &key, &|| work.cancelled());
            key_step(&app, &state.data_dir, &conn, &key, &|| work.cancelled());
            Ok(())
        });
        if let Err(e) = outcome {
            log::warn!("peer pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            crate::problems::record_known(moth_core::problem_report::ProblemKind::Sync, &format!("{e:#}"), moth_core::error_catalog::Source::Other);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_device_silent_for_over_a_day_is_named() {
        let facts = |name: &str, secs: Option<i64>| moth_core::sync_status::PeerFacts { name: name.into(), last_seen_secs: secs, ..Default::default() };
        let peers = [facts("Phone", Some(SILENT_AFTER_SECS + 1)), facts("Deck", Some(3600)), facts("New", None)];
        assert_eq!(long_silent(&peers), vec!["Phone".to_string()]);
    }
    use crate::repo::{self, NewSession, KIND_MANUAL};

    fn mem() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn manual(conn: &Connection, appid: &str, start: &str) {
        repo::append_session(conn, &NewSession { appid, start, end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }

    fn sessions(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap()
    }

    fn exchange(server: Connection, server_key: SyncKey, client: &Connection, client_key: &SyncKey) -> (Result<Report>, Result<Report>, Connection) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let result = serve(&server, &server_key, stream);
            (result, server)
        });
        let theirs = connect(client, client_key, addr);
        let (mine, server) = handle.join().unwrap();
        (mine, theirs, server)
    }

    fn recording(conn: &Connection, appid: &str, name: &str) {
        conn.execute("INSERT OR REPLACE INTO local_games (appid, name) VALUES (?1, ?2)", [appid, name]).unwrap();
        crate::live::with_state(conn, |s| {
            s.live = Some(moth_core::live::Live { appid: appid.into(), session_id: "s1".into(), start: chrono::Utc::now(), source: moth_core::live::LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        })
        .unwrap();
    }

    #[test]
    fn the_device_that_answers_and_the_one_that_calls_each_learn_what_the_other_is_recording() {
        let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let (server, client) = (mem(), mem());
        recording(&server, "1145360", "Hades");
        let (mine, theirs, server) = exchange(server, key(1), &client, &key(1));
        mine.unwrap();
        theirs.unwrap();
        let on_client = crate::peer_live::elsewhere(None).expect("the caller hears the server's game");
        assert_eq!((on_client.live.appid.as_str(), on_client.live.name.as_str()), ("1145360", "Hades"));
        crate::peer_live::clear();
        recording(&client, "292030", "The Witcher 3");
        crate::live::with_state(&server, |s| s.live = None).unwrap();
        let (mine, theirs, _server) = exchange(server, key(1), &client, &key(1));
        mine.unwrap();
        theirs.unwrap();
        assert_eq!(crate::peer_live::elsewhere(Some("292030")).map(|e| e.live.appid), None, "the server hears the caller's game, which the caller itself shows as its own");
        assert_eq!(crate::peer_live::elsewhere(None).map(|e| e.live.appid).as_deref(), Some("292030"));
        crate::peer_live::clear();
    }

    #[test]
    fn asking_only_for_the_live_line_hears_the_game_both_ways_and_syncs_nothing() {
        let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let (server, client) = (mem(), mem());
        recording(&server, "1145360", "Hades");
        recording(&client, "292030", "The Witcher 3");
        manual(&server, "730", "2026-10-01T20:00:00+02:00");
        manual(&client, "440", "2026-10-02T20:00:00+02:00");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let result = serve(&server, &key(1), stream);
            (result, server)
        });
        ask_live(&client, &key(1), &addr.to_string()).unwrap();
        let (served, server) = handle.join().unwrap();
        assert_eq!(served.unwrap(), Report::default());
        let mut heard: Vec<String> = crate::peer_live::all_heard().into_iter().map(|(_, l, _)| l.appid).collect();
        heard.sort();
        assert_eq!(heard, ["1145360", "292030"], "each side heard the other's game");
        assert!(crate::peer_live::last_heard_age().is_some());
        assert_eq!((sessions(&client), sessions(&server)), (1, 1), "nothing was synced");
        crate::peer_live::clear();
    }

    #[test]
    fn asking_a_device_with_another_key_hears_nothing() {
        let _only = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let (server, client) = (mem(), mem());
        recording(&server, "1145360", "Hades");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&server, &key(2), stream).is_err()
        });
        assert!(ask_live(&client, &key(1), &addr.to_string()).is_err());
        assert!(handle.join().unwrap(), "the server drops a hello it cannot open, so the caller hears nothing");
    }

    #[test]
    fn a_paused_game_is_not_told_to_the_other_device() {
        let conn = mem();
        recording(&conn, "1145360", "Hades");
        crate::live::with_state(&conn, |s| s.live.as_mut().unwrap().paused_at = Some(chrono::Utc::now())).unwrap();
        assert_eq!(crate::peer_live::own(&conn).unwrap(), None);
    }

    #[test]
    fn a_forgotten_device_is_reported_as_fully_held() {
        let conn = mem();
        manual(&conn, "730", "2026-10-01T20:00:00+02:00");
        crate::sync_peers::forget(&conn, "dphone").unwrap();
        let held = held_for_hello(&conn).unwrap();
        assert_eq!((held.get("dphone"), held.get("origin-dphone")), (Some(&u64::MAX), Some(&u64::MAX)));
        let own = session_events::device_id(&conn).unwrap();
        assert_ne!(held.get(own.as_str()), Some(&u64::MAX));
        let theirs = BTreeMap::from([("dphone".to_string(), 5u64)]);
        assert!(moth_core::events::lan::plan_offers(&theirs, &held, "x").is_empty());
    }

    #[test]
    fn events_travel_both_ways_in_one_exchange_and_the_next_changes_nothing() {
        let (a, b) = (mem(), mem());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        let (served, connected, b) = exchange(b, key(1), &a, &key(1));
        served.unwrap();
        connected.unwrap();
        assert_eq!((sessions(&a), sessions(&b)), (2, 2));
        let (served, connected, _) = exchange(b, key(1), &a, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default());
    }

    #[test]
    fn a_peer_with_another_key_gets_nothing_and_changes_nothing() {
        let (a, b) = (mem(), mem());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let (served, connected, b) = exchange(b, key(2), &a, &key(1));
        assert!(served.is_err());
        assert!(connected.is_err());
        assert_eq!(sessions(&b), 0);
    }

    #[test]
    fn a_third_device_gets_what_the_first_wrote_through_the_second() {
        let (a, b, c) = (mem(), mem(), mem());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let (served, connected, b) = exchange(b, key(1), &a, &key(1));
        served.unwrap();
        connected.unwrap();
        let (served, connected, c) = exchange(c, key(1), &b, &key(1));
        served.unwrap();
        connected.unwrap();
        assert_eq!(sessions(&c), 1, "a never met c");
        let (served, connected, c) = exchange(c, key(1), &a, &key(1));
        served.unwrap();
        connected.unwrap();
        let (served, connected, _) = exchange(c, key(1), &a, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default());
    }

    #[test]
    fn a_peer_that_holds_more_of_this_devices_stream_makes_it_take_a_new_id_and_the_pass_still_succeeds() {
        let a = mem();
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&a, "730", "2026-10-02T20:00:00+02:00");
        let da = session_events::device_id(&a).unwrap();
        let b = mem();
        let (served, connected, b) = exchange(b, key(1), &a, &key(1));
        served.unwrap();
        connected.unwrap();
        assert!(have_up_to(&b, &da).unwrap() >= 2);
        let restored = mem();
        restored.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [da.as_str()]).unwrap();
        let (served, connected, restored) = exchange(restored, key(1), &b, &key(1));
        served.unwrap();
        connected.unwrap();
        let now = session_events::device_id(&restored).unwrap();
        assert_ne!(now, da, "the copy took a new name");
        let (served, connected, _) = exchange(restored, key(1), &b, &key(1));
        served.unwrap();
        connected.unwrap();
    }

    #[test]
    fn a_device_that_forgot_us_dialling_in_changes_neither_side_and_our_id_stays() {
        let server = mem();
        manual(&server, "730", "2026-10-01T20:00:00+02:00");
        let ds = session_events::device_id(&server).unwrap();
        let client = mem();
        crate::sync_peers::forget(&client, ds.as_str()).unwrap();
        let dc = session_events::device_id(&client).unwrap();
        let (served, connected, server) = exchange(server, key(1), &client, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default(), "the dialler ends quietly, so no problem is recorded");
        assert_eq!(session_events::device_id(&server).unwrap(), ds, "forgetting does not make the other side switch ids");
        assert_eq!(session_events::device_id(&client).unwrap(), dc);
        assert_eq!((sessions(&client), sessions(&server)), (0, 1));
    }

    #[test]
    fn a_device_dialling_one_that_forgot_it_ends_quietly_and_changes_nothing() {
        let server = mem();
        let client = mem();
        manual(&client, "730", "2026-10-01T20:00:00+02:00");
        let dc = session_events::device_id(&client).unwrap();
        crate::sync_peers::forget(&server, dc.as_str()).unwrap();
        let ds = session_events::device_id(&server).unwrap();
        let (served, connected, server) = exchange(server, key(1), &client, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default());
        assert_eq!((sessions(&server), sessions(&client)), (0, 1));
        assert_eq!(session_events::device_id(&server).unwrap(), ds);
        assert_eq!(session_events::device_id(&client).unwrap(), dc);
    }

    #[test]
    fn a_device_dialling_one_it_forgot_ends_quietly_on_both_sides() {
        let server = mem();
        manual(&server, "730", "2026-10-01T20:00:00+02:00");
        let ds = session_events::device_id(&server).unwrap();
        let client = mem();
        let dc = session_events::device_id(&client).unwrap();
        crate::sync_peers::forget(&client, ds.as_str()).unwrap();
        let (served, connected, server) = exchange(server, key(1), &client, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default());
        assert_eq!((sessions(&client), sessions(&server)), (0, 1));
        assert_eq!(session_events::device_id(&server).unwrap(), ds);
        assert_eq!(session_events::device_id(&client).unwrap(), dc);
    }

    #[test]
    fn a_peer_is_not_sent_its_own_stream_and_a_stray_chunk_of_ours_is_skipped_not_fatal() {
        let a = mem();
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let b = mem();
        manual(&b, "730", "2026-10-03T20:00:00+02:00");
        let (served, connected, b) = exchange(b, key(1), &a, &key(1));
        served.unwrap();
        connected.unwrap();
        let (served, connected, _) = exchange(b, key(1), &a, &key(1));
        assert_eq!(served.unwrap(), Report::default());
        assert_eq!(connected.unwrap(), Report::default());
        let own = session_events::device_id(&a).unwrap();
        let mut report = Report::default();
        let chunk = chunk_for(&a, &key(1), &own, 0).unwrap().unwrap();
        take(&a, &key(1), &own, &chunk.0, chunk.1, &mut report).unwrap();
        assert_eq!(report, Report::default());
    }

    fn fake_peer(hello: Value) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let challenge = random_bytes::<CHALLENGE_LEN>();
            let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToClient).unwrap();
            wire.put(&challenge).unwrap();
            let (first, _) = wire.receive().unwrap();
            wire.bind(nonce_from_hex(first.get("nonce").and_then(Value::as_str).unwrap()).unwrap());
            wire.send(&hello, &[]).unwrap();
        });
        (addr, handle)
    }

    #[test]
    fn a_peer_that_refuses_is_listed_for_the_person_and_an_absent_one_is_too() {
        let a = mem();
        let (addr, handle) = fake_peer(json!({"device": "dold"}));
        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = dead.local_addr().unwrap().to_string();
        drop(dead);
        set_peers(&a, &[addr.clone(), gone.clone()]).unwrap();
        let pass = sync_peers(&a, &key(1), &|| false).unwrap();
        handle.join().unwrap();
        assert_eq!(pass.failures.len(), 2);
        assert_eq!(pass.failures[0].fault, Fault::PeerOlder);
        assert!(pass.failures[0].sentence.contains("Update Moth on that device"), "{}", pass.failures[0].sentence);
        assert_eq!(pass.failures[1].fault, Fault::Unreachable);
        assert!(install_value(&a, &refusal_key(&addr, Fault::PeerOlder)).unwrap().is_some(), "the refusal was recorded and stamped");
        assert!(install_value(&a, &refusal_key(&gone, Fault::Unreachable)).unwrap().is_none(), "an absent peer is not a recorded problem");
    }

    #[test]
    fn a_pass_stops_between_peers_when_asked() {
        let a = mem();
        set_peers(&a, &["127.0.0.1:1".into(), "127.0.0.1:2".into()]).unwrap();
        let pass = sync_peers(&a, &key(1), &|| true).unwrap();
        assert!(pass.failures.is_empty());
    }

    fn pair_of_listener(server: Connection) -> (SocketAddr, std::thread::JoinHandle<Result<Report>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&server, &key(1), stream)
        });
        (addr, handle)
    }

    #[test]
    fn a_busy_server_answers_with_its_hello_so_the_dialler_sees_an_unreachable_peer_not_a_code_mismatch() {
        let dir = std::env::temp_dir().join(format!("moth-lan-busy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server = crate::db::open(&dir.join("server.sqlite3")).unwrap();
        let held = crate::device_sync::take_pass_turn_within(Some(std::path::PathBuf::from(server.path().unwrap())), Duration::from_secs(1)).unwrap();
        let (addr, handle) = pair_of_listener(server);
        let a = mem();
        set_peers(&a, &[addr.to_string()]).unwrap();
        let pass = sync_peers(&a, &key(1), &|| false).unwrap();
        assert!(handle.join().unwrap().is_err());
        drop(held);
        assert_eq!(pass.failures.len(), 1);
        assert_eq!(pass.failures[0].fault, Fault::Unreachable, "{}", pass.failures[0].sentence);
        assert!(install_value(&a, &refusal_key(&addr.to_string(), Fault::NoAnswer)).unwrap().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_installs_sharing_one_device_id_each_learn_it_from_the_other_s_hello() {
        let (a, b) = (mem(), mem());
        for conn in [&a, &b] {
            conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', 'dsame')", []).unwrap();
        }
        let (addr, handle) = pair_of_listener(b);
        let err = connect(&a, &key(1), addr).unwrap_err();
        assert_eq!(fault_of(&format!("{err:#}")), Fault::SameDevice, "{err:#}");
        let served = handle.join().unwrap().unwrap_err();
        assert_eq!(fault_of(&format!("{served:#}")), Fault::SameDevice);
    }

    #[test]
    fn a_peer_that_does_not_say_its_version_is_refused_and_told_to_update() {
        let a = mem();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&a, &key(1), stream)
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToServer).unwrap();
        wire.send(&json!({"device": "dold"}), &[]).unwrap();
        let err = handle.join().unwrap().unwrap_err();
        assert!(format!("{err:#}").contains("older Moth"), "{err:#}");
    }

    #[test]
    fn a_recorded_conversation_cannot_be_replayed_to_a_new_connection() {
        let a = mem();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&a, &key(1), stream)
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        let nonce = [9u8; CLIENT_NONCE_LEN];
        let hello = serde_json::to_vec(&json!({"proto": PROTOCOL, "device": "dnew", "nonce": nonce_to_hex(&nonce), "held": {}})).unwrap();
        let mut payload = (hello.len() as u32).to_be_bytes().to_vec();
        payload.extend_from_slice(&hello);
        let other_nonce = [8u8; CLIENT_NONCE_LEN];
        let frame = seal_frame(&key(1), random_bytes::<NONCE_LEN>(), &challenge, &other_nonce, Direction::ToServer, 0, &payload).unwrap();
        stream.write_all(&(frame.len() as u32).to_be_bytes()).unwrap();
        stream.write_all(&frame).unwrap();
        assert!(handle.join().unwrap().is_err(), "a frame sealed for another nonce does not open");
    }

    #[test]
    fn peers_are_saved_one_per_line_and_bad_addresses_refused() {
        let conn = mem();
        set_peers(&conn, &["192.168.1.20".into(), "10.0.0.5:5000".into()]).unwrap();
        assert_eq!(peers(&conn).unwrap(), vec!["192.168.1.20", "10.0.0.5:5000"]);
        assert!(set_peers(&conn, &["not an address".into()]).is_err());
        set_peers(&conn, &[]).unwrap();
        assert!(peers(&conn).unwrap().is_empty());
        assert!(!listening(&conn).unwrap());
        set_listening(&conn, true).unwrap();
        assert!(listening(&conn).unwrap());
    }

    fn serving(limits: Limits) -> (SocketAddr, std::thread::JoinHandle<Result<Report>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_within(&mem(), &key(1), stream, limits, None, None)
        });
        (addr, handle)
    }

    fn quick(hello_ms: u64, total_ms: u64) -> Limits {
        Limits { step: TIMEOUT, hello: Duration::from_millis(hello_ms), total: Duration::from_millis(total_ms) }
    }

    #[test]
    fn a_host_that_trickles_bytes_before_authenticating_is_dropped_at_the_hello_deadline() {
        let (addr, handle) = serving(quick(500, 60_000));
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        let begun = Instant::now();
        std::thread::spawn(move || {
            for byte in [0u8, 0, 0, 200, 1, 2, 3, 4, 5, 6] {
                if stream.write_all(&[byte]).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let err = handle.join().unwrap().unwrap_err();
        assert!(format!("{err:#}").contains("took too long"), "{err:#}");
        assert!(begun.elapsed() < Duration::from_secs(3), "{:?}", begun.elapsed());
    }

    #[test]
    fn a_host_that_says_nothing_is_dropped_at_the_hello_deadline() {
        let (addr, handle) = serving(quick(300, 60_000));
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        let begun = Instant::now();
        assert!(handle.join().unwrap().is_err());
        assert!(begun.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_first_frame_that_announces_megabytes_is_refused_before_a_buffer_is_made() {
        let (addr, handle) = serving(Limits::default());
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        stream.write_all(&(16u32 * 1024 * 1024).to_be_bytes()).unwrap();
        let begun = Instant::now();
        let err = handle.join().unwrap().unwrap_err();
        assert!(format!("{err:#}").contains("frame too big"), "{err:#}");
        assert!(begun.elapsed() < Duration::from_secs(2), "refused without waiting for the body");
    }

    #[test]
    fn a_peer_that_proved_the_key_but_then_stalls_is_cut_off_by_the_whole_connection_deadline() {
        let (addr, handle) = serving(quick(5_000, 700));
        let mut stream = TcpStream::connect(addr).unwrap();
        let mut challenge = [0u8; CHALLENGE_LEN];
        stream.read_exact(&mut challenge).unwrap();
        let mut wire = Wire::new(stream, &key(1), challenge, Direction::ToServer).unwrap();
        let nonce = [5u8; CLIENT_NONCE_LEN];
        wire.send(&json!({"proto": PROTOCOL, "device": "dpeer", "nonce": nonce_to_hex(&nonce), "held": {}}), &[]).unwrap();
        wire.bind(nonce);
        let begun = Instant::now();
        let err = handle.join().unwrap().unwrap_err();
        assert!(format!("{err:#}").contains("took too long"), "{err:#}");
        assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
    }

    #[test]
    fn after_the_hello_proved_the_key_a_chunk_sized_frame_is_allowed() {
        assert!(frame_limit(true) > frame_limit(false) * 100);
    }

    #[test]
    fn only_local_sources_get_a_place_and_only_two_at_a_time() {
        let active = Arc::new(AtomicUsize::new(0));
        assert_eq!(admit("8.8.8.8".parse().unwrap(), &active).err(), Some(Refused::Remote));
        assert_eq!(admit("100.64.1.1".parse().unwrap(), &active).err(), Some(Refused::Remote));
        assert_eq!(admit("2001:db8::1".parse().unwrap(), &active).err(), Some(Refused::Remote));
        assert_eq!(active.load(Ordering::SeqCst), 0, "a refused source takes no place");
        let first = admit("192.168.1.9".parse().unwrap(), &active).unwrap();
        let second = admit("127.0.0.1".parse().unwrap(), &active).unwrap();
        assert_eq!(admit("10.0.0.2".parse().unwrap(), &active).err(), Some(Refused::Busy));
        assert_eq!(active.load(Ordering::SeqCst), MAX_CONNECTIONS);
        drop(first);
        let third = admit("10.0.0.2".parse().unwrap(), &active).unwrap();
        drop((second, third));
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn refusals_are_summarised_once_a_minute_not_one_line_each() {
        let mut refusals = Refusals::default();
        let t0 = Instant::now();
        assert_eq!(refusals.summary(t0, Duration::from_secs(60)), None);
        for _ in 0..500 {
            refusals.note(&Refused::Remote, t0);
        }
        refusals.note(&Refused::Busy, t0);
        assert_eq!(refusals.summary(t0 + Duration::from_secs(10), Duration::from_secs(60)), None);
        assert_eq!(refusals.summary(t0 + Duration::from_secs(61), Duration::from_secs(60)), Some((500, 1)));
        assert_eq!(refusals.summary(t0 + Duration::from_secs(200), Duration::from_secs(60)), None);
    }

    #[test]
    fn a_stream_bigger_than_one_chunk_arrives_whole_in_one_connection() {
        let (a, b) = (mem(), mem());
        let big = "x".repeat(512 * 1024);
        crate::db::write(&a, |tx| {
            for n in 0..30 {
                session_events::emit(tx, moth_core::events::Fact::Set { key: format!("pref:t:big{n}"), value: serde_json::json!(big) }, Some("manual"))?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .unwrap();
        let from = session_events::device_id(&a).unwrap();
        let count = |conn: &Connection| -> i64 { conn.query_row("SELECT count(*) FROM event_log WHERE device = ?1", [from.as_str()], |r| r.get(0)).unwrap() };
        let (served, called, b) = exchange(b, key(1), &a, &key(1));
        served.unwrap();
        assert!(called.unwrap().exported > 0);
        assert_eq!(count(&b), count(&a), "more than one chunk went in the same connection");
    }

    #[test]
    fn a_bad_peer_in_the_list_saves_nothing_not_even_the_peers_before_it() {
        let conn = mem();
        set_peers(&conn, &["192.168.1.20".into()]).unwrap();
        let e = set_peers(&conn, &["10.0.0.9".into(), "not an address".into()]).unwrap_err();
        assert!(format!("{e:#}").contains("not an address"));
        assert_eq!(peers(&conn).unwrap(), vec!["192.168.1.20"]);
        assert!(check_peers(&["a\nb".into()]).is_err());
        assert!(check_peers(&["10.0.0.9".into(), "bad host name".into()]).is_err());
    }

    #[test]
    fn a_bare_ip_takes_the_sync_port_and_ipv6_needs_no_brackets() {
        let port = |t: &str| resolve_all(t).unwrap();
        assert_eq!(port("192.168.1.20"), vec![SocketAddr::new("192.168.1.20".parse().unwrap(), PORT)]);
        assert_eq!(port("fe80::1"), vec![SocketAddr::new("fe80::1".parse().unwrap(), PORT)]);
        assert_eq!(port("[fe80::1]"), vec![SocketAddr::new("fe80::1".parse().unwrap(), PORT)]);
        assert_eq!(port("[fe80::1]:47300"), vec!["[fe80::1]:47300".parse::<SocketAddr>().unwrap()]);
        assert_eq!(port("10.0.0.2:47300"), vec!["10.0.0.2:47300".parse::<SocketAddr>().unwrap()]);
        assert!(check_peers(&["fe80::1".to_string()]).is_ok());
    }

    #[test]
    fn a_peer_name_that_resolves_to_several_addresses_is_tried_on_each() {
        let (a, b) = (mem(), mem());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&b, &key(1), stream).unwrap();
            b
        });
        let report = reach(&a, &key(1), &format!("localhost:{port}")).unwrap();
        assert!(report.exported >= 1);
        assert_eq!(sessions(&handle.join().unwrap()), 1);
    }

    fn listening_on_loopback(name: &str, on_connection: impl FnMut(TcpStream, SocketAddr) + Send + 'static) -> (Listening, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        (Listening::start(listener, name, on_connection).unwrap(), addr)
    }

    #[test]
    fn the_wake_address_of_a_listener_on_every_address_is_loopback_on_its_port() {
        let addr = |s: &str| s.parse::<SocketAddr>().unwrap();
        assert_eq!(wake_address(addr("0.0.0.0:47210")), addr("127.0.0.1:47210"));
        assert_eq!(wake_address(addr("[::]:47210")), addr("[::1]:47210"));
        assert_eq!(wake_address(addr("192.168.1.5:9")), addr("192.168.1.5:9"));
    }

    #[test]
    fn a_blocking_listener_takes_a_connection_at_once() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (listening, addr) = listening_on_loopback("lan-test-accept", move |_, from| tx.send(from).unwrap());
        std::thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        let _client = TcpStream::connect(addr).unwrap();
        let from = rx.recv_timeout(Duration::from_secs(1)).expect("accepted");
        assert!(asked.elapsed() < Duration::from_millis(500), "took {:?}", asked.elapsed());
        assert!(from.ip().is_loopback());
        assert!(listening.stop().is_none());
    }

    #[test]
    fn stopping_an_idle_listener_returns_at_once_and_frees_the_port() {
        let (listening, addr) = listening_on_loopback("lan-test-stop", |_, _| panic!("the wake connection is not served"));
        std::thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        assert!(listening.stop().is_none());
        assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
        TcpListener::bind(addr).expect("the port is free again");
    }

    #[test]
    fn stopping_while_a_connection_is_served_returns_at_once_and_the_connection_goes_on() {
        let (started_tx, started) = std::sync::mpsc::channel();
        let (served_tx, served) = std::sync::mpsc::channel();
        let (listening, addr) = listening_on_loopback("lan-test-busy", move |mut stream, _| {
            let (started_tx, served_tx) = (started_tx.clone(), served_tx.clone());
            std::thread::spawn(move || {
                started_tx.send(()).unwrap();
                let mut byte = [0u8; 1];
                stream.read_exact(&mut byte).unwrap();
                served_tx.send(byte[0]).unwrap();
            });
        });
        let mut client = TcpStream::connect(addr).unwrap();
        started.recv_timeout(Duration::from_secs(1)).expect("being served");
        let asked = Instant::now();
        assert!(listening.stop().is_none());
        assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
        client.write_all(&[7]).unwrap();
        assert_eq!(served.recv_timeout(Duration::from_secs(1)), Ok(7));
    }

    /// A listener whose one connection is served on its own thread until `release` sends, so its stop times out.
    fn stuck_listener(name: &str) -> (Listening, SocketAddr, std::sync::mpsc::Sender<()>) {
        let (entered_tx, entered) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (listening, addr) = listening_on_loopback(name, move |_, _| {
            entered_tx.send(()).unwrap();
            held.recv().ok();
        });
        let client = TcpStream::connect(addr).unwrap();
        entered.recv_timeout(Duration::from_secs(1)).expect("being served");
        drop(client);
        (listening, addr, release)
    }

    #[test]
    fn a_re_enable_after_a_timed_out_stop_binds_once_the_old_loop_ends() {
        let (listening, addr, release) = stuck_listener("lan-test-stuck");
        let stuck = listening.stop().expect("the stop times out while the loop is busy");
        assert!(TcpListener::bind(addr).is_err(), "the old loop still holds the port");
        let stopping = Mutex::new(Some(stuck));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(STOP_WITHIN + Duration::from_millis(300));
            release.send(()).unwrap();
        });
        let asked = Instant::now();
        let listener = bind_freed(addr, &stopping).expect("the port is free once the old loop ends");
        assert!(asked.elapsed() < STOP_WITHIN + BIND_RETRY_WITHIN, "took {:?}", asked.elapsed());
        assert!(stopping.lock().unwrap().is_none(), "nothing is left stopping");
        assert_eq!(listener.local_addr().unwrap(), addr);
        releaser.join().unwrap();
    }

    #[test]
    fn a_loop_still_busy_after_the_retries_is_kept_and_its_port_is_bound_once_it_ends() {
        let (listening, addr, release) = stuck_listener("lan-test-stuck-long");
        let stopping = Mutex::new(listening.stop());
        assert!(stopping.lock().unwrap().is_some());
        let asked = Instant::now();
        assert_eq!(bind_freed(addr, &stopping).map_err(|e| e.kind()).err(), Some(ErrorKind::AddrInUse));
        assert!(asked.elapsed() < STOP_WITHIN + BIND_RETRY_WITHIN + Duration::from_secs(1), "bounded: {:?}", asked.elapsed());
        assert!(stopping.lock().unwrap().is_some(), "kept, so the next re-enable asks it again");
        release.send(()).unwrap();
        bind_freed(addr, &stopping).expect("the old loop ended and freed the port");
        assert!(stopping.lock().unwrap().is_none());
    }

    #[test]
    fn with_nothing_of_ours_stopping_a_port_in_use_fails_at_once() {
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let asked = Instant::now();
        assert!(bind_freed(held.local_addr().unwrap(), &Mutex::new(None)).is_err());
        assert!(asked.elapsed() < Duration::from_millis(500), "no retries: {:?}", asked.elapsed());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_idle_listener_does_not_wake() {
        let (listening, _) = listening_on_loopback("lan-test-idle", |_, _| {});
        std::thread::sleep(Duration::from_millis(100));
        let task = std::fs::read_dir("/proc/self/task")
            .unwrap()
            .filter_map(|e| e.ok())
            .find(|e| std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "lan-test-idle"))
            .expect("the listener thread")
            .path();
        let switches = || std::fs::read_to_string(task.join("status")).unwrap().lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:").map(|v| v.trim().parse::<u64>().unwrap())).unwrap();
        let before = switches();
        std::thread::sleep(Duration::from_secs(1));
        let woke = switches() - before;
        eprintln!("idle listener wakeups in 1 s: {woke}");
        assert!(woke <= 1, "{woke} wakeups in 1 s");
        assert!(listening.stop().is_none());
    }
}
