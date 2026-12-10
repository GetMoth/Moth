use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{ensure, Result};
use moth_core::events::lan::is_local_address;
use moth_core::events::chunk::SyncKey;
use moth_core::pairing::{self, choose_giver, Channel, Counts, DeviceKind, Message, Offer, OfferRefusal, PairError, PairingStep, PairingView, Role, Transcript, ViewInput, PAIR_PROTOCOL, PROOF_NONCE_LEN};

use crate::device_sync::random_bytes;


/// A typed address that is not a local IPv4 address, or one typed before any code was.
#[derive(Debug)]
pub struct BadAddress;

impl std::fmt::Display for BadAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not a local address")
    }
}

impl std::error::Error for BadAddress {}

pub const PAIRING_PORTS: std::ops::RangeInclusive<u16> = 47800..=47809;

fn bind_pairing_listener() -> std::io::Result<TcpListener> {
    PAIRING_PORTS.clone().find_map(|port| TcpListener::bind(("0.0.0.0", port)).ok()).map_or_else(|| TcpListener::bind(("0.0.0.0", 0)), Ok)
}

const FRAME_MAX: usize = 4096;
const STEP: Duration = Duration::from_secs(10);
const FIRST_FRAME: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(150);
const CONNECT_ONE: Duration = Duration::from_secs(3);
pub const CONNECT_WITHIN: Duration = Duration::from_secs(30);
const SESSION_WITHIN: Duration = Duration::from_secs(15 * 60);
const KEY_ACK_WITHIN: Duration = Duration::from_secs(15);

/// What this device says about itself once the code has been proved.
#[derive(Debug, Clone)]
pub struct Local {
    pub device: String,
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    pub counts: Counts,
    pub key: Option<SyncKey>,
    pub folder: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Peer {
    pub device: String,
    pub name: String,
    pub kind: DeviceKind,
    pub keyed: bool,
    pub nonce: String,
    pub counts: Counts,
}

/// One address to try; the addresses of one announcing device share an instance, and a wrong answer from one rules out the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub instance: String,
    pub addr: SocketAddr,
}

impl Target {
    pub fn alone(addr: SocketAddr) -> Self {
        Target { instance: addr.to_string(), addr }
    }
}

/// Everything the session needs from the outside world, so the protocol can be run in tests on two threads.
pub trait Effects: Send + Sync + 'static {
    fn now(&self) -> i64;
    fn lan_ips(&self) -> Vec<IpAddr>;
    /// Addresses of devices showing a code, found by looking for a few seconds.
    fn nearby(&self) -> Vec<Target>;
    /// Starts announcing a showing screen; dropping the guard stops it.
    fn advertise(&self, port: u16, kind: DeviceKind) -> Box<dyn Send>;
    fn connect_within(&self) -> Duration {
        CONNECT_WITHIN
    }
    fn key_to_give(&self) -> Result<String>;
    fn adopt_key(&self, code: &str) -> Result<()>;
    /// The pairing is complete: forget nothing, save the other device, return its final (numbered) name.
    fn paired(&self, peer: &Peer, ip: IpAddr, role: Role) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    Combine,
    Cancel,
    NewCode,
    Retry,
    BackToCode,
    BackToChoose,
    Done,
    /// Join again at an address the person typed (`address:<text>`).
    TryAddress(String),
}

impl Cmd {
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(addr) = text.strip_prefix("address:") {
            return Some(Self::TryAddress(addr.to_string()));
        }
        Some(match text {
            "combine" => Self::Combine,
            "cancel" => Self::Cancel,
            "new_code" => Self::NewCode,
            "retry" => Self::Retry,
            "back_to_code" => Self::BackToCode,
            "back" => Self::BackToChoose,
            "done" => Self::Done,
            _ => return None,
        })
    }
}

struct State {
    step: PairingStep,
    code: Option<String>,
    offer: Option<Offer>,
    addrs: Vec<SocketAddr>,
    peer: Option<Peer>,
    paired_name: Option<String>,
    waiting: bool,
    join: Option<(String, Vec<SocketAddr>)>,
    cmds: VecDeque<Cmd>,
    closed: bool,
    attempt: u64,
    guard: Option<Box<dyn Send>>,
}

pub struct Session {
    local: Local,
    fx: Arc<dyn Effects>,
    state: Mutex<State>,
}

#[derive(Debug)]
struct Closed;

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("closed")
    }
}

impl std::error::Error for Closed {}

fn gone(e: anyhow::Error) -> Fail {
    if e.is::<Closed>() {
        Fail::Wrong
    } else {
        Fail::Lost
    }
}

enum Fail {
    Wrong,
    Lost,
    Ended,
}

fn write_frame(stream: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    stream.set_write_timeout(Some(STEP))?;
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(bytes)
}

#[derive(Default)]
struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    fn take(&mut self) -> Result<Option<Vec<u8>>> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        ensure!(len <= FRAME_MAX, "frame too big");
        if self.buf.len() < 4 + len {
            return Ok(None);
        }
        let frame = self.buf[4..4 + len].to_vec();
        self.buf.drain(..4 + len);
        Ok(Some(frame))
    }

    fn poll(&mut self, stream: &mut TcpStream, wait: Duration) -> Result<Option<Vec<u8>>> {
        if let Some(frame) = self.take()? {
            return Ok(Some(frame));
        }
        stream.set_read_timeout(Some(wait))?;
        let mut chunk = [0u8; 1024];
        match stream.read(&mut chunk) {
            Ok(0) => return Err(Closed.into()),
            Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => return Ok(None),
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof) => return Err(Closed.into()),
            Err(e) => return Err(e.into()),
        }
        self.take()
    }
}

impl Session {
    pub fn new(local: Local, fx: Arc<dyn Effects>) -> Arc<Self> {
        let state = State { step: PairingStep::Choose, code: None, offer: None, addrs: vec![], peer: None, paired_name: None, waiting: false, join: None, cmds: VecDeque::new(), closed: false, attempt: 0, guard: None };
        Arc::new(Self { local, fx, state: Mutex::new(state) })
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn alive(&self, attempt: u64) -> bool {
        let s = self.st();
        s.attempt == attempt && !s.closed
    }

    pub fn is_closed(&self) -> bool {
        self.st().closed
    }

    pub fn close(&self) {
        let mut s = self.st();
        s.closed = true;
        s.attempt += 1;
        s.guard = None;
    }

    fn set_step(&self, attempt: u64, step: PairingStep) {
        let mut s = self.st();
        if s.attempt == attempt && !s.closed {
            s.step = step;
        }
    }

    pub fn view(&self, lang: moth_core::i18n::Lang) -> Option<PairingView> {
        let now = self.fx.now();
        let s = self.st();
        if s.closed {
            return None;
        }
        let seconds_left = match (s.step, &s.offer) {
            (PairingStep::Showing | PairingStep::Expired, Some(o)) => Some(o.seconds_left(now)),
            _ => None,
        };
        let refusal = s.offer.as_ref().filter(|o| !o.is_used()).and_then(|o| o.may_try(now).err());
        let dead = refusal.is_some();
        let step = if s.step == PairingStep::Showing && (seconds_left == Some(0) || dead) { PairingStep::Expired } else { s.step };
        let qr = s.code.as_deref().filter(|_| matches!(step, PairingStep::Showing)).map(|c| pairing::qr_payload(c, &s.addrs));
        let theirs = s.peer.as_ref().map(|p| p.counts);
        let input = ViewInput {
            step,
            this_name: self.local.name.clone(),
            this_kind: self.local.kind,
            this_os: self.local.os.clone(),
            other_name: s.paired_name.clone().or_else(|| s.peer.as_ref().map(|p| p.name.clone())),
            other_kind: s.peer.as_ref().map(|p| p.kind),
            code: s.code.clone().filter(|_| matches!(step, PairingStep::Showing | PairingStep::SelfScan)),
            qr,
            seconds_left: seconds_left.filter(|_| matches!(step, PairingStep::Showing | PairingStep::Expired)),
            mine: Some(self.local.counts),
            theirs,
            folder: self.local.folder.clone(),
            waiting_on_other: s.waiting,
            address: s.addrs.iter().find(|a| a.is_ipv4()).map(|a| a.ip().to_string()),
            too_many_tries: step == PairingStep::Expired && refusal == Some(OfferRefusal::Dead),
        };
        Some(pairing::view(lang, &input))
    }

    /// Errors are the person's to see: a new code that could not be shown, an address Moth can't use.
    pub fn act(self: &Arc<Self>, cmd: Cmd) -> Result<()> {
        match cmd {
            Cmd::Combine => self.st().cmds.push_back(Cmd::Combine),
            Cmd::Cancel | Cmd::Done => self.close(),
            Cmd::NewCode => self.show()?,
            Cmd::TryAddress(text) => {
                let addrs = pairing::typed_address(&text, PAIRING_PORTS.clone()).ok_or(BadAddress)?;
                let code = self.st().join.as_ref().map(|(code, _)| code.clone()).ok_or(BadAddress)?;
                self.start_join(code, addrs);
            }
            Cmd::Retry => {
                let join = self.st().join.clone();
                if let Some((code, addrs)) = join {
                    self.start_join(code, addrs);
                }
            }
            Cmd::BackToCode => {
                let alive = {
                    let s = self.st();
                    s.guard.is_some() && s.offer.as_ref().is_some_and(|o| o.may_try(self.fx.now()).is_ok())
                };
                if alive {
                    let mut s = self.st();
                    s.step = PairingStep::Showing;
                } else {
                    self.show()?;
                }
            }
            Cmd::BackToChoose => {
                let mut s = self.st();
                s.attempt += 1;
                s.guard = None;
                s.step = PairingStep::Choose;
            }
        }
        Ok(())
    }

    /// Shows a fresh code and starts waiting for the other device.
    pub fn show(self: &Arc<Self>) -> Result<()> {
        let listener = bind_pairing_listener()?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let code = pairing::generate(&random_bytes::<5>());
        let old = self.st().guard.take();
        drop(old);
        let guard = self.fx.advertise(port, self.local.kind);
        let addrs: Vec<SocketAddr> = self.fx.lan_ips().into_iter().map(|ip| SocketAddr::new(ip, port)).collect();
        let attempt = {
            let mut s = self.st();
            s.attempt += 1;
            s.closed = false;
            s.step = PairingStep::Showing;
            s.code = Some(code);
            s.offer = Some(Offer::new(self.fx.now()));
            s.addrs = addrs;
            s.peer = None;
            s.waiting = false;
            s.cmds.clear();
            s.guard = Some(guard);
            s.attempt
        };
        log::info!("pairing offered port={port}");
        let me = self.clone();
        std::thread::Builder::new().name("moth-pair-offer".into()).spawn(move || me.accept_loop(listener, attempt))?;
        Ok(())
    }

    /// Joins with typed text or a scanned QR text. A code this device is itself showing is no join.
    pub fn join(self: &Arc<Self>, text: &str) {
        let (code, addrs) = match pairing::parse_scan(text) {
            Some(scan) => (Some(scan.code), scan.addrs),
            None => (pairing::normalise(text), vec![]),
        };
        let Some(code) = code else {
            self.st().step = PairingStep::Wrong;
            return;
        };
        {
            let mut s = self.st();
            if s.offer.is_some() && s.code.as_deref() == Some(code.as_str()) && s.step == PairingStep::Showing {
                s.step = PairingStep::SelfScan;
                return;
            }
        }
        self.start_join(code, addrs);
    }

    fn start_join(self: &Arc<Self>, code: String, addrs: Vec<SocketAddr>) {
        let attempt = {
            let mut s = self.st();
            s.attempt += 1;
            s.closed = false;
            s.guard = None;
            s.step = PairingStep::Connecting;
            s.peer = None;
            s.waiting = false;
            s.cmds.clear();
            s.join = Some((code.clone(), addrs.clone()));
            s.attempt
        };
        log::info!("pairing joining");
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("moth-pair-join".into()).spawn(move || me.run_join(code, addrs, attempt));
        if spawned.is_err() {
            self.set_step(attempt, PairingStep::Unreachable);
        }
    }

    fn accept_loop(self: Arc<Self>, listener: TcpListener, attempt: u64) {
        while self.alive(attempt) {
            let spent = {
                let now = self.fx.now();
                let mut s = self.st();
                if s.attempt == attempt && Self::refused(&s, now).is_some() {
                    s.guard.take()
                } else {
                    None
                }
            };
            drop(spent);
            match listener.accept() {
                Ok((stream, from)) => {
                    if !is_local_address(from.ip()) {
                        continue;
                    }
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    self.serve(stream, from, attempt);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    }

    fn refused(s: &State, now: i64) -> Option<OfferRefusal> {
        s.offer.as_ref().and_then(|o| o.may_try(now).err())
    }

    fn refuse_reason(&self) -> Option<OfferRefusal> {
        Self::refused(&self.st(), self.fx.now())
    }

    fn serve(self: &Arc<Self>, mut stream: TcpStream, from: SocketAddr, attempt: u64) {
        if self.refuse_reason().is_some() {
            return;
        }
        let Some(code) = self.st().code.clone() else { return };
        let mut reader = Reader::default();
        let nonce = fresh_nonce();
        let outcome = (|| -> Result<(Channel, Peer), Fail> {
            let theirs = self.read_within(&mut stream, &mut reader, FIRST_FRAME, attempt).map_err(|_| Fail::Lost)?;
            ensure_proto(&theirs).map_err(|_| Fail::Lost)?;
            let (pake, mine) = pairing::start(Role::Offerer, &code, random_bytes());
            write_frame(&mut stream, &with_proto(&mine)).map_err(|_| Fail::Lost)?;
            let mut chan = pake.finish(&theirs[1..]).map_err(|_| Fail::Lost)?;
            let hello = self.read_within(&mut stream, &mut reader, STEP, attempt).map_err(|_| Fail::Lost)?;
            let msg = chan.open(&hello).map_err(|_| Fail::Wrong)?;
            let peer = peer_of(msg).ok_or(Fail::Wrong)?;
            write_frame(&mut stream, &chan.seal(random_bytes(), &self.hello(&nonce)).map_err(|_| Fail::Lost)?).map_err(|_| Fail::Lost)?;
            Ok((chan, peer))
        })();
        match outcome {
            Ok((chan, peer)) => {
                let Some(spent) = self.use_code(attempt, &peer) else { return };
                drop(spent);
                log::info!("pairing code accepted");
                self.set_step(attempt, PairingStep::Connecting);
                let done = self.converse(stream, reader, chan, Role::Offerer, (peer, nonce), from.ip(), attempt);
                if let Err(fail) = done {
                    self.after_failure(attempt, fail, Role::Offerer);
                }
            }
            Err(Fail::Wrong) => {
                self.note_wrong(attempt);
                log::info!("pairing attempt refused");
            }
            Err(_) => {}
        }
    }

    /// Spends the code and records who used it, only if this attempt is still the current one. Returns the announcement to take down.
    fn use_code(&self, attempt: u64, peer: &Peer) -> Option<Option<Box<dyn Send>>> {
        let mut s = self.st();
        if s.attempt != attempt || s.closed {
            return None;
        }
        if let Some(o) = s.offer.as_mut() {
            o.use_up();
        }
        s.peer = Some(peer.clone());
        Some(s.guard.take())
    }

    fn note_wrong(&self, attempt: u64) {
        let mut s = self.st();
        if s.attempt == attempt {
            if let Some(o) = s.offer.as_mut() {
                o.wrong_try();
            }
        }
    }

    fn set_peer(&self, attempt: u64, peer: Option<Peer>) {
        let mut s = self.st();
        if s.attempt == attempt && !s.closed {
            s.peer = peer;
        }
    }

    fn after_failure(&self, attempt: u64, fail: Fail, role: Role) {
        if !self.alive(attempt) {
            return;
        }
        match fail {
            Fail::Ended => self.set_step(attempt, PairingStep::Cancelled),
            Fail::Wrong => self.set_step(attempt, PairingStep::Wrong),
            Fail::Lost if role == Role::Offerer => self.set_step(attempt, PairingStep::Dropped),
            Fail::Lost => {
                self.set_peer(attempt, None);
                self.set_step(attempt, PairingStep::Unreachable);
            }
        }
    }

    fn read_within(&self, stream: &mut TcpStream, reader: &mut Reader, within: Duration, attempt: u64) -> Result<Vec<u8>> {
        let until = Instant::now() + within;
        loop {
            ensure!(self.alive(attempt), "stopped");
            if let Some(frame) = reader.poll(stream, POLL)? {
                return Ok(frame);
            }
            ensure!(Instant::now() < until, "timed out");
        }
    }

    fn hello(&self, nonce: &str) -> Message {
        Message::Hello { proto: PAIR_PROTOCOL, name: self.local.name.clone(), kind: self.local.kind, device: self.local.device.clone(), keyed: self.local.key.is_some(), nonce: nonce.into(), counts: self.local.counts }
    }

    fn run_join(self: Arc<Self>, code: String, addrs: Vec<SocketAddr>, attempt: u64) {
        let until = Instant::now() + self.fx.connect_within();
        let mut tried_nearby = false;
        let mut list: Vec<Target> = addrs.into_iter().map(Target::alone).collect();
        let mut connected = None;
        let nonce = fresh_nonce();
        'search: while Instant::now() < until && self.alive(attempt) {
            if list.is_empty() && !tried_nearby {
                list = self.fx.nearby();
                tried_nearby = true;
            }
            let mut wrong: Vec<&str> = vec![];
            for Target { instance, addr } in &list {
                if !self.alive(attempt) {
                    return;
                }
                if wrong.contains(&instance.as_str()) {
                    continue;
                }
                let Ok(mut stream) = TcpStream::connect_timeout(addr, CONNECT_ONE) else { continue };
                let _ = stream.set_nodelay(true);
                let mut reader = Reader::default();
                match self.join_handshake(&mut stream, &mut reader, &code, &nonce, attempt) {
                    Ok((chan, peer)) => {
                        connected = Some((stream, reader, chan, peer, *addr));
                        break 'search;
                    }
                    Err(Fail::Wrong) => wrong.push(instance),
                    Err(_) => {}
                }
            }
            if !wrong.is_empty() {
                self.after_failure(attempt, Fail::Wrong, Role::Joiner);
                return;
            }
            if !tried_nearby {
                let mut nearby = self.fx.nearby();
                nearby.retain(|t| !list.contains(t));
                list.extend(nearby);
                tried_nearby = true;
            } else if list.is_empty() {
                std::thread::sleep(Duration::from_millis(500));
                list = self.fx.nearby();
            } else {
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let Some((stream, reader, chan, peer, addr)) = connected else {
            self.set_step(attempt, PairingStep::Unreachable);
            return;
        };
        log::info!("pairing code accepted");
        self.set_peer(attempt, Some(peer.clone()));
        if let Err(fail) = self.converse(stream, reader, chan, Role::Joiner, (peer, nonce), addr.ip(), attempt) {
            self.after_failure(attempt, fail, Role::Joiner);
        }
    }

    fn join_handshake(&self, stream: &mut TcpStream, reader: &mut Reader, code: &str, nonce: &str, attempt: u64) -> Result<(Channel, Peer), Fail> {
        let (pake, mine) = pairing::start(Role::Joiner, code, random_bytes());
        write_frame(stream, &with_proto(&mine)).map_err(|_| Fail::Lost)?;
        let theirs = self.read_within(stream, reader, STEP, attempt).map_err(gone)?;
        ensure_proto(&theirs).map_err(|_| Fail::Lost)?;
        let mut chan = pake.finish(&theirs[1..]).map_err(|_| Fail::Lost)?;
        write_frame(stream, &chan.seal(random_bytes(), &self.hello(nonce)).map_err(|_| Fail::Lost)?).map_err(|_| Fail::Lost)?;
        let hello = self.read_within(stream, reader, STEP, attempt).map_err(gone)?;
        let msg = chan.open(&hello).map_err(|_| Fail::Wrong)?;
        let peer = peer_of(msg).ok_or(Fail::Wrong)?;
        Ok((chan, peer))
    }

    fn send(&self, stream: &mut TcpStream, chan: &mut Channel, msg: &Message) -> Result<(), Fail> {
        let bytes = chan.seal(random_bytes(), msg).map_err(|_| Fail::Lost)?;
        write_frame(stream, &bytes).map_err(|_| Fail::Lost)
    }

    #[allow(clippy::too_many_arguments)]
    fn converse(&self, mut stream: TcpStream, mut reader: Reader, mut chan: Channel, role: Role, (peer, nonce): (Peer, String), ip: IpAddr, attempt: u64) -> Result<(), Fail> {
        if peer.device == self.local.device {
            self.send(&mut stream, &mut chan, &Message::Cancel).ok();
            self.set_step(attempt, PairingStep::SelfScan);
            return Ok(());
        }
        if let (Some(key), true) = (&self.local.key, peer.keyed) {
            let transcript = Transcript::new(chan.binding(), role, (&self.local.device, &nonce), (&peer.device, &peer.nonce));
            self.send(&mut stream, &mut chan, &Message::Proof { mac: transcript.proof(key, role) })?;
            let other = if role == Role::Offerer { Role::Joiner } else { Role::Offerer };
            let frame = self.read_within(&mut stream, &mut reader, STEP, attempt).map_err(gone)?;
            match chan.open(&frame).map_err(|_| Fail::Lost)? {
                Message::Proof { mac } if transcript.verify(key, other, &mac) => return self.settle_known(&peer, ip, role, attempt),
                Message::Proof { .. } => {}
                Message::Cancel => return Err(Fail::Ended),
                _ => return Err(Fail::Lost),
            }
        }
        let (offerer, joiner) = match role {
            Role::Offerer => (&self.local.counts, &peer.counts),
            Role::Joiner => (&peer.counts, &self.local.counts),
        };
        let giver = choose_giver(offerer, joiner) == role;
        self.set_step(attempt, PairingStep::Merge);
        let (mut sent, mut got, mut key_sent) = (false, false, false);
        let mut key_sent_at = Instant::now();
        let until = Instant::now() + SESSION_WITHIN;
        loop {
            if !self.alive(attempt) {
                self.send(&mut stream, &mut chan, &Message::Cancel).ok();
                return Err(Fail::Ended);
            }
            if Instant::now() > until {
                return Err(Fail::Lost);
            }
            let combine = self.st().cmds.pop_front() == Some(Cmd::Combine);
            if combine && !sent {
                self.send(&mut stream, &mut chan, &Message::Combine)?;
                sent = true;
                self.st().waiting = true;
            }
            if giver && sent && got && !key_sent {
                let code = self.fx.key_to_give().map_err(|_| Fail::Lost)?;
                self.send(&mut stream, &mut chan, &Message::Key { code })?;
                key_sent = true;
                key_sent_at = Instant::now();
            }
            if key_sent && key_sent_at.elapsed() > KEY_ACK_WITHIN {
                return Err(Fail::Lost);
            }
            let frame = match reader.poll(&mut stream, POLL) {
                Ok(f) => f,
                Err(_) => return Err(Fail::Lost),
            };
            let Some(frame) = frame else { continue };
            match chan.open(&frame).map_err(|_| Fail::Lost)? {
                Message::Combine => {
                    got = true;
                    self.st().waiting = false;
                }
                Message::Cancel => return Err(Fail::Ended),
                Message::AlreadyPaired => return Err(Fail::Lost),
                Message::Key { code } if !giver && sent => {
                    self.fx.adopt_key(&code).map_err(|_| Fail::Lost)?;
                    self.send(&mut stream, &mut chan, &Message::Done).ok();
                    return self.finish_paired(&peer, ip, role, attempt);
                }
                Message::Done if giver && key_sent => return self.finish_paired(&peer, ip, role, attempt),
                _ => return Err(Fail::Lost),
            }
        }
    }

    /// The two devices already share a key: nothing moves, but the other device is welcomed back, named, kept by address and listened for.
    fn settle_known(&self, peer: &Peer, ip: IpAddr, role: Role, attempt: u64) -> Result<(), Fail> {
        let name = self.fx.paired(peer, ip, role);
        let mut s = self.st();
        if s.attempt == attempt && !s.closed {
            s.paired_name = Some(name);
            s.step = PairingStep::AlreadyPaired;
        }
        Ok(())
    }

    fn finish_paired(&self, peer: &Peer, ip: IpAddr, role: Role, attempt: u64) -> Result<(), Fail> {
        let name = self.fx.paired(peer, ip, role);
        log::info!("pairing finished");
        let mut s = self.st();
        if s.attempt == attempt && !s.closed {
            s.paired_name = Some(name);
            s.step = PairingStep::Paired;
            s.waiting = false;
        }
        Ok(())
    }
}

fn fresh_nonce() -> String {
    pairing::nonce_hex(&random_bytes::<PROOF_NONCE_LEN>())
}

fn with_proto(msg: &[u8]) -> Vec<u8> {
    let mut out = vec![PAIR_PROTOCOL as u8];
    out.extend_from_slice(msg);
    out
}

fn ensure_proto(frame: &[u8]) -> Result<()> {
    ensure!(frame.first() == Some(&(PAIR_PROTOCOL as u8)) && frame.len() > 1, "{}", PairError::Protocol);
    Ok(())
}

fn peer_of(msg: Message) -> Option<Peer> {
    match msg {
        Message::Hello { proto, name, kind, device, keyed, nonce, counts } if proto == PAIR_PROTOCOL => {
            let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
            let nonce: String = nonce.chars().take(2 * PROOF_NONCE_LEN).collect();
            Some(Peer { device, name, kind, keyed, nonce, counts })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pairing_listener_takes_the_fixed_range_and_a_second_one_takes_the_next_port() {
        let first = bind_pairing_listener().unwrap();
        let second = bind_pairing_listener().unwrap();
        let (a, b) = (first.local_addr().unwrap().port(), second.local_addr().unwrap().port());
        assert!(a != b);
        assert!(PAIRING_PORTS.contains(&b) || !PAIRING_PORTS.contains(&a));
    }
    use std::sync::atomic::{AtomicI64, Ordering};

    struct Fx {
        now: AtomicI64,
        key: String,
        adopted: Mutex<Vec<String>>,
        paired: Mutex<Vec<(String, IpAddr, Role)>>,
        within: Duration,
        events: Arc<Mutex<Vec<&'static str>>>,
        near: Mutex<Vec<Target>>,
    }

    struct Guard(Arc<Mutex<Vec<&'static str>>>);

    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.lock().unwrap().push("down");
        }
    }

    impl Fx {
        fn new(key: &str) -> Arc<Self> {
            Arc::new(Self { now: AtomicI64::new(1_000), key: key.into(), adopted: Mutex::default(), paired: Mutex::default(), within: Duration::from_secs(5), events: Arc::default(), near: Mutex::default() })
        }
    }

    impl Effects for Fx {
        fn now(&self) -> i64 {
            self.now.load(Ordering::SeqCst)
        }
        fn lan_ips(&self) -> Vec<IpAddr> {
            vec!["127.0.0.1".parse().unwrap()]
        }
        fn nearby(&self) -> Vec<Target> {
            self.near.lock().unwrap().clone()
        }
        fn advertise(&self, _port: u16, _kind: DeviceKind) -> Box<dyn Send> {
            self.events.lock().unwrap().push("up");
            Box::new(Guard(self.events.clone()))
        }
        fn connect_within(&self) -> Duration {
            self.within
        }
        fn key_to_give(&self) -> Result<String> {
            Ok(self.key.clone())
        }
        fn adopt_key(&self, code: &str) -> Result<()> {
            self.adopted.lock().unwrap().push(code.to_string());
            Ok(())
        }
        fn paired(&self, peer: &Peer, ip: IpAddr, role: Role) -> String {
            self.paired.lock().unwrap().push((peer.name.clone(), ip, role));
            peer.name.clone()
        }
    }

    fn local(name: &str, kind: DeviceKind, games: u32, devices: u32, key: Option<u8>) -> Local {
        Local { device: format!("dev-{name}"), name: name.into(), kind, os: "Linux".into(), counts: Counts { games, sessions: games * 2, devices }, key: key.map(|n| SyncKey::from_bytes([n; 32])), folder: None }
    }

    fn step_of(s: &Arc<Session>) -> Option<PairingStep> {
        s.view(moth_core::i18n::Lang::English).map(|v| v.step)
    }

    fn wait_for(what: &str, cond: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < until {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out waiting for {what}");
    }

    fn two(a: Local, b: Local, key_a: &str, key_b: &str) -> (Arc<Session>, Arc<Fx>, Arc<Session>, Arc<Fx>) {
        let (fa, fb) = (Fx::new(key_a), Fx::new(key_b));
        let (sa, sb) = (Session::new(a, fa.clone()), Session::new(b, fb.clone()));
        sa.show().unwrap();
        (sa, fa, sb, fb)
    }

    #[test]
    fn two_devices_pair_through_the_qr_and_the_key_moves_only_after_combine() {
        let (sa, fa, sb, fb) = two(local("Mira's PC", DeviceKind::Pc, 1250, 1, None), local("Mira's phone", DeviceKind::Phone, 311, 1, None), "KEY-A", "KEY-B");
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        sb.join(&qr);
        wait_for("both on the merge preview", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        let (va, vb) = (sa.view(moth_core::i18n::Lang::English).unwrap().merge.unwrap(), sb.view(moth_core::i18n::Lang::English).unwrap().merge.unwrap());
        assert_eq!((va.mine_count.as_str(), va.theirs_count.as_str()), ("1,250", "311"));
        assert_eq!((vb.mine_count.as_str(), vb.theirs_count.as_str()), ("311", "1,250"));
        assert_eq!(va.theirs_label, "games on Mira's phone");
        std::thread::sleep(Duration::from_millis(400));
        assert!(fb.adopted.lock().unwrap().is_empty() && fa.adopted.lock().unwrap().is_empty(), "nothing is shared before Combine");
        sb.act(Cmd::Combine).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(fb.adopted.lock().unwrap().is_empty(), "the key waits for both people");
        sa.act(Cmd::Combine).unwrap();
        wait_for("both paired", || step_of(&sa) == Some(PairingStep::Paired) && step_of(&sb) == Some(PairingStep::Paired));
        assert_eq!(*fb.adopted.lock().unwrap(), vec!["KEY-A".to_string()], "the offerer wins a tie and gives its key");
        assert!(fa.adopted.lock().unwrap().is_empty());
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().title, "Paired with Mira's phone");
        assert_eq!(sb.view(moth_core::i18n::Lang::English).unwrap().title, "Paired with Mira's PC");
        assert_eq!(fa.paired.lock().unwrap().len(), 1);
        assert_eq!(fb.paired.lock().unwrap()[0].1, "127.0.0.1".parse::<IpAddr>().unwrap());
        assert_eq!(fa.paired.lock().unwrap()[0].2, Role::Offerer);
        assert_eq!(fb.paired.lock().unwrap()[0].2, Role::Joiner);
    }

    #[test]
    fn the_device_with_more_devices_gives_its_key_once_both_have_pressed_combine() {
        let (sa, fa, sb, fb) = two(local("A", DeviceKind::Pc, 10, 1, None), local("B", DeviceKind::Phone, 20, 3, None), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        sa.act(Cmd::Combine).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(fa.adopted.lock().unwrap().is_empty() && step_of(&sa) == Some(PairingStep::Merge), "one press moves nothing");
        sb.act(Cmd::Combine).unwrap();
        wait_for("paired", || step_of(&sa) == Some(PairingStep::Paired) && step_of(&sb) == Some(PairingStep::Paired));
        assert_eq!(*fa.adopted.lock().unwrap(), vec!["KEY-B".to_string()]);
        assert!(fb.adopted.lock().unwrap().is_empty());
    }

    #[test]
    fn cancelling_on_the_preview_unpairs_before_anything_is_shared() {
        let (sa, fa, sb, fb) = two(local("A", DeviceKind::Pc, 10, 1, None), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        sb.act(Cmd::Cancel).unwrap();
        wait_for("the other side to say so", || step_of(&sa) == Some(PairingStep::Cancelled));
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().body, "B cancelled pairing.");
        assert!(sb.view(moth_core::i18n::Lang::English).is_none());
        assert!(fa.adopted.lock().unwrap().is_empty() && fb.adopted.lock().unwrap().is_empty());
        assert!(fa.paired.lock().unwrap().is_empty() && fb.paired.lock().unwrap().is_empty());
    }

    #[test]
    fn a_wrong_code_fails_for_the_joiner_and_five_wrong_tries_kill_the_real_one() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        let real = qr.split("c=").nth(1).unwrap().split('&').next().unwrap().to_string();
        let addrs = qr.split("a=").nth(1).unwrap().to_string();
        let wrong = if real.starts_with('0') { "1234ABCD" } else { "00000000" };
        for _ in 0..5 {
            sb.join(&format!("moth-pair:1?c={wrong}&a={addrs}"));
            wait_for("wrong", || step_of(&sb) == Some(PairingStep::Wrong));
            assert_eq!(sb.view(moth_core::i18n::Lang::English).unwrap().body, "The code didn't work or has expired. Ask the other device for a new one.");
        }
        sb.join(&qr);
        wait_for("the dead code to be refused", || step_of(&sb) == Some(PairingStep::Wrong));
        assert_eq!(step_of(&sa), Some(PairingStep::Expired));
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().body, "It was typed wrong too many times. Show a new code to try again.");
    }

    #[test]
    fn a_code_expires_after_ten_minutes_and_a_new_one_replaces_it() {
        let (sa, fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().expires_line.as_deref(), Some("Expires in 10:00"));
        fa.now.fetch_add(600, Ordering::SeqCst);
        let v = sa.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!((v.step, v.title.as_str()), (PairingStep::Expired, "This code has expired"));
        sb.join(&qr);
        wait_for("expired code refused", || step_of(&sb) == Some(PairingStep::Wrong));
        let old = qr.clone();
        sa.act(Cmd::NewCode).unwrap();
        let v = sa.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!(v.step, PairingStep::Showing);
        assert_ne!(v.qr.unwrap(), old);
    }

    #[test]
    fn a_device_that_reads_its_own_code_goes_back_to_it() {
        let (sa, _fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let code = sa.view(moth_core::i18n::Lang::English).unwrap().code.unwrap();
        sa.join(&code.to_lowercase());
        let v = sa.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!(v.step, PairingStep::SelfScan);
        assert_eq!(v.body, "That's this device's own code. Enter it on your other device instead.");
        assert_eq!(v.code.as_deref(), Some(code.as_str()));
        sa.act(Cmd::BackToCode).unwrap();
        let v = sa.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!((v.step, v.code), (PairingStep::Showing, Some(code)));
    }

    #[test]
    fn going_back_to_a_code_whose_announcement_is_gone_shows_a_fresh_one() {
        let (sa, _fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let old = sa.view(moth_core::i18n::Lang::English).unwrap().code.unwrap();
        sa.act(Cmd::BackToChoose).unwrap();
        assert_eq!(step_of(&sa), Some(PairingStep::Choose));
        sa.act(Cmd::BackToCode).unwrap();
        let v = sa.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!(v.step, PairingStep::Showing);
        assert_ne!(v.code.unwrap(), old);
        assert!(sa.st().guard.is_some());
    }

    #[test]
    fn devices_that_already_share_a_key_say_so_and_share_nothing() {
        let (sa, fa, sb, fb) = two(local("Mira's PC", DeviceKind::Pc, 1, 2, Some(1)), local("Mira's phone", DeviceKind::Phone, 1, 2, Some(1)), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("already paired", || step_of(&sa) == Some(PairingStep::AlreadyPaired) && step_of(&sb) == Some(PairingStep::AlreadyPaired));
        assert_eq!(sb.view(moth_core::i18n::Lang::English).unwrap().body, "You're already paired with Mira's PC. Nothing to do.");
        assert!(fa.adopted.lock().unwrap().is_empty() && fb.adopted.lock().unwrap().is_empty() && fa.paired.lock().unwrap().len() == 1 && fb.paired.lock().unwrap().len() == 1);
        assert_eq!(fa.paired.lock().unwrap()[0].2, Role::Offerer);
        assert_eq!(fb.paired.lock().unwrap()[0].2, Role::Joiner);
    }

    #[test]
    fn a_dead_code_shows_as_expired() {
        let (sa, _fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        assert_eq!(step_of(&sa), Some(PairingStep::Showing));
        let attempt = sa.st().attempt;
        for _ in 0..5 {
            sa.note_wrong(attempt);
        }
        assert_eq!(step_of(&sa), Some(PairingStep::Expired));
    }

    #[test]
    fn a_stale_attempt_cannot_spend_the_new_code_or_set_its_peer() {
        let (sa, _fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let old = sa.st().attempt;
        sa.show().unwrap();
        for _ in 0..5 {
            sa.note_wrong(old);
        }
        let peer = Peer { device: "x".into(), name: "X".into(), kind: DeviceKind::Pc, keyed: false, nonce: String::new(), counts: Counts::default() };
        assert!(sa.use_code(old, &peer).is_none());
        sa.set_peer(old, Some(peer));
        assert!(sa.st().peer.is_none());
        assert_eq!(step_of(&sa), Some(PairingStep::Showing));
    }

    #[test]
    fn a_wrong_answer_from_one_found_address_moves_on_to_the_next() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let real: SocketAddr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("a=").nth(1).unwrap().parse().unwrap();
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        let code = qr.split("c=").nth(1).unwrap().split('&').next().unwrap().to_string();
        let other = Session::new(local("C", DeviceKind::Pc, 1, 1, None), Fx::new("KEY-C"));
        other.show().unwrap();
        let liar_addr = other.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("a=").nth(1).unwrap().to_string();
        sb.join(&format!("moth-pair:1?c={code}&a={liar_addr},{real}"));
        wait_for("both on the merge preview", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
    }

    fn showing_address(s: &Arc<Session>) -> SocketAddr {
        s.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("a=").nth(1).unwrap().parse().unwrap()
    }

    fn code_of(s: &Arc<Session>) -> String {
        s.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("c=").nth(1).unwrap().split('&').next().unwrap().to_string()
    }

    #[test]
    fn a_wrong_answer_rules_out_the_rest_of_that_devices_addresses_but_not_the_next_device() {
        let (sa, _fa, sb, fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let other = Session::new(local("C", DeviceKind::Pc, 1, 1, None), Fx::new("KEY-C"));
        other.show().unwrap();
        let (liar, real) = (showing_address(&other), showing_address(&sa));
        fb.near.lock().unwrap().extend([Target { instance: "c".into(), addr: liar }, Target { instance: "c".into(), addr: real }]);
        sb.join(&code_of(&sa));
        wait_for("wrong", || step_of(&sb) == Some(PairingStep::Wrong));
        assert_eq!(step_of(&sa), Some(PairingStep::Showing), "the other address of the same device was never tried");
        fb.near.lock().unwrap().clear();
        fb.near.lock().unwrap().extend([Target { instance: "c".into(), addr: liar }, Target { instance: "a".into(), addr: real }]);
        sb.join(&code_of(&sa));
        wait_for("the next device to be tried", || step_of(&sb) == Some(PairingStep::Merge));
    }

    #[test]
    fn a_connection_that_drops_moves_on_to_the_next_address() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let dropper = TcpListener::bind("127.0.0.1:0").unwrap();
        let dropped = dropper.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = dropper.accept() {
                let _ = stream.write_all(&[0, 0, 0, 1, 99]);
                std::thread::sleep(Duration::from_millis(300));
            }
        });
        sb.join(&format!("moth-pair:1?c={}&a={dropped},{}", code_of(&sa), showing_address(&sa)));
        wait_for("both on the merge preview", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
    }

    #[test]
    fn an_already_paired_message_in_the_merge_loop_settles_nothing() {
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 10, 3, Some(1)), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw = raw_join(&sa, "dev-raw");
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        write_frame(&mut raw.stream, &raw.chan.seal(random_bytes(), &Message::AlreadyPaired).unwrap()).unwrap();
        wait_for("the pairing to fail", || step_of(&sa) == Some(PairingStep::Dropped));
        assert!(fa.paired.lock().unwrap().is_empty() && fa.adopted.lock().unwrap().is_empty());
    }

    #[test]
    fn devices_with_different_keys_fall_to_the_merge_and_move_the_key_as_before() {
        let (sa, fa, sb, fb) = two(local("A", DeviceKind::Pc, 20, 3, Some(1)), local("B", DeviceKind::Phone, 10, 1, Some(2)), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("both on the merge preview", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        sa.act(Cmd::Combine).unwrap();
        sb.act(Cmd::Combine).unwrap();
        wait_for("paired", || step_of(&sa) == Some(PairingStep::Paired) && step_of(&sb) == Some(PairingStep::Paired));
        assert_eq!(fb.adopted.lock().unwrap().as_slice(), ["KEY-A"]);
        assert!(fa.adopted.lock().unwrap().is_empty());
    }

    #[test]
    fn a_device_without_a_key_never_gets_a_proof_to_answer() {
        let (sa, fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, Some(1)), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("both on the merge preview", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        assert!(fa.paired.lock().unwrap().is_empty());
    }

    fn proof_of(raw: &mut Raw) -> String {
        loop {
            if let Some(f) = raw.reader.poll(&mut raw.stream, Duration::from_millis(200)).unwrap() {
                let Message::Proof { mac } = raw.chan.open(&f).unwrap() else { panic!("not a proof") };
                return mac;
            }
        }
    }

    fn say(raw: &mut Raw, msg: &Message) {
        write_frame(&mut raw.stream, &raw.chan.seal(random_bytes(), msg).unwrap()).unwrap();
    }

    #[test]
    fn a_peer_that_proves_the_key_settles_and_one_that_cannot_does_not() {
        let key = SyncKey::from_bytes([1; 32]);
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 10, 3, Some(1)), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw = raw_join_as(&sa, "dev-raw", true);
        let _ = proof_of(&mut raw);
        let mac = raw.transcript("dev-A").proof(&key, Role::Joiner);
        say(&mut raw, &Message::Proof { mac });
        wait_for("already paired", || step_of(&sa) == Some(PairingStep::AlreadyPaired));
        assert_eq!(fa.paired.lock().unwrap().len(), 1);
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 10, 3, Some(1)), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw = raw_join_as(&sa, "dev-raw", true);
        let _ = proof_of(&mut raw);
        let mac = raw.transcript("dev-A").proof(&SyncKey::from_bytes([2; 32]), Role::Joiner);
        say(&mut raw, &Message::Proof { mac });
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        assert!(fa.paired.lock().unwrap().is_empty() && fa.adopted.lock().unwrap().is_empty());
    }

    #[test]
    fn a_proof_reflected_or_tampered_does_not_settle() {
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 10, 3, Some(1)), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw = raw_join_as(&sa, "dev-raw", true);
        let offered = proof_of(&mut raw);
        say(&mut raw, &Message::Proof { mac: offered });
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        let (sa2, fa2, _sb2, _fb2) = two(local("A", DeviceKind::Pc, 10, 3, Some(1)), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw2 = raw_join_as(&sa2, "dev-raw", true);
        let _ = proof_of(&mut raw2);
        let tampered = Transcript::new(raw2.chan.binding(), Role::Joiner, ("dev-other", "raw-nonce"), ("dev-A", &raw2.theirs)).proof(&SyncKey::from_bytes([1; 32]), Role::Joiner);
        say(&mut raw2, &Message::Proof { mac: tampered });
        wait_for("merge", || step_of(&sa2) == Some(PairingStep::Merge));
        assert!(fa.paired.lock().unwrap().is_empty() && fa2.paired.lock().unwrap().is_empty());
    }

    #[test]
    fn nothing_listening_is_unreachable_and_try_again_looks_again() {
        let fx = Fx::new("K");
        let mut quick = Fx::new("K");
        Arc::get_mut(&mut quick).unwrap().within = Duration::from_millis(600);
        let _ = fx;
        let s = Session::new(local("B", DeviceKind::Phone, 1, 1, None), quick);
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        s.join(&format!("moth-pair:1?c=K7QM2XDF&a={dead}"));
        wait_for("unreachable", || step_of(&s) == Some(PairingStep::Unreachable));
        let v = s.view(moth_core::i18n::Lang::English).unwrap();
        assert_eq!(v.body, "Can't reach the other device. Use the same Wi-Fi, or pick a shared folder.");
        s.act(Cmd::Retry).unwrap();
        assert_eq!(step_of(&s), Some(PairingStep::Connecting));
        wait_for("unreachable again", || step_of(&s) == Some(PairingStep::Unreachable));
    }

    #[test]
    fn a_typed_address_joins_where_the_search_found_nothing_and_a_bad_one_says_so() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        assert!(sb.act(Cmd::TryAddress("127.0.0.1:47800".into())).is_err(), "no code typed yet");
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let addr = showing_address(&sa);
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().address_line.as_deref(), Some("This device's address: 127.0.0.1"));
        sb.join(&format!("moth-pair:1?c={}&a={dead}", code_of(&sa)));
        for bad in ["moth-pc", "8.8.8.8", "fe80::1"] {
            assert!(sb.act(Cmd::TryAddress(bad.into())).unwrap_err().is::<BadAddress>(), "{bad}");
        }
        sb.act(Cmd::parse(&format!("address:{addr}")).unwrap()).unwrap();
        wait_for("the typed address to reach the code", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
    }

    #[test]
    fn stale_qr_addresses_fall_back_to_the_network_search() {
        let (sa, _fa, sb, fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        *fb.near.lock().unwrap() = vec![Target { instance: "a".into(), addr: showing_address(&sa) }];
        sb.join(&format!("moth-pair:1?c={}&a={dead}", code_of(&sa)));
        wait_for("the search to find it", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
    }

    #[test]
    fn a_junk_connection_costs_the_offerer_nothing_but_a_try() {
        let (sa, _fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let addr: SocketAddr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("a=").nth(1).unwrap().parse().unwrap();
        let mut raw = TcpStream::connect(addr).unwrap();
        raw.write_all(&[0xFF, 0xFF, 0xFF, 0xFF, 1, 2, 3]).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(step_of(&sa), Some(PairingStep::Showing));
    }

    #[test]
    fn the_key_and_the_wire_secrets_never_appear_in_any_view() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "SECRETKEYCODE", "OTHERKEY");
        let mut seen = vec![serde_json::to_string(&sa.view(moth_core::i18n::Lang::English).unwrap()).unwrap()];
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        seen.push(serde_json::to_string(&sa.view(moth_core::i18n::Lang::English).unwrap()).unwrap());
        sb.act(Cmd::Combine).unwrap();
        sa.act(Cmd::Combine).unwrap();
        wait_for("paired", || step_of(&sb) == Some(PairingStep::Paired));
        seen.push(serde_json::to_string(&sb.view(moth_core::i18n::Lang::English).unwrap()).unwrap());
        seen.push(serde_json::to_string(&sa.view(moth_core::i18n::Lang::English).unwrap()).unwrap());
        for json in seen {
            assert!(!json.contains("SECRETKEYCODE") && !json.contains("OTHERKEY"), "{json}");
        }
    }

    #[test]
    fn cancelling_after_one_person_pressed_combine_still_shares_nothing() {
        let (sa, fa, sb, fb) = two(local("A", DeviceKind::Pc, 10, 3, None), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
        sb.act(Cmd::Combine).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        sb.act(Cmd::Cancel).unwrap();
        wait_for("the other side to say so", || step_of(&sa) == Some(PairingStep::Cancelled));
        assert!(fa.adopted.lock().unwrap().is_empty() && fb.adopted.lock().unwrap().is_empty() && fa.paired.lock().unwrap().is_empty() && fb.paired.lock().unwrap().is_empty());
    }

    struct Raw {
        stream: TcpStream,
        reader: Reader,
        chan: Channel,
        nonce: String,
        theirs: String,
        device: String,
    }

    impl Raw {
        fn transcript(&self, offerer: &str) -> Transcript {
            Transcript::new(self.chan.binding(), Role::Joiner, (&self.device, &self.nonce), (offerer, &self.theirs))
        }
    }

    fn raw_join(sa: &Arc<Session>, device: &str) -> Raw {
        raw_join_as(sa, device, false)
    }

    fn raw_join_as(sa: &Arc<Session>, device: &str, keyed: bool) -> Raw {
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        let scan = pairing::parse_scan(&qr).unwrap();
        let mut stream = TcpStream::connect(scan.addrs[0]).unwrap();
        let (pake, mine) = pairing::start(Role::Joiner, &scan.code, random_bytes());
        write_frame(&mut stream, &with_proto(&mine)).unwrap();
        let mut reader = Reader::default();
        let theirs = loop {
            if let Some(f) = reader.poll(&mut stream, Duration::from_millis(200)).unwrap() {
                break f;
            }
        };
        let mut chan = pake.finish(&theirs[1..]).unwrap();
        let hello = Message::Hello { proto: PAIR_PROTOCOL, name: "Raw".into(), kind: DeviceKind::Phone, device: device.into(), keyed, nonce: "raw-nonce".into(), counts: Counts { games: 1, sessions: 1, devices: 1 } };
        write_frame(&mut stream, &chan.seal(random_bytes(), &hello).unwrap()).unwrap();
        let theirs = loop {
            if let Some(f) = reader.poll(&mut stream, Duration::from_millis(200)).unwrap() {
                let Message::Hello { nonce, .. } = chan.open(&f).unwrap() else { panic!("not a hello") };
                break nonce;
            }
        };
        Raw { stream, reader, chan, nonce: "raw-nonce".into(), theirs, device: device.into() }
    }

    #[test]
    fn a_giver_that_never_hears_done_saves_nothing_and_shows_a_failure_step() {
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 10, 3, None), local("B", DeviceKind::Phone, 20, 1, None), "KEY-A", "KEY-B");
        let mut raw = raw_join(&sa, "dev-raw");
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        sa.act(Cmd::Combine).unwrap();
        let combine = random_bytes();
        write_frame(&mut raw.stream, &raw.chan.seal(combine, &Message::Combine).unwrap()).unwrap();
        loop {
            let frame = loop {
                if let Some(f) = raw.reader.poll(&mut raw.stream, Duration::from_millis(200)).unwrap() {
                    break f;
                }
            };
            if matches!(raw.chan.open(&frame).unwrap(), Message::Key { .. }) {
                break;
            }
        }
        drop(raw);
        wait_for("a failure step", || step_of(&sa) == Some(PairingStep::Dropped));
        assert_eq!(sa.view(moth_core::i18n::Lang::English).unwrap().primary.as_deref(), Some("Show a new code"));
        assert!(fa.paired.lock().unwrap().is_empty());
    }

    #[test]
    fn a_device_that_shares_this_ones_id_is_told_instead_of_silently_closed() {
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let _raw = raw_join(&sa, "dev-A");
        wait_for("the clash to be shown", || step_of(&sa) == Some(PairingStep::SelfScan));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(step_of(&sa), Some(PairingStep::SelfScan));
        assert!(fa.paired.lock().unwrap().is_empty());
    }

    #[test]
    fn a_silent_host_does_not_hold_the_accept_thread_for_longer_than_the_first_frame_deadline() {
        let (sa, _fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let qr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap();
        let addr: SocketAddr = qr.split("a=").nth(1).unwrap().parse().unwrap();
        let _silent = TcpStream::connect(addr).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        sb.join(&qr);
        wait_for("the real join to get through", || step_of(&sa) == Some(PairingStep::Merge) && step_of(&sb) == Some(PairingStep::Merge));
    }

    #[test]
    fn frames_that_are_not_pairing_cost_no_try_and_showing_again_withdraws_the_old_announcement_first() {
        let (sa, fa, _sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        let addr: SocketAddr = sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap().split("a=").nth(1).unwrap().parse().unwrap();
        for _ in 0..6 {
            let mut raw = TcpStream::connect(addr).unwrap();
            write_frame(&mut raw, &[9, 1, 2, 3]).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(sa.refuse_reason().is_none(), "six bad frames used no tries");
        sa.act(Cmd::NewCode).unwrap();
        assert_eq!(*fa.events.lock().unwrap(), ["up", "down", "up"]);
    }

    #[test]
    fn the_announcement_is_withdrawn_once_the_code_is_used() {
        let (sa, fa, sb, _fb) = two(local("A", DeviceKind::Pc, 1, 1, None), local("B", DeviceKind::Phone, 1, 1, None), "KEY-A", "KEY-B");
        sb.join(&sa.view(moth_core::i18n::Lang::English).unwrap().qr.unwrap());
        wait_for("merge", || step_of(&sa) == Some(PairingStep::Merge));
        assert_eq!(*fa.events.lock().unwrap(), ["up", "down"]);
    }

    #[test]
    fn a_closed_stream_is_a_wrong_code_and_anything_else_is_lost() {
        assert!(matches!(gone(Closed.into()), Fail::Wrong));
        assert!(matches!(gone(anyhow::anyhow!("timed out")), Fail::Lost));
    }

    #[test]
    fn no_log_line_names_a_code_key_or_address() {
        for file in ["pairing.rs", "pairing_app.rs", "pair_discovery.rs"] {
            let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file)).unwrap();
            for line in text.lines().filter(|l| l.contains("log::")) {
                let lower = line.to_lowercase();
                assert!(!["{code", "{key", "{addr", "{ip", "{peer", "fingerprint", "{text", "{name"].iter().any(|bad| lower.contains(bad)), "{file}: {line}");
            }
        }
    }
}
