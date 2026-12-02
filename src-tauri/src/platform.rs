//! The one place that knows which window and tray features this build has. Desktop forwards to the
//! tray, window geometry and native dialogs; a phone has no tray, no resizable windows and no folder
//! dialog, so the same calls answer "nothing to do". See src-tauri/README.md "Android build".

use tauri::webview::NewWindowFeatures;
use tauri::{AppHandle, Runtime, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::FilePath;

use moth_core::live::LiveState;

/// Whether this build runs the desktop-only loops (process watcher, installed-game scan) and the
/// run marker. A phone has none of them: Android ends the app without telling it.
pub const DESKTOP_LOOPS: bool = cfg!(desktop);

#[cfg(desktop)]
mod imp {
    use super::*;
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;

    pub fn install_tray(app: &tauri::App) -> bool {
        match crate::tray::install(app.handle()) {
            Ok(_) => true,
            Err(e) => {
                log::warn!("no tray icon, closing the window will quit: {e}");
                false
            }
        }
    }
    pub fn tray_refresh(app: &AppHandle, state: &LiveState) {
        crate::tray::refresh(app, state);
    }
    pub fn tray_set_theme(app: &AppHandle, theme: tauri::Theme) {
        crate::tray::set_theme(app, theme);
    }
    pub fn has_tray(app: &AppHandle) -> bool {
        app.tray_by_id("moth").is_some()
    }
    pub fn pick_folder(app: &AppHandle) -> Option<FilePath> {
        app.dialog().file().blocking_pick_folder()
    }
    pub fn child_of<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>, parent: &WebviewWindow<R>) -> Result<WebviewWindowBuilder<'a, R, M>, String> {
        builder.parent(parent).map_err(|e| e.to_string())
    }
    pub fn centered<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
        builder.center()
    }
    pub fn with_features<'a, M: Manager<tauri::Wry>>(builder: WebviewWindowBuilder<'a, tauri::Wry, M>, features: NewWindowFeatures) -> WebviewWindowBuilder<'a, tauri::Wry, M> {
        builder.window_features(features)
    }
}

#[cfg(mobile)]
mod imp {
    use super::*;
    use tauri::Manager;

    pub fn install_tray(_app: &tauri::App) -> bool {
        false
    }
    pub fn tray_refresh(_app: &AppHandle, _state: &LiveState) {}
    pub fn tray_set_theme(_app: &AppHandle, _theme: tauri::Theme) {}
    pub fn has_tray(_app: &AppHandle) -> bool {
        false
    }
    pub fn pick_folder(_app: &AppHandle) -> Option<FilePath> {
        None
    }
    pub fn child_of<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>, _parent: &WebviewWindow<R>) -> Result<WebviewWindowBuilder<'a, R, M>, String> {
        Ok(builder)
    }
    pub fn centered<'a, R: Runtime, M: Manager<R>>(builder: WebviewWindowBuilder<'a, R, M>) -> WebviewWindowBuilder<'a, R, M> {
        builder
    }
    pub fn with_features<'a, M: Manager<tauri::Wry>>(builder: WebviewWindowBuilder<'a, tauri::Wry, M>, _features: NewWindowFeatures) -> WebviewWindowBuilder<'a, tauri::Wry, M> {
        builder
    }
}

pub use imp::*;
