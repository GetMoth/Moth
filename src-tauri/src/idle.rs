/// Seconds since the last keyboard or mouse input, wherever the platform will
/// say. See src-tauri/README.md "Idle detection".
pub struct IdleMonitor {
    backend: std::sync::Mutex<Backend>,
    #[cfg(target_os = "linux")]
    reconnect: std::sync::Mutex<Backoff>,
}

/// When a dead Wayland connection may be tried again: 5 s after the first loss, doubling up to 5 minutes.
#[cfg(target_os = "linux")]
struct Backoff {
    next: Option<std::time::Instant>,
    delay: std::time::Duration,
}

#[cfg(target_os = "linux")]
impl Backoff {
    const FIRST: std::time::Duration = std::time::Duration::from_secs(5);
    const LONGEST: std::time::Duration = std::time::Duration::from_secs(300);

    fn new() -> Self {
        Backoff { next: None, delay: Self::FIRST }
    }

    fn due(&self, now: std::time::Instant) -> bool {
        self.next.is_none_or(|at| now >= at)
    }

    fn failed(&mut self, now: std::time::Instant) {
        self.next = Some(now + self.delay);
        self.delay = (self.delay * 2).min(Self::LONGEST);
    }

    fn reset(&mut self) {
        *self = Backoff::new();
    }
}

enum Backend {
    #[cfg(target_os = "linux")]
    Wayland(std::sync::Arc<wayland::Watch>),
    #[cfg(target_os = "linux")]
    X11(Box<x11::Probe>),
    #[cfg(windows)]
    Windows,
    #[cfg_attr(windows, allow(dead_code))]
    Unavailable(String),
    #[cfg(test)]
    Fixed(Option<f64>),
}

impl IdleMonitor {
    pub fn start() -> Self {
        IdleMonitor { backend: std::sync::Mutex::new(pick_backend()), #[cfg(target_os = "linux")] reconnect: std::sync::Mutex::new(Backoff::new()) }
    }

    #[cfg(test)]
    pub fn fixed(secs: Option<f64>) -> Self {
        IdleMonitor { backend: std::sync::Mutex::new(Backend::Fixed(secs)), #[cfg(target_os = "linux")] reconnect: std::sync::Mutex::new(Backoff::new()) }
    }

    pub fn idle_secs(&self) -> Option<f64> {
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut backend = self.backend.lock().unwrap_or_else(|e| e.into_inner());
        let secs = Self::read(&backend);
        #[cfg(target_os = "linux")]
        if secs.is_none() && matches!(*backend, Backend::Wayland(_)) {
            let mut again = self.reconnect.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            if again.due(now) {
                match wayland::Watch::shared() {
                    Ok(w) => {
                        again.reset();
                        *backend = Backend::Wayland(w);
                        return Self::read(&backend);
                    }
                    Err(_) => again.failed(now),
                }
            }
        }
        secs
    }

    fn read(backend: &Backend) -> Option<f64> {
        match backend {
            #[cfg(target_os = "linux")]
            Backend::Wayland(w) => w.idle_secs(),
            #[cfg(target_os = "linux")]
            Backend::X11(p) => p.idle_secs(),
            #[cfg(windows)]
            Backend::Windows => windows::idle_secs(),
            Backend::Unavailable(_) => None,
            #[cfg(test)]
            Backend::Fixed(secs) => *secs,
        }
    }

    pub fn describe(&self) -> String {
        match &*self.backend.lock().unwrap_or_else(|e| e.into_inner()) {
            #[cfg(target_os = "linux")]
            Backend::Wayland(_) => "Wayland ext-idle-notify".to_string(),
            #[cfg(target_os = "linux")]
            Backend::X11(_) => "X11 screensaver extension".to_string(),
            #[cfg(windows)]
            Backend::Windows => "GetLastInputInfo".to_string(),
            Backend::Unavailable(why) => format!("unavailable: {why}"),
            #[cfg(test)]
            Backend::Fixed(_) => "fixed for tests".to_string(),
        }
    }
}

/// The one object in `slot`, started the first time and again only when it has died: the Wayland
/// connection and its dispatch thread outlive a watcher, so a restart must not add another pair.
#[cfg(target_os = "linux")]
fn shared_or_start<T>(slot: &std::sync::Mutex<Option<std::sync::Arc<T>>>, alive: impl Fn(&T) -> bool, start: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<std::sync::Arc<T>> {
    let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = held.as_ref().filter(|w| alive(w)) {
        return Ok(existing.clone());
    }
    let fresh = std::sync::Arc::new(start()?);
    *held = Some(fresh.clone());
    Ok(fresh)
}

#[cfg(target_os = "linux")]
fn pick_backend() -> Backend {
    let mut reasons = vec![];
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        match wayland::Watch::shared() {
            Ok(w) => return Backend::Wayland(w),
            Err(e) => reasons.push(format!("Wayland: {e}")),
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        match x11::Probe::connect() {
            Ok(p) => return Backend::X11(Box::new(p)),
            Err(e) => reasons.push(format!("X11: {e}")),
        }
    }
    Backend::Unavailable(if reasons.is_empty() { "no display".to_string() } else { reasons.join("; ") })
}

#[cfg(windows)]
fn pick_backend() -> Backend {
    Backend::Windows
}

#[cfg(not(any(target_os = "linux", windows)))]
fn pick_backend() -> Backend {
    Backend::Unavailable("not implemented on this platform".to_string())
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use wayland_client::globals::{registry_queue_init, GlobalListContents};
    use wayland_client::protocol::{wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1, ext_idle_notifier_v1};

    /// The compositor tells us when a minute passes without input, and when
    /// input resumes; idle time is that minute plus the time since.
    const NOTIFY_AFTER_MS: u32 = 60_000;

    pub struct Watch {
        idle_since: Arc<Mutex<Option<Instant>>>,
        alive: Arc<AtomicBool>,
    }

    static SHARED: Mutex<Option<Arc<Watch>>> = Mutex::new(None);

    impl Watch {
        /// The process's one watch (see `shared_or_start`).
        pub fn shared() -> anyhow::Result<Arc<Watch>> {
            super::shared_or_start(&SHARED, |w| w.alive.load(Ordering::SeqCst), Watch::start)
        }

        fn start() -> anyhow::Result<Self> {
            let conn = Connection::connect_to_env()?;
            let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
            let qh = queue.handle();
            let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ())?;
            let notifier: ext_idle_notifier_v1::ExtIdleNotifierV1 = globals.bind(&qh, 1..=1, ())?;
            notifier.get_idle_notification(NOTIFY_AFTER_MS, &seat, &qh, ());
            let idle_since = Arc::new(Mutex::new(None));
            let mut state = State { idle_since: idle_since.clone() };
            queue.roundtrip(&mut state)?;
            let alive = Arc::new(AtomicBool::new(true));
            let alive_for_thread = alive.clone();
            std::thread::spawn(move || {
                let _keep = (seat, notifier);
                while queue.blocking_dispatch(&mut state).is_ok() {}
                alive_for_thread.store(false, Ordering::SeqCst);
            });
            Ok(Watch { idle_since, alive })
        }

        /// `None` once the dispatch thread has ended: a dead connection says nothing about input.
        pub fn idle_secs(&self) -> Option<f64> {
            if !self.alive.load(Ordering::SeqCst) {
                return None;
            }
            Some(match *self.idle_since.lock().unwrap_or_else(|e| e.into_inner()) {
                Some(since) => NOTIFY_AFTER_MS as f64 / 1000.0 + since.elapsed().as_secs_f64(),
                None => 0.0,
            })
        }
    }

    struct State {
        idle_since: Arc<Mutex<Option<Instant>>>,
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<wl_seat::WlSeat, ()> for State {
        fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<ext_idle_notifier_v1::ExtIdleNotifierV1, ()> for State {
        fn event(_: &mut Self, _: &ext_idle_notifier_v1::ExtIdleNotifierV1, _: ext_idle_notifier_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, ()> for State {
        fn event(state: &mut Self, _: &ext_idle_notification_v1::ExtIdleNotificationV1, event: ext_idle_notification_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            let mut since = state.idle_since.lock().unwrap_or_else(|e| e.into_inner());
            match event {
                ext_idle_notification_v1::Event::Idled => *since = Some(Instant::now()),
                ext_idle_notification_v1::Event::Resumed => *since = None,
                _ => {}
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_dead_connection_reports_no_idle_time_instead_of_a_frozen_one() {
            let watch = Watch { idle_since: Arc::new(Mutex::new(Some(Instant::now()))), alive: Arc::new(AtomicBool::new(true)) };
            assert!(watch.idle_secs().unwrap() >= 60.0);
            watch.alive.store(false, Ordering::SeqCst);
            assert_eq!(watch.idle_secs(), None);
        }
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use x11rb::connection::Connection;
    use x11rb::protocol::screensaver::ConnectionExt;
    use x11rb::rust_connection::RustConnection;

    pub struct Probe {
        conn: RustConnection,
        root: u32,
    }

    impl Probe {
        pub fn connect() -> anyhow::Result<Self> {
            let (conn, screen) = x11rb::connect(None)?;
            let root = conn.setup().roots[screen].root;
            conn.screensaver_query_info(root)?.reply()?;
            Ok(Probe { conn, root })
        }

        pub fn idle_secs(&self) -> Option<f64> {
            let info = self.conn.screensaver_query_info(self.root).ok()?.reply().ok()?;
            Some(info.ms_since_user_input as f64 / 1000.0)
        }
    }
}

/// A game pad never reaches GetLastInputInfo or the X screensaver, so play on a pad would read as idle.
/// Each poll feeds the pads' packet numbers (they change on every button or stick change); a change
/// counts as input at that moment.
#[cfg(any(windows, test))]
struct PadWatch {
    packets: [Option<u32>; 4],
    last_change: Option<std::time::Instant>,
}

#[cfg(any(windows, test))]
impl PadWatch {
    fn new() -> Self {
        PadWatch { packets: [None; 4], last_change: None }
    }

    /// Seconds since a pad last changed, or None if none has since the first poll.
    fn secs_since_input(&mut self, now: std::time::Instant, packets: [Option<u32>; 4]) -> Option<f64> {
        let first = self.packets.iter().all(Option::is_none);
        if !first && packets.iter().zip(&self.packets).any(|(new, old)| new.is_some() && new != old) {
            self.last_change = Some(now);
        }
        self.packets = packets;
        self.last_change.map(|t| now.saturating_duration_since(t).as_secs_f64())
    }
}

#[cfg(windows)]
mod windows {
    use super::PadWatch;
    use std::sync::Mutex;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    static PADS: Mutex<Option<PadWatch>> = Mutex::new(None);

    fn pad_idle_secs() -> Option<f64> {
        let mut packets = [None; 4];
        for (user, slot) in packets.iter_mut().enumerate() {
            // SAFETY: `state` is a valid XINPUT_STATE; a missing pad just returns an error code.
            let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
            if unsafe { XInputGetState(user as u32, &mut state) } == 0 {
                *slot = Some(state.dwPacketNumber);
            }
        }
        let mut guard = PADS.lock().ok()?;
        guard.get_or_insert_with(PadWatch::new).secs_since_input(std::time::Instant::now(), packets)
    }

    pub fn idle_secs() -> Option<f64> {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: `info` is a valid, correctly sized LASTINPUTINFO.
        let ok = unsafe { GetLastInputInfo(&mut info) } != 0;
        let keys = ok.then(|| unsafe { GetTickCount() }.wrapping_sub(info.dwTime) as f64 / 1000.0)?;
        Some(pad_idle_secs().map_or(keys, |pad| pad.min(keys)))
    }
}

#[cfg(test)]
mod pad_tests {
    use super::PadWatch;
    use std::time::{Duration, Instant};

    #[test]
    fn a_changing_pad_counts_as_input_and_a_still_one_goes_idle() {
        let t0 = Instant::now();
        let mut w = PadWatch::new();
        assert_eq!(w.secs_since_input(t0, [Some(5), None, None, None]), None, "the first poll only records");
        assert_eq!(w.secs_since_input(t0 + Duration::from_secs(10), [Some(5), None, None, None]), None);
        let at = t0 + Duration::from_secs(20);
        assert_eq!(w.secs_since_input(at, [Some(6), None, None, None]), Some(0.0));
        let later = w.secs_since_input(at + Duration::from_secs(90), [Some(6), None, None, None]).unwrap();
        assert!((later - 90.0).abs() < 0.01);
    }

    #[test]
    fn a_pad_plugged_in_later_counts_as_input() {
        let t0 = Instant::now();
        let mut w = PadWatch::new();
        w.secs_since_input(t0, [Some(1), None, None, None]);
        assert_eq!(w.secs_since_input(t0 + Duration::from_secs(5), [Some(1), Some(0), None, None]), Some(0.0));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_dead_connection_is_retried_after_a_growing_pause() {
        let start = std::time::Instant::now();
        let mut b = Backoff::new();
        assert!(b.due(start));
        b.failed(start);
        assert!(!b.due(start + std::time::Duration::from_secs(4)) && b.due(start + std::time::Duration::from_secs(5)));
        b.failed(start + std::time::Duration::from_secs(5));
        assert!(!b.due(start + std::time::Duration::from_secs(14)) && b.due(start + std::time::Duration::from_secs(15)));
        for _ in 0..20 {
            b.failed(start);
        }
        assert!(b.delay <= Backoff::LONGEST);
        b.reset();
        assert!(b.due(start));
    }

    #[test]
    fn a_restart_reuses_the_live_connection_and_only_a_dead_one_is_started_again() {
        let slot: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
        let starts = AtomicUsize::new(0);
        let start = || {
            starts.fetch_add(1, Ordering::SeqCst);
            Ok(AtomicBool::new(true))
        };
        let first = shared_or_start(&slot, |a| a.load(Ordering::SeqCst), start).unwrap();
        let second = shared_or_start(&slot, |a| a.load(Ordering::SeqCst), start).unwrap();
        assert!(Arc::ptr_eq(&first, &second) && starts.load(Ordering::SeqCst) == 1, "one thread per process, not per watcher start");
        first.store(false, Ordering::SeqCst);
        let third = shared_or_start(&slot, |a| a.load(Ordering::SeqCst), start).unwrap();
        assert!(!Arc::ptr_eq(&first, &third) && starts.load(Ordering::SeqCst) == 2);
        assert!(shared_or_start(&Mutex::new(None), |_: &AtomicBool| true, || anyhow::bail!("no display")).is_err());
    }
}
