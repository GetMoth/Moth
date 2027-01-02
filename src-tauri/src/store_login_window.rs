//! Connect GOG or Epic by signing in inside a Moth window instead of pasting a code. The window
//! has no IPC (no capability names its label); Rust watches its navigations, takes the code
//! itself, exchanges it and tells the main window with a `store-connected` event. The rules for
//! what the window may load live in `moth_core::login_window`. See src-tauri/README.md
//! "Store login window".

use crate::ipc::IpcResult;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use moth_core::launch::Os;
use moth_core::login_window::{block_reason, classify_navigation, counts_as_previous_host, epic_injection_script, has_origin_client, is_hand_off_landing, log_host, log_host_path, store_user_agent, LoginNav, LoginProvider, NavContext, StoreConnected};

use crate::commands::AppState;
use crate::wiping::Wiping;

const MAIN: &str = "main";
const PROVIDERS: [LoginProvider; 2] = [LoginProvider::Gog, LoginProvider::Epic];
const TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long a hand-off page may sit without a code (and without the window moving on) before the
/// sign-in is reported as "didn't send a login code".
const LANDING_WAIT: Duration = Duration::from_secs(8);

pub(crate) fn label(provider: LoginProvider) -> String {
    format!("store-login-{}", provider.id())
}

pub(crate) fn current_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Linux
    }
}

/// One open login window and its popups. The first outcome claims it; later ones (a second
/// navigation event, a close after success) do nothing.
pub(crate) struct Session {
    pub(crate) provider: LoginProvider,
    done: AtomicBool,
    wake: Mutex<Option<mpsc::Sender<()>>>,
    logs_dir: PathBuf,
    popups: Mutex<Vec<String>>,
    popup_seq: AtomicUsize,
    page_gen: AtomicU64,
    /// Random per window; only the injected Epic script knows it.
    epic_nonce: String,
    /// The host of the last navigation the login window (never a popup) was allowed to make.
    previous_host: Mutex<Option<String>>,
}

/// 244 random bits as hex, from the OS random source behind `uuid`'s v4.
fn new_nonce() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

impl Session {
    fn new(provider: LoginProvider, logs_dir: PathBuf, wake: mpsc::Sender<()>) -> Session {
        Session { provider, done: AtomicBool::new(false), wake: Mutex::new(Some(wake)), logs_dir, popups: Mutex::default(), popup_seq: AtomicUsize::new(0), page_gen: AtomicU64::new(0), epic_nonce: new_nonce(), previous_host: Mutex::default() }
    }

    fn claim(&self) -> bool {
        let first = !self.done.swap(true, Ordering::SeqCst);
        if first {
            if let Ok(mut wake) = self.wake.lock() {
                wake.take();
            }
        }
        first
    }

    /// One line in `logs/login.log`: an event kind plus hosts, never a full address or a code.
    pub(crate) fn note(&self, text: &str) {
        log::info!("{} login: {text}", self.provider.id());
        crate::login_log::append(&self.logs_dir, self.provider.id(), text);
    }

    fn previous_host(&self) -> Option<String> {
        self.previous_host.lock().ok().and_then(|h| h.clone())
    }

    fn remember_host(&self, url: &Url) {
        if let (Some(host), Ok(mut previous)) = (url.host_str(), self.previous_host.lock()) {
            *previous = Some(host.to_string());
        }
    }

    /// The rules' view of one navigation: where it happens and where the window came from.
    fn context<'a>(&'a self, previous: &'a Option<String>, popup: bool) -> NavContext<'a> {
        if popup { NavContext::popup() } else { NavContext::main_window(&self.epic_nonce, previous.as_deref()) }
    }

    pub(crate) fn popup_labels(&self) -> Vec<String> {
        self.popups.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub(crate) fn add_popup(&self) -> String {
        let label = format!("{}-popup-{}", label(self.provider), self.popup_seq.fetch_add(1, Ordering::SeqCst) + 1);
        if let Ok(mut popups) = self.popups.lock() {
            popups.push(label.clone());
        }
        label
    }

    pub(crate) fn remove_popup(&self, label: &str) {
        if let Ok(mut popups) = self.popups.lock() {
            popups.retain(|l| l != label);
        }
    }
}

pub(crate) fn off_loop(work: impl FnOnce() + Send + 'static) {
    tauri::async_runtime::spawn_blocking(work);
}

fn tell_main(app: &AppHandle, result: &StoreConnected) {
    if let Err(e) = app.emit_to(MAIN, crate::events::STORE_CONNECTED, result) {
        log::warn!("could not tell the main window about the {} login: {e}", result.store);
    }
}

fn close_window(app: &AppHandle, provider: LoginProvider) {
    if let Some(window) = app.get_webview_window(&label(provider)) {
        let _ = window.close();
    }
}

fn close_popups(app: &AppHandle, session: &Session) {
    for label in session.popup_labels() {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.close();
        }
    }
}

fn settle(app: &AppHandle, session: &Session, result: &StoreConnected) {
    tell_main(app, result);
    close_popups(app, session);
    close_window(app, session.provider);
}

fn exchange(app: &AppHandle, session: &Session, code: &str) -> StoreConnected {
    let provider = session.provider;
    let (id, name) = (provider.id(), provider.name());
    if let Err(e) = app.state::<Wiping>().check() {
        return StoreConnected::failed(id, e);
    }
    let data_dir = app.state::<AppState>().data_dir.clone();
    let wiping = app.state::<Wiping>();
    let done = match provider {
        LoginProvider::Gog => crate::fetch::gog_login(&data_dir, code, &wiping),
        LoginProvider::Epic => crate::fetch::epic_login(&data_dir, code, &wiping),
    };
    match done {
        Ok(()) => {
            session.note("exchange succeeded");
            StoreConnected::connected(crate::steam_login_window::app_lang(app), id, name)
        }
        Err(e) => {
            session.note(&format!("exchange failed: {e:#}"));
            StoreConnected::exchange_failed(crate::steam_login_window::app_lang(app), id, name, &format!("{e:#}"))
        }
    }
}

pub(crate) fn take_code(app: &AppHandle, session: &Arc<Session>, code: String, url: &Url) {
    if !session.claim() {
        return;
    }
    session.note(&format!("code length {}", code.chars().count()));
    if session.provider == LoginProvider::Gog {
        session.note(&format!("redirect has origin: {}", if has_origin_client(url) { "yes" } else { "no" }));
    }
    session.note("code intercepted, exchange started");
    let (app, session) = (app.clone(), session.clone());
    off_loop(move || {
        let result = exchange(&app, &session, &code);
        settle(&app, &session, &result);
    });
}

pub(crate) fn give_up(app: &AppHandle, session: &Arc<Session>, result: StoreConnected) {
    if !session.claim() {
        return;
    }
    let (app, session) = (app.clone(), session.clone());
    off_loop(move || settle(&app, &session, &result));
}

/// Runs the policy for one navigation (`popup`: it happens in a popup); true lets the window
/// load it. Only the login window's own allowed navigations count as "where it came from".
pub(crate) fn judge(app: &AppHandle, session: &Arc<Session>, url: &Url, popup: bool) -> bool {
    let provider = session.provider;
    let previous = session.previous_host();
    match classify_navigation(provider, url, &session.context(&previous, popup)) {
        LoginNav::Allow => {
            if !popup && counts_as_previous_host(provider, url) {
                session.remember_host(url);
            }
            session.note(&format!("{} allowed: {}", if popup { "popup navigation" } else { "navigation" }, log_host(url)));
            true
        }
        LoginNav::Code(code) => {
            session.note(&format!("navigation to the hand-off address: {}, code handed off", log_host_path(url)));
            take_code(app, session, code, url);
            false
        }
        LoginNav::BadRedirect => {
            session.note(&format!("hand-off address without a usable code: {}", log_host_path(url)));
            give_up(app, session, StoreConnected::no_code(crate::steam_login_window::app_lang(app), provider.id(), provider.name()));
            false
        }
        LoginNav::Block => {
            let reason = block_reason(provider, url, &session.context(&previous, popup));
            session.note(&format!("{} blocked: {} ({reason})", if popup { "popup navigation" } else { "navigation" }, log_host(url)));
            false
        }
    }
}

/// A page started or finished loading, in the login window or a popup.
pub(crate) fn on_page(app: &AppHandle, session: &Arc<Session>, payload: &PageLoadPayload<'_>, popup: bool) {
    let url = payload.url();
    match payload.event() {
        PageLoadEvent::Started => {
            session.page_gen.fetch_add(1, Ordering::SeqCst);
            session.note(&format!("page started: {}", log_host_path(url)));
            let previous = session.previous_host();
            if let LoginNav::Code(code) = classify_navigation(session.provider, url, &session.context(&previous, popup)) {
                take_code(app, session, code, url);
            }
        }
        PageLoadEvent::Finished => {
            session.note(&format!("page loaded: {}", log_host_path(url)));
            if !popup && is_hand_off_landing(session.provider, url) {
                watch_landing(app, session, url);
            }
        }
    }
}

/// The window sits on the store's hand-off host. If nothing takes a code and the window does not
/// move on within `LANDING_WAIT`, report it instead of waiting out the ten minutes.
fn watch_landing(app: &AppHandle, session: &Arc<Session>, url: &Url) {
    session.note(&format!("landed on the hand-off host, waiting for a code: {}", log_host_path(url)));
    let (app, session) = (app.clone(), session.clone());
    let generation = session.page_gen.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(LANDING_WAIT);
        if session.page_gen.load(Ordering::SeqCst) == generation && !session.done.load(Ordering::SeqCst) {
            session.note("no code arrived from the hand-off page");
            let provider = session.provider;
            give_up(&app, &session, StoreConnected::no_code(crate::steam_login_window::app_lang(&app), provider.id(), provider.name()));
        }
    });
}

fn watch_for_close(app: &AppHandle, window: &WebviewWindow, session: &Arc<Session>) {
    let (app, session) = (app.clone(), session.clone());
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            close_popups(&app, &session);
            if session.claim() {
                session.note("closed by the user");
                tell_main(&app, &StoreConnected::cancelled(crate::steam_login_window::app_lang(&app), session.provider.id()));
            } else {
                session.note("window closed");
            }
        }
    });
}

fn start_timeout(app: &AppHandle, session: &Arc<Session>, wake: mpsc::Receiver<()>) {
    let (app, session) = (app.clone(), session.clone());
    std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = wake.recv_timeout(TIMEOUT) {
            let provider = session.provider;
            if session.claim() {
                session.note("timed out");
                settle(&app, &session, &StoreConnected::timed_out(crate::steam_login_window::app_lang(&app), provider.id(), provider.name()));
            }
        }
    });
}

fn start_url(provider: LoginProvider) -> Result<Url, String> {
    let text = match provider {
        LoginProvider::Gog => crate::fetch::gog_login_url(),
        LoginProvider::Epic => crate::fetch::epic_login_url(),
    };
    Url::parse(&text).map_err(|e| format!("bad login address: {e}"))
}

pub(crate) fn with_identity<'a>(builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    match store_user_agent(current_os()) {
        Some(identity) => builder.user_agent(&identity),
        None => builder,
    }
}

fn build_window(app: &AppHandle, session: &Arc<Session>) -> Result<WebviewWindow, String> {
    let provider = session.provider;
    let main = app.get_webview_window(MAIN).ok_or("The main window is not open.")?;
    let (nav_app, nav_session) = (app.clone(), session.clone());
    let (pop_app, pop_session) = (app.clone(), session.clone());
    let (load_app, load_session) = (app.clone(), session.clone());
    let builder = WebviewWindowBuilder::new(app, label(provider), WebviewUrl::External(start_url(provider)?))
        .title(format!("Connect {}", provider.name()))
        .inner_size(480.0, 720.0)
        .resizable(true)
        .incognito(true);
    let mut builder = crate::platform::child_of(crate::platform::centered(with_identity(builder)), &main)?
        .on_navigation(move |url| judge(&nav_app, &nav_session, url, false))
        .on_new_window(move |url, features| crate::store_login_popup::request(&pop_app, &pop_session, url, features))
        .on_page_load(move |_, payload| on_page(&load_app, &load_session, &payload, false));
    if provider == LoginProvider::Epic {
        builder = builder.initialization_script(epic_injection_script(&session.epic_nonce));
    }
    builder.build().map_err(|e| e.to_string())
}

fn open_existing(app: &AppHandle, wanted: LoginProvider) -> Result<bool, String> {
    for provider in PROVIDERS {
        if let Some(window) = app.get_webview_window(&label(provider)) {
            if provider != wanted {
                return Err(moth_core::i18n::tr_with(crate::steam_login_window::app_lang(app), "Finish or cancel the {} sign-in first.", &[provider.name()]));
            }
            let _ = window.set_focus();
            return Ok(true);
        }
    }
    Ok(false)
}

/// Opens the login window for `store` ("gog" or "epic"), or focuses it when already open.
/// `async` because a window cannot be created from a synchronous command on Windows.
#[tauri::command]
pub async fn store_login_start(app: AppHandle, wiping: State<'_, Wiping>, store: String) -> IpcResult<()> {
    wiping.check()?;
    let provider = LoginProvider::from_id(&store).ok_or("Only GOG and Epic sign in this way.")?;
    let conn = app.state::<AppState>().open_read()?;
    if crate::repo::connector_off(&conn, provider.id()) {
        return Err(moth_core::unofficial::turned_off_message(crate::repo::language(&conn), provider.name()).into());
    }
    if open_existing(&app, provider)? {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    let session = Arc::new(Session::new(provider, app.state::<AppState>().repo_root.join("logs"), tx));
    session.note("window opened");
    let window = build_window(&app, &session).inspect_err(|e| session.note(&format!("window failed to open: {e}")))?;
    watch_for_close(&app, &window, &session);
    start_timeout(&app, &session, rx);
    Ok(())
}

/// Closes an open login window; the close reports "Sign-in cancelled".
#[tauri::command]
pub async fn store_login_cancel(app: AppHandle) -> IpcResult<()> {
    for provider in PROVIDERS {
        close_window(&app, provider);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_windows_are_named_apart_from_main() {
        assert_eq!(label(LoginProvider::Gog), "store-login-gog");
        assert_eq!(label(LoginProvider::Epic), "store-login-epic");
    }

    #[test]
    fn only_the_main_window_has_a_capability_and_no_login_or_popup_label_matches_one() {
        let (tx, _rx) = mpsc::channel::<()>();
        let session = Session::new(LoginProvider::Gog, std::env::temp_dir().join("moth-unused-logs"), tx);
        let labels = [label(LoginProvider::Gog), label(LoginProvider::Epic), session.add_popup(), session.add_popup()];
        assert_eq!(labels[2], "store-login-gog-popup-1");
        let caps = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities")).unwrap();
        for entry in caps {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let json: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(json["windows"], serde_json::json!(["main"]));
            assert!(json.get("webviews").is_none() && json.get("remote").is_none());
            for covered in json["windows"].as_array().unwrap().iter().filter_map(|w| w.as_str()) {
                let prefix = covered.trim_end_matches('*');
                for l in &labels {
                    assert!(!(covered == "*" || (covered.ends_with('*') && l.starts_with(prefix)) || covered == l), "{l} is covered by {covered}");
                }
            }
        }
    }

    #[test]
    fn each_session_gets_its_own_strong_nonce_and_remembers_only_the_last_host() {
        let (tx, _rx) = mpsc::channel::<()>();
        let logs = std::env::temp_dir().join("moth-unused-logs");
        let (a, b) = (Session::new(LoginProvider::Epic, logs.clone(), tx.clone()), Session::new(LoginProvider::Epic, logs, tx));
        assert!(moth_core::login_window::nonce_is_strong(&a.epic_nonce) && a.epic_nonce.len() >= 32);
        assert_ne!(a.epic_nonce, b.epic_nonce);
        assert_eq!(a.previous_host(), None);
        a.remember_host(&Url::parse("https://login.gog.com/x").unwrap());
        a.remember_host(&Url::parse("about:blank").unwrap());
        assert_eq!(a.previous_host().as_deref(), Some("login.gog.com"));
        assert_eq!(b.previous_host(), None);
    }

    #[test]
    fn popups_are_counted_and_forgotten() {
        let (tx, _rx) = mpsc::channel::<()>();
        let session = Session::new(LoginProvider::Epic, std::env::temp_dir().join("moth-unused-logs"), tx);
        let (a, b) = (session.add_popup(), session.add_popup());
        assert_eq!(session.popup_labels(), vec![a.clone(), b.clone()]);
        session.remove_popup(&a);
        assert_eq!(session.popup_labels(), vec![b]);
    }

    #[test]
    fn the_first_outcome_claims_the_session_and_wakes_the_timeout() {
        let (tx, rx) = mpsc::channel::<()>();
        let session = Session::new(LoginProvider::Gog, std::env::temp_dir().join("moth-unused-logs"), tx);
        assert!(session.claim());
        assert!(!session.claim());
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)));
    }

    #[test]
    fn the_code_never_appears_in_a_log_line_or_a_command_result() {
        let source = include_str!("store_login_window.rs").split("#[cfg(test)]").next().unwrap_or_default();
        let code_in_log = source.lines().filter(|l| l.contains("log::")).any(|l| l.contains("code") || l.contains("{url") || l.contains("url}"));
        assert!(!code_in_log);
        let notes = source.lines().filter(|l| l.contains(".note("));
        let leaks = notes.filter(|l| l.contains("{url") || l.contains("url}") || l.contains("{code") || l.contains("as_str()") || l.contains("(&code"));
        assert_eq!(leaks.count(), 0);
    }
}
