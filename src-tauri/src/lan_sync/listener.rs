use super::*;

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use moth_core::events::chunk::SyncKey;
use moth_core::events::lan::{is_local_address, MAX_CONNECTIONS};
use tauri::Manager;

use crate::commands::AppState;
use crate::session_events;

/// Connections dropped since the last summary line, so a scan of the port cannot flood the log.
#[derive(Default)]
pub(super) struct Refusals {
    remote: u32,
    busy: u32,
    since: Option<Instant>,
}

impl Refusals {
    pub(super) fn note(&mut self, why: &Refused, now: Instant) {
        self.since.get_or_insert(now);
        match why {
            Refused::Remote => self.remote += 1,
            Refused::Busy => self.busy += 1,
        }
    }

    pub(super) fn summary(&mut self, now: Instant, every: Duration) -> Option<(u32, u32)> {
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
pub(super) enum Refused {
    Remote,
    Busy,
}

/// One of the `MAX_CONNECTIONS` places; given back when the connection ends, however it ends.
pub(super) struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Decides before anything is read: only a source on the local network, and only while a place is free.
pub(super) fn admit(from: IpAddr, active: &Arc<AtomicUsize>) -> Result<Slot, Refused> {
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
pub(super) struct Listening {
    stop: Arc<AtomicBool>,
    wake: SocketAddr,
    thread: std::thread::JoinHandle<()>,
}

impl Listening {
    pub(super) fn start(listener: TcpListener, name: &str, mut on_connection: impl FnMut(TcpStream, SocketAddr) + Send + 'static) -> std::io::Result<Listening> {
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
    pub(super) fn stop(self) -> Option<Listening> {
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
pub(super) fn wake_address(bound: SocketAddr) -> SocketAddr {
    let ip = match bound.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bound.port())
}

static ANNOUNCED: Mutex<Option<(u64, crate::lan_find::Announcement, crate::pairing_app::MulticastHold)>> = Mutex::new(None);

/// Lets the paired devices find this one by its tag if its address changes. Best effort: without it they still use the saved address.
pub(super) fn announce(app: &tauri::AppHandle) {
    if cfg!(test) {
        return;
    }
    *ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let Some(state) = app.try_state::<AppState>() else { return };
    let generation = crate::device_sync::key_generation();
    let made = (|| -> Result<_> {
        let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
        let key = crate::device_sync::load_or_create_key(&state.data_dir.join("sync_key"))?;
        let own = session_events::device_id(&conn)?;
        let hold = crate::pairing_app::hold_multicast();
        let tag = crate::lan_find::tag(&key, moth_core::events::sessions::owner_of(own.as_str()));
        Ok(crate::lan_find::Announcement::start(PORT, &tag, &crate::pairing_app::lan_ips()).map(|a| (generation, a, hold)))
    })();
    if let Ok(Some(held)) = made {
        let mut slot = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(held);
    }
}

/// Re-advertises this device's mDNS tag if the LAN listener is running and the sync key changed.
pub fn reannounce(app: &tauri::AppHandle) {
    let slot = LISTENER.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        return;
    }
    let stale = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|(g, _, _)| *g != crate::device_sync::key_generation());
    if stale {
        announce(app);
    }
}

static LISTENER: Mutex<Option<Listening>> = Mutex::new(None);

/// A listener whose stop timed out; its thread holds the port until it ends.
static STOPPING: Mutex<Option<Listening>> = Mutex::new(None);

/// Binds `addr`. When a listener of ours is still stopping, it is asked to stop again and the bind is retried while
/// the port is in use, for at most `BIND_RETRY_WITHIN`; if it still fails, that listener is kept for the next try.
pub(super) fn bind_freed(addr: SocketAddr, stopping: &Mutex<Option<Listening>>) -> std::io::Result<TcpListener> {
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

/// Starts or stops the listener to match the person's choice; a listener already in the wanted state is left alone
/// (refreshing its mDNS tag if the sync key changed).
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
        let stale = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|(g, _, _)| *g != crate::device_sync::key_generation());
        if stale {
            announce(app);
        }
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
