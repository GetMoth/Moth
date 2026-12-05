//! Steam sign-in by QR code (Nenad 2026-11-20): Steam's own login API, the one the Steam client and
//! phone app use. `steam_qr_start` asks `IAuthenticationService/BeginAuthSessionViaQR` for a challenge
//! and the page shows it as a QR code drawn by `moth_core::steam_qr`; `steam_qr_poll` asks
//! `PollAuthSessionStatus` once per call, at the interval Steam gave; once the person approves on the
//! phone, the refresh token goes into the secret store and the account is linked
//! (`steam_setup::connect_session`). A sync then mints an access token with `GenerateAccessTokenForApp`
//! and reads the library, wishlist, achievements and profile with it where the Web API key went before,
//! so a private profile reads too.
//!
//! The refresh token is a whole account session: it lives only in the secret store (OS keychain), never
//! in a JSON file, the database, a log, a sync payload, an error or anything sent to the page, and it is
//! used only for the calls above. Disconnect deletes it and asks Steam to revoke it (`RevokeToken`, best
//! effort, in the background); Delete all deletes it (`secrets::KEPT_IN_KEYCHAIN`). https only, a timeout
//! and a size cap on every call, redirects never followed. No password is ever typed into Moth.
//!
//! Off while `moth_core::steam_qr::STEAM_QR_SHIPPED` is false: start refuses, poll has nothing to poll, a sync
//! and Disconnect delete a saved sign-in without a call, and no call reaches Steam. See src-tauri/README.md
//! "Steam sign-in by QR".

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use moth_core::i18n::Lang;
use moth_core::steam_qr::{self as rules, Minted, PollAnswer, QrSession, QrStep, SteamQrPhase, SteamQrView};
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::ipc::{IpcError, IpcResult};
use crate::wiping::Wiping;

/// The secret store's name for the saved sign-in (the refresh token).
pub const FIELD: &str = "steam_session";
const STORE: &str = "steam";
const TIMEOUT: Duration = Duration::from_secs(15);
/// No answer of these calls comes near this.
const MAX_BYTES: u64 = 64 << 10;
/// The sync failure a sign-in Steam no longer takes leaves; `connector_state` reads it as "sign-in expired".
pub const EXPIRED: &str = "couldn't refresh the Steam sign-in (it may have expired)";
const UNANSWERED: &str = "Steam did not answer when Moth asked for a fresh sign-in token";

pub fn session_path(data_dir: &Path) -> PathBuf {
    data_dir.join(FIELD)
}

/// Where the calls go. Tests point it at a local stub server.
pub struct Endpoints {
    pub api: String,
}

impl Endpoints {
    pub fn production() -> Self {
        Self { api: crate::steam_stats::STEAM_API.into() }
    }

    /// The same host as the sync's other Steam calls, so a test that points `SteamNet` at a stub reaches no real address.
    pub fn following(net: &crate::steam_stats::SteamNet) -> Self {
        Self { api: net.base.clone() }
    }
}

/// https only; a test build reaches the local stub and nothing else.
fn allowed(url: &str) -> bool {
    if cfg!(test) { url.starts_with("http://127.0.0.1:") } else { url.starts_with("https://") }
}

fn client() -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none()).https_only(!cfg!(test)).timeout(TIMEOUT).user_agent(crate::fetch::USER_AGENT).build().ok()
}

/// One answer: the HTTP status (0 when nothing usable came back), Steam's EResult header and the body.
struct Reply {
    status: u16,
    eresult: Option<i32>,
    body: Vec<u8>,
}

const NOTHING: Reply = Reply { status: 0, eresult: None, body: Vec::new() };

/// One `IAuthenticationService` call: the protobuf goes base64 in the `input_protobuf_encoded` form field,
/// the access token (when the call needs one) in the query. Nothing here is ever logged.
fn call(ep: &Endpoints, method: &str, message: &[u8], access_token: Option<&str>) -> Reply {
    if !rules::STEAM_QR_SHIPPED && !cfg!(test) {
        return NOTHING;
    }
    let url = format!("{}/{}/{method}/v1/", ep.api, rules::SERVICE);
    let Some(http) = client().filter(|_| allowed(&url)) else { return NOTHING };
    let mut request = http.post(&url).form(&[(rules::FORM_FIELD, rules::form_value(message))]);
    if let Some(token) = access_token {
        request = request.query(&[("access_token", token)]);
    }
    let Ok(response) = request.send() else { return NOTHING };
    let status = response.status().as_u16();
    let eresult = response.headers().get(rules::ERESULT_HEADER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
    if response.content_length().is_some_and(|n| n > MAX_BYTES) {
        return NOTHING;
    }
    let mut body = Vec::new();
    if response.take(MAX_BYTES + 1).read_to_end(&mut body).is_err() || body.len() as u64 > MAX_BYTES {
        return NOTHING;
    }
    Reply { status, eresult, body }
}

fn ok_status(status: u16) -> bool {
    (200..300).contains(&status)
}

// ---- the QR sign-in in flight ----

struct Flow {
    id: u64,
    session: QrSession,
}

/// The one QR sign-in in flight, in memory only.
pub struct Flows {
    flow: Mutex<Option<Flow>>,
    next: AtomicU64,
}

impl Flows {
    pub const fn new() -> Self {
        Flows { flow: Mutex::new(None), next: AtomicU64::new(1) }
    }

    fn held(&self) -> MutexGuard<'_, Option<Flow>> {
        self.flow.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Default for Flows {
    fn default() -> Self {
        Self::new()
    }
}

static FLOWS: Flows = Flows::new();

/// What a poll came to: a view for the page, or Steam's yes, which the caller saves.
#[derive(Debug, PartialEq)]
pub enum Polled {
    View(Box<SteamQrView>),
    Approved { refresh_token: String, steam_id: String },
}

/// `steam_qr_start`: refused, with nothing asked of Steam, while this build has the QR sign-in off.
pub fn start_if_shipped(flows: &Flows, ep: &Endpoints, lang: Lang, now_ms: i64) -> Result<SteamQrView, String> {
    if !rules::STEAM_QR_SHIPPED {
        cancel(flows);
        return Err(rules::no_sign_in_message(lang));
    }
    Ok(start(flows, ep, lang, now_ms))
}

/// `steam_qr_poll`: while the QR sign-in is off there is nothing in flight, so nothing is polled.
pub fn poll_if_shipped(flows: &Flows, ep: &Endpoints, lang: Lang, now_ms: i64) -> Polled {
    if !rules::STEAM_QR_SHIPPED {
        cancel(flows);
        return Polled::View(Box::new(rules::ended_view(lang, SteamQrPhase::Expired, None)));
    }
    poll(flows, ep, lang, now_ms)
}

/// Asks Steam for a challenge and keeps it as the sign-in in flight, replacing any other.
pub fn start(flows: &Flows, ep: &Endpoints, lang: Lang, now_ms: i64) -> SteamQrView {
    let reply = call(ep, "BeginAuthSessionViaQR", &rules::begin_request(), None);
    let begun = ok_status(reply.status).then(|| rules::parse_begin(reply.eresult, &reply.body)).flatten();
    let mut held = flows.held();
    match begun {
        Some(b) => {
            let session = QrSession::begin(b, now_ms);
            let view = rules::session_view(lang, &session);
            *held = Some(Flow { id: flows.next.fetch_add(1, Ordering::Relaxed), session });
            view
        }
        None => {
            *held = None;
            let message = if reply.status == 0 || reply.status >= 500 || reply.status == 429 { rules::unreachable_message(lang) } else { rules::refused_message(lang) };
            rules::ended_view(lang, SteamQrPhase::Failed, Some(message))
        }
    }
}

/// One poll of the sign-in in flight. A sign-in cancelled or replaced while Steam answered ends as expired,
/// and a yes that arrives for it is revoked rather than kept.
pub fn poll(flows: &Flows, ep: &Endpoints, lang: Lang, now_ms: i64) -> Polled {
    let Some((id, mut session)) = flows.held().as_ref().map(|f| (f.id, f.session.clone())) else { return Polled::View(Box::new(rules::ended_view(lang, SteamQrPhase::Expired, None))) };
    let answer = if session.timed_out(now_ms) {
        PollAnswer::Expired
    } else {
        let reply = call(ep, "PollAuthSessionStatus", &rules::poll_request(session.client_id, &session.request_id), None);
        rules::poll_answer(reply.status, reply.eresult, &reply.body)
    };
    let step = session.apply(answer, now_ms);
    let mut held = flows.held();
    if held.as_ref().map(|f| f.id) != Some(id) {
        if let QrStep::Approved { refresh_token, .. } = step {
            revoke_later(refresh_token);
        }
        return Polled::View(Box::new(rules::ended_view(lang, SteamQrPhase::Expired, None)));
    }
    let view = rules::step_view(lang, &session, &step);
    match step {
        QrStep::Wait => {
            if let Some(f) = held.as_mut() {
                f.session = session;
            }
            Polled::View(Box::new(view))
        }
        QrStep::Approved { refresh_token, steam_id } => {
            *held = None;
            Polled::Approved { refresh_token, steam_id }
        }
        QrStep::Expired | QrStep::Refused | QrStep::Unreachable => {
            *held = None;
            Polled::View(Box::new(view))
        }
    }
}

pub fn cancel(flows: &Flows) {
    *flows.held() = None;
}

// ---- the saved sign-in ----

struct Cached {
    data_dir: PathBuf,
    refresh: String,
    access: String,
    claims: rules::Claims,
}

/// The last access token, in memory only, for the refresh token it came from.
static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn cache() -> MutexGuard<'static, Option<Cached>> {
    CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn drop_cached(data_dir: &Path) {
    let mut held = cache();
    if held.as_ref().is_some_and(|c| c.data_dir == data_dir) {
        *held = None;
    }
}

/// Saves a new sign-in (after a QR approval), replacing any other.
pub fn save_session(data_dir: &Path, refresh_token: &str) -> anyhow::Result<()> {
    crate::secrets::save(&session_path(data_dir), refresh_token.as_bytes())?;
    drop_cached(data_dir);
    Ok(())
}

/// A sign-in is saved and this build uses it (a locked keychain reads as not saved; `settings::connections`
/// tells it apart). A sign-in left from a build with the QR sign-in on does not count.
pub fn signed_in(data_dir: &Path) -> bool {
    rules::STEAM_QR_SHIPPED && crate::secrets::exists(&session_path(data_dir))
}

/// What a sync gets for Steam from the saved sign-in.
#[derive(Debug, PartialEq, Eq)]
pub enum Access {
    /// No sign-in saved.
    None,
    /// An access token, used where the Web API key went.
    Token(String),
    /// Steam no longer takes the sign-in: the person signs in again.
    Expired,
    /// The sign-in stays; Steam or the keychain could not be asked this time. The sync's short reason.
    Unavailable(String),
}

/// A renewed refresh token replaces the saved one only while that is still the one it renewed: a disconnect
/// or a new sign-in meanwhile wins.
fn replace_session(data_dir: &Path, old: &str, new: &str) -> bool {
    let _held = crate::disconnect::guard();
    let path = session_path(data_dir);
    if crate::secrets::load_text(&path).as_deref().map(str::trim) != Some(old) {
        return false;
    }
    match crate::secrets::save(&path, new.as_bytes()) {
        Ok(()) => {
            log::info!("steam sign-in renewed");
            true
        }
        Err(_) => {
            log::warn!("steam sign-in renewed but the new one could not be saved; the next sync may ask to sign in again");
            false
        }
    }
}

/// What a sync gets from the saved sign-in. While the QR sign-in is off, nothing: a saved sign-in is deleted
/// instead, and Steam is not asked for anything.
pub fn access_for_sync(ep: &Endpoints, data_dir: &Path, now_secs: i64) -> Access {
    if !rules::STEAM_QR_SHIPPED {
        discard_leftover(data_dir);
        return Access::None;
    }
    access_signed_in(ep, data_dir, now_secs)
}

/// A sign-in saved by a build with the QR sign-in on is deleted locally. No revoke: that would mint an access
/// token from it first. A keychain that cannot be read leaves it for the next sync.
fn discard_leftover(data_dir: &Path) {
    drop_cached(data_dir);
    let path = session_path(data_dir);
    if !crate::secrets::present(&path).unwrap_or(false) {
        return;
    }
    match crate::secrets::remove(&path) {
        Ok(()) => {
            log::info!("steam sign-in from an earlier version deleted without a call; QR sign-in is off");
            crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::StoreLoginExpired, Some("steam sync failed"));
        }
        Err(_) => log::warn!("steam sign-in from an earlier version could not be deleted; the next sync tries again"),
    }
}

/// A Steam sync failure the saved sign-in left ("expired", "did not answer"). It reads as nothing once the QR
/// sign-in is off: the sign-in it was about is gone.
pub fn leftover_failure(error: &str) -> bool {
    !rules::STEAM_QR_SHIPPED && (error == EXPIRED || error == moth_core::sync::short_reason(UNANSWERED))
}

fn access_signed_in(ep: &Endpoints, data_dir: &Path, now_secs: i64) -> Access {
    let refresh = match crate::secrets::load(&session_path(data_dir)) {
        Ok(Some(bytes)) => String::from_utf8(bytes).map(|t| t.trim().to_string()).unwrap_or_default(),
        Ok(None) => return Access::None,
        Err(e) => return Access::Unavailable(e.to_string()),
    };
    let Some(claims) = rules::claims(&refresh).filter(|c| rules::usable(c, now_secs)) else { return Access::Expired };
    if let Some(c) = cache().as_ref().filter(|c| c.data_dir == data_dir && c.refresh == refresh && c.claims.steam_id == claims.steam_id && rules::access_fresh(&c.claims, now_secs)) {
        return Access::Token(c.access.clone());
    }
    let Ok(id) = claims.steam_id.parse::<u64>() else { return Access::Expired };
    let reply = call(ep, "GenerateAccessTokenForApp", &rules::access_request(&refresh, id, rules::renew_now(&claims, now_secs)), None);
    match rules::minted(reply.status, reply.eresult, &reply.body) {
        Minted::Fresh { access_token, refresh_token } => {
            let renewed = refresh_token.filter(|new| rules::claims(new).is_some_and(|c| c.steam_id == claims.steam_id)).filter(|new| replace_session(data_dir, &refresh, new));
            if let Some(access_claims) = rules::claims(&access_token).filter(|c| c.steam_id == claims.steam_id) {
                *cache() = Some(Cached { data_dir: data_dir.to_path_buf(), refresh: renewed.unwrap_or(refresh), access: access_token.clone(), claims: access_claims });
            }
            Access::Token(access_token)
        }
        Minted::Gone => {
            drop_cached(data_dir);
            log::warn!("steam sign-in refused by Steam; asking to sign in again");
            Access::Expired
        }
        Minted::Unavailable => Access::Unavailable(UNANSWERED.to_string()),
    }
}

/// Disconnect: the saved sign-in goes, and Steam is asked (in the background, best effort) to revoke it; while the
/// QR sign-in is off it only goes, with no call.
pub fn forget(data_dir: &Path) -> anyhow::Result<()> {
    forget_with(data_dir, rules::STEAM_QR_SHIPPED)
}

fn forget_with(data_dir: &Path, revoke: bool) -> anyhow::Result<()> {
    let path = session_path(data_dir);
    let token = if revoke { crate::secrets::load_text(&path) } else { None };
    crate::secrets::remove(&path)?;
    drop_cached(data_dir);
    if let Some(token) = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        revoke_later(token);
    }
    Ok(())
}

/// Revokes a refresh token: an access token for the call first (Steam needs one), then `RevokeToken`.
/// A sign-in Steam no longer takes needs no revoking. Only the outcome's numbers are logged.
fn revoke(ep: &Endpoints, refresh: &str) -> bool {
    let Some(id) = rules::claims(refresh).and_then(|c| c.steam_id.parse::<u64>().ok()) else { return false };
    let minted = call(ep, "GenerateAccessTokenForApp", &rules::access_request(refresh, id, false), None);
    let Minted::Fresh { access_token, .. } = rules::minted(minted.status, minted.eresult, &minted.body) else {
        log::info!("steam sign-in revoke skipped: Steam no longer takes it or did not answer");
        return false;
    };
    let reply = call(ep, "RevokeToken", &rules::revoke_request(refresh), Some(&access_token));
    let done = ok_status(reply.status) && reply.eresult == Some(rules::ERESULT_OK);
    log::info!("steam sign-in revoke status={} eresult={:?}", reply.status, reply.eresult);
    done
}

#[cfg(not(test))]
fn revoke_later(token: String) {
    std::thread::spawn(move || revoke(&Endpoints::production(), &token));
}

/// Tests never reach Steam: the tokens a revoke was asked for are kept here instead.
#[cfg(test)]
static REVOKE_ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(test)]
fn revoke_later(token: String) {
    REVOKE_ASKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(token);
}

// ---- commands ----

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn note(app: &AppHandle, text: &str) {
    log::info!("steam qr: {text}");
    crate::login_log::append(&app.state::<AppState>().repo_root.join("logs"), STORE, &format!("qr: {text}"));
}

fn phase_word(view: &SteamQrView) -> &'static str {
    match view.phase {
        SteamQrPhase::Waiting => "waiting",
        SteamQrPhase::Scanned => "scanned",
        SteamQrPhase::Expired => "expired",
        SteamQrPhase::Done => "done",
        SteamQrPhase::Failed => "failed",
    }
}

/// Starts a QR sign-in (and drops any other in flight). The view carries the code to scan.
#[tauri::command]
pub async fn steam_qr_start(app: AppHandle, wiping: State<'_, Wiping>) -> IpcResult<SteamQrView> {
    wiping.check()?;
    crate::steam_login_window::refuse_if_off(&app)?;
    let lang = crate::steam_login_window::app_lang(&app);
    let view = tauri::async_runtime::spawn_blocking(move || start_if_shipped(&FLOWS, &Endpoints::production(), lang, now_ms())).await.map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))??;
    note(&app, &format!("started, {}", phase_word(&view)));
    Ok(view)
}

/// Asks Steam once whether the code was scanned and approved. On a yes the sign-in is saved and the account
/// linked before the view says done.
#[tauri::command]
pub async fn steam_qr_poll(app: AppHandle, wiping: State<'_, Wiping>) -> IpcResult<SteamQrView> {
    wiping.check()?;
    let lang = crate::steam_login_window::app_lang(&app);
    let polled = tauri::async_runtime::spawn_blocking(move || poll_if_shipped(&FLOWS, &Endpoints::production(), lang, now_ms())).await.map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))?;
    let view = match polled {
        Polled::View(view) => *view,
        Polled::Approved { refresh_token, steam_id } => {
            note(&app, "approved on the phone");
            save(&app, lang, refresh_token, steam_id).await
        }
    };
    if view.phase != SteamQrPhase::Waiting {
        note(&app, phase_word(&view));
    }
    Ok(view)
}

async fn save(app: &AppHandle, lang: Lang, refresh_token: String, steam_id: String) -> SteamQrView {
    let saved = crate::writer::run(app, "steam_qr_connect", move |app| {
        let state = app.state::<AppState>();
        let linked = state.open().and_then(|conn| crate::steam_setup::connect_session(&state.data_dir, &conn, &app.state::<Wiping>(), &steam_id, &refresh_token));
        if linked.is_err() {
            revoke_later(refresh_token);
        }
        linked
    })
    .await;
    match saved {
        Ok(()) => rules::ended_view(lang, SteamQrPhase::Done, Some(rules::connected_message(lang))),
        Err(e) => rules::ended_view(lang, SteamQrPhase::Failed, Some(moth_core::i18n::tr(lang, &e.message))),
    }
}

/// Drops the sign-in in flight; nothing is sent to Steam.
#[tauri::command(async)]
pub fn steam_qr_cancel() -> IpcResult<()> {
    cancel(&FLOWS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_posted_raw, Answer, Headers};
    use moth_core::steam_qr::wire;

    const ID: &str = "76561198000000000";
    const NOW: i64 = 1_800_000_000;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-steam-qr-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn proto(body: Vec<u8>, eresult: i32) -> (Answer, Headers) {
        (Answer::bytes(body, "application/octet-stream"), vec![("X-eresult", eresult.to_string())])
    }

    fn plain(answer: Answer) -> (Answer, Headers) {
        (answer, Headers::new())
    }

    /// The protobuf a request carried, read back from its form body.
    fn sent(head: &str) -> Vec<u8> {
        use base64::Engine;
        let body = head.split("\r\n\r\n").nth(1).unwrap_or_default();
        let value = body.strip_prefix("input_protobuf_encoded=").expect("the protobuf field");
        let decoded: String = tauri::Url::parse(&format!("http://x/?v={value}")).unwrap().query_pairs().next().unwrap().1.into_owned();
        base64::engine::general_purpose::STANDARD.decode(decoded).unwrap()
    }

    fn ep(stub: &crate::stub_http::Stub) -> Endpoints {
        Endpoints { api: stub.base.clone() }
    }

    #[test]
    fn a_scan_and_a_yes_on_the_phone_give_the_sign_in_and_the_code_rolls_on_the_way() {
        let refresh = wire::token(ID, NOW + 200 * 86_400);
        let polls = std::sync::Arc::new(AtomicU64::new(0));
        let seen = polls.clone();
        let token = refresh.clone();
        let stub = serve_posted_raw(move |target, head| {
            if target.contains("BeginAuthSessionViaQR") {
                let begin = sent(head);
                let device = moth_core::steam_qr::fields(&begin).unwrap();
                assert_eq!(device.len(), 1, "only the device details");
                return proto(wire::begin_reply(11, "https://s.team/q/1/111", b"\x07", 1.0), 1);
            }
            assert!(target.contains("PollAuthSessionStatus"), "{target}");
            let polled = sent(head);
            assert_eq!(moth_core::steam_qr::fields(&polled).unwrap()[1], (2, moth_core::steam_qr::Wire::Bytes(b"\x07")));
            match seen.fetch_add(1, Ordering::SeqCst) {
                0 => proto(wire::poll_reply(Some(12), Some("https://s.team/q/1/222"), None, None, false), 1),
                1 => proto(wire::poll_reply(None, None, None, None, true), 1),
                _ => proto(wire::poll_reply(None, None, Some(&token), Some("a.b.c"), true), 1),
            }
        });
        let flows = Flows::new();
        let first = start(&flows, &ep(&stub), Lang::English, 0);
        assert_eq!((first.phase, first.poll_ms), (SteamQrPhase::Waiting, 1000));
        let Polled::View(rolled) = poll(&flows, &ep(&stub), Lang::English, 1000) else { panic!("still waiting") };
        assert!(rolled.qr.is_some() && rolled.qr != first.qr, "a new challenge is a new picture");
        assert_eq!(flows.held().as_ref().unwrap().session.client_id, 12);
        let Polled::View(scanned) = poll(&flows, &ep(&stub), Lang::English, 2000) else { panic!("still waiting") };
        assert_eq!((scanned.phase, scanned.qr.is_none()), (SteamQrPhase::Scanned, true));
        assert_eq!(poll(&flows, &ep(&stub), Lang::English, 3000), Polled::Approved { refresh_token: refresh, steam_id: ID.into() });
        assert!(flows.held().is_none(), "the sign-in in flight is over");
        assert!(stub.heads().iter().all(|h| h.starts_with("POST ") && !h.contains("access_token=")));
        assert_eq!(polls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn an_expired_code_a_no_and_an_unreachable_steam_each_end_the_sign_in_with_their_own_words() {
        let flows = Flows::new();
        let expired = serve_posted_raw(|target, _| if target.contains("Begin") { proto(wire::begin_reply(1, "https://s.team/q/1/1", b"\x01", 5.0), 1) } else { proto(vec![], 9) });
        start(&flows, &ep(&expired), Lang::English, 0);
        let Polled::View(v) = poll(&flows, &ep(&expired), Lang::English, 10) else { panic!() };
        assert_eq!((v.phase, v.poll_ms), (SteamQrPhase::Expired, 0));
        assert_eq!(poll(&flows, &ep(&expired), Lang::English, 20), Polled::View(Box::new(rules::ended_view(Lang::English, SteamQrPhase::Expired, None))), "nothing in flight");

        start(&flows, &ep(&expired), Lang::English, 0);
        let Polled::View(late) = poll(&flows, &ep(&expired), Lang::English, rules::QR_LIFETIME_MS) else { panic!() };
        assert_eq!(late.phase, SteamQrPhase::Expired, "an old code is not polled");

        let no = serve_posted_raw(|target, _| if target.contains("Begin") { proto(wire::begin_reply(1, "https://s.team/q/1/1", b"\x01", 5.0), 1) } else { proto(vec![], 15) });
        start(&flows, &ep(&no), Lang::English, 0);
        let Polled::View(v) = poll(&flows, &ep(&no), Lang::English, 10) else { panic!() };
        assert_eq!((v.phase, v.message.as_deref()), (SteamQrPhase::Failed, Some("Steam didn't sign you in. Try again.")));

        let down = serve_posted_raw(|_, _| plain(Answer::status(503)));
        let v = start(&flows, &ep(&down), Lang::English, 0);
        assert_eq!((v.phase, v.message.as_deref()), (SteamQrPhase::Failed, Some("Can't reach Steam.")));
        let refused = serve_posted_raw(|_, _| proto(vec![], 2));
        assert_eq!(start(&flows, &ep(&refused), Lang::English, 0).message.as_deref(), Some("Steam didn't sign you in. Try again."));
        let redirect = serve_posted_raw(|_, _| plain(Answer::redirect("https://example.com/")));
        assert_eq!(start(&flows, &ep(&redirect), Lang::English, 0).phase, SteamQrPhase::Failed, "a redirect is never followed");
        assert!(!allowed("http://api.steampowered.com/x") && Endpoints::production().api.starts_with("https://"));
        assert!(!allowed(&format!("{}/IAuthenticationService/BeginAuthSessionViaQR/v1/", Endpoints::production().api)), "a test never reaches Steam itself");    }

    #[test]
    fn a_yes_that_arrives_after_cancel_is_revoked_not_kept() {
        let refresh = wire::token(ID, NOW + 86_400);
        let token = refresh.clone();
        let flows = std::sync::Arc::new(Flows::new());
        let during = flows.clone();
        let stub = serve_posted_raw(move |target, _| {
            if target.contains("Begin") {
                return proto(wire::begin_reply(1, "https://s.team/q/1/1", b"\x01", 5.0), 1);
            }
            cancel(&during);
            proto(wire::poll_reply(None, None, Some(&token), None, true), 1)
        });
        start(&flows, &ep(&stub), Lang::English, 0);
        let Polled::View(v) = poll(&flows, &ep(&stub), Lang::English, 10) else { panic!("a cancelled sign-in is not kept") };
        assert_eq!(v.phase, SteamQrPhase::Expired);
        assert!(REVOKE_ASKED.lock().unwrap().contains(&refresh));
    }

    #[test]
    fn a_sync_mints_an_access_token_keeps_it_and_takes_a_renewed_sign_in() {
        let d = dir("access");
        let old = wire::token(ID, NOW + 10 * 86_400);
        let renewed = wire::token(ID, NOW + 200 * 86_400);
        let access = wire::token(ID, NOW + 3600);
        save_session(&d, &old).unwrap();
        let (a, r) = (access.clone(), renewed.clone());
        let stub = serve_posted_raw(move |target, _| {
            assert!(target.contains("GenerateAccessTokenForApp"));
            proto(wire::access_reply(&a, Some(&r)), 1)
        });
        assert_eq!(access_signed_in(&ep(&stub), &d, NOW), Access::Token(access.clone()));
        let request = sent(&stub.heads()[0]);
        let asked = moth_core::steam_qr::fields(&request).unwrap();
        assert_eq!(asked[1], (2, moth_core::steam_qr::Wire::Fixed64(76_561_198_000_000_000)));
        assert_eq!(asked[2], (3, moth_core::steam_qr::Wire::Varint(1)), "ten days left: ask for a renewed sign-in");
        assert_eq!(crate::secrets::load_text(&session_path(&d)).as_deref(), Some(renewed.as_str()));
        assert_eq!(access_signed_in(&ep(&stub), &d, NOW + 60), Access::Token(access), "the access token is kept while fresh");
        assert_eq!(stub.requests().len(), 1);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_sign_in_steam_no_longer_takes_reads_as_expired_and_a_silent_steam_does_not() {
        let d = dir("gone");
        assert_eq!(access_signed_in(&Endpoints { api: "http://127.0.0.1:1".into() }, &d, NOW), Access::None, "nothing saved, nothing asked");
        save_session(&d, &wire::token(ID, NOW + 86_400)).unwrap();
        let gone = serve_posted_raw(|_, _| proto(vec![], 26));
        assert_eq!(access_signed_in(&ep(&gone), &d, NOW), Access::Expired);
        let down = serve_posted_raw(|_, _| plain(Answer::status(502)));
        assert_eq!(access_signed_in(&ep(&down), &d, NOW), Access::Unavailable(UNANSWERED.into()));
        assert!(crate::secrets::exists(&session_path(&d)), "the sign-in stays until the person signs in again or disconnects");
        save_session(&d, &wire::token(ID, NOW - 1)).unwrap();
        assert_eq!(access_signed_in(&ep(&down), &d, NOW), Access::Expired, "an expired sign-in is not sent");
        assert_eq!(gone.requests().len() + down.requests().len(), 2);
        assert!(moth_core::connector_state::derive(&moth_core::connector_state::StateIn { connected: true, last_error: Some(EXPIRED.into()), ..Default::default() }) == moth_core::connector_state::ConnectorState::LoginExpired);
        assert!(moth_core::connector_state::derive(&moth_core::connector_state::StateIn { connected: true, last_error: Some(UNANSWERED.into()), ..Default::default() }) != moth_core::connector_state::ConnectorState::LoginExpired);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn forgetting_deletes_the_sign_in_and_asks_for_a_revoke_and_a_revoke_sends_the_token_to_revoke_token_only() {
        let d = dir("forget");
        let refresh = wire::token(ID, NOW + 86_400);
        save_session(&d, &refresh).unwrap();
        forget_with(&d, true).unwrap();
        assert!(!signed_in(&d) && !session_path(&d).exists());
        assert!(REVOKE_ASKED.lock().unwrap().contains(&refresh));
        forget_with(&d, true).unwrap();

        let access = wire::token(ID, NOW + 3600);
        let a = access.clone();
        let stub = serve_posted_raw(move |target, _| if target.contains("Generate") { proto(wire::access_reply(&a, None), 1) } else { proto(vec![], 1) });
        assert!(revoke(&ep(&stub), &refresh));
        let heads = stub.heads();
        assert!(heads[1].starts_with(&format!("POST /IAuthenticationService/RevokeToken/v1/?access_token={access}")));
        let revoked = sent(&heads[1]);
        assert_eq!(moth_core::steam_qr::fields(&revoked).unwrap(), vec![(1, moth_core::steam_qr::Wire::Bytes(refresh.as_bytes())), (2, moth_core::steam_qr::Wire::Varint(1))]);
        let gone = serve_posted_raw(|_, _| proto(vec![], 27));
        assert!(!revoke(&ep(&gone), &refresh));
        assert_eq!(gone.requests().len(), 1, "no access token, no revoke call");
        std::fs::remove_dir_all(&d).ok();
    }

    /// A stub that answers every Steam call as a yes; the tests below check it is never asked anything.
    fn willing() -> crate::stub_http::Stub {
        serve_posted_raw(|target, _| {
            if target.contains("Begin") {
                return proto(wire::begin_reply(1, "https://s.team/q/1/1", b"\x01", 1.0), 1);
            }
            let token = wire::token(ID, NOW + 3600);
            proto(wire::access_reply(&token, None), 1)
        })
    }

    #[test]
    fn with_the_qr_sign_in_off_start_refuses_and_poll_has_nothing_to_poll_without_a_call() {
        const { assert!(!rules::STEAM_QR_SHIPPED) };
        let stub = willing();
        let flows = Flows::new();
        let refused = start_if_shipped(&flows, &ep(&stub), Lang::English, 0).unwrap_err();
        assert_eq!(refused, "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.");
        assert!(flows.held().is_none());
        start(&flows, &ep(&stub), Lang::English, 0);
        assert!(flows.held().is_some(), "a sign-in in flight from before");
        let asked = stub.requests().len();
        let Polled::View(v) = poll_if_shipped(&flows, &ep(&stub), Lang::English, 10) else { panic!("nothing is approved") };
        assert_eq!((v.phase, v.poll_ms, v.qr.is_none()), (SteamQrPhase::Expired, 0, true));
        assert!(flows.held().is_none(), "it is dropped, not polled");
        assert_eq!(stub.requests().len(), asked, "the poll asked Steam nothing");
        let fresh = willing();
        start_if_shipped(&flows, &ep(&fresh), Lang::English, 0).unwrap_err();
        poll_if_shipped(&flows, &ep(&fresh), Lang::English, 0);
        assert!(fresh.requests().is_empty(), "no call at all");
    }

    #[test]
    fn with_the_qr_sign_in_off_a_sync_deletes_a_saved_sign_in_without_minting_or_revoking() {
        let d = dir("off-sync");
        let refresh = wire::token(ID, NOW + 86_400 + 11);
        save_session(&d, &refresh).unwrap();
        let minting = willing();
        assert!(matches!(access_signed_in(&ep(&minting), &d, NOW), Access::Token(_)), "an access token from before, cached");
        let stub = willing();
        assert_eq!(access_for_sync(&ep(&stub), &d, NOW), Access::None);
        assert!(stub.requests().is_empty(), "GenerateAccessTokenForApp is not asked");
        assert!(!crate::secrets::exists(&session_path(&d)) && !session_path(&d).exists(), "the saved sign-in is deleted");
        assert!(cache().as_ref().is_none_or(|c| c.data_dir != d), "and the cached access token dropped");
        assert!(!REVOKE_ASKED.lock().unwrap().contains(&refresh), "no revoke");
        assert_eq!(access_for_sync(&ep(&stub), &d, NOW), Access::None, "nothing saved, nothing to do");
        assert!(stub.requests().is_empty() && !signed_in(&d));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn with_the_qr_sign_in_off_disconnect_deletes_the_sign_in_and_asks_steam_nothing() {
        let d = dir("off-forget");
        let refresh = wire::token(ID, NOW + 86_400 + 12);
        save_session(&d, &refresh).unwrap();
        forget(&d).unwrap();
        assert!(!session_path(&d).exists() && !crate::secrets::exists(&session_path(&d)));
        assert!(!REVOKE_ASKED.lock().unwrap().contains(&refresh), "no revoke, so no access token minted for one");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn with_the_qr_sign_in_off_the_failures_it_left_read_as_nothing() {
        assert!(leftover_failure(EXPIRED) && leftover_failure(&moth_core::sync::short_reason(UNANSWERED)));
        assert!(!leftover_failure("offline") && !leftover_failure("Steam didn't accept this key. Copy the whole key and paste it again."));
    }

    #[test]
    fn the_sign_in_is_kept_in_the_keychain_list_that_delete_all_clears() {
        assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&FIELD));
    }
}
