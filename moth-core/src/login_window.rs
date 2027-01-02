//! The pure rules of the GOG login window: which pages it may show, how the login redirect is
//! recognised, the browser identity it presents and the words of the result event. The window
//! itself lives in `src-tauri/src/store_login_window.rs`. See src-tauri/README.md "Store login window".

use serde::Serialize;
use url::{Host, Url};

use crate::google_domains::is_google_country_sign_in_host;
use crate::i18n::{tr, tr_with, Lang};
use crate::launch::Os;

/// A store that signs in through the in-app login window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginProvider {
    Gog,
    Epic,
}

impl LoginProvider {
    pub fn from_id(id: &str) -> Option<LoginProvider> {
        match id {
            "gog" => Some(LoginProvider::Gog),
            "epic" => Some(LoginProvider::Epic),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            LoginProvider::Gog => "gog",
            LoginProvider::Epic => "epic",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LoginProvider::Gog => "GOG",
            LoginProvider::Epic => "Epic",
        }
    }

    /// Hosts that count with every subdomain (a company's own account domains).
    fn own_suffixes(self) -> &'static [&'static str] {
        match self {
            LoginProvider::Gog => &[],
            LoginProvider::Epic => &["epicgames.com", "hcaptcha.com", "appleid.apple.com", "idmsa.apple.com", "accounts.nintendo.com", "account.sony.com"],
        }
    }

    /// Hosts that count exactly. GOG's `forum.gog.com` and the like hold user posts, so only the
    /// hosts a sign-in needs are listed.
    fn own_exact(self) -> &'static [&'static str] {
        match self {
            LoginProvider::Gog => &["gog.com", "www.gog.com", "auth.gog.com", "login.gog.com", "embed.gog.com", "menu.gog.com"],
            LoginProvider::Epic => &[],
        }
    }

    /// Hosts a sign-in page pulls in besides the store's own: GOG's third-party sign-in bridge
    /// (opened as a popup) and Cloudflare's Turnstile bot check. Exact hosts, allowed to load but
    /// never counted as "where the login window came from".
    fn helper_exact(self) -> &'static [&'static str] {
        match self {
            LoginProvider::Gog => &["external-accounts.gog.com", "challenges.cloudflare.com"],
            LoginProvider::Epic => &[],
        }
    }
}

/// The identity providers behind "Continue with ..." and the captcha, shared by both stores.
/// Only Google's own sign-in domains match with subdomains (minus `USER_CONTENT`); every other
/// provider is listed host by host, because a suffix like `googleapis.com` or `gstatic.com` or
/// `facebook.com` also hosts pages anyone can publish.
const SHARED_SUFFIXES: [&str; 2] = ["google.com", "recaptcha.net"];
const SHARED_EXACT: [&str; 18] = [
    "www.googleapis.com",
    "content.googleapis.com",
    "oauth2.googleapis.com",
    "www.gstatic.com",
    "ssl.gstatic.com",
    "fonts.gstatic.com",
    "accounts.youtube.com",
    "facebook.com",
    "www.facebook.com",
    "m.facebook.com",
    "web.facebook.com",
    "login.live.com",
    "account.live.com",
    "login.microsoftonline.com",
    "microsoft.com",
    "www.microsoft.com",
    "account.microsoft.com",
    "login.microsoft.com",
];

/// Steam's sign-in page behind "Continue with Steam". Shown only while Moth shows Steam's sign-in page at all
/// (`steam_openid::STEAM_WINDOW_SHIPPED`); with it off a GOG or Epic window never loads it, so no Moth window offers
/// Steam's QR sign-in.
const STEAM_SIGN_IN: [&str; 2] = ["steamcommunity.com", "www.steamcommunity.com"];

/// Hosts (and all their subdomains) that serve whatever a user uploads or deploys. They are
/// refused even where an allowed suffix would cover them (`sites.google.com` is under
/// `google.com`).
const USER_CONTENT: [&str; 13] = [
    "storage.googleapis.com",
    "firebasestorage.googleapis.com",
    "googleusercontent.com",
    "sites.google.com",
    "script.google.com",
    "docs.google.com",
    "drive.google.com",
    "translate.google.com",
    "appspot.com",
    "web.app",
    "firebaseapp.com",
    "run.app",
    "cloudfunctions.net",
];

const GOG_REDIRECT_HOST: &str = "embed.gog.com";
const GOG_REDIRECT_PATH: &str = "/on_login_success";
/// Epic's redirect page renders the code as JSON text; the injected script reads it there.
pub const EPIC_REDIRECT_ORIGIN: &str = "https://www.epicgames.com";
pub const EPIC_REDIRECT_PATH: &str = "/id/api/redirect";
/// Never resolves: the script navigates here so Rust can see the code, and Rust blocks it.
pub const EPIC_SENTINEL_HOST: &str = "moth.invalid";
/// The code arrives on `<EPIC_SENTINEL_PATH>/<nonce>`; the nonce is random per login window.
pub const EPIC_SENTINEL_PATH: &str = "/epic-code";
const MIN_NONCE_LEN: usize = 32;
const MAX_CODE_LEN: usize = 512;

fn host_exact(host: &str, hosts: &[&str]) -> bool {
    hosts.contains(&host)
}

fn host_in(host: &str, domains: &[&str]) -> bool {
    domains.iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.')))
}

/// `https` only, a named host (never an IP), the default port, no user info, and a host that is
/// one of the provider's domains or a subdomain of one. `about:blank` is the one other address.
pub fn is_allowed_login_host(provider: LoginProvider, url: &Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Domain(host)) => {
            !host_in(host, &USER_CONTENT)
                && (host_in(host, provider.own_suffixes())
                    || host_exact(host, provider.own_exact())
                    || host_exact(host, provider.helper_exact())
                    || host_in(host, &SHARED_SUFFIXES)
                    || host_exact(host, &SHARED_EXACT)
                    || (crate::steam_openid::STEAM_WINDOW_SHIPPED && host_exact(host, &STEAM_SIGN_IN))
                    || is_google_country_sign_in_host(host))
        }
        _ => false,
    }
}

/// Whether an allowed navigation to `url` counts as the login window's "previous host". Only the
/// store's own sign-in hosts do: captcha frames, identity providers and the sign-in bridge load
/// beside the page and must not hide that the user came from `login.gog.com` / `auth.gog.com`.
pub fn counts_as_previous_host(provider: LoginProvider, url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(host)) => is_allowed_login_host(provider, url) && !host_in(host, &USER_CONTENT) && (host_in(host, provider.own_suffixes()) || host_exact(host, provider.own_exact())),
        _ => false,
    }
}

/// What the login window does with a navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginNav {
    /// The store's authorization code. The navigation is never loaded.
    Code(String),
    /// The store's hand-off address without a usable code. Never loaded.
    BadRedirect,
    Allow,
    Block,
}

fn is_gog_redirect(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str() == Some(GOG_REDIRECT_HOST) && url.port().is_none() && url.path() == GOG_REDIRECT_PATH
}

/// Compares without stopping at the first difference.
fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

/// The sentinel address carrying this window's nonce: right host, path `/epic-code/<nonce>`.
fn is_epic_sentinel(url: &Url, nonce: &str) -> bool {
    if nonce.len() < MIN_NONCE_LEN || url.scheme() != "https" || url.host_str() != Some(EPIC_SENTINEL_HOST) || url.port().is_some() || !url.username().is_empty() {
        return false;
    }
    url.path().strip_prefix(EPIC_SENTINEL_PATH).and_then(|rest| rest.strip_prefix('/')).is_some_and(|given| same_secret(given, nonce))
}

fn code_is_plausible(code: &str) -> bool {
    !code.is_empty() && code.len() <= MAX_CODE_LEN && code.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~'))
}

fn code_param(url: &Url) -> Option<String> {
    let (_, code) = url.query_pairs().find(|(k, _)| k == "code")?;
    code_is_plausible(&code).then(|| code.into_owned())
}

/// The Epic code out of what the person pasted: the bare code, the page's JSON
/// (`{"authorizationCode":"…"}`), an address with `code=…` or any text that holds one of those.
pub fn clean_epic_code(lang: Lang, pasted: &str) -> Result<String, String> {
    let t = pasted.trim();
    let named = |key: &str| {
        let rest = t[t.find(key)? + key.len()..].trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '"' | ':' | '='));
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        Some(rest[..end].to_string()).filter(|c| !c.is_empty() && c != "null")
    };
    let code = named("authorizationCode").or_else(|| named("code=")).unwrap_or_else(|| t.trim_matches('"').to_string());
    if code.is_empty() || code == "null" || code.len() > MAX_CODE_LEN || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(tr(lang, "Not an Epic code. Paste the code from the page after sign-in."));
    }
    Ok(code)
}

/// The code on `https://embed.gog.com/on_login_success?...code=<code>`, URL-decoded. `None` for
/// any other address and for a code that is empty, oversized or has odd characters.
pub fn extract_gog_code(url: &Url) -> Option<String> {
    if is_gog_redirect(url) { code_param(url) } else { None }
}

/// Whether the address carries the exact `origin=client` pair GOG's redirect address is registered with.
pub fn has_origin_client(url: &Url) -> bool {
    url.query_pairs().any(|(k, v)| k == "origin" && v == "client")
}

/// The code on the sentinel address the Epic script navigates to. Same strictness as GOG's, and
/// the path must carry this window's `nonce`, which only the injected script knows.
pub fn extract_epic_code(url: &Url, nonce: &str) -> Option<String> {
    if is_epic_sentinel(url, nonce) { code_param(url) } else { None }
}

/// A fresh nonce needs at least this many characters (hex digits: 128 bits).
pub fn nonce_is_strong(nonce: &str) -> bool {
    nonce.len() >= MIN_NONCE_LEN && nonce.chars().all(|c| c.is_ascii_hexdigit())
}

/// What the rules need to know about where a navigation happens.
#[derive(Debug, Clone, Copy)]
pub struct NavContext<'a> {
    /// This window's random secret in the Epic sentinel path.
    pub epic_nonce: &'a str,
    /// The host of the last navigation the login window itself was allowed to make.
    pub previous_host: Option<&'a str>,
    /// The navigation happens in a popup (or asks for one): popups never hand off a code.
    pub popup: bool,
}

impl<'a> NavContext<'a> {
    pub fn main_window(epic_nonce: &'a str, previous_host: Option<&'a str>) -> NavContext<'a> {
        NavContext { epic_nonce, previous_host, popup: false }
    }

    pub fn popup() -> NavContext<'a> {
        NavContext { epic_nonce: "", previous_host: None, popup: true }
    }
}

/// GOG offers no `state` parameter Moth can verify (its redirect is fixed), so the code is taken
/// only right after the user was on GOG's own sign-in hosts.
const GOG_SIGN_IN_HOSTS: [&str; 2] = ["login.gog.com", "auth.gog.com"];

fn gog_came_from_sign_in(previous_host: Option<&str>) -> bool {
    previous_host.is_some_and(|h| GOG_SIGN_IN_HOSTS.contains(&h))
}

pub fn classify_navigation(provider: LoginProvider, url: &Url, ctx: &NavContext) -> LoginNav {
    let (hand_off, code) = match provider {
        LoginProvider::Gog => (is_gog_redirect(url), extract_gog_code(url)),
        LoginProvider::Epic => (is_epic_sentinel(url, ctx.epic_nonce), extract_epic_code(url, ctx.epic_nonce)),
    };
    if hand_off {
        return hand_off_outcome(provider, ctx, code);
    }
    if is_inert_about(url) || is_allowed_login_host(provider, url) { LoginNav::Allow } else { LoginNav::Block }
}

/// `about:blank` and `about:srcdoc`: internal documents with no network and no host. Allowed as
/// navigations (iframes load them); a popup may be opened on `about:blank` only.
fn is_inert_about(url: &Url) -> bool {
    matches!(url.as_str(), "about:blank" | "about:srcdoc")
}

fn hand_off_outcome(provider: LoginProvider, ctx: &NavContext, code: Option<String>) -> LoginNav {
    if ctx.popup || (provider == LoginProvider::Gog && !gog_came_from_sign_in(ctx.previous_host)) {
        return LoginNav::Block;
    }
    code.map_or(LoginNav::BadRedirect, LoginNav::Code)
}

/// Why `classify_navigation` blocked this address, as a fixed phrase for the login log.
pub fn block_reason(provider: LoginProvider, url: &Url, ctx: &NavContext) -> &'static str {
    let hand_off = match provider {
        LoginProvider::Gog => is_gog_redirect(url),
        LoginProvider::Epic => is_epic_sentinel(url, ctx.epic_nonce),
    };
    if hand_off {
        return if ctx.popup { "hand-off address in a popup" } else { "hand-off address not right after a sign-in host" };
    }
    if url.scheme() != "https" {
        return "not https";
    }
    if url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return "port or user info";
    }
    match url.host() {
        Some(Host::Domain(host)) if host_in(host, &USER_CONTENT) => "user-content host",
        Some(Host::Domain(_)) => "host not on the allow-list",
        _ => "no named host",
    }
}

/// How many `window.open` popups may be open at once (Google/Facebook open one; two is slack).
pub const MAX_POPUPS: usize = 2;
/// A popup that calls `window.close()` navigates here instead; Rust sees it, blocks it and closes
/// the popup window itself, because a webview's own close does not close its Tauri window.
pub const POPUP_CLOSE_PATH: &str = "/popup-closed";

/// What to do with a `window.open` request: `Allow` opens a popup tied to its opener, `Block`
/// refuses it. Same address policy as `classify_navigation`, plus at most `MAX_POPUPS` open at
/// once. A popup (or a request for one) never hands off a code, so the hand-off addresses are
/// `Block` here.
pub fn classify_new_window(provider: LoginProvider, url: &Url, open_popups: usize) -> LoginNav {
    if url.as_str() == "about:srcdoc" {
        return LoginNav::Block;
    }
    match classify_navigation(provider, url, &NavContext::popup()) {
        LoginNav::Allow if open_popups >= MAX_POPUPS => LoginNav::Block,
        other => other,
    }
}

/// The address a popup's `window.close()` is rewritten to.
pub fn is_popup_close(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str() == Some(EPIC_SENTINEL_HOST) && url.port().is_none() && url.path() == POPUP_CLOSE_PATH && url.username().is_empty()
}

/// Runs in popups only. Replaces `window.close` so the close reaches Rust as a blocked navigation.
/// Sends no data and uses no network or messaging call.
pub fn popup_close_script() -> String {
    format!(
        "(function(){{if(window.top!==window)return;\
window.close=function(){{location.replace('https://{EPIC_SENTINEL_HOST}{POPUP_CLOSE_PATH}');}};}})();"
    )
}

/// Whether landing on this page means the store's hand-off happened but no code reached Moth:
/// anything on GOG's `embed.gog.com`, or Epic's redirect page (its code comes from the script).
pub fn is_hand_off_landing(provider: LoginProvider, url: &Url) -> bool {
    match provider {
        LoginProvider::Gog => url.scheme() == "https" && url.host_str() == Some(GOG_REDIRECT_HOST),
        LoginProvider::Epic => should_inject(provider, url),
    }
}

const MAX_LOG_SEGMENT: usize = 24;
const MAX_LOG_HOST: usize = 80;

/// The host alone, for the login log: never a path, query, fragment or user info.
pub fn log_host(url: &Url) -> String {
    match url.host_str() {
        Some(host) => host.chars().take(MAX_LOG_HOST).collect(),
        None => url.scheme().chars().take(16).chain(std::iter::once(':')).collect(),
    }
}

/// Host and path for the login log, never the query or fragment. A path segment that is long or
/// looks like a parameter (`code=...`, `;x`, `%..`) is shown as `*`.
pub fn log_host_path(url: &Url) -> String {
    let hidden = |s: &str| s.len() > MAX_LOG_SEGMENT || s.contains(['=', ';', '%', '&', '@']);
    let path: Vec<&str> = url.path().split('/').map(|s| if hidden(s) { "*" } else { s }).collect();
    let path = path.join("/");
    let path: String = path.chars().take(120).collect();
    format!("{}{path}", log_host(url))
}

/// Whether the Epic script does anything on this page: only Epic's own redirect page.
pub fn should_inject(provider: LoginProvider, url: &Url) -> bool {
    provider == LoginProvider::Epic
        && url.scheme() == "https"
        && url.host_str() == Some("www.epicgames.com")
        && url.port().is_none()
        && url.path() == EPIC_REDIRECT_PATH
}

/// The script injected into the Epic login window (top frame only). It gates itself on the same
/// origin and path as `should_inject`, reads the redirect page's JSON text and, if it holds an
/// `authorizationCode`, navigates to the sentinel address carrying `nonce`. It sends the code
/// nowhere else. `nonce` must pass `nonce_is_strong` (hex only, so it is safe inside the script).
pub fn epic_injection_script(nonce: &str) -> String {
    let nonce: String = nonce.chars().filter(char::is_ascii_hexdigit).collect();
    format!(
        "(function(){{\
if(window.top!==window||location.origin!=='{EPIC_REDIRECT_ORIGIN}'||location.pathname!=='{EPIC_REDIRECT_PATH}')return;\
function go(){{try{{var c=JSON.parse(document.body.innerText).authorizationCode;\
if(typeof c==='string'&&c)location.replace('https://{EPIC_SENTINEL_HOST}{EPIC_SENTINEL_PATH}/{nonce}?code='+encodeURIComponent(c));}}catch(e){{}}}}\
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',go);else go();}})();"
    )
}

/// A current desktop Firefox string for the platform. Google refuses sign-in in what it
/// recognises as an embedded webview, so the window introduces itself as an ordinary browser.
pub fn login_user_agent(os: Os) -> String {
    let platform = match os {
        Os::Linux => "X11; Linux x86_64",
        Os::Windows => "Windows NT 10.0; Win64; x64",
        Os::Mac => "Macintosh; Intel Mac OS X 10.15",
    };
    format!("Mozilla/5.0 ({platform}; rv:140.0) Gecko/20100101 Firefox/140.0")
}

/// The identity of the GOG and Epic windows; `None` keeps the engine's own. See "Identity" in `src-tauri/README.md`.
pub fn store_user_agent(os: Os) -> Option<String> {
    (os != Os::Windows).then(|| login_user_agent(os))
}

/// The Tauri event `store-connected`, sent to the main window when the login window is done.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoreConnected {
    pub store: String,
    pub ok: bool,
    /// The toast, or the reason.
    pub message: String,
}

impl StoreConnected {
    pub fn connected(lang: Lang, store: &str, name: &str) -> StoreConnected {
        StoreConnected { store: store.into(), ok: true, message: tr_with(lang, "{} connected.", &[name]) }
    }

    pub fn failed(store: &str, message: impl Into<String>) -> StoreConnected {
        StoreConnected { store: store.into(), ok: false, message: message.into() }
    }

    pub fn cancelled(lang: Lang, store: &str) -> StoreConnected {
        StoreConnected::failed(store, tr(lang, "Sign-in cancelled"))
    }

    pub fn timed_out(lang: Lang, store: &str, name: &str) -> StoreConnected {
        StoreConnected::failed(store, tr_with(lang, "{} sign-in timed out. Try again. See logs/login.log.", &[name]))
    }

    pub fn no_code(lang: Lang, store: &str, name: &str) -> StoreConnected {
        StoreConnected::failed(store, tr_with(lang, "{} didn't send a sign-in code. Try again, or paste a code instead. See logs/login.log.", &[name]))
    }

    pub fn exchange_failed(lang: Lang, store: &str, name: &str, reason: &str) -> StoreConnected {
        StoreConnected::failed(store, tr_with(lang, "{} sign-in failed: {} See logs/login.log.", &[name, reason]))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_epic_code_is_found_in_every_shape_the_page_gives_it() {
        let code = "0123456789abcdef0123456789abcdef";
        let json = format!(r#"{{"redirectUrl":"https://localhost/launcher/authorized?code={code}","authorizationCode":"{code}","sid":null}}"#);
        for pasted in [code.to_string(), format!("  {code}\n"), format!("\"{code}\""), json, format!("https://localhost/launcher/authorized?code={code}&x=1"), format!(r#"authorizationCode: "{code}""#)] {
            assert_eq!(clean_epic_code(Lang::English, &pasted).as_deref(), Ok(code), "{pasted}");
        }
        for bad in ["", "   ", r#"{"authorizationCode":null,"sid":null}"#, "https://localhost/x?code=&state=x", "null", "https://www.epicgames.com/id/api/redirect?clientId=x&responseType=code", "a b!c"] {
            assert!(clean_epic_code(Lang::English, bad).is_err(), "{bad}");
        }
    }

    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_code_comes_out_of_gogs_redirect_in_either_parameter_order() {
        assert_eq!(extract_gog_code(&u("https://embed.gog.com/on_login_success?origin=client&code=AbC-123_x.y~z")).as_deref(), Some("AbC-123_x.y~z"));
        assert_eq!(extract_gog_code(&u("https://embed.gog.com/on_login_success?code=abc&origin=client")).as_deref(), Some("abc"));
        assert_eq!(extract_gog_code(&u("https://embed.gog.com/on_login_success?origin=client&code=ab%2Dc&state=1#frag")).as_deref(), Some("ab-c"));
    }

    #[test]
    fn a_wrong_address_a_missing_code_or_an_odd_code_gives_nothing() {
        let huge = format!("https://embed.gog.com/on_login_success?code={}", "a".repeat(MAX_CODE_LEN + 1));
        let edge = format!("https://embed.gog.com/on_login_success?code={}", "a".repeat(MAX_CODE_LEN));
        assert!(extract_gog_code(&u(&edge)).is_some());
        for bad in [
            "http://embed.gog.com/on_login_success?code=abc",
            "https://embed.gog.com/other?code=abc",
            "https://embed.gog.com/on_login_success/?code=abc",
            "https://embed.gog.com/on_login_success?origin=client",
            "https://embed.gog.com/on_login_success?code=",
            "https://embed.gog.com/on_login_success?code=a%20b",
            "https://embed.gog.com/on_login_success?code=a%26b",
            "https://embed.gog.com/on_login_success?code=%3Cscript%3E",
            "https://embed.gog.com:8443/on_login_success?code=abc",
            "https://www.gog.com/on_login_success?code=abc",
            "https://embed.gog.com.evil.test/on_login_success?code=abc",
            "https://evil.test/on_login_success?code=abc&x=embed.gog.com",
            "https://notembed.gog.com/on_login_success?code=abc",
            "https://embed.gog.com@evil.test/on_login_success?code=abc",
            huge.as_str(),
        ] {
            assert_eq!(extract_gog_code(&u(bad)), None, "{bad}");
        }
    }

    #[test]
    fn login_and_identity_provider_hosts_are_allowed() {
        for ok in [
            "https://auth.gog.com/auth?client_id=1",
            "https://login.gog.com/",
            "https://www.gog.com/",
            "https://gog.com/",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://www.google.com/recaptcha/api2/anchor",
            "https://www.gstatic.com/recaptcha/",
            "https://www.recaptcha.net/recaptcha/api.js",
            "https://accounts.youtube.com/accounts/SetSID",
            "https://www.facebook.com/v10.0/dialog/oauth",
            "https://m.facebook.com/login",
            "https://login.live.com/oauth20_authorize.srf",
            "https://login.microsoftonline.com/common/oauth2",
            "https://account.live.com/",
            "https://apis.google.com/js/api.js",
            "https://content.googleapis.com/discovery/v1/apis",
            "https://www.googleapis.com/oauth2/v3/tokeninfo",
            "https://ssl.gstatic.com/accounts/",
            "https://menu.gog.com/",
            "https://embed.gog.com/account",
            "about:blank",
        ] {
            assert!(is_allowed_login_host(LoginProvider::Gog, &u(ok)), "{ok}");
        }
    }

    #[test]
    fn look_alikes_other_hosts_ips_ports_and_plain_http_are_blocked() {
        for bad in [
            "http://auth.gog.com/auth",
            "http://accounts.google.com/",
            "https://gog.com.evil.test/",
            "https://evilgog.com/",
            "https://notgoogle.com/",
            "https://google.com.evil.test/",
            "https://accounts.google.com.evil.test/",
            "https://evil.test/gog.com",
            "https://evil.test/?u=https://gog.com",
            "https://gog.com:8443/",
            "https://gog.com:443@evil.test/",
            "https://user@gog.com/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://93.184.216.34/",
            "https://login.live.com.evil.test/",
            "https://live.com/",
            "https://googleapis.com.evil.test/",
            "https://evilgoogleapis.com/",
            "https://gstatic.com.evil.test/",
            "https://auth.gog.com.evil.test/",
            "https://example.com/",
            "https://twitter.com/",
            "ftp://gog.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "blob:https://gog.com/abc",
        ] {
            assert!(!is_allowed_login_host(LoginProvider::Gog, &u(bad)), "{bad}");
        }
    }

    const NONCE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

    fn gog_ctx(prev: Option<&str>) -> NavContext<'_> {
        NavContext::main_window(NONCE, prev)
    }

    #[test]
    fn navigations_are_sorted_into_code_bad_redirect_allow_and_block() {
        let gog = LoginProvider::Gog;
        let ctx = gog_ctx(Some("login.gog.com"));
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/on_login_success?origin=client&code=abc"), &ctx), LoginNav::Code("abc".into()));
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/on_login_success?origin=client"), &ctx), LoginNav::BadRedirect);
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/on_login_success?code=a%20b"), &ctx), LoginNav::BadRedirect);
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/account"), &ctx), LoginNav::Allow);
        assert_eq!(classify_navigation(gog, &u("https://auth.gog.com/auth"), &ctx), LoginNav::Allow);
        assert_eq!(classify_navigation(gog, &u("https://evil.test/on_login_success?code=abc"), &ctx), LoginNav::Block);
    }

    #[test]
    fn gog_hands_off_a_code_only_right_after_its_own_sign_in_hosts() {
        let hand_off = u("https://embed.gog.com/on_login_success?origin=client&code=abc");
        for prev in ["login.gog.com", "auth.gog.com"] {
            assert_eq!(classify_navigation(LoginProvider::Gog, &hand_off, &gog_ctx(Some(prev))), LoginNav::Code("abc".into()), "{prev}");
        }
        for prev in [None, Some("accounts.google.com"), Some("www.gog.com"), Some("embed.gog.com"), Some("login.gog.com.evil.test"), Some("")] {
            assert_eq!(classify_navigation(LoginProvider::Gog, &hand_off, &gog_ctx(prev)), LoginNav::Block, "{prev:?}");
        }
    }

    #[test]
    fn a_popup_never_hands_off_a_code_for_either_store() {
        let popup = NavContext::popup();
        let gog = u("https://embed.gog.com/on_login_success?origin=client&code=abc");
        assert_eq!(classify_navigation(LoginProvider::Gog, &gog, &popup), LoginNav::Block);
        let in_popup = NavContext { epic_nonce: NONCE, previous_host: Some("login.gog.com"), popup: true };
        assert_eq!(classify_navigation(LoginProvider::Gog, &gog, &in_popup), LoginNav::Block);
        let epic = u(&format!("https://moth.invalid/epic-code/{NONCE}?code=abc"));
        assert_eq!(classify_navigation(LoginProvider::Epic, &epic, &in_popup), LoginNav::Block);
        assert_eq!(classify_navigation(LoginProvider::Gog, &u("https://embed.gog.com/on_login_success?origin=client"), &in_popup), LoginNav::Block);
    }

    #[test]
    fn google_hosts_a_real_sign_in_needs_pass_and_user_content_hosts_do_not() {
        for ok in [
            "https://accounts.google.com/",
            "https://apis.google.com/js/api.js",
            "https://www.google.com/recaptcha/api2/anchor",
            "https://www.googleapis.com/oauth2/v3/tokeninfo",
            "https://content.googleapis.com/discovery/v1/apis",
            "https://oauth2.googleapis.com/token",
            "https://www.gstatic.com/recaptcha/",
            "https://ssl.gstatic.com/accounts/",
        ] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(is_allowed_login_host(p, &u(ok)), "{ok}");
            }
        }
        for bad in [
            "https://storage.googleapis.com/bucket/page.html",
            "https://evil-bucket.storage.googleapis.com/",
            "https://firebasestorage.googleapis.com/v0/b/x/o/y",
            "https://lh3.googleusercontent.com/a",
            "https://evil.googleusercontent.com/",
            "https://sites.google.com/view/phish",
            "https://script.google.com/macros/s/x/exec",
            "https://docs.google.com/forms/d/x",
            "https://drive.google.com/file/d/x",
            "https://translate.google.com/translate?u=https://evil.test",
            "https://evil.appspot.com/",
            "https://evil.web.app/",
            "https://evil.firebaseapp.com/",
            "https://evil.run.app/",
            "https://evil.cloudfunctions.net/",
            "https://other.googleapis.com/",
            "https://googleapis.com/",
            "https://random.gstatic.com/",
            "https://gstatic.com/",
            "https://storage.googleapis.com.evil.test/",
            "https://sites.google.com.evil.test/",
            "https://evilgoogleusercontent.com/",
            "https://evil.appspot.com.evil.test/",
        ] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(!is_allowed_login_host(p, &u(bad)), "{bad}");
            }
        }
    }

    #[test]
    fn with_the_steam_window_off_no_store_window_shows_steams_sign_in_page() {
        const { assert!(!crate::steam_openid::STEAM_WINDOW_SHIPPED) };
        for steam in ["https://steamcommunity.com/openid/login?openid.mode=checkid_setup", "https://www.steamcommunity.com/openid/login", "https://steamcommunity.com/login/home"] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(!is_allowed_login_host(p, &u(steam)), "{steam}");
                assert_eq!(classify_navigation(p, &u(steam), &NavContext::main_window(NONCE, Some("login.gog.com"))), LoginNav::Block, "{steam}");
                assert_eq!(classify_new_window(p, &u(steam), 0), LoginNav::Block, "{steam}: no popup either");
            }
        }
    }

    #[test]
    fn other_identity_providers_and_gog_match_host_by_host() {
        for ok in ["https://www.facebook.com/v10.0/dialog/oauth", "https://m.facebook.com/login", "https://web.facebook.com/", "https://www.microsoft.com/", "https://login.live.com/", "https://login.gog.com/", "https://menu.gog.com/"] {
            assert!(is_allowed_login_host(LoginProvider::Gog, &u(ok)), "{ok}");
        }
        for bad in ["https://forum.gog.com/", "https://evil.gog.com/", "https://apps.facebook.com/x", "https://developers.facebook.com/", "https://evil.steamcommunity.com/", "https://answers.microsoft.com/", "https://sway.microsoft.com/", "https://evil.live.com/"] {
            assert!(!is_allowed_login_host(LoginProvider::Gog, &u(bad)), "{bad}");
        }
    }

    const EPIC_OK: [&str; 13] = [
        "https://www.epicgames.com/id/login",
        "https://epicgames.com/id/api/redirect",
        "https://www.epicgames.com/id/api/redirect?clientId=1&responseType=code",
        "https://accounts.google.com/o/oauth2/v2/auth",
        "https://www.facebook.com/dialog/oauth",
        "https://appleid.apple.com/auth/authorize",
        "https://login.live.com/oauth20_authorize.srf",
        "https://ca.account.sony.com/api/authz/v3/oauth/authorize",
        "https://accounts.nintendo.com/connect/1.0.0/authorize",
        "https://newassets.hcaptcha.com/captcha/v1/",
        "https://hcaptcha.com/",
        "https://www.recaptcha.net/",
        "about:blank",
    ];

    #[test]
    fn epic_allows_its_own_and_its_identity_provider_hosts_and_gog_does_not_borrow_them() {
        for ok in EPIC_OK {
            assert!(is_allowed_login_host(LoginProvider::Epic, &u(ok)), "{ok}");
        }
        for bad in [
            "http://www.epicgames.com/id/login",
            "https://epicgames.com.evil.test/",
            "https://notepicgames.com/",
            "https://www.epicgames.com:444/",
            "https://moth.invalid/epic-code?code=abc",
            "https://auth.gog.com/auth",
            "https://apple.com/",
            "https://sony.com/",
            "https://evilaccount.sony.com/",
            "https://127.0.0.1/",
        ] {
            assert!(!is_allowed_login_host(LoginProvider::Epic, &u(bad)), "{bad}");
        }
        assert!(!is_allowed_login_host(LoginProvider::Gog, &u("https://www.epicgames.com/id/login")));
        assert!(!is_allowed_login_host(LoginProvider::Gog, &u("https://appleid.apple.com/")));
    }

    fn sentinel(nonce: &str, rest: &str) -> Url {
        u(&format!("https://moth.invalid/epic-code/{nonce}{rest}"))
    }

    #[test]
    fn the_epic_sentinel_is_strict_and_carries_the_nonce() {
        assert_eq!(extract_epic_code(&sentinel(NONCE, "?code=0a1b2c%2Dd"), NONCE).as_deref(), Some("0a1b2c-d"));
        let huge = format!("https://moth.invalid/epic-code/{NONCE}?code={}", "a".repeat(MAX_CODE_LEN + 1));
        let wrong = "ffffffffffffffffffffffffffffffffffffffffffffffff";
        let near = format!("{}0", &NONCE[..NONCE.len() - 1]);
        let longer = format!("https://moth.invalid/epic-code/{NONCE}0?code=abc");
        let shorter = format!("https://moth.invalid/epic-code/{}?code=abc", &NONCE[..NONCE.len() - 1]);
        for bad in [
            "https://moth.invalid/epic-code?code=abc".to_string(),
            "https://moth.invalid/epic-code/?code=abc".to_string(),
            format!("https://moth.invalid/epic-code/{wrong}?code=abc"),
            format!("https://moth.invalid/epic-code/{near}?code=abc"),
            format!("https://moth.invalid/epic-code/{NONCE}/x?code=abc"),
            longer,
            shorter,
            format!("https://moth.invalid/epic-code/{NONCE}"),
            format!("https://moth.invalid/epic-code/{NONCE}?code="),
            format!("https://moth.invalid/epic-code/{NONCE}?code=a%20b"),
            format!("https://moth.invalid/other/{NONCE}?code=abc"),
            format!("http://moth.invalid/epic-code/{NONCE}?code=abc"),
            format!("https://moth.invalid:8443/epic-code/{NONCE}?code=abc"),
            format!("https://sub.moth.invalid/epic-code/{NONCE}?code=abc"),
            format!("https://moth.invalid.evil.test/epic-code/{NONCE}?code=abc"),
            format!("https://evil.test/epic-code/{NONCE}?code=abc"),
            format!("https://www.epicgames.com/epic-code/{NONCE}?code=abc"),
            format!("https://user@moth.invalid/epic-code/{NONCE}?code=abc"),
            huge,
        ] {
            assert_eq!(extract_epic_code(&u(&bad), NONCE), None, "{bad}");
        }
        assert_eq!(extract_gog_code(&sentinel(NONCE, "?code=abc")), None);
    }

    #[test]
    fn an_empty_or_short_expected_nonce_matches_nothing() {
        assert_eq!(extract_epic_code(&u("https://moth.invalid/epic-code/?code=abc"), ""), None);
        assert_eq!(extract_epic_code(&u("https://moth.invalid/epic-code/abc?code=abc"), "abc"), None);
        assert!(nonce_is_strong(NONCE) && !nonce_is_strong("abc") && !nonce_is_strong(&"g".repeat(40)));
        assert!(same_secret("abc", "abc") && !same_secret("abc", "abd") && !same_secret("abc", "ab") && !same_secret("", "a"));
    }

    #[test]
    fn epic_navigations_are_classified_and_the_sentinel_is_never_allowed_for_gog() {
        let epic = LoginProvider::Epic;
        let ctx = NavContext::main_window(NONCE, None);
        assert_eq!(classify_navigation(epic, &sentinel(NONCE, "?code=abc"), &ctx), LoginNav::Code("abc".into()));
        assert_eq!(classify_navigation(epic, &sentinel(NONCE, "?code="), &ctx), LoginNav::BadRedirect);
        assert_eq!(classify_navigation(epic, &u("https://moth.invalid/epic-code?code=abc"), &ctx), LoginNav::Block);
        assert_eq!(classify_navigation(epic, &sentinel("00000000000000000000000000000000", "?code=abc"), &ctx), LoginNav::Block);
        assert_eq!(classify_navigation(epic, &u("https://moth.invalid/else"), &ctx), LoginNav::Block);
        assert_eq!(classify_navigation(epic, &u("https://www.epicgames.com/id/api/redirect?clientId=1"), &ctx), LoginNav::Allow);
        assert_eq!(classify_navigation(epic, &u("https://embed.gog.com/on_login_success?code=abc"), &ctx), LoginNav::Block);
        assert_eq!(classify_navigation(LoginProvider::Gog, &sentinel(NONCE, "?code=abc"), &gog_ctx(Some("login.gog.com"))), LoginNav::Block);
    }

    #[test]
    fn the_script_is_injected_only_on_epics_redirect_page_and_gates_itself_the_same_way() {
        let epic = LoginProvider::Epic;
        assert!(should_inject(epic, &u("https://www.epicgames.com/id/api/redirect?clientId=1&responseType=code")));
        for bad in [
            "https://www.epicgames.com/id/login",
            "https://www.epicgames.com/id/api/redirect/x",
            "https://epicgames.com/id/api/redirect",
            "https://www.epicgames.com.evil.test/id/api/redirect",
            "http://www.epicgames.com/id/api/redirect",
            "https://www.epicgames.com:8443/id/api/redirect",
            "https://evil.test/id/api/redirect",
        ] {
            assert!(!should_inject(epic, &u(bad)), "{bad}");
        }
        assert!(!should_inject(LoginProvider::Gog, &u("https://www.epicgames.com/id/api/redirect")));
        let script = epic_injection_script(NONCE);
        assert!(script.contains("window.top!==window") && script.contains("location.origin!=='https://www.epicgames.com'") && script.contains("location.pathname!=='/id/api/redirect'"));
        assert!(script.contains(&format!("https://moth.invalid/epic-code/{NONCE}?code=")) && script.contains("encodeURIComponent"));
        assert!(!script.contains("fetch(") && !script.contains("XMLHttpRequest") && !script.contains("postMessage") && !script.contains("sendBeacon"));
        assert!(!epic_injection_script("a';alert(1);'").contains("alert"));
    }

    #[test]
    fn epic_allows_its_login_and_captcha_hosts_and_blocks_look_alikes() {
        for ok in ["https://www.epicgames.com/id/login/google", "https://www.epicgames.com/id/api/redirect?clientId=1", "https://newassets.hcaptcha.com/", "https://api.hcaptcha.com/checksiteconfig", "https://accounts.google.com/o/oauth2/auth", "https://apis.google.com/js/api.js"] {
            assert!(is_allowed_login_host(LoginProvider::Epic, &u(ok)), "{ok}");
        }
        for bad in ["https://www.epicgames.com.evil.test/id/login", "https://hcaptcha.com.evil.test/", "https://evilhcaptcha.com/", "https://googleapis.com.evil.test/"] {
            assert!(!is_allowed_login_host(LoginProvider::Epic, &u(bad)), "{bad}");
        }
    }

    #[test]
    fn a_popup_opens_only_for_an_allowed_address_and_only_up_to_the_limit() {
        let gog = LoginProvider::Gog;
        assert_eq!(classify_new_window(gog, &u("https://accounts.google.com/o/oauth2/auth?x=1"), 0), LoginNav::Allow);
        assert_eq!(classify_new_window(gog, &u("about:blank"), MAX_POPUPS - 1), LoginNav::Allow);
        assert_eq!(classify_new_window(gog, &u("about:blank"), MAX_POPUPS), LoginNav::Block);
        assert_eq!(classify_new_window(gog, &u("https://evil.test/"), 0), LoginNav::Block);
        assert_eq!(classify_new_window(gog, &u("http://accounts.google.com/"), 0), LoginNav::Block);
        assert_eq!(classify_new_window(gog, &u("https://accounts.google.com.evil.test/"), 0), LoginNav::Block);
        assert_eq!(classify_new_window(gog, &u("https://embed.gog.com/on_login_success?origin=client&code=abc"), 0), LoginNav::Block);
        assert_eq!(classify_new_window(gog, &u("https://embed.gog.com/on_login_success?origin=client"), 0), LoginNav::Block);
        assert_eq!(classify_new_window(LoginProvider::Epic, &u("https://www.facebook.com/dialog/oauth"), 1), LoginNav::Allow);
    }

    #[test]
    fn a_popup_close_is_recognised_only_on_the_sentinel_and_never_allowed_as_a_page() {
        assert!(is_popup_close(&u("https://moth.invalid/popup-closed")));
        for bad in ["https://moth.invalid/other", "http://moth.invalid/popup-closed", "https://moth.invalid:1/popup-closed", "https://x.moth.invalid/popup-closed", "https://evil.test/popup-closed"] {
            assert!(!is_popup_close(&u(bad)), "{bad}");
        }
        assert_eq!(classify_navigation(LoginProvider::Gog, &u("https://moth.invalid/popup-closed"), &gog_ctx(None)), LoginNav::Block);
        let script = popup_close_script();
        assert!(script.contains("window.close=") && script.contains("https://moth.invalid/popup-closed"));
        assert!(!script.contains("fetch(") && !script.contains("XMLHttpRequest") && !script.contains("postMessage") && !script.contains("sendBeacon"));
    }

    #[test]
    fn landing_on_a_hand_off_page_is_recognised_per_store() {
        assert!(is_hand_off_landing(LoginProvider::Gog, &u("https://embed.gog.com/")));
        assert!(is_hand_off_landing(LoginProvider::Gog, &u("https://embed.gog.com/on_login_success?origin=client")));
        assert!(!is_hand_off_landing(LoginProvider::Gog, &u("https://login.gog.com/")));
        assert!(!is_hand_off_landing(LoginProvider::Gog, &u("https://embed.gog.com.evil.test/")));
        assert!(is_hand_off_landing(LoginProvider::Epic, &u("https://www.epicgames.com/id/api/redirect?clientId=1")));
        assert!(!is_hand_off_landing(LoginProvider::Epic, &u("https://www.epicgames.com/id/login")));
    }

    #[test]
    fn the_log_shows_a_host_or_host_and_path_but_never_a_query_fragment_or_token() {
        let url = u("https://embed.gog.com/on_login_success?origin=client&code=SECRETCODE#frag");
        assert_eq!(log_host(&url), "embed.gog.com");
        assert_eq!(log_host_path(&url), "embed.gog.com/on_login_success");
        let long = u("https://accounts.google.com/signin/oauth/AbCdEfGhIjKlMnOpQrStUvWxYz0123456789?x=SECRET");
        assert_eq!(log_host_path(&long), "accounts.google.com/signin/oauth/*");
        assert_eq!(log_host(&u("https://user:pw@evil.test:8443/a?b=c")), "evil.test");
        assert_eq!(log_host_path(&u("about:blank")), "about:blank");
        for shown in [log_host(&url), log_host_path(&url), log_host_path(&long)] {
            assert!(!shown.contains("SECRET") && !shown.contains('?') && !shown.contains('#') && !shown.contains("pw"));
        }
    }

    #[test]
    fn gogs_bridge_turnstile_and_google_session_hosts_pass_for_gog_only() {
        for ok in ["https://external-accounts.gog.com/", "https://external-accounts.gog.com/google/start?x=1", "https://challenges.cloudflare.com/turnstile/v0/api.js", "https://accounts.youtube.com/accounts/SetSID", "https://accounts.google.com/o/oauth2/v2/auth"] {
            assert!(is_allowed_login_host(LoginProvider::Gog, &u(ok)), "{ok}");
            assert_eq!(classify_new_window(LoginProvider::Gog, &u(ok), 0), LoginNav::Allow, "{ok}");
        }
        for bad in [
            "https://external-accounts.gog.com.evil.com/",
            "https://evilexternal-accounts.gog.com/",
            "https://x.external-accounts.gog.com/",
            "https://evilchallenges.cloudflare.com/",
            "https://challenges.cloudflare.com.evil/",
            "https://challenges.cloudflare.com.evil.com/",
            "https://cloudflare.com/",
            "https://www.cloudflare.com/",
            "https://x.challenges.cloudflare.com/",
            "https://accounts.youtube.com.evil.com/",
            "https://www.youtube.com/",
            "https://youtube.com/",
            "http://external-accounts.gog.com/",
            "https://external-accounts.gog.com:8443/",
            "https://challenges.cloudflare.com@evil.test/",
        ] {
            assert!(!is_allowed_login_host(LoginProvider::Gog, &u(bad)), "{bad}");
        }
        for gog_only in ["https://external-accounts.gog.com/", "https://challenges.cloudflare.com/turnstile/v0/api.js"] {
            assert!(!is_allowed_login_host(LoginProvider::Epic, &u(gog_only)), "{gog_only}");
            assert_eq!(classify_new_window(LoginProvider::Epic, &u(gog_only), 0), LoginNav::Block, "{gog_only}");
        }
    }

    #[test]
    fn user_content_hosts_stay_blocked_for_every_provider() {
        for bad in ["https://sites.google.com/x", "https://evil.web.app/", "https://storage.googleapis.com/b", "https://docs.google.com/forms"] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(!is_allowed_login_host(p, &u(bad)), "{bad}");
                assert!(!counts_as_previous_host(p, &u(bad)), "{bad}");
            }
        }
    }

    #[test]
    fn only_the_stores_own_hosts_count_as_where_the_window_came_from() {
        let gog = LoginProvider::Gog;
        for yes in ["https://login.gog.com/auth", "https://auth.gog.com/auth", "https://www.gog.com/", "https://embed.gog.com/account"] {
            assert!(counts_as_previous_host(gog, &u(yes)), "{yes}");
        }
        for no in ["https://challenges.cloudflare.com/cdn-cgi/challenge-platform", "https://external-accounts.gog.com/", "https://accounts.google.com/", "https://www.google.com/recaptcha/api2/anchor", "https://evil.test/", "about:blank", "http://login.gog.com/"] {
            assert!(!counts_as_previous_host(gog, &u(no)), "{no}");
        }
    }

    #[test]
    fn the_gog_flow_through_a_popup_still_ends_in_a_code_from_the_main_window() {
        let gog = LoginProvider::Gog;
        let mut previous: Option<String> = None;
        let main_nav = |url: &str, previous: &mut Option<String>| {
            let url = u(url);
            let verdict = classify_navigation(gog, &url, &NavContext::main_window(NONCE, previous.as_deref()));
            if verdict == LoginNav::Allow && counts_as_previous_host(gog, &url) {
                *previous = url.host_str().map(str::to_string);
            }
            verdict
        };
        assert_eq!(main_nav("https://login.gog.com/auth?client_id=1", &mut previous), LoginNav::Allow);
        assert_eq!(main_nav("https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile", &mut previous), LoginNav::Allow);
        assert_eq!(previous.as_deref(), Some("login.gog.com"));
        for url in ["https://external-accounts.gog.com/google", "https://accounts.google.com/o/oauth2/v2/auth", "https://accounts.youtube.com/accounts/SetSID", "https://external-accounts.gog.com/callback?code=x"] {
            assert_eq!(classify_navigation(gog, &u(url), &NavContext::popup()), LoginNav::Allow, "{url}");
        }
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/on_login_success?code=abc"), &NavContext::popup()), LoginNav::Block);
        assert_eq!(main_nav("https://auth.gog.com/auth?x=1", &mut previous), LoginNav::Allow);
        assert_eq!(main_nav("https://embed.gog.com/on_login_success?origin=client&code=abc", &mut previous), LoginNav::Code("abc".into()));
    }

    #[test]
    fn block_reasons_are_fixed_phrases_and_the_log_text_never_holds_a_query_fragment_or_code() {
        let gog = LoginProvider::Gog;
        let main = NavContext::main_window(NONCE, None);
        let hand_off = u("https://embed.gog.com/on_login_success?origin=client&code=SECRETCODE");
        assert_eq!(block_reason(gog, &hand_off, &main), "hand-off address not right after a sign-in host");
        assert_eq!(block_reason(gog, &hand_off, &NavContext::popup()), "hand-off address in a popup");
        assert_eq!(block_reason(gog, &u("http://evil.test/"), &main), "not https");
        assert_eq!(block_reason(gog, &u("https://evil.test:8443/"), &main), "port or user info");
        assert_eq!(block_reason(gog, &u("https://sites.google.com/x"), &main), "user-content host");
        assert_eq!(block_reason(gog, &u("https://cloudflare.com/"), &main), "host not on the allow-list");
        assert_eq!(block_reason(gog, &u("https://127.0.0.1/"), &main), "no named host");
        for raw in [
            "https://external-accounts.gog.com/cb/code=SECRETCODE?code=SECRETCODE#code=SECRETCODE",
            "https://external-accounts.gog.com/cb;code=SECRETCODE/x?token=SECRETTOKEN",
            "https://embed.gog.com/on_login_success?origin=client&code=SECRETCODE#access_token=SECRETTOKEN",
            "https://user:SECRETPW@evil.test:8443/a/code%3DSECRETCODE?b=c",
            "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/orchestrate/SECRETSECRETSECRETSECRETSECRET",
        ] {
            let url = u(raw);
            for shown in [log_host(&url), log_host_path(&url), block_reason(gog, &url, &main).to_string(), block_reason(gog, &url, &NavContext::popup()).to_string()] {
                assert!(!shown.contains("SECRET") && !shown.contains("code=") && !shown.contains('?') && !shown.contains('#') && !shown.contains('='), "{shown}");
            }
        }
    }

    #[test]
    fn providers_map_from_store_ids() {
        assert_eq!(LoginProvider::from_id("gog"), Some(LoginProvider::Gog));
        assert_eq!(LoginProvider::from_id("epic").map(|p| (p.id(), p.name())), Some(("epic", "Epic")));
        assert_eq!(LoginProvider::from_id("steam"), None);
    }

    #[test]
    fn the_user_agent_is_a_desktop_firefox_per_platform() {
        let linux = login_user_agent(Os::Linux);
        let win = login_user_agent(Os::Windows);
        let mac = login_user_agent(Os::Mac);
        assert!(linux.contains("X11; Linux x86_64") && win.contains("Windows NT 10.0; Win64; x64") && mac.contains("Macintosh; Intel Mac OS X"));
        for ua in [&linux, &win, &mac] {
            assert!(ua.starts_with("Mozilla/5.0 (") && ua.ends_with("Firefox/140.0"));
            assert!(!ua.contains("Moth") && !ua.contains("Tauri") && !ua.contains("WebKit"));
        }
    }

    #[test]
    fn the_store_windows_keep_the_engines_own_identity_on_windows() {
        assert_eq!(store_user_agent(Os::Windows), None);
        assert_eq!(store_user_agent(Os::Linux), Some(login_user_agent(Os::Linux)));
    }

    #[test]
    fn the_origin_pair_is_found_only_when_exact() {
        assert!(has_origin_client(&u("https://embed.gog.com/on_login_success?origin=client&code=abc")));
        assert!(!has_origin_client(&u("https://embed.gog.com/on_login_success?code=abc")));
        assert!(!has_origin_client(&u("https://embed.gog.com/on_login_success?origin=other&code=abc")));
    }

    #[test]
    fn the_event_payload_carries_the_store_and_the_words() {
        assert_eq!(StoreConnected::connected(Lang::English, "gog", "GOG"), StoreConnected { store: "gog".into(), ok: true, message: "GOG connected.".into() });
        assert_eq!(StoreConnected::cancelled(Lang::English, "gog").message, "Sign-in cancelled");
        assert!(!StoreConnected::cancelled(Lang::English, "gog").ok);
        assert_eq!(StoreConnected::timed_out(Lang::English, "gog", "GOG").message, "GOG sign-in timed out. Try again. See logs/login.log.");
        assert_eq!(StoreConnected::no_code(Lang::English, "gog", "GOG").message, "GOG didn't send a sign-in code. Try again, or paste a code instead. See logs/login.log.");
        assert_eq!(StoreConnected::exchange_failed(Lang::English, "gog", "GOG", "HTTP 400").message, "GOG sign-in failed: HTTP 400 See logs/login.log.");
        let json = serde_json::to_string(&StoreConnected::failed("gog", "nope")).unwrap();
        assert_eq!(json, r#"{"store":"gog","ok":false,"message":"nope"}"#);
    }

    #[test]
    fn google_country_sign_in_hosts_pass_for_both_stores_and_only_those_hosts() {
        for ok in ["https://accounts.google.rs/signin/v2/identifier", "https://consent.google.rs/m", "https://accounts.google.de/", "https://accounts.google.co.uk/", "https://consent.google.com.br/"] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(is_allowed_login_host(p, &u(ok)), "{ok}");
                assert_eq!(classify_navigation(p, &u(ok), &NavContext::popup()), LoginNav::Allow, "{ok}");
                assert_eq!(classify_navigation(p, &u(ok), &gog_ctx(None)), LoginNav::Allow, "{ok}");
                assert_eq!(classify_new_window(p, &u(ok), 0), LoginNav::Allow, "{ok}");
                assert!(!counts_as_previous_host(p, &u(ok)), "{ok}");
            }
        }
        for bad in [
            "https://accounts.google.rs.evil.com/",
            "https://accounts.google.xx/",
            "https://evilaccounts.google.rs/",
            "https://evil.accounts.google.rs/",
            "https://www.google.rs/",
            "https://google.rs/",
            "https://mail.google.rs/",
            "https://sites.google.rs/",
            "https://accounts.google.rs:8443/",
            "https://user@accounts.google.rs/",
            "http://accounts.google.rs/",
            "https://accounts.google.rs@evil.test/",
            "https://evil.test/accounts.google.rs",
        ] {
            for p in [LoginProvider::Gog, LoginProvider::Epic] {
                assert!(!is_allowed_login_host(p, &u(bad)), "{bad}");
                assert_eq!(classify_navigation(p, &u(bad), &NavContext::popup()), LoginNav::Block, "{bad}");
            }
        }
        assert!(is_allowed_login_host(LoginProvider::Gog, &u("https://ACCOUNTS.Google.RS/")));
        assert!(!is_allowed_login_host(LoginProvider::Gog, &u("https://accounts.google.rs./")));
        assert_eq!(block_reason(LoginProvider::Gog, &u("https://www.google.rs/"), &NavContext::popup()), "host not on the allow-list");
    }

    #[test]
    fn about_blank_and_about_srcdoc_are_inert_navigations_and_nothing_else_about_is() {
        for p in [LoginProvider::Gog, LoginProvider::Epic] {
            for ok in ["about:blank", "about:srcdoc"] {
                for ctx in [gog_ctx(None), NavContext::popup()] {
                    assert_eq!(classify_navigation(p, &u(ok), &ctx), LoginNav::Allow, "{ok}");
                }
                assert!(!counts_as_previous_host(p, &u(ok)), "{ok}");
            }
            for bad in ["about:blank#x", "about:blank?x", "about:srcdoc#x", "about:config", "about:", "about:blank/x", "data:text/html,hi", "javascript:alert(1)", "blob:https://gog.com/abc", "blob:null/abc"] {
                assert_eq!(classify_navigation(p, &u(bad), &gog_ctx(None)), LoginNav::Block, "{bad}");
                assert_eq!(classify_navigation(p, &u(bad), &NavContext::popup()), LoginNav::Block, "{bad}");
            }
            assert_eq!(classify_new_window(p, &u("about:srcdoc"), 0), LoginNav::Block);
            assert_eq!(classify_new_window(p, &u("about:blank"), 0), LoginNav::Allow);
        }
    }

    #[test]
    fn the_country_redirect_and_about_pages_leave_the_previous_host_alone() {
        let gog = LoginProvider::Gog;
        let mut previous: Option<String> = None;
        let main_nav = |url: &str, previous: &mut Option<String>| {
            let url = u(url);
            let verdict = classify_navigation(gog, &url, &NavContext::main_window(NONCE, previous.as_deref()));
            if verdict == LoginNav::Allow && counts_as_previous_host(gog, &url) {
                *previous = url.host_str().map(str::to_string);
            }
            verdict
        };
        assert_eq!(main_nav("https://login.gog.com/auth?client_id=1", &mut previous), LoginNav::Allow);
        assert_eq!(main_nav("about:srcdoc", &mut previous), LoginNav::Allow);
        assert_eq!(main_nav("about:blank", &mut previous), LoginNav::Allow);
        for url in [
            "https://external-accounts.gog.com/google",
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://accounts.google.rs/CheckCookie?continue=x",
            "https://consent.google.rs/m",
            "https://accounts.google.com/signin/oauth/consent",
            "https://external-accounts.gog.com/callback?code=x",
        ] {
            assert_eq!(classify_navigation(gog, &u(url), &NavContext::popup()), LoginNav::Allow, "{url}");
        }
        assert_eq!(classify_navigation(gog, &u("https://embed.gog.com/on_login_success?code=abc"), &NavContext::popup()), LoginNav::Block);
        assert_eq!(main_nav("https://accounts.google.rs/signin", &mut previous), LoginNav::Allow);
        assert_eq!(previous.as_deref(), Some("login.gog.com"));
        assert_eq!(main_nav("https://auth.gog.com/auth?x=1", &mut previous), LoginNav::Allow);
        assert_eq!(main_nav("https://embed.gog.com/on_login_success?origin=client&code=abc", &mut previous), LoginNav::Code("abc".into()));
    }
}
