//! Steam sign-in by QR code (Nenad 2026-11-20): the login the Steam client and phone app use,
//! `IAuthenticationService` on api.steampowered.com. Moth shows the challenge as a QR code, the
//! person scans it with the Steam app and approves, and Moth keeps the refresh token (in the secret
//! store, never anywhere else) to mint short-lived access tokens for reading the library and the
//! wishlist. No password is ever typed into Moth, so there is no `BeginAuthSessionViaCredentials`.
//!
//! Plain data in, plain data out: the few protobuf fields these calls use (encoded and decoded by
//! hand, no protobuf crate), the classification of each answer, the token-expiry rules (the clock is
//! an argument), the QR session's state and the words and picture the page shows. The network and
//! the keychain are `src-tauri/src/steam_qr.rs`. See src-tauri/README.md "Steam sign-in by QR".

use base64::{engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};

/// Whether this build signs in to Steam by QR code at all. Off since 2026-11-25 (src-tauri/README.md
/// "Steam sign-in by QR"): no challenge, no poll, no token minted or revoked, and a saved sign-in is deleted locally.
pub const STEAM_QR_SHIPPED: bool = false;

/// Why Moth does not sign in to Steam: the Steam connect dialog's warning, and the refusal of a QR sign-in.
pub const NO_SIGN_IN: &str = "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.";

pub fn no_sign_in_message(lang: Lang) -> String {
    tr(lang, NO_SIGN_IN)
}

/// The warning the Steam connect dialog and first run show while the QR sign-in is off.
pub fn connect_warning(lang: Lang) -> Option<String> {
    (!STEAM_QR_SHIPPED).then(|| no_sign_in_message(lang))
}

/// The name the Steam app's "Authorized devices" list shows for this sign-in.
pub const DEVICE_NAME: &str = "Moth";
/// `EAuthTokenPlatformType::MobileApp`. Steam only mints access tokens over the Web API for this
/// platform type (`GenerateAccessTokenForApp` answers AccessDenied for WebBrowser tokens).
pub const PLATFORM_MOBILE_APP: u64 = 3;
/// `EAuthTokenRevokeAction::Permanent`.
pub const REVOKE_PERMANENT: u64 = 1;
pub const SERVICE: &str = "IAuthenticationService";
/// The Web API field every request's protobuf goes in, base64 encoded.
pub const FORM_FIELD: &str = "input_protobuf_encoded";
/// The response header that carries Steam's `EResult`.
pub const ERESULT_HEADER: &str = "x-eresult";

/// A QR code that has not been approved by then is replaced by "Code expired" and a New code button,
/// so a dialog left open does not poll forever.
pub const QR_LIFETIME_MS: i64 = 5 * 60 * 1000;
/// Unreadable or failed polls in a row before the sign-in gives up.
pub const MAX_MISSES: u32 = 4;
const MIN_POLL_MS: u32 = 1000;
const MAX_POLL_MS: u32 = 15_000;
const DEFAULT_POLL_MS: u32 = 5000;
/// A cached access token is used only while it has this long left.
pub const ACCESS_MARGIN_SECS: i64 = 5 * 60;
/// Inside this window before the refresh token runs out, Moth asks Steam for a new one.
pub const RENEW_WITHIN_SECS: i64 = 30 * 86_400;
/// No challenge address is longer than this; anything longer is not drawn.
const MAX_CHALLENGE_LEN: usize = 512;

// EResult values these calls answer with.
pub const ERESULT_OK: i32 = 1;
const ERESULT_INVALID_PASSWORD: i32 = 5;
const ERESULT_INVALID_PARAM: i32 = 8;
const ERESULT_FILE_NOT_FOUND: i32 = 9;
const ERESULT_ACCESS_DENIED: i32 = 15;
const ERESULT_REVOKED: i32 = 26;
const ERESULT_EXPIRED: i32 = 27;

// ---- protobuf, by hand ----

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_key(out: &mut Vec<u8>, field: u32, wire: u8) {
    put_varint(out, (u64::from(field) << 3) | u64::from(wire));
}

fn put_uint(out: &mut Vec<u8>, field: u32, v: u64) {
    put_key(out, field, 0);
    put_varint(out, v);
}

fn put_bytes(out: &mut Vec<u8>, field: u32, b: &[u8]) {
    put_key(out, field, 2);
    put_varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

fn put_fixed64(out: &mut Vec<u8>, field: u32, v: u64) {
    put_key(out, field, 1);
    out.extend_from_slice(&v.to_le_bytes());
}

/// One field of a decoded message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wire<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

fn take_varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (&byte, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if b.len() < n {
        return None;
    }
    let (head, rest) = b.split_at(n);
    *b = rest;
    Some(head)
}

/// Every field of a protobuf message, in order; none for anything malformed (groups included).
pub fn fields(mut b: &[u8]) -> Option<Vec<(u32, Wire<'_>)>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let key = take_varint(&mut b)?;
        let field = u32::try_from(key >> 3).ok().filter(|f| *f > 0)?;
        let wire = match key & 7 {
            0 => Wire::Varint(take_varint(&mut b)?),
            1 => Wire::Fixed64(u64::from_le_bytes(take(&mut b, 8)?.try_into().ok()?)),
            2 => {
                let len = usize::try_from(take_varint(&mut b)?).ok()?;
                Wire::Bytes(take(&mut b, len)?)
            }
            5 => Wire::Fixed32(u32::from_le_bytes(take(&mut b, 4)?.try_into().ok()?)),
            _ => return None,
        };
        out.push((field, wire));
    }
    Some(out)
}

struct Message<'a>(Vec<(u32, Wire<'a>)>);

impl<'a> Message<'a> {
    fn parse(b: &'a [u8]) -> Option<Self> {
        fields(b).map(Message)
    }

    /// The last value of a field, as protobuf reads a repeated scalar.
    fn last(&self, field: u32) -> Option<Wire<'a>> {
        self.0.iter().rev().find(|(f, _)| *f == field).map(|(_, w)| *w)
    }

    fn uint(&self, field: u32) -> Option<u64> {
        match self.last(field)? {
            Wire::Varint(v) | Wire::Fixed64(v) => Some(v),
            _ => None,
        }
    }

    fn bytes(&self, field: u32) -> Option<&'a [u8]> {
        match self.last(field)? {
            Wire::Bytes(b) => Some(b),
            _ => None,
        }
    }

    fn text(&self, field: u32) -> Option<String> {
        self.bytes(field).and_then(|b| std::str::from_utf8(b).ok()).filter(|s| !s.is_empty()).map(String::from)
    }

    fn float(&self, field: u32) -> Option<f32> {
        match self.last(field)? {
            Wire::Fixed32(v) => Some(f32::from_bits(v)),
            _ => None,
        }
    }
}

/// The form value a request's protobuf travels in.
pub fn form_value(message: &[u8]) -> String {
    STANDARD.encode(message)
}

// ---- requests ----

/// `BeginAuthSessionViaQR`: the device Moth names itself as. Only the device details are sent, as the
/// Steam app's own login library does; Steam takes the platform from them.
pub fn begin_request() -> Vec<u8> {
    let mut device = Vec::new();
    put_bytes(&mut device, 1, DEVICE_NAME.as_bytes());
    put_uint(&mut device, 2, PLATFORM_MOBILE_APP);
    let mut out = Vec::new();
    put_bytes(&mut out, 3, &device);
    out
}

/// `PollAuthSessionStatus`.
pub fn poll_request(client_id: u64, request_id: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_uint(&mut out, 1, client_id);
    put_bytes(&mut out, 2, request_id);
    out
}

/// `GenerateAccessTokenForApp`; `renew` asks for a new refresh token as well (`ETokenRenewalType::Allow`).
pub fn access_request(refresh_token: &str, steam_id: u64, renew: bool) -> Vec<u8> {
    let mut out = Vec::new();
    put_bytes(&mut out, 1, refresh_token.as_bytes());
    put_fixed64(&mut out, 2, steam_id);
    put_uint(&mut out, 3, u64::from(renew));
    out
}

/// `RevokeToken`: the refresh token itself, revoked for good. (`RevokeRefreshToken` needs the token's
/// id and a signature only the account's authenticator can make.)
pub fn revoke_request(refresh_token: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_bytes(&mut out, 1, refresh_token.as_bytes());
    put_uint(&mut out, 2, REVOKE_PERMANENT);
    out
}

// ---- answers ----

/// What `BeginAuthSessionViaQR` gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Begun {
    pub client_id: u64,
    pub challenge_url: String,
    pub request_id: Vec<u8>,
    pub poll_ms: u32,
}

fn poll_ms(interval_secs: Option<f32>) -> u32 {
    match interval_secs {
        Some(s) if s.is_finite() && s > 0.0 => ((s * 1000.0) as u32).clamp(MIN_POLL_MS, MAX_POLL_MS),
        _ => DEFAULT_POLL_MS,
    }
}

fn challenge(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://") && u.len() <= MAX_CHALLENGE_LEN && !u.contains(char::is_whitespace))
}

/// The start of a QR sign-in, or none when Steam said no or sent something Moth cannot use.
pub fn parse_begin(eresult: Option<i32>, body: &[u8]) -> Option<Begun> {
    if eresult != Some(ERESULT_OK) {
        return None;
    }
    let m = Message::parse(body)?;
    Some(Begun {
        client_id: m.uint(1).filter(|id| *id != 0)?,
        challenge_url: challenge(m.text(2))?,
        request_id: m.bytes(3).filter(|r| !r.is_empty())?.to_vec(),
        poll_ms: poll_ms(m.float(4)),
    })
}

/// What one `PollAuthSessionStatus` call means.
#[derive(Debug, Clone, PartialEq)]
pub enum PollAnswer {
    /// Not approved yet. A new challenge replaces the QR code; `scanned` once the phone has opened it.
    Pending { new_client_id: Option<u64>, new_challenge_url: Option<String>, scanned: bool },
    Approved { refresh_token: String, access_token: Option<String>, account_name: Option<String> },
    /// The challenge is gone: a new code is needed.
    Expired,
    /// Steam said no.
    Refused,
    /// No answer Moth can use (network, a 5xx, a 429): try again at the next poll.
    Unavailable,
}

/// Reads one poll. `status` is the HTTP status (0 when nothing came back).
pub fn poll_answer(status: u16, eresult: Option<i32>, body: &[u8]) -> PollAnswer {
    if !(200..300).contains(&status) {
        return PollAnswer::Unavailable;
    }
    match eresult {
        Some(ERESULT_OK) => {}
        Some(ERESULT_FILE_NOT_FOUND | ERESULT_EXPIRED) => return PollAnswer::Expired,
        Some(ERESULT_ACCESS_DENIED | ERESULT_REVOKED | ERESULT_INVALID_PASSWORD) => return PollAnswer::Refused,
        _ => return PollAnswer::Unavailable,
    }
    let Some(m) = Message::parse(body) else { return PollAnswer::Unavailable };
    if let Some(refresh_token) = m.text(3) {
        return PollAnswer::Approved { refresh_token, access_token: m.text(4), account_name: m.text(6) };
    }
    PollAnswer::Pending { new_client_id: m.uint(1).filter(|id| *id != 0), new_challenge_url: challenge(m.text(2)), scanned: m.uint(5).is_some_and(|v| v != 0) }
}

/// What `GenerateAccessTokenForApp` means for the saved sign-in.
#[derive(Debug, Clone, PartialEq)]
pub enum Minted {
    /// A new access token; `refresh_token` when Steam renewed the sign-in too (the old one stops working).
    Fresh { access_token: String, refresh_token: Option<String> },
    /// The sign-in is revoked, expired or refused: the person signs in again.
    Gone,
    /// No answer Moth can use; the sign-in stays and the next sync asks again.
    Unavailable,
}

pub fn minted(status: u16, eresult: Option<i32>, body: &[u8]) -> Minted {
    if status == 401 || status == 403 {
        return Minted::Gone;
    }
    if !(200..300).contains(&status) {
        return Minted::Unavailable;
    }
    match eresult {
        Some(ERESULT_OK) => {}
        Some(ERESULT_INVALID_PASSWORD | ERESULT_INVALID_PARAM | ERESULT_FILE_NOT_FOUND | ERESULT_ACCESS_DENIED | ERESULT_REVOKED | ERESULT_EXPIRED) => return Minted::Gone,
        _ => return Minted::Unavailable,
    }
    let Some(m) = Message::parse(body) else { return Minted::Unavailable };
    match m.text(1) {
        Some(access_token) if looks_like_jwt(&access_token) => Minted::Fresh { access_token, refresh_token: m.text(2).filter(|r| looks_like_jwt(r)) },
        _ => Minted::Unavailable,
    }
}

// ---- tokens ----

/// The claims Moth reads from a Steam token. The signature is not checked: these only decide when
/// to ask Steam again, and Steam checks every token it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    /// The SteamID the token belongs to.
    pub steam_id: String,
    /// Seconds since 1970 when the token runs out.
    pub expires: i64,
}

fn looks_like_jwt(token: &str) -> bool {
    token.split('.').count() == 3 && token.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'='))
}

pub fn claims(token: &str) -> Option<Claims> {
    if !looks_like_jwt(token) {
        return None;
    }
    let payload = token.split('.').nth(1)?.trim_end_matches('=');
    let json: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    let steam_id = json.get("sub")?.as_str()?.to_string();
    let expires = json.get("exp")?.as_i64()?;
    crate::steam_public::is_steam_id(&steam_id).then_some(Claims { steam_id, expires })
}

/// The saved sign-in can still mint access tokens.
pub fn usable(c: &Claims, now_secs: i64) -> bool {
    c.expires > now_secs
}

/// A cached access token is still good for a sync.
pub fn access_fresh(c: &Claims, now_secs: i64) -> bool {
    c.expires - ACCESS_MARGIN_SECS > now_secs
}

/// The refresh token runs out within `RENEW_WITHIN_SECS`: ask Steam for a new one with the next access token.
pub fn renew_now(c: &Claims, now_secs: i64) -> bool {
    c.expires - now_secs < RENEW_WITHIN_SECS
}

/// A Steam credential is a Web API key (32 hex characters) or a sign-in's access token (a JWT); the Web
/// API takes the first as `key` and the second as `access_token`, everything else being the same.
pub fn credential_param(credential: &str) -> &'static str {
    if looks_like_jwt(credential) { "access_token" } else { "key" }
}

// ---- the QR session ----

/// A QR sign-in in progress. It lives in memory only; nothing of it reaches the page but the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct QrSession {
    pub client_id: u64,
    pub request_id: Vec<u8>,
    pub challenge_url: String,
    pub poll_ms: u32,
    pub started_ms: i64,
    pub scanned: bool,
    pub misses: u32,
}

/// What the session does after a poll.
#[derive(Debug, Clone, PartialEq)]
pub enum QrStep {
    /// Keep polling (the code or the phase may have changed).
    Wait,
    Approved { refresh_token: String, steam_id: String },
    Expired,
    /// Steam said no, sent a sign-in Moth cannot use, or stopped answering.
    Refused,
    Unreachable,
}

impl QrSession {
    pub fn begin(b: Begun, now_ms: i64) -> QrSession {
        QrSession { client_id: b.client_id, request_id: b.request_id, challenge_url: b.challenge_url, poll_ms: b.poll_ms, started_ms: now_ms, scanned: false, misses: 0 }
    }

    pub fn timed_out(&self, now_ms: i64) -> bool {
        now_ms - self.started_ms >= QR_LIFETIME_MS
    }

    pub fn apply(&mut self, answer: PollAnswer, now_ms: i64) -> QrStep {
        match answer {
            PollAnswer::Approved { refresh_token, .. } => match claims(&refresh_token) {
                Some(c) => QrStep::Approved { refresh_token, steam_id: c.steam_id },
                None => QrStep::Refused,
            },
            PollAnswer::Expired => QrStep::Expired,
            PollAnswer::Refused => QrStep::Refused,
            PollAnswer::Unavailable => {
                self.misses += 1;
                if self.misses >= MAX_MISSES {
                    QrStep::Unreachable
                } else if self.timed_out(now_ms) {
                    QrStep::Expired
                } else {
                    QrStep::Wait
                }
            }
            PollAnswer::Pending { new_client_id, new_challenge_url, scanned } => {
                self.misses = 0;
                if let Some(id) = new_client_id {
                    self.client_id = id;
                }
                if let Some(url) = new_challenge_url {
                    self.challenge_url = url;
                }
                self.scanned |= scanned;
                if self.timed_out(now_ms) { QrStep::Expired } else { QrStep::Wait }
            }
        }
    }

    pub fn phase(&self) -> SteamQrPhase {
        if self.scanned { SteamQrPhase::Scanned } else { SteamQrPhase::Waiting }
    }
}

// ---- what the page shows ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SteamQrPhase {
    /// The code is up; poll again after `poll_ms`.
    Waiting,
    /// The phone opened the code; the person confirms there. Still polling.
    Scanned,
    /// The code ran out: New code starts another.
    Expired,
    /// Steam is connected; `message` is the toast.
    Done,
    /// `message` says why; Try again starts another.
    Failed,
}

/// A QR code as one SVG path: dark modules on a `size` x `size` grid that already has the quiet zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct QrPicture {
    pub size: u32,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamQrCopy {
    /// "Scan with the Steam app": the heading, and the picture's label.
    pub title: String,
    pub hint: String,
    pub scanned: String,
    pub expired: String,
    /// New code.
    pub refresh: String,
    pub try_again: String,
    pub other_ways: String,
    pub use_window: String,
    /// While the Steam window (the other way) is open.
    pub window_waiting: String,
    pub use_name: String,
    pub use_key: String,
    pub cancel: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamQrView {
    pub phase: SteamQrPhase,
    /// The code to scan, while waiting.
    pub qr: Option<QrPicture>,
    /// Poll again after this long; 0 means stop.
    pub poll_ms: u32,
    /// The toast when done, the reason when failed.
    pub message: Option<String>,
    pub copy: SteamQrCopy,
}

/// Modules of white around the code, as the QR standard asks.
const QUIET_ZONE: usize = 4;

/// The challenge drawn as a QR code, locally (no QR service is asked). One path, runs of dark modules
/// merged into rectangles.
pub fn qr_picture(text: &str) -> Option<QrPicture> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut path = String::new();
    for y in 0..width {
        let mut x = 0;
        while x < width {
            if colors[y * width + x] != qrcode::Color::Dark {
                x += 1;
                continue;
            }
            let start = x;
            while x < width && colors[y * width + x] == qrcode::Color::Dark {
                x += 1;
            }
            path.push_str(&format!("M{} {}h{}v1h-{}z", start + QUIET_ZONE, y + QUIET_ZONE, x - start, x - start));
        }
    }
    Some(QrPicture { size: u32::try_from(width + 2 * QUIET_ZONE).ok()?, path })
}

pub fn copy(lang: Lang) -> SteamQrCopy {
    SteamQrCopy {
        title: tr(lang, "Scan with the Steam app"),
        hint: tr(lang, "In the Steam app, open Steam Guard and scan this code."),
        scanned: tr(lang, "Confirm on your phone."),
        expired: tr(lang, "Code expired."),
        refresh: tr(lang, "New code"),
        try_again: tr(lang, "Try again"),
        other_ways: tr(lang, "Other ways"),
        use_window: tr(lang, "Use the Steam window instead"),
        window_waiting: tr(lang, "Waiting for the Steam window"),
        use_name: tr(lang, "Use a profile name instead"),
        use_key: tr(lang, "Use a key instead"),
        cancel: tr(lang, "Cancel"),
    }
}

pub fn refused_message(lang: Lang) -> String {
    tr(lang, "Steam didn't sign you in. Try again.")
}

pub fn unreachable_message(lang: Lang) -> String {
    tr(lang, "Can't reach Steam.")
}

pub fn connected_message(lang: Lang) -> String {
    tr_with(lang, "{} connected.", &["Steam"])
}

/// The view for a live session (waiting or scanned).
pub fn session_view(lang: Lang, s: &QrSession) -> SteamQrView {
    let phase = s.phase();
    let qr = if phase == SteamQrPhase::Waiting { qr_picture(&s.challenge_url) } else { None };
    SteamQrView { phase, qr, poll_ms: s.poll_ms, message: None, copy: copy(lang) }
}

/// The view once the session is over: expired, done or failed.
pub fn ended_view(lang: Lang, phase: SteamQrPhase, message: Option<String>) -> SteamQrView {
    SteamQrView { phase, qr: None, poll_ms: 0, message, copy: copy(lang) }
}

/// The view after a step: the session's own view while waiting, otherwise the ending it reached.
pub fn step_view(lang: Lang, s: &QrSession, step: &QrStep) -> SteamQrView {
    match step {
        QrStep::Wait => session_view(lang, s),
        QrStep::Approved { .. } => ended_view(lang, SteamQrPhase::Done, Some(connected_message(lang))),
        QrStep::Expired => ended_view(lang, SteamQrPhase::Expired, None),
        QrStep::Refused => ended_view(lang, SteamQrPhase::Failed, Some(refused_message(lang))),
        QrStep::Unreachable => ended_view(lang, SteamQrPhase::Failed, Some(unreachable_message(lang))),
    }
}

/// Answers shaped like Steam's, for the tests here and src-tauri's stub servers.
#[doc(hidden)]
pub mod wire {
    use super::*;

    pub fn begin_reply(client_id: u64, url: &str, request_id: &[u8], interval_secs: f32) -> Vec<u8> {
        let mut out = Vec::new();
        put_uint(&mut out, 1, client_id);
        put_bytes(&mut out, 2, url.as_bytes());
        put_bytes(&mut out, 3, request_id);
        put_key(&mut out, 4, 5);
        out.extend_from_slice(&interval_secs.to_bits().to_le_bytes());
        out
    }

    pub fn poll_reply(new_client_id: Option<u64>, new_url: Option<&str>, refresh: Option<&str>, access: Option<&str>, scanned: bool) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(id) = new_client_id {
            put_uint(&mut out, 1, id);
        }
        if let Some(url) = new_url {
            put_bytes(&mut out, 2, url.as_bytes());
        }
        if let Some(r) = refresh {
            put_bytes(&mut out, 3, r.as_bytes());
        }
        if let Some(a) = access {
            put_bytes(&mut out, 4, a.as_bytes());
        }
        if scanned {
            put_uint(&mut out, 5, 1);
        }
        out
    }

    pub fn access_reply(access: &str, refresh: Option<&str>) -> Vec<u8> {
        let mut out = Vec::new();
        put_bytes(&mut out, 1, access.as_bytes());
        if let Some(r) = refresh {
            put_bytes(&mut out, 2, r.as_bytes());
        }
        out
    }

    /// A token shaped like Steam's (header, claims, signature), for tests.
    pub fn token(steam_id: &str, expires: i64) -> String {
        let head = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"EdDSA"}"#);
        let body = URL_SAFE_NO_PAD.encode(format!(r#"{{"iss":"steam","sub":"{steam_id}","aud":["web","mobile"],"exp":{expires}}}"#));
        format!("{head}.{body}.c2lnbmF0dXJl")
    }
}

#[cfg(test)]
mod tests {
    use super::wire::*;
    use super::*;

    const ID: &str = "76561198000000000";
    const NOW: i64 = 1_800_000_000;

    #[test]
    fn requests_carry_exactly_the_fields_steam_reads() {
        let begin = begin_request();
        let outer = fields(&begin).unwrap();
        assert_eq!(outer.len(), 1);
        let Wire::Bytes(device) = outer[0].1 else { panic!("device details") };
        assert_eq!(outer[0].0, 3);
        assert_eq!(fields(device).unwrap(), vec![(1, Wire::Bytes(b"Moth")), (2, Wire::Varint(3))]);

        let poll = poll_request(300, b"\x01\x02");
        assert_eq!(fields(&poll).unwrap(), vec![(1, Wire::Varint(300)), (2, Wire::Bytes(b"\x01\x02"))]);

        let access = access_request("r.t.s", 76_561_198_000_000_000, true);
        assert_eq!(fields(&access).unwrap(), vec![(1, Wire::Bytes(b"r.t.s")), (2, Wire::Fixed64(76_561_198_000_000_000)), (3, Wire::Varint(1))]);
        assert_eq!(fields(&access_request("r.t.s", 1, false)).unwrap()[2], (3, Wire::Varint(0)));

        assert_eq!(fields(&revoke_request("r.t.s")).unwrap(), vec![(1, Wire::Bytes(b"r.t.s")), (2, Wire::Varint(1))]);
        assert_eq!(form_value(&[0x08, 0x96, 0x01]), "CJYB");
    }

    #[test]
    fn a_varint_over_ten_bytes_a_short_field_and_a_group_are_refused() {
        assert_eq!(fields(&[0x08, 0x96, 0x01]).unwrap(), vec![(1, Wire::Varint(150))]);
        assert!(fields(&[0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]).is_none());
        assert!(fields(&[0x12, 0x05, b'a']).is_none());
        assert!(fields(&[0x0b]).is_none());
        assert!(fields(&[0x00, 0x01]).is_none(), "field 0 does not exist");
        assert_eq!(fields(&[]).unwrap(), vec![]);
    }

    #[test]
    fn a_begun_session_needs_ok_an_id_an_https_challenge_and_a_request_id() {
        let body = begin_reply(42, "https://s.team/q/1/2304977434563473011", b"\x09\x08", 5.0);
        let b = parse_begin(Some(ERESULT_OK), &body).unwrap();
        assert_eq!((b.client_id, b.challenge_url.as_str(), b.request_id.as_slice(), b.poll_ms), (42, "https://s.team/q/1/2304977434563473011", &b"\x09\x08"[..], 5000));
        assert!(parse_begin(Some(2), &body).is_none());
        assert!(parse_begin(None, &body).is_none());
        assert!(parse_begin(Some(ERESULT_OK), &begin_reply(42, "http://s.team/q/1/2", b"\x09", 5.0)).is_none());
        assert!(parse_begin(Some(ERESULT_OK), &begin_reply(0, "https://s.team/q/1/2", b"\x09", 5.0)).is_none());
        assert!(parse_begin(Some(ERESULT_OK), &begin_reply(42, "https://s.team/q/1/2", b"", 5.0)).is_none());
        assert_eq!(parse_begin(Some(ERESULT_OK), &begin_reply(42, "https://s.team/q/1/2", b"\x09", 0.1)).unwrap().poll_ms, 1000);
        assert_eq!(parse_begin(Some(ERESULT_OK), &begin_reply(42, "https://s.team/q/1/2", b"\x09", 600.0)).unwrap().poll_ms, 15_000);
        assert_eq!(parse_begin(Some(ERESULT_OK), &begin_reply(42, "https://s.team/q/1/2", b"\x09", f32::NAN)).unwrap().poll_ms, 5000);
        assert!(parse_begin(Some(ERESULT_OK), b"\xff").is_none());
    }

    #[test]
    fn each_poll_answer_is_read_by_its_status_its_eresult_and_its_fields() {
        let refresh = token(ID, NOW + 100);
        assert_eq!(poll_answer(200, Some(1), &[]), PollAnswer::Pending { new_client_id: None, new_challenge_url: None, scanned: false });
        assert_eq!(
            poll_answer(200, Some(1), &wire::poll_reply(Some(7), Some("https://s.team/q/1/9"), None, None, true)),
            PollAnswer::Pending { new_client_id: Some(7), new_challenge_url: Some("https://s.team/q/1/9".into()), scanned: true }
        );
        assert_eq!(
            poll_answer(200, Some(1), &wire::poll_reply(None, None, Some(&refresh), Some("a.b.c"), true)),
            PollAnswer::Approved { refresh_token: refresh.clone(), access_token: Some("a.b.c".into()), account_name: None }
        );
        assert_eq!(poll_answer(200, Some(9), &[]), PollAnswer::Expired);
        assert_eq!(poll_answer(200, Some(27), &[]), PollAnswer::Expired);
        assert_eq!(poll_answer(200, Some(15), &[]), PollAnswer::Refused);
        assert_eq!(poll_answer(200, Some(2), &[]), PollAnswer::Unavailable);
        assert_eq!(poll_answer(200, None, &[]), PollAnswer::Unavailable);
        assert_eq!(poll_answer(429, Some(1), &[]), PollAnswer::Unavailable);
        assert_eq!(poll_answer(0, None, &[]), PollAnswer::Unavailable);
        assert_eq!(poll_answer(200, Some(1), b"\xff"), PollAnswer::Unavailable);
    }

    #[test]
    fn minting_tells_a_gone_sign_in_from_a_steam_that_could_not_answer() {
        let access = token(ID, NOW + 3600);
        let renewed = token(ID, NOW + 200 * 86_400);
        assert_eq!(minted(200, Some(1), &access_reply(&access, None)), Minted::Fresh { access_token: access.clone(), refresh_token: None });
        assert_eq!(minted(200, Some(1), &access_reply(&access, Some(&renewed))), Minted::Fresh { access_token: access.clone(), refresh_token: Some(renewed) });
        assert_eq!(minted(200, Some(1), &access_reply(&access, Some("not a token"))), Minted::Fresh { access_token: access.clone(), refresh_token: None });
        for gone in [15, 26, 27, 8, 5, 9] {
            assert_eq!(minted(200, Some(gone), &[]), Minted::Gone, "{gone}");
        }
        assert_eq!(minted(401, None, &[]), Minted::Gone);
        assert_eq!(minted(403, None, &[]), Minted::Gone);
        for (status, eresult) in [(500, None), (429, None), (200, Some(2)), (200, Some(20)), (200, Some(84)), (200, None), (0, None)] {
            assert_eq!(minted(status, eresult, &[]), Minted::Unavailable, "{status} {eresult:?}");
        }
        assert_eq!(minted(200, Some(1), &access_reply("plain", None)), Minted::Unavailable);
    }

    #[test]
    fn the_claims_give_the_account_and_the_end_and_decide_when_to_ask_again() {
        let c = claims(&token(ID, NOW + 3600)).unwrap();
        assert_eq!(c, Claims { steam_id: ID.into(), expires: NOW + 3600 });
        assert!(usable(&c, NOW) && access_fresh(&c, NOW) && !access_fresh(&c, NOW + 3600 - 299) && !usable(&c, NOW + 3600));
        assert!(!renew_now(&claims(&token(ID, NOW + 31 * 86_400)).unwrap(), NOW));
        assert!(renew_now(&claims(&token(ID, NOW + 29 * 86_400)).unwrap(), NOW));
        assert!(claims(&token("123", NOW)).is_none(), "the subject must be a SteamID");
        assert!(claims("abc").is_none() && claims("a.b.c").is_none() && claims("a.b c.d").is_none());
    }

    #[test]
    fn a_key_goes_as_key_and_a_token_as_access_token() {
        assert_eq!(credential_param("0123456789ABCDEF0123456789ABCD12"), "key");
        assert_eq!(credential_param(&token(ID, NOW)), "access_token");
    }

    fn session() -> QrSession {
        QrSession::begin(Begun { client_id: 1, challenge_url: "https://s.team/q/1/1".into(), request_id: vec![9], poll_ms: 5000 }, 0)
    }

    #[test]
    fn the_session_follows_the_phone_rolls_the_code_and_ends_once() {
        let mut s = session();
        assert_eq!(s.phase(), SteamQrPhase::Waiting);
        assert_eq!(s.apply(PollAnswer::Pending { new_client_id: Some(2), new_challenge_url: Some("https://s.team/q/1/2".into()), scanned: false }, 1000), QrStep::Wait);
        assert_eq!((s.client_id, s.challenge_url.as_str()), (2, "https://s.team/q/1/2"));
        assert_eq!(s.apply(PollAnswer::Pending { new_client_id: None, new_challenge_url: None, scanned: true }, 2000), QrStep::Wait);
        assert_eq!(s.phase(), SteamQrPhase::Scanned);
        assert_eq!(s.apply(PollAnswer::Pending { new_client_id: None, new_challenge_url: None, scanned: false }, 3000), QrStep::Wait);
        assert_eq!(s.phase(), SteamQrPhase::Scanned, "scanned stays scanned");
        let refresh = token(ID, NOW);
        assert_eq!(s.apply(PollAnswer::Approved { refresh_token: refresh.clone(), access_token: None, account_name: None }, 4000), QrStep::Approved { refresh_token: refresh, steam_id: ID.into() });
        assert_eq!(session().apply(PollAnswer::Approved { refresh_token: "a.b.c".into(), access_token: None, account_name: None }, 0), QrStep::Refused, "a token without a SteamID is not a sign-in");
    }

    #[test]
    fn an_old_code_expires_and_silence_gives_up_after_a_few_polls() {
        let mut s = session();
        assert_eq!(s.apply(PollAnswer::Pending { new_client_id: None, new_challenge_url: None, scanned: false }, QR_LIFETIME_MS), QrStep::Expired);
        assert_eq!(session().apply(PollAnswer::Expired, 0), QrStep::Expired);
        assert_eq!(session().apply(PollAnswer::Refused, 0), QrStep::Refused);
        let mut quiet = session();
        for _ in 1..MAX_MISSES {
            assert_eq!(quiet.apply(PollAnswer::Unavailable, 0), QrStep::Wait);
        }
        assert_eq!(quiet.apply(PollAnswer::Unavailable, 0), QrStep::Unreachable);
        let mut back = session();
        back.apply(PollAnswer::Unavailable, 0);
        back.apply(PollAnswer::Pending { new_client_id: None, new_challenge_url: None, scanned: false }, 0);
        assert_eq!(back.misses, 0, "an answer resets the count");
    }

    #[test]
    fn the_code_is_drawn_locally_with_a_quiet_zone_and_hidden_once_scanned() {
        let pic = qr_picture("https://s.team/q/1/2304977434563473011").unwrap();
        assert_eq!(pic.size, 29 + 8, "version 3 at level M, plus the quiet zone");
        assert!(pic.path.starts_with("M4 4h7v1h-7z"), "the finder pattern's top row: {}", &pic.path[..20]);
        assert!(!pic.path.contains("https") && !pic.path.contains("s.team"));
        let mut s = session();
        let waiting = session_view(Lang::English, &s);
        assert_eq!((waiting.phase, waiting.poll_ms, waiting.qr.is_some()), (SteamQrPhase::Waiting, 5000, true));
        s.scanned = true;
        let scanned = session_view(Lang::English, &s);
        assert_eq!((scanned.phase, scanned.qr), (SteamQrPhase::Scanned, None));
        assert_eq!(scanned.copy.scanned, "Confirm on your phone.");
    }

    #[test]
    fn every_ending_stops_polling_and_says_what_happened() {
        let s = session();
        let done = step_view(Lang::English, &s, &QrStep::Approved { refresh_token: "secret".into(), steam_id: ID.into() });
        assert_eq!((done.phase, done.poll_ms, done.message.as_deref()), (SteamQrPhase::Done, 0, Some("Steam connected.")));
        assert!(!serde_json::to_string(&done).unwrap().contains("secret"), "the token never reaches the page");
        assert_eq!(step_view(Lang::English, &s, &QrStep::Expired).phase, SteamQrPhase::Expired);
        assert_eq!(step_view(Lang::English, &s, &QrStep::Refused).message.as_deref(), Some("Steam didn't sign you in. Try again."));
        assert_eq!(step_view(Lang::English, &s, &QrStep::Unreachable).message.as_deref(), Some("Can't reach Steam."));
        assert_eq!(step_view(Lang::English, &s, &QrStep::Wait).phase, SteamQrPhase::Waiting);
    }

    #[test]
    fn the_qr_sign_in_is_off_and_the_warning_says_why() {
        const { assert!(!STEAM_QR_SHIPPED, "turning the QR sign-in back on is a deliberate decision (src-tauri/README.md)") };
        let warning = connect_warning(Lang::English).unwrap();
        assert_eq!(warning, "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.");
        assert_eq!(no_sign_in_message(Lang::English), warning);
    }

    #[test]
    fn write_fixture_scenes() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/first_run");
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = QrSession::begin(Begun { client_id: 1, challenge_url: "https://s.team/q/1/2304977434563473011".into(), request_id: vec![9], poll_ms: 2000 }, 0);
        let waiting = session_view(Lang::English, &s);
        s.scanned = true;
        let scenes = [
            ("steam_qr_waiting", waiting),
            ("steam_qr_scanned", session_view(Lang::English, &s)),
            ("steam_qr_expired", step_view(Lang::English, &s, &QrStep::Expired)),
            ("steam_qr_done", step_view(Lang::English, &s, &QrStep::Approved { refresh_token: String::new(), steam_id: ID.into() })),
        ];
        for (name, view) in scenes {
            std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string(&view).unwrap() + "\n").unwrap();
        }
    }
}
