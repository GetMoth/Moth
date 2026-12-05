use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};

use moth_core::live::LiveState;

use crate::commands::AppState;
use crate::live::{self, Action};

const TRAY_ID: &str = "moth";

/// The menu-bar / system-tray companion from `Moth Tray.dc.html`, as a
/// native menu. See src-tauri/README.md "Tray".
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let live_state = state.open().ok().and_then(|c| live::read_state(&c).ok()).unwrap_or_default();
    let menu = build_menu(app, &live_state)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID).menu(&menu).tooltip(tooltip(app, &live_state)).on_menu_event(|app, event| handle(app, event.id().as_ref()));
    let theme = app.get_webview_window("main").and_then(|w| w.theme().ok());
    let variant = tray_variant(theme);
    match variant.image() {
        Ok(icon) => builder = builder.icon(icon),
        Err(e) => {
            log::warn!("tray icon asset unreadable, using the app icon: {e}");
            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
        }
    }
    let tray = builder.build(app)?;
    let _ = tray.set_icon_as_template(variant == TrayVariant::Black);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayVariant {
    White,
    Black,
}

const TRAY_WHITE: &[u8] = include_bytes!("../icons/tray-white.png");
const TRAY_BLACK: &[u8] = include_bytes!("../icons/tray-black.png");

impl TrayVariant {
    fn bytes(self) -> &'static [u8] {
        match self {
            TrayVariant::White => TRAY_WHITE,
            TrayVariant::Black => TRAY_BLACK,
        }
    }

    fn image(self) -> tauri::Result<tauri::image::Image<'static>> {
        tauri::image::Image::from_bytes(self.bytes())
    }
}

pub fn tray_variant(theme: Option<tauri::Theme>) -> TrayVariant {
    match theme {
        Some(tauri::Theme::Light) => TrayVariant::Black,
        _ => TrayVariant::White,
    }
}

pub fn set_theme(app: &AppHandle, theme: tauri::Theme) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let variant = tray_variant(Some(theme));
    match variant.image() {
        Ok(icon) => {
            if let Err(e) = tray.set_icon(Some(icon)) {
                log::warn!("could not update the tray icon for the {theme} theme: {e}");
                return;
            }
            let _ = tray.set_icon_as_template(variant == TrayVariant::Black);
        }
        Err(e) => log::warn!("tray icon asset unreadable: {e}"),
    }
}

pub fn refresh(app: &AppHandle, state: &LiveState) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    if let Ok(menu) = build_menu(app, state) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = tray.set_tooltip(Some(tooltip(app, state)));
}

fn status_line(app: &AppHandle, state: &LiveState) -> String {
    let name = |appid: &str| app.state::<AppState>().open().ok().and_then(|c| crate::repo::game_name(&c, appid).ok()).unwrap_or_else(|| appid.to_string());
    let lang = crate::steam_login_window::app_lang(app);
    let down = moth_core::watcher_health::tray_line(&crate::watch_health::current()).map(|line| moth_core::i18n::tr(lang, &line));
    status_text(lang, state, down, chrono::Utc::now(), &chrono::Local, name)
}

/// The tray's first line: the watcher being down wins, then the running game, then a detection pause, else idle.
fn status_text<Tz: chrono::TimeZone>(lang: moth_core::i18n::Lang, state: &LiveState, watcher_down: Option<String>, now: chrono::DateTime<chrono::Utc>, tz: &Tz, name: impl Fn(&str) -> String) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if let Some(down) = watcher_down {
        return down;
    }
    match &state.live {
        Some(l) => {
            let since = l.start.with_timezone(tz).format("%H:%M");
            let what = moth_core::i18n::tr(lang, if l.paused_at.is_some() { "Paused" } else { "Recording" });
            moth_core::i18n::tr_with(lang, "{} · {} · since {}", &[&what, &name(&l.appid), &since.to_string()])
        }
        None => match state.detection_paused_until.filter(|u| *u > now) {
            Some(until) => moth_core::i18n::tr_with(lang, "Detection paused until {}", &[&until.with_timezone(tz).format("%H:%M").to_string()]),
            None => moth_core::i18n::tr(lang, "Watching for games"),
        },
    }
}

fn tooltip(app: &AppHandle, state: &LiveState) -> String {
    format!("Moth · {}", status_line(app, state))
}

fn build_menu(app: &AppHandle, state: &LiveState) -> tauri::Result<Menu<tauri::Wry>> {
    let live = state.live.as_ref();
    let paused = live.is_some_and(|l| l.paused_at.is_some());
    let detection_paused = state.detection_paused_until.is_some_and(|u| u > chrono::Utc::now());
    let lang = crate::steam_login_window::app_lang(app);
    let tr = |english: &str| moth_core::i18n::tr(lang, english);
    let status = MenuItem::with_id(app, "status", status_line(app, state), false, None::<&str>)?;
    let pause = MenuItem::with_id(app, if paused { "resume" } else { "pause" }, tr(if paused { "Resume" } else { "Pause" }), live.is_some(), None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", tr("Stop and save"), live.is_some(), None::<&str>)?;
    let swap = MenuItem::with_id(app, "swap", tr("This isn't the right game"), live.is_some(), None::<&str>)?;
    let log = MenuItem::with_id(app, "log", tr("Log missed play"), true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", tr("Open Moth"), true, None::<&str>)?;
    let detect = if detection_paused {
        MenuItem::with_id(app, "resume_detection", tr("Resume detection"), true, None::<&str>)?
    } else {
        MenuItem::with_id(app, "pause_detection", tr("Pause detection for 1 hour"), true, None::<&str>)?
    };
    let quit = MenuItem::with_id(app, "quit", tr("Quit Moth"), true, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);
    Menu::with_items(app, &[&status, &sep()?, &pause, &stop, &sep()?, &swap, &log, &open, &detect, &sep()?, &quit])
}

fn handle(app: &AppHandle, id: &str) {
    match id {
        "swap" | "log" => {
            show_window(app);
            let _ = app.emit(crate::events::TRAY_ACTION, id);
        }
        "open" => show_window(app),
        "quit" => app.exit(0),
        _ => {
            if let Some(action) = live_action(id) {
                let state = app.state::<AppState>();
                let result = state.open().map_err(anyhow::Error::msg).and_then(|conn| live::apply(&conn, &state.data_dir, Some(app), action));
                if let Err(e) = result {
                    log::warn!("tray action {id} failed: {e:#}");
                }
            }
        }
    }
}

fn live_action(id: &str) -> Option<Action> {
    Some(match id {
        "pause" => Action::Pause,
        "resume" => Action::Resume,
        "stop" => Action::Stop,
        "pause_detection" => Action::PauseDetection { minutes: 60 },
        "resume_detection" => Action::ResumeDetection,
        _ => return None,
    })
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::i18n::Lang;

    #[test]
    fn menu_ids_map_to_live_actions_and_screen_items_do_not() {
        assert!(matches!(live_action("pause"), Some(Action::Pause)));
        assert!(matches!(live_action("resume"), Some(Action::Resume)));
        assert!(matches!(live_action("stop"), Some(Action::Stop)));
        assert!(matches!(live_action("pause_detection"), Some(Action::PauseDetection { minutes: 60 })));
        assert!(matches!(live_action("resume_detection"), Some(Action::ResumeDetection)));
        for screen_item in ["swap", "log", "open", "quit", "status"] {
            assert!(live_action(screen_item).is_none(), "{screen_item}");
        }
    }

    #[test]
    fn the_status_line_prefers_a_down_watcher_then_the_game_then_a_pause() {
        use chrono::{FixedOffset, TimeZone, Utc};
        let tz = FixedOffset::east_opt(3600).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 10, 15, 20, 0, 0).unwrap();
        let name = |a: &str| format!("Game {a}");
        let mut state = LiveState::default();
        assert_eq!(status_text(Lang::English, &state, None, now, &tz, name), "Watching for games");
        state.detection_paused_until = Some(now - chrono::Duration::minutes(1));
        assert_eq!(status_text(Lang::English, &state, None, now, &tz, name), "Watching for games", "an expired pause is ignored");
        state.detection_paused_until = Some(now + chrono::Duration::minutes(30));
        assert_eq!(status_text(Lang::English, &state, None, now, &tz, name), "Detection paused until 21:30");
        let start = Utc.with_ymd_and_hms(2026, 10, 15, 18, 5, 0).unwrap();
        state.live = Some(moth_core::live::Live { appid: "7".into(), session_id: "s".into(), start, source: moth_core::live::LiveSource::Timer, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        assert_eq!(status_text(Lang::English, &state, None, now, &tz, name), "Recording · Game 7 · since 19:05");
        state.live.as_mut().unwrap().paused_at = Some(now);
        assert_eq!(status_text(Lang::English, &state, None, now, &tz, name), "Paused · Game 7 · since 19:05");
        assert_eq!(status_text(Lang::English, &state, Some("Recording isn't running".into()), now, &tz, name), "Recording isn't running");
    }

    #[test]
    fn tray_variant_follows_the_theme_and_defaults_to_white() {
        assert_eq!(tray_variant(Some(tauri::Theme::Dark)), TrayVariant::White);
        assert_eq!(tray_variant(Some(tauri::Theme::Light)), TrayVariant::Black);
        assert_eq!(tray_variant(None), TrayVariant::White);
    }

    #[test]
    fn embedded_tray_icons_decode_as_44px_with_alpha() {
        for variant in [TrayVariant::White, TrayVariant::Black] {
            let mut reader = png::Decoder::new(std::io::Cursor::new(variant.bytes())).read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).unwrap();
            assert_eq!((info.width, info.height), (44, 44), "{variant:?}");
            assert_eq!(info.color_type, png::ColorType::Rgba, "{variant:?}");
            assert!(buf.chunks(4).any(|px| px[3] > 0), "{variant:?} has no opaque pixel");
            assert!(variant.image().is_ok(), "{variant:?}");
        }
    }
}
