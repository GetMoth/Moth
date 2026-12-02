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
    return Box::new(x11::Xprop::new());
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

/// The window id in `xprop -root _NET_ACTIVE_WINDOW` output.
pub fn parse_window_id(output: &str) -> Option<&str> {
    output.split("window id # ").nth(1)?.split_whitespace().next().filter(|id| id.starts_with("0x") && id != &"0x0")
}

/// The pid in `xprop -id <window> _NET_WM_PID` output.
pub fn parse_wm_pid(output: &str) -> Option<i32> {
    output.split('=').nth(1)?.trim().parse().ok()
}

#[cfg(target_os = "linux")]
mod x11 {
    use super::{parse_window_id, parse_wm_pid, FocusBackend};

    pub struct Xprop {
        installed: bool,
    }

    impl Xprop {
        pub fn new() -> Self {
            Xprop { installed: std::process::Command::new("xprop").arg("-version").output().is_ok() }
        }
    }

    impl FocusBackend for Xprop {
        fn status(&self) -> (bool, String) {
            if std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland") {
                return (false, "Wayland session -- no compositor-agnostic active-window API yet".to_string());
            }
            if !self.installed {
                return (false, "xprop not found (X11 utils not installed)".to_string());
            }
            (true, "xprop".to_string())
        }

        fn active_pid(&self) -> Option<i32> {
            let active = std::process::Command::new("xprop").args(["-root", "_NET_ACTIVE_WINDOW"]).output().ok()?;
            let stdout = String::from_utf8_lossy(&active.stdout);
            let win_id = parse_window_id(&stdout)?;
            let pid_out = std::process::Command::new("xprop").args(["-id", win_id, "_NET_WM_PID"]).output().ok()?;
            parse_wm_pid(&String::from_utf8_lossy(&pid_out.stdout))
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

    #[test]
    fn the_active_window_id_is_read_from_xprop_output() {
        assert_eq!(parse_window_id("_NET_ACTIVE_WINDOW(WINDOW): window id # 0x3a00007\n"), Some("0x3a00007"));
        assert_eq!(parse_window_id("_NET_ACTIVE_WINDOW(WINDOW): window id # 0x0\n"), None);
        assert_eq!(parse_window_id("_NET_ACTIVE_WINDOW:  not found.\n"), None);
        assert_eq!(parse_window_id(""), None);
    }

    #[test]
    fn the_window_pid_is_read_from_xprop_output() {
        assert_eq!(parse_wm_pid("_NET_WM_PID(CARDINAL) = 4242\n"), Some(4242));
        assert_eq!(parse_wm_pid("_NET_WM_PID:  not found.\n"), None);
        assert_eq!(parse_wm_pid("_NET_WM_PID(CARDINAL) = soon\n"), None);
    }
}
