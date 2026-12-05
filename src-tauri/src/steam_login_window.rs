//! Connect Steam by signing in inside a Moth window (v22 request 01): Steam OpenID 2.0. The window
//! has no IPC (no capability names its label). Rust watches its navigations, reads Steam's assertion
//! off the blocked hand-back address, asks Steam to confirm it (`check_authentication`, server to
//! server) and only then links the SteamID. The rules live in `moth_core::steam_openid`; the
//! profile-name fallback shares the final step. See src-tauri/README.md "Steam sign-in".
//!
//! Off while `moth_core::steam_openid::STEAM_WINDOW_SHIPPED` is false: `steam_login_start` refuses without opening a
//! window and Steam is never asked to confirm a sign-in. `steam_connect_profile` reads the public profile and signs in to
//! nothing; it follows `STEAM_PROFILE_SHIPPED`.

use crate::ipc::{IpcError, IpcResult};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use moth_core::i18n::Lang;
use moth_core::login_window::{log_host, login_user_agent, StoreConnected};
use moth_core::steam_openid::{classify_navigation, login_url, parse_assertion, reply_is_valid, verification_form, Assertion, SteamNav, ENDPOINT, STEAM_PROFILE_SHIPPED, STEAM_WINDOW_SHIPPED};

use crate::commands::AppState;
use crate::wiping::Wiping;

const MAIN: &str = "main";
pub(crate) const LABEL: &str = "steam-login";
const STORE: &str = "steam";
const NAME: &str = "Steam";
const TIMEOUT: Duration = Duration::from_secs(10 * 60);
const VERIFY_TIMEOUT: Duration = Duration::from_secs(15);

struct Session {
    nonce: String,
    done: AtomicBool,
    wake: Mutex<Option<mpsc::Sender<()>>>,
    logs_dir: std::path::PathBuf,
}

impl Session {
    fn new(logs_dir: std::path::PathBuf, wake: mpsc::Sender<()>) -> Session {
        let nonce = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
        Session { nonce, done: AtomicBool::new(false), wake: Mutex::new(Some(wake)), logs_dir }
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

    fn note(&self, text: &str) {
        log::info!("steam login: {text}");
        crate::login_log::append(&self.logs_dir, STORE, text);
    }
}

fn tell_main(app: &AppHandle, result: &StoreConnected) {
    if let Err(e) = app.emit_to(MAIN, crate::events::STORE_CONNECTED, result) {
        log::warn!("could not tell the main window about the Steam login: {e}");
    }
}

fn close_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.close();
    }
}

fn settle(app: &AppHandle, result: &StoreConnected) {
    tell_main(app, result);
    close_window(app);
}

/// `verify`, refused with no request while this build connects Steam with the key only.
fn verify_if_shipped(endpoint: &str, assertion: &Assertion) -> Result<String, String> {
    if !STEAM_WINDOW_SHIPPED {
        return Err(moth_core::steam_qr::NO_SIGN_IN.to_string());
    }
    verify(endpoint, assertion)
}

/// Steam's own answer to "did you issue this?". Only `is_valid:true` counts; any failure to ask is
/// a failure of the sign-in. Errors are fixed sentences. Outside tests it asks nothing while the window is off.
pub(crate) fn verify(endpoint: &str, assertion: &Assertion) -> Result<String, String> {
    if !STEAM_WINDOW_SHIPPED && !cfg!(test) {
        return Err(moth_core::steam_qr::NO_SIGN_IN.to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(VERIFY_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(crate::fetch::USER_AGENT)
        .build()
        .map_err(|_| moth_core::ipc_error::NO_CONNECTION.to_string())?;
    let resp = client.post(endpoint).form(&verification_form(assertion)).send().map_err(|_| CONFIRM_UNREACHABLE.to_string())?;
    if !resp.status().is_success() {
        return Err(CONFIRM_REFUSED.to_string());
    }
    let body = crate::bounded::text(resp, crate::bounded::SIGN_IN).map_err(|_| crate::steam_public_fetch::STEAM_UNREADABLE.to_string())?;
    if reply_is_valid(&body) {
        Ok(assertion.steam_id.clone())
    } else {
        Err(NOT_CONFIRMED.to_string())
    }
}

const CONFIRM_UNREACHABLE: &str = moth_core::i18n::i18n_key("Could not reach Steam to confirm the sign-in.");
const CONFIRM_REFUSED: &str = moth_core::i18n::i18n_key("Steam would not confirm the sign-in.");
const NOT_CONFIRMED: &str = moth_core::i18n::i18n_key("Steam did not confirm the sign-in.");

/// `verify`'s English refusal in `lang`.
fn refusal(lang: moth_core::i18n::Lang, english: &str) -> String {
    if [CONFIRM_UNREACHABLE, CONFIRM_REFUSED, NOT_CONFIRMED].contains(&english) {
        return moth_core::i18n::tr(lang, english);
    }
    moth_core::ipc_error::classify_named(lang, english, &["Steam"]).message
}

/// Links the account and records the keyless connection, on the single writer.
pub(crate) async fn link(app: &AppHandle, steam_id: String, name: Option<String>) -> IpcResult<()> {
    crate::writer::run(app, "steam_connect", move |app| {
        let state = app.state::<AppState>();
        let conn = state.open()?;
        crate::steam_setup::connect_public(&state.data_dir, &conn, &steam_id, name.as_deref()).map_err(|e| crate::steam_setup::sign_in_failed(crate::steam_setup::SIGNED_IN_NOT_SAVED, &e))
    })
    .await
}

fn finish(app: &AppHandle, session: &Arc<Session>, assertion: Assertion) {
    if !session.claim() {
        return;
    }
    session.note("assertion intercepted, verification started");
    let (app, session) = (app.clone(), session.clone());
    tauri::async_runtime::spawn(async move {
        let result = confirm(&app, &session, assertion).await;
        settle(&app, &result);
    });
}

async fn confirm(app: &AppHandle, session: &Session, assertion: Assertion) -> StoreConnected {
    if let Err(e) = app.state::<Wiping>().check() {
        return StoreConnected::failed(STORE, e);
    }
    let lang = app_lang(app);
    let checked = tauri::async_runtime::spawn_blocking(move || verify_if_shipped(ENDPOINT, &assertion)).await;
    let id = match checked {
        Ok(Ok(id)) => id,
        Ok(Err(e)) => {
            session.note("verification refused");
            return StoreConnected::failed(STORE, refusal(lang, &e));
        }
        Err(_) => return StoreConnected::failed(STORE, moth_core::i18n::tr(lang, moth_core::ipc_error::INTERRUPTED)),
    };
    let community = moth_core::steam_public::COMMUNITY.to_string();
    let lookup = id.clone();
    let name = tauri::async_runtime::spawn_blocking(move || crate::steam_public_fetch::resolve(&community, &lookup).ok().and_then(|f| f.name)).await.ok().flatten();
    match link(app, id, name).await {
        Ok(()) => {
            session.note("verified and linked");
            StoreConnected::connected(crate::steam_login_window::app_lang(app), STORE, NAME)
        }
        Err(e) => StoreConnected::failed(STORE, moth_core::i18n::tr(lang, &e.message)),
    }
}

fn give_up(app: &AppHandle, session: &Arc<Session>, result: StoreConnected) {
    if session.claim() {
        let app = app.clone();
        crate::store_login_window::off_loop(move || settle(&app, &result));
    }
}

/// Runs the policy for one navigation; true lets the window load it.
fn judge(app: &AppHandle, session: &Arc<Session>, url: &Url) -> bool {
    match classify_navigation(url, &session.nonce) {
        SteamNav::Allow => {
            session.note(&format!("navigation allowed: {}", log_host(url)));
            true
        }
        SteamNav::Assertion(a) => {
            finish(app, session, a);
            false
        }
        SteamNav::BadReturn => {
            let declined = matches!(parse_assertion(url, &session.nonce), Err(moth_core::steam_openid::AssertionError::Cancelled));
            session.note(if declined { "sign-in declined" } else { "hand-back without a usable assertion" });
            let result = if declined { StoreConnected::cancelled(crate::steam_login_window::app_lang(app), STORE) } else { StoreConnected::failed(STORE, moth_core::i18n::tr(crate::steam_login_window::app_lang(app), "Steam did not send back a sign-in Moth could use. Try again.")) };
            give_up(app, session, result);
            false
        }
        SteamNav::Block => {
            session.note(&format!("navigation blocked: {}", log_host(url)));
            false
        }
    }
}

/// Some webviews do not call the navigation handler for every redirect, so the hand-back is also
/// looked for when a page starts loading. Claiming the session is idempotent.
fn page_started(app: &AppHandle, session: &Arc<Session>, url: &Url) {
    if !matches!(classify_navigation(url, &session.nonce), SteamNav::Allow | SteamNav::Block) {
        judge(app, session, url);
    }
}

fn watch_for_close(app: &AppHandle, window: &WebviewWindow, session: &Arc<Session>) {
    let (app, session) = (app.clone(), session.clone());
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) && session.claim() {
            session.note("closed by the user");
            tell_main(&app, &StoreConnected::cancelled(crate::steam_login_window::app_lang(&app), STORE));
        }
    });
}

fn start_timeout(app: &AppHandle, session: &Arc<Session>, wake: mpsc::Receiver<()>) {
    let (app, session) = (app.clone(), session.clone());
    std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = wake.recv_timeout(TIMEOUT) {
            if session.claim() {
                session.note("timed out");
                settle(&app, &StoreConnected::timed_out(crate::steam_login_window::app_lang(&app), STORE, NAME));
            }
        }
    });
}

fn build_window(app: &AppHandle, session: &Arc<Session>) -> Result<WebviewWindow, String> {
    let main = app.get_webview_window(MAIN).ok_or("The main window is not open.")?;
    let start = Url::parse(&login_url(&session.nonce)).map_err(|e| format!("bad login address: {e}"))?;
    let (nav_app, nav_session) = (app.clone(), session.clone());
    let (load_app, load_session) = (app.clone(), session.clone());
    let deny_session = session.clone();
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(start))
        .title("Connect Steam")
        .inner_size(480.0, 720.0)
        .resizable(true)
        .incognito(true)
        .user_agent(&login_user_agent(crate::store_login_window::current_os()));
    crate::platform::child_of(crate::platform::centered(builder), &main)?
        .on_navigation(move |url| judge(&nav_app, &nav_session, url))
        .on_new_window(move |url, _| {
            deny_session.note(&format!("popup denied: {}", log_host(&url)));
            NewWindowResponse::Deny
        })
        .on_page_load(move |_, payload| match payload.event() {
            PageLoadEvent::Started => page_started(&load_app, &load_session, payload.url()),
            PageLoadEvent::Finished => log::debug!("steam login page loaded: {}", log_host(payload.url())),
        })
        .build()
        .map_err(|e| e.to_string())
}

/// A connector Moth has paused makes no call and takes no sign-in.
pub(crate) fn refuse_if_off(app: &AppHandle) -> Result<(), String> {
    let conn = app.state::<AppState>().open_read()?;
    if crate::repo::connector_off(&conn, STORE) {
        return Err(moth_core::unofficial::turned_off_message(crate::repo::language(&conn), NAME));
    }
    Ok(())
}

/// `steam_login_start`: `open` makes the window, which loads Steam's sign-in page. While the key is the only way to
/// connect Steam it is never called: the answer is a refusal, with no window and nothing asked of Steam.
fn start_if_shipped(lang: Lang, open: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !STEAM_WINDOW_SHIPPED {
        return Err(moth_core::steam_qr::no_sign_in_message(lang));
    }
    open()
}

/// `steam_connect_profile`: the profile lookup, refused without a request while the profile route is off.
fn resolve_if_shipped(lang: Lang, community: &str, input: &str) -> Result<moth_core::steam_public::ProfileFacts, IpcError> {
    if !STEAM_PROFILE_SHIPPED {
        return Err(moth_core::connect_copy::steam_key_intro(lang).into());
    }
    crate::steam_public_fetch::resolve(community, input).map_err(|e| crate::steam_public_fetch::for_reader(lang, &e))
}

/// Opens the Steam sign-in window, or focuses it when already open. `async` because a window
/// cannot be created from a synchronous command on Windows.
#[tauri::command]
pub async fn steam_login_start(app: AppHandle, wiping: State<'_, Wiping>) -> IpcResult<()> {
    wiping.check()?;
    Ok(start_if_shipped(app_lang(&app), || open_window(&app))?)
}

fn open_window(app: &AppHandle) -> Result<(), String> {
    refuse_if_off(app)?;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_focus();
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    let session = Arc::new(Session::new(app.state::<AppState>().repo_root.join("logs"), tx));
    session.note("window opened");
    let window = build_window(app, &session).inspect_err(|e| session.note(&format!("window failed to open: {e}")))?;
    watch_for_close(app, &window, &session);
    start_timeout(app, &session, rx);
    Ok(())
}

#[tauri::command]
pub async fn steam_login_cancel(app: AppHandle) -> IpcResult<()> {
    close_window(&app);
    Ok(())
}

/// The profile-name fallback: resolves a profile name, address or ID to a SteamID through the public
/// profile document and connects it. The answer is the same event the window sends.
#[tauri::command]
pub async fn steam_connect_profile(app: AppHandle, wiping: State<'_, Wiping>, input: String) -> IpcResult<StoreConnected> {
    wiping.check()?;
    let lang = app_lang(&app);
    refuse_if_off(&app)?;
    let community = moth_core::steam_public::COMMUNITY.to_string();
    let facts = tauri::async_runtime::spawn_blocking(move || resolve_if_shipped(lang, &community, &input)).await.map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))??;
    link(&app, facts.steam_id, facts.name).await?;
    Ok(StoreConnected::connected(crate::steam_login_window::app_lang(&app), STORE, NAME))
}

pub(crate) fn app_lang(app: &AppHandle) -> moth_core::i18n::Lang {
    app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::serve;
    use moth_core::steam_openid::{return_to, RETURN_HOST};

    const NONCE: &str = "0123456789abcdef0123456789abcdef";
    const ID: &str = "76561198000000000";

    fn assertion() -> Assertion {
        let claimed = format!("https://steamcommunity.com/openid/id/{ID}");
        let params = [
            ("openid.ns", "http://specs.openid.net/auth/2.0"),
            ("openid.mode", "id_res"),
            ("openid.op_endpoint", ENDPOINT),
            ("openid.claimed_id", claimed.as_str()),
            ("openid.identity", claimed.as_str()),
            ("openid.return_to", &return_to(NONCE)),
            ("openid.response_nonce", "2026-10-22T10:00:00ZabcDEF"),
            ("openid.assoc_handle", "1234567890"),
            ("openid.signed", "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle"),
            ("openid.sig", "c2ln"),
        ];
        let mut url = Url::parse(&format!("https://{RETURN_HOST}/steam-openid/{NONCE}")).unwrap();
        url.query_pairs_mut().extend_pairs(params);
        parse_assertion(&url, NONCE).unwrap()
    }

    #[test]
    fn the_window_is_named_apart_from_main_and_no_capability_covers_it() {
        assert_eq!(LABEL, "steam-login");
        let caps = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities")).unwrap();
        for entry in caps {
            let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap()).unwrap();
            assert_eq!(json["windows"], serde_json::json!(["main"]));
        }
    }

    #[test]
    fn steam_is_asked_to_confirm_the_exact_assertion_and_its_yes_gives_the_account() {
        let stub = serve(|_| (200, "ns:http://specs.openid.net/auth/2.0\nis_valid:true\n".to_string()));
        assert_eq!(verify(&format!("{}/openid/login", stub.base), &assertion()).unwrap(), ID);
        let head = stub.heads().remove(0);
        assert!(head.starts_with("POST /openid/login"));
        assert!(head.contains("openid.mode=check_authentication"));
        assert!(head.contains("openid.sig=c2ln"));
        assert!(!head.contains("id_res"));
        assert_eq!(stub.requests().len(), 1);
    }

    #[test]
    fn a_no_from_steam_an_error_or_silence_is_not_a_sign_in() {
        let no = serve(|_| (200, "ns:http://specs.openid.net/auth/2.0\nis_valid:false\n".to_string()));
        assert_eq!(verify(&no.base, &assertion()).unwrap_err(), "Steam did not confirm the sign-in.");
        let broken = serve(|_| (500, String::new()));
        assert_eq!(verify(&broken.base, &assertion()).unwrap_err(), "Steam would not confirm the sign-in.");
        assert_eq!(verify("http://127.0.0.1:1", &assertion()).unwrap_err(), "Could not reach Steam to confirm the sign-in.");
    }

    #[test]
    fn an_answer_over_64_kb_is_not_a_sign_in() {
        let huge = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(format!("is_valid:true\n{}", " ".repeat(64 << 10)).into_bytes(), "text/plain"));
        assert_eq!(verify(&huge.base, &assertion()).unwrap_err(), crate::steam_public_fetch::STEAM_UNREADABLE);
    }

    #[test]
    fn a_refused_confirmation_is_said_in_the_readers_language() {
        let no = serve(|_| (200, "is_valid:false\n".to_string()));
        let broken = serve(|_| (500, String::new()));
        let huge = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(" ".repeat(65 << 10).into_bytes(), "text/plain"));
        let unreadable = moth_core::i18n::tr_with(Lang::German, moth_core::ipc_error::ANSWER_UNREADABLE, &["Steam"]);
        for (endpoint, german) in [(no.base.clone(), moth_core::i18n::tr(Lang::German, NOT_CONFIRMED)), (broken.base.clone(), moth_core::i18n::tr(Lang::German, CONFIRM_REFUSED)), ("http://127.0.0.1:1".to_string(), moth_core::i18n::tr(Lang::German, CONFIRM_UNREACHABLE)), (huge.base.clone(), unreadable)] {
            let english = verify(&endpoint, &assertion()).unwrap_err();
            let said = refusal(Lang::German, &english);
            assert_eq!(said, german);
            assert_ne!(said, english, "{english} stays English");
        }
    }

    /// A stub that answers every call as a yes: Steam's sign-in page, its confirmation and the profile lookup. The tests
    /// below check it is never asked anything.
    fn willing() -> crate::stub_http::Stub {
        serve(|target| {
            if target.contains("xml=1") {
                return (200, format!("<profile><steamID64>{ID}</steamID64><steamID>Mira</steamID></profile>"));
            }
            (200, "ns:http://specs.openid.net/auth/2.0\nis_valid:true\n".to_string())
        })
    }

    #[test]
    fn with_the_window_off_steam_login_start_refuses_without_a_window_or_a_request() {
        const { assert!(!STEAM_WINDOW_SHIPPED) };
        let stub = willing();
        let opened = std::cell::Cell::new(false);
        let refused = start_if_shipped(Lang::English, || {
            opened.set(true);
            reqwest::blocking::get(login_url(NONCE).replace(ENDPOINT, &format!("{}/openid/login", stub.base))).map(|_| ()).map_err(|e| e.to_string())
        })
        .unwrap_err();
        assert_eq!(refused, "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.");
        assert!(!opened.get(), "no window is made");
        assert!(stub.requests().is_empty(), "Steam's sign-in page is never loaded");
    }

    #[test]
    fn with_the_window_off_steam_is_never_asked_to_confirm_a_sign_in() {
        let stub = willing();
        let refused = verify_if_shipped(&format!("{}/openid/login", stub.base), &assertion()).unwrap_err();
        assert_eq!(refused, moth_core::steam_qr::NO_SIGN_IN);
        assert!(stub.requests().is_empty(), "no check_authentication");
    }

    #[test]
    fn with_the_window_off_a_profile_name_still_connects_without_a_key_or_a_sign_in() {
        const { assert!(STEAM_PROFILE_SHIPPED && !STEAM_WINDOW_SHIPPED) };
        let stub = willing();
        let facts = resolve_if_shipped(Lang::English, &stub.base, "mira").unwrap();
        assert_eq!((facts.steam_id.as_str(), facts.name.as_deref()), (ID, Some("Mira")));
        let requests = stub.requests();
        assert!(requests.iter().all(|r| r.contains("xml=1") && !r.contains("openid") && !r.contains("key=")), "only the public profile is read: {requests:?}");
    }

    #[test]
    fn a_session_is_claimed_once_and_keeps_its_nonce_out_of_the_log() {
        let dir = std::env::temp_dir().join(format!("moth-steamlogin-{}", uuid::Uuid::new_v4()));
        let (tx, _rx) = mpsc::channel();
        let s = Session::new(dir.clone(), tx);
        assert!(s.nonce.len() >= moth_core::steam_openid::MIN_NONCE_LEN);
        assert!(s.claim() && !s.claim());
        s.note("assertion intercepted, verification started");
        let log = std::fs::read_to_string(dir.join(crate::login_log::LOG_NAME)).unwrap();
        assert!(!log.contains(&s.nonce) && !log.contains(ID));
        std::fs::remove_dir_all(dir).ok();
    }
}
