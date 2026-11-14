//! The desktop shell around the window (Phase 12g): start at login in the tray, `--hidden`, and the
//! window's size and position remembered between runs.
//!
//! Start at login writes the platform's own per-user entry and nothing else: an XDG autostart file on
//! Linux (`~/.config/autostart/moth.desktop`), a LaunchAgent on macOS, the per-user Run key on
//! Windows. The entry starts `moth --hidden` by full path: the profile link when `moth` is on PATH (so
//! a Nix profile update or garbage collection never leaves it pointing at a removed store path), the
//! AppImage file itself for an AppImage (its mount point changes every run), else this executable.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Manager, PhysicalPosition, PhysicalSize};

pub const START_AT_LOGIN_KEY: &str = "start_at_login";
pub const HIDDEN_FLAG: &str = "--hidden";
const WINDOW_FILE: &str = "window.json";
const ENTRY_NAME: &str = "moth.desktop";

/// Whether this run was started with `--hidden` (by the login entry).
pub fn started_hidden() -> bool {
    std::env::args().any(|a| a == HIDDEN_FLAG)
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// What the login entry runs: the full path of `moth` when it is on PATH and is not a store path (a
/// profile link survives updates; the session's PATH at login may not hold it, so never the bare
/// name), else this executable.
pub fn launch_command(on_path: Option<&Path>, current: &Path) -> String {
    exec_quote(&launch_program(None, on_path, current).display().to_string())
}

/// The program the login entry runs: the AppImage file when running from one, else the profile link,
/// else this executable.
pub fn launch_program(appimage: Option<&Path>, on_path: Option<&Path>, current: &Path) -> PathBuf {
    match (appimage, on_path) {
        (Some(a), _) if a.is_absolute() => a.to_path_buf(),
        (_, Some(p)) if p.is_absolute() && !p.starts_with("/nix/store") => p.to_path_buf(),
        _ => current.to_path_buf(),
    }
}

fn running_program() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let appimage = crate::updates::running_appimage(&current.to_string_lossy()).map(PathBuf::from);
    Ok(launch_program(appimage.as_deref(), on_path("moth").as_deref(), &current))
}

/// The macOS LaunchAgent that starts Moth at login.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn launch_agent_plist(program: &Path) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>com.shone93.moth</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>\n    <string>{HIDDEN_FLAG}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n",
        esc(&program.display().to_string())
    )
}

/// One argument of an `Exec=` line as the Desktop Entry spec wants it: `%` doubled, and an argument
/// with a reserved character in double quotes, where `"`, `` ` ``, `$` and `\` take a backslash
/// (doubled again, as the string level of the file format escapes backslashes first). Line breaks
/// and other control characters are dropped: they would end the line.
fn exec_quote(arg: &str) -> String {
    let arg: String = arg.chars().filter(|c| !c.is_control() || *c == ' ').collect();
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@,=".contains(c);
    let arg = arg.replace('%', "%%");
    if arg.chars().all(|c| plain(c) || c == '%') {
        return arg;
    }
    let mut out = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '\\' => out.push_str("\\\\\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The XDG autostart entry.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub fn desktop_entry(command: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Moth\nComment=Records what you play, from the tray\nExec={command} {HIDDEN_FLAG}\nIcon=moth\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).map(|c| c.join("autostart"))
}

/// Writes or removes the login entry so it matches `enabled`.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_start_at_login(enabled: bool) -> Result<(), String> {
    let dir = autostart_dir().ok_or("Moth could not find your config folder.")?;
    let path = dir.join(ENTRY_NAME);
    if enabled {
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        std::fs::write(&path, desktop_entry(&exec_quote(&running_program()?.display().to_string()))).map_err(|e| format!("could not write {}: {e}", path.display()))
    } else {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not remove {}: {e}", path.display())),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
pub fn set_start_at_login(enabled: bool) -> Result<(), String> {
    let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/LaunchAgents")).ok_or("Moth could not find your home folder.")?;
    let path = dir.join("com.shone93.moth.plist");
    if enabled {
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        std::fs::write(&path, launch_agent_plist(&running_program()?)).map_err(|e| format!("could not write {}: {e}", path.display()))
    } else {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not remove {}: {e}", path.display())),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
pub fn set_start_at_login(enabled: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new("reg");
    if enabled {
        cmd.args(["add", RUN, "/v", "Moth", "/t", "REG_SZ", "/d", &format!("\"{}\" {HIDDEN_FLAG}", exe.display()), "/f"]);
    } else {
        cmd.args(["delete", RUN, "/v", "Moth", "/f"]);
    }
    let out = cmd.creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    // Deleting a value that is not there is not a problem.
    if out.status.success() || !enabled {
        Ok(())
    } else {
        Err("Windows refused the startup entry.".to_string())
    }
}

/// Makes the login entry match the stored switch (after a change, an undo, or at start).
pub fn reconcile(conn: &rusqlite::Connection) {
    if cfg!(target_os = "android") {
        return;
    }
    let wanted = crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(START_AT_LOGIN_KEY).copied()).unwrap_or(false);
    if let Err(e) = set_start_at_login(wanted) {
        log::warn!("start at login: {e}");
    }
}

/// The window's last size and position, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

static LAST: Mutex<Option<WindowGeometry>> = Mutex::new(None);

fn window_file(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.try_state::<crate::commands::AppState>().map(|s| s.data_dir.join(WINDOW_FILE))
}

/// A saved geometry is used only when its middle is on a monitor that is still there.
pub fn on_a_monitor(g: &WindowGeometry, monitors: &[(i32, i32, u32, u32)]) -> bool {
    let (cx, cy) = (i64::from(g.x) + i64::from(g.width / 2), i64::from(g.y) + i64::from(g.height / 2));
    g.width >= 400 && g.height >= 300 && monitors.iter().any(|(x, y, w, h)| cx >= i64::from(*x) && cy >= i64::from(*y) && cx < i64::from(*x) + i64::from(*w) && cy < i64::from(*y) + i64::from(*h))
}

fn restore(window: &tauri::WebviewWindow, file: &Path) {
    let Some(g) = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<WindowGeometry>(&t).ok()) else { return };
    let monitors: Vec<(i32, i32, u32, u32)> = window.available_monitors().unwrap_or_default().iter().map(|m| (m.position().x, m.position().y, m.size().width, m.size().height)).collect();
    if !on_a_monitor(&g, &monitors) {
        return;
    }
    let _ = window.set_size(PhysicalSize::new(g.width, g.height));
    let _ = window.set_position(PhysicalPosition::new(g.x, g.y));
    #[cfg(desktop)]
    if g.maximized {
        let _ = window.maximize();
    }
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some(g);
}

/// Notes the window's geometry as it moves or resizes; written when the window hides or Moth quits.
pub fn remember(window: &tauri::Window) {
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else { return };
    let maximized = window.is_maximized().unwrap_or(false);
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    // A maximized window keeps the size it had before, so un-maximizing next time lands somewhere sensible.
    let base = if maximized { last.unwrap_or(WindowGeometry { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized }) } else { WindowGeometry { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized } };
    *last = Some(WindowGeometry { maximized, ..base });
}

/// Writes the geometry file unless Moth is deleting its data (see src-tauri/README.md "Import, export and delete").
fn write_unless_wiping(wiping: Option<&crate::wiping::Wiping>, file: &std::path::Path, text: &str) -> bool {
    if wiping.is_some_and(|w| w.active()) {
        return false;
    }
    std::fs::write(file, text).is_ok()
}

pub fn save(app: &tauri::AppHandle) {
    let wiping = app.try_state::<crate::wiping::Wiping>();
    if wiping.as_ref().is_some_and(|w| w.active()) {
        return;
    }
    let Some(file) = window_file(app) else { return };
    // Nothing moved or resized this run (or no window manager says so): read the window as it is.
    if LAST.lock().unwrap_or_else(|p| p.into_inner()).is_none() {
        if let Some(w) = app.get_webview_window("main") {
            remember(&w.as_ref().window());
        }
    }
    let Some(g) = *LAST.lock().unwrap_or_else(|p| p.into_inner()) else { return };
    if let Ok(text) = serde_json::to_string(&g) {
        write_unless_wiping(wiping.as_deref(), &file, &text);
    }
}

/// Startup: restore the last geometry, then show the window unless this run started hidden in the
/// tray. Without a tray the window always shows, or Moth would be running with no way to reach it.
pub fn show_main(app: &tauri::AppHandle, has_tray: bool) {
    let Some(window) = app.get_webview_window("main") else { return };
    if let Some(file) = window_file(app) {
        restore(&window, &file);
    }
    if started_hidden() && has_tray {
        return;
    }
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_file_is_not_written_while_the_data_is_being_deleted() {
        let file = std::env::temp_dir().join(format!("moth-window-wipe-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let wiping = crate::wiping::Wiping::default();
        wiping.begin();
        assert!(!write_unless_wiping(Some(&wiping), &file, "{}"));
        assert!(!file.exists());
        wiping.end();
        assert!(write_unless_wiping(Some(&wiping), &file, "{}"));
        assert!(file.exists());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn the_login_entry_runs_moth_by_its_full_path_unless_only_a_store_path_has_it() {
        let current = Path::new("/nix/store/abc-moth-0.1.0/bin/.moth-wrapped");
        assert_eq!(launch_command(Some(Path::new("/home/n/.nix-profile/bin/moth")), current), "/home/n/.nix-profile/bin/moth");
        assert_eq!(launch_command(Some(Path::new("moth")), current), "/nix/store/abc-moth-0.1.0/bin/.moth-wrapped");
        assert_eq!(launch_command(Some(Path::new("/nix/store/abc/bin/moth")), current), "/nix/store/abc-moth-0.1.0/bin/.moth-wrapped");
        assert_eq!(launch_command(None, Path::new("/opt/My Apps/moth")), "\"/opt/My Apps/moth\"");
        let entry = desktop_entry("/home/n/.nix-profile/bin/moth");
        assert!(entry.starts_with("[Desktop Entry]\n") && entry.contains("\nExec=/home/n/.nix-profile/bin/moth --hidden\n") && entry.contains("Type=Application"));
    }

    #[test]
    fn an_appimage_starts_from_its_own_file_and_other_systems_get_their_own_entry() {
        let current = Path::new("/tmp/.mount_MothXYZ/usr/bin/moth");
        let on_path = Some(Path::new("/home/n/.nix-profile/bin/moth"));
        assert_eq!(launch_program(Some(Path::new("/home/n/Apps/Moth.AppImage")), on_path, current), Path::new("/home/n/Apps/Moth.AppImage"));
        assert_eq!(launch_program(Some(Path::new("relative.AppImage")), None, current), current);
        assert_eq!(launch_program(None, on_path, current), Path::new("/home/n/.nix-profile/bin/moth"));
        let plist = launch_agent_plist(Path::new("/Applications/Moth & Co/Moth.app/Contents/MacOS/moth"));
        assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>") && plist.contains("/Applications/Moth &amp; Co/Moth.app/Contents/MacOS/moth</string>") && plist.contains("<string>--hidden</string>"));
    }

    #[test]
    fn exec_arguments_are_quoted_and_escaped_for_the_desktop_entry_format() {
        assert_eq!(exec_quote("/opt/moth/bin/moth"), "/opt/moth/bin/moth");
        assert_eq!(exec_quote("/opt/My Apps/moth"), "\"/opt/My Apps/moth\"");
        assert_eq!(exec_quote("/opt/100%/moth"), "/opt/100%%/moth");
        assert_eq!(exec_quote("/o/a\"b`c$d/moth"), "\"/o/a\\\\\"b\\\\`c\\\\$d/moth\"");
        assert_eq!(exec_quote("/o/a\\b"), "\"/o/a\\\\\\\\b\"");
        assert_eq!(exec_quote("/o/x\nExec=evil"), "/o/xExec=evil");
        assert_eq!(exec_quote("/o/(x)&y;z"), "\"/o/(x)&y;z\"");
    }

    #[test]
    fn a_corrupt_window_file_cannot_overflow_the_monitor_check() {
        let g = WindowGeometry { x: i32::MAX, y: i32::MAX, width: u32::MAX, height: u32::MAX, maximized: false };
        let _ = on_a_monitor(&g, &[(i32::MAX, i32::MAX, u32::MAX, u32::MAX), (0, 0, 1920, 1080)]);
        assert!(!on_a_monitor(&WindowGeometry { width: 500, height: 400, ..g }, &[(0, 0, 1920, 1080)]));
        let low = WindowGeometry { x: i32::MIN, y: i32::MIN, width: 500, height: 400, maximized: false };
        assert!(!on_a_monitor(&low, &[(i32::MIN, 0, u32::MAX, u32::MAX)]));
        assert!(on_a_monitor(&low, &[(i32::MIN, i32::MIN, u32::MAX, u32::MAX)]));
    }

    #[test]
    fn a_saved_window_is_used_only_on_a_monitor_that_is_still_there() {
        let g = WindowGeometry { x: 2000, y: 100, width: 1280, height: 880, maximized: false };
        assert!(on_a_monitor(&g, &[(0, 0, 1920, 1080), (1920, 0, 2560, 1440)]));
        assert!(!on_a_monitor(&g, &[(0, 0, 1920, 1080)]), "the second monitor is gone");
        assert!(!on_a_monitor(&WindowGeometry { width: 120, ..g }, &[(0, 0, 4000, 2000)]), "too small to be a real window");
    }
}
