//! Which process owns the window the person is looking at. The watcher asks a `FocusBackend` once per
//! poll; each system has its own, and a system without one says why. See src-tauri/README.md
//! "Focus backends".

pub trait FocusBackend: Send + Sync {
    /// Whether the backend can answer, and a short reason shown in the debug console.
    fn status(&self) -> (bool, String);
    /// The process id of the foreground window, if there is one.
    fn active_pid(&self) -> Option<i32>;
}

pub fn backend() -> Box<dyn FocusBackend> {
    #[cfg(target_os = "linux")]
    return Box::new(x11::X11Focus::new());
    #[cfg(windows)]
    return Box::new(win::Foreground);
    #[cfg(not(any(target_os = "linux", windows)))]
    return Box::new(Unavailable(unavailable_reason()));
}

#[cfg(not(any(target_os = "linux", windows)))]
fn unavailable_reason() -> &'static str {
    if cfg!(target_os = "android") {
        "the phone has no desktop windows"
    } else {
        "no focus backend on this system"
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
struct Unavailable(&'static str);

#[cfg(not(any(target_os = "linux", windows)))]
impl FocusBackend for Unavailable {
    fn status(&self) -> (bool, String) {
        (false, self.0.to_string())
    }
    fn active_pid(&self) -> Option<i32> {
        None
    }
}

/// The window `_NET_ACTIVE_WINDOW` names; 0 is "no window has focus".
pub fn active_window(value: Option<u32>) -> Option<u32> {
    value.filter(|w| *w != 0)
}

/// The pid `_NET_WM_PID` holds, when it is one.
pub fn wm_pid(value: Option<u32>) -> Option<i32> {
    value.and_then(|p| i32::try_from(p).ok()).filter(|p| *p > 0)
}

/// Asks a worker thread and waits at most `within` for its answer. A worker still busy with an
/// earlier question (a hung display server) gets no new one: the poll goes on without an answer.
#[cfg(any(target_os = "linux", test))]
pub(crate) struct Asker<T> {
    ask: std::sync::mpsc::SyncSender<()>,
    answer: std::sync::mpsc::Receiver<Option<T>>,
    pending: bool,
}

#[cfg(any(target_os = "linux", test))]
impl<T: Send + 'static> Asker<T> {
    pub(crate) fn spawn(name: &str, mut work: impl FnMut() -> Option<T> + Send + 'static) -> std::io::Result<Self> {
        let (ask, questions) = std::sync::mpsc::sync_channel::<()>(1);
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new().name(name.into()).spawn(move || {
            for () in questions {
                if reply.send(work()).is_err() {
                    break;
                }
            }
        })?;
        Ok(Asker { ask, answer, pending: false })
    }

    /// `Err` when the worker is gone and a new one is needed.
    pub(crate) fn ask(&mut self, within: std::time::Duration) -> Result<Option<T>, ()> {
        use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
        if self.pending {
            match self.answer.try_recv() {
                Ok(_) => self.pending = false,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err(()),
            }
        }
        self.ask.send(()).map_err(|_| ())?;
        match self.answer.recv_timeout(within) {
            Ok(v) => Ok(v),
            Err(RecvTimeoutError::Timeout) => {
                self.pending = true;
                Ok(None)
            }
            Err(RecvTimeoutError::Disconnected) => Err(()),
        }
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::sync::Mutex;
    use std::time::Duration;

    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, Window};
    use x11rb::rust_connection::RustConnection;

    use super::{active_window, wm_pid, Asker, FocusBackend};

    const ANSWER_WITHIN: Duration = Duration::from_millis(500);

    struct Session {
        conn: RustConnection,
        root: Window,
        active: u32,
        pid: u32,
    }

    impl Session {
        fn connect() -> anyhow::Result<Self> {
            let (conn, screen) = x11rb::connect(None)?;
            let root = conn.setup().roots[screen].root;
            let active = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
            let pid = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
            Ok(Session { conn, root, active, pid })
        }

        fn card(&self, window: Window, property: u32, kind: AtomEnum) -> anyhow::Result<Option<u32>> {
            let reply = self.conn.get_property(false, window, property, kind, 0, 1)?.reply()?;
            Ok(reply.value32().and_then(|mut v| v.next()))
        }

        /// `Err` only when the connection itself failed; a window without a pid is `Ok(None)`.
        fn active_pid(&self) -> anyhow::Result<Option<i32>> {
            let Some(window) = active_window(self.card(self.root, self.active, AtomEnum::WINDOW)?) else { return Ok(None) };
            match self.card(window, self.pid, AtomEnum::CARDINAL) {
                Ok(pid) => Ok(wm_pid(pid)),
                Err(e) if e.downcast_ref::<x11rb::errors::ReplyError>().is_some_and(|r| matches!(r, x11rb::errors::ReplyError::X11Error(_))) => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    /// The worker's side: one connection, made again (with a growing pause) after it fails.
    fn worker() -> impl FnMut() -> Option<i32> + Send {
        let mut session: Option<Session> = None;
        let mut again = crate::idle::Backoff::new();
        move || {
            let now = std::time::Instant::now();
            if session.is_none() && again.due(now) {
                match Session::connect() {
                    Ok(s) => {
                        again.reset();
                        session = Some(s);
                    }
                    Err(e) => {
                        log::debug!("focus: no X connection: {e:#}");
                        again.failed(now);
                    }
                }
            }
            match session.as_ref()?.active_pid() {
                Ok(pid) => pid,
                Err(e) => {
                    log::debug!("focus: X connection lost: {e:#}");
                    session = None;
                    again.failed(now);
                    None
                }
            }
        }
    }

    pub struct X11Focus {
        asker: Mutex<Option<Asker<i32>>>,
    }

    impl X11Focus {
        pub fn new() -> Self {
            X11Focus { asker: Mutex::new(None) }
        }
    }

    impl FocusBackend for X11Focus {
        fn status(&self) -> (bool, String) {
            if std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland") {
                return (false, "Wayland session -- no compositor-agnostic active-window API yet".to_string());
            }
            if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
                return (false, "no X display".to_string());
            }
            (true, "X11 _NET_ACTIVE_WINDOW".to_string())
        }

        fn active_pid(&self) -> Option<i32> {
            let mut held = self.asker.lock().unwrap_or_else(|e| e.into_inner());
            if held.is_none() {
                *held = Asker::spawn("moth-focus-x11", worker()).ok();
            }
            match held.as_mut()?.ask(ANSWER_WITHIN) {
                Ok(pid) => pid,
                Err(()) => {
                    *held = None;
                    None
                }
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use super::FocusBackend;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    pub struct Foreground;

    impl FocusBackend for Foreground {
        fn status(&self) -> (bool, String) {
            (true, "GetForegroundWindow".to_string())
        }

        fn active_pid(&self) -> Option<i32> {
            // SAFETY: no arguments; answers a null handle when no window has focus (locked screen, desktop switch).
            let window = unsafe { GetForegroundWindow() };
            if window.is_null() {
                return None;
            }
            let mut pid: u32 = 0;
            // SAFETY: `window` is a window handle and `pid` is a writable u32.
            let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
            (thread != 0 && pid != 0).then_some(pid as i32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn no_active_window_and_no_pid_answer_nothing() {
        assert_eq!(active_window(Some(0x3a00007)), Some(0x3a00007));
        assert_eq!(active_window(Some(0)), None);
        assert_eq!(active_window(None), None);
        assert_eq!(wm_pid(Some(4242)), Some(4242));
        assert_eq!(wm_pid(Some(0)), None);
        assert_eq!(wm_pid(Some(u32::MAX)), None);
        assert_eq!(wm_pid(None), None);
    }

    #[test]
    fn a_quick_worker_answers_each_question() {
        let mut n = 0;
        let mut asker = Asker::spawn("t-quick", move || {
            n += 1;
            Some(n)
        })
        .unwrap();
        assert_eq!(asker.ask(Duration::from_secs(5)), Ok(Some(1)));
        assert_eq!(asker.ask(Duration::from_secs(5)), Ok(Some(2)));
    }

    #[test]
    fn a_hung_worker_never_holds_the_poll_and_is_not_asked_again_until_it_answers() {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let mut asker = Asker::spawn("t-hung", move || {
            gate.recv().ok()?;
            Some(7)
        })
        .unwrap();
        let at = std::time::Instant::now();
        assert_eq!(asker.ask(Duration::from_millis(50)), Ok(None));
        assert_eq!(asker.ask(Duration::from_secs(30)), Ok(None), "still busy: no wait at all");
        assert!(at.elapsed() < Duration::from_secs(5));
        release.send(()).unwrap();
        release.send(()).unwrap();
        let mut answered = None;
        for _ in 0..100 {
            match asker.ask(Duration::from_millis(100)) {
                Ok(Some(v)) => {
                    answered = Some(v);
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(()) => panic!("worker gone"),
            }
        }
        assert_eq!(answered, Some(7), "the stale answer is dropped and a fresh one comes back");
    }

    #[test]
    fn a_worker_that_ended_asks_for_a_new_one() {
        let mut asker: Asker<i32> = Asker::spawn("t-panics", || panic!("worker died")).unwrap();
        assert_eq!(asker.ask(Duration::from_secs(5)), Err(()));
    }
}
