//! Steam's OpenID 2.0 sign-in for first run (v22 request 01): the pure rules. The window and the
//! `check_authentication` call live in `src-tauri/src/steam_login_window.rs`. Rationale in
//! src-tauri/README.md, "Steam sign-in".

use url::{Host, Url};

/// Whether this build opens the Steam window (Steam's own sign-in page, which offers "Sign in with QR" too). Off since
/// 2026-11-25 (src-tauri/README.md "Steam sign-in"): no window opens and Steam is never asked to confirm a sign-in.
pub const STEAM_WINDOW_SHIPPED: bool = false;

/// Whether this build connects Steam by profile name, SteamID or profile address, with no key and no sign-in: the public
/// profile is read and nothing else. Back on since 2026-12-03 (src-tauri/README.md "Steam sign-in"); a Steam linked this
/// way counts as connected and is read from its public profile.
pub const STEAM_PROFILE_SHIPPED: bool = true;

pub const ENDPOINT: &str = "https://steamcommunity.com/openid/login";
const NS: &str = "http://specs.openid.net/auth/2.0";
const IDENTIFIER_SELECT: &str = "http://specs.openid.net/auth/2.0/identifier_select";
const CLAIMED_PREFIX: &str = "https://steamcommunity.com/openid/id/";
pub const RETURN_HOST: &str = "moth.invalid";
pub const RETURN_PATH: &str = "/steam-openid";
pub const MIN_NONCE_LEN: usize = 32;
const MAX_PARAM_LEN: usize = 2048;
const REQUIRED_SIGNED: [&str; 5] = ["claimed_id", "identity", "return_to", "response_nonce", "assoc_handle"];

/// The address Steam sends the person back to. It never resolves: the window blocks the navigation
/// and reads the assertion from it.
pub fn return_to(nonce: &str) -> String {
    format!("https://{RETURN_HOST}{RETURN_PATH}/{nonce}")
}

pub fn login_url(nonce: &str) -> String {
    let rt = return_to(nonce);
    let realm = format!("https://{RETURN_HOST}");
    let mut url = Url::parse(ENDPOINT).expect("the endpoint is a valid address");
    url.query_pairs_mut()
        .append_pair("openid.ns", NS)
        .append_pair("openid.mode", "checkid_setup")
        .append_pair("openid.return_to", &rt)
        .append_pair("openid.realm", &realm)
        .append_pair("openid.identity", IDENTIFIER_SELECT)
        .append_pair("openid.claimed_id", IDENTIFIER_SELECT);
    url.to_string()
}

/// Hosts the Steam window may show: the sign-in itself, its assets and the captcha. Everything
/// else is refused, so the window cannot be steered to another site.
pub fn is_allowed_host(url: &Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(Host::Domain(host)) = url.host() else { return false };
    const EXACT: [&str; 12] = [
        "steamcommunity.com",
        "www.steamcommunity.com",
        "login.steampowered.com",
        "store.steampowered.com",
        "help.steampowered.com",
        "community.cloudflare.steamstatic.com",
        "community.akamai.steamstatic.com",
        "steamcdn-a.akamaihd.net",
        "www.google.com",
        "www.gstatic.com",
        "www.recaptcha.net",
        "challenges.cloudflare.com",
    ];
    EXACT.contains(&host) || host.ends_with(".steamstatic.com") || host.ends_with(".hcaptcha.com") || host == "hcaptcha.com"
}

fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

fn is_return(url: &Url, nonce: &str) -> bool {
    if nonce.len() < MIN_NONCE_LEN || url.scheme() != "https" || url.host_str() != Some(RETURN_HOST) || url.port().is_some() || !url.username().is_empty() {
        return false;
    }
    url.path().strip_prefix(RETURN_PATH).and_then(|r| r.strip_prefix('/')).is_some_and(|given| same_secret(given, nonce))
}

/// What the window does with a navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteamNav {
    /// Steam answered. The navigation is never loaded; the assertion still has to be verified.
    Assertion(Assertion),
    /// Steam's hand-back address without a usable assertion, or the person declined. Never loaded.
    BadReturn,
    Allow,
    Block,
}

/// The `openid.*` parameters Steam sent back and the account they name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assertion {
    params: Vec<(String, String)>,
    pub steam_id: String,
}

pub fn classify_navigation(url: &Url, nonce: &str) -> SteamNav {
    if is_return(url, nonce) {
        return match parse_assertion(url, nonce) {
            Ok(a) => SteamNav::Assertion(a),
            Err(_) => SteamNav::BadReturn,
        };
    }
    if is_allowed_host(url) {
        SteamNav::Allow
    } else {
        SteamNav::Block
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertionError {
    NotAReturn,
    Cancelled,
    Malformed,
    WrongEndpoint,
    WrongReturn,
    NotSigned,
    NoAccount,
}

fn steam_id_of(claimed: &str) -> Option<String> {
    let id = claimed.strip_prefix(CLAIMED_PREFIX)?;
    (id.len() == 17 && id.starts_with("7656119") && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

/// Reads the assertion off the return address. Steam's own checks come later (`check_authentication`);
/// this refuses anything that cannot be a Steam sign-in for this window: a different endpoint or return
/// address, a signature that does not cover the account, or a claimed id that is not a SteamID.
pub fn parse_assertion(url: &Url, nonce: &str) -> Result<Assertion, AssertionError> {
    if !is_return(url, nonce) {
        return Err(AssertionError::NotAReturn);
    }
    let params: Vec<(String, String)> = url.query_pairs().filter(|(k, _)| k.starts_with("openid.")).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    if params.iter().any(|(k, v)| k.len() > 64 || v.len() > MAX_PARAM_LEN) {
        return Err(AssertionError::Malformed);
    }
    let get = |name: &str| params.iter().find(|(k, _)| k == &format!("openid.{name}")).map(|(_, v)| v.as_str());
    match get("mode") {
        Some("id_res") => {}
        Some("cancel") => return Err(AssertionError::Cancelled),
        _ => return Err(AssertionError::Malformed),
    }
    if get("ns") != Some(NS) {
        return Err(AssertionError::Malformed);
    }
    if get("op_endpoint") != Some(ENDPOINT) {
        return Err(AssertionError::WrongEndpoint);
    }
    if get("return_to") != Some(return_to(nonce).as_str()) {
        return Err(AssertionError::WrongReturn);
    }
    let signed: Vec<&str> = get("signed").unwrap_or("").split(',').collect();
    if !REQUIRED_SIGNED.iter().all(|f| signed.contains(f)) || get("sig").is_none_or(str::is_empty) || get("response_nonce").is_none_or(str::is_empty) {
        return Err(AssertionError::NotSigned);
    }
    let claimed = get("claimed_id").ok_or(AssertionError::NoAccount)?;
    if get("identity") != Some(claimed) {
        return Err(AssertionError::NoAccount);
    }
    let steam_id = steam_id_of(claimed).ok_or(AssertionError::NoAccount)?;
    Ok(Assertion { params, steam_id })
}

/// The form posted back to Steam: every `openid.*` parameter as received, with the mode changed. Only
/// Steam's "is_valid:true" for this exact form makes the sign-in count.
pub fn verification_form(a: &Assertion) -> Vec<(String, String)> {
    a.params.iter().map(|(k, v)| if k == "openid.mode" { (k.clone(), "check_authentication".to_string()) } else { (k.clone(), v.clone()) }).collect()
}

/// Steam answers `ns:...` and `is_valid:true` lines. Anything else is a refusal.
pub fn reply_is_valid(body: &str) -> bool {
    body.lines().any(|l| l.trim() == "is_valid:true") && !body.lines().any(|l| l.trim() == "is_valid:false")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "0123456789abcdef0123456789abcdef";
    const ID: &str = "76561198000000000";

    type Params = Vec<(String, String)>;

    fn assertion_url(edit: impl Fn(&mut Vec<(String, String)>)) -> Url {
        let claimed = format!("{CLAIMED_PREFIX}{ID}");
        let mut p: Vec<(String, String)> = vec![
            ("openid.ns".into(), NS.into()),
            ("openid.mode".into(), "id_res".into()),
            ("openid.op_endpoint".into(), ENDPOINT.into()),
            ("openid.claimed_id".into(), claimed.clone()),
            ("openid.identity".into(), claimed),
            ("openid.return_to".into(), return_to(NONCE)),
            ("openid.response_nonce".into(), "2026-10-22T10:00:00Zabc".into()),
            ("openid.assoc_handle".into(), "1234567890".into()),
            ("openid.signed".into(), "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle".into()),
            ("openid.sig".into(), "c2ln+/=".into()),
        ];
        edit(&mut p);
        let mut u = Url::parse(&return_to(NONCE)).unwrap();
        u.query_pairs_mut().extend_pairs(p.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        u
    }

    fn set(p: &mut [(String, String)], key: &str, value: &str) {
        p.iter_mut().find(|(k, _)| k == key).unwrap().1 = value.into();
    }

    #[test]
    fn the_steam_window_is_off_so_the_key_is_the_only_way_to_connect_steam() {
        const { assert!(!STEAM_WINDOW_SHIPPED, "turning the Steam window back on is a deliberate decision (src-tauri/README.md)") };
        const { assert!(STEAM_PROFILE_SHIPPED, "the profile-name route is on by Nenad's decision of 2026-12-03 (src-tauri/README.md)") };
        const { assert!(!crate::steam_qr::STEAM_QR_SHIPPED) };
    }

    #[test]
    fn the_login_url_asks_steam_to_choose_the_account_and_return_to_the_window() {
        let u = Url::parse(&login_url(NONCE)).unwrap();
        assert_eq!((u.scheme(), u.host_str(), u.path()), ("https", Some("steamcommunity.com"), "/openid/login"));
        let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!(q["openid.mode"], "checkid_setup");
        assert_eq!(q["openid.return_to"], return_to(NONCE));
        assert_eq!(q["openid.identity"], IDENTIFIER_SELECT);
        assert_eq!(q["openid.claimed_id"], IDENTIFIER_SELECT);
        assert_eq!(q["openid.realm"], "https://moth.invalid");
    }

    #[test]
    fn a_real_looking_answer_gives_the_steam_id_from_the_claimed_id() {
        let a = parse_assertion(&assertion_url(|_| {}), NONCE).unwrap();
        assert_eq!(a.steam_id, ID);
    }

    #[test]
    fn the_answer_must_come_back_on_this_windows_nonce() {
        let u = assertion_url(|_| {});
        assert_eq!(parse_assertion(&u, "ffffffffffffffffffffffffffffffff"), Err(AssertionError::NotAReturn));
        assert_eq!(parse_assertion(&u, "short"), Err(AssertionError::NotAReturn));
        assert_eq!(classify_navigation(&u, "ffffffffffffffffffffffffffffffff"), SteamNav::Block);
    }

    #[test]
    fn a_wrong_endpoint_return_address_or_account_is_refused() {
        let bad = |edit: &dyn Fn(&mut Params)| parse_assertion(&assertion_url(edit), NONCE).unwrap_err();
        assert_eq!(bad(&|p| set(p, "openid.op_endpoint", "https://evil.example/openid/login")), AssertionError::WrongEndpoint);
        assert_eq!(bad(&|p| set(p, "openid.return_to", "https://moth.invalid/steam-openid/other")), AssertionError::WrongReturn);
        assert_eq!(bad(&|p| set(p, "openid.claimed_id", "https://evil.example/openid/id/76561198000000000")), AssertionError::NoAccount);
        assert_eq!(bad(&|p| set(p, "openid.claimed_id", "https://steamcommunity.com/openid/id/7656119800000000x")), AssertionError::NoAccount);
        assert_eq!(bad(&|p| set(p, "openid.claimed_id", "https://steamcommunity.com/openid/id/123")), AssertionError::NoAccount);
        assert_eq!(bad(&|p| set(p, "openid.identity", "https://steamcommunity.com/openid/id/76561198000000001")), AssertionError::NoAccount);
    }

    #[test]
    fn the_signature_has_to_cover_the_fields_that_decide_who_signed_in() {
        for dropped in REQUIRED_SIGNED {
            let u = assertion_url(|p| {
                let list: Vec<&str> = "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle".split(',').filter(|f| *f != dropped).collect();
                set(p, "openid.signed", &list.join(","));
            });
            assert_eq!(parse_assertion(&u, NONCE), Err(AssertionError::NotSigned), "{dropped}");
        }
        assert_eq!(parse_assertion(&assertion_url(|p| p.retain(|(k, _)| k != "openid.sig")), NONCE), Err(AssertionError::NotSigned));
    }

    #[test]
    fn declining_in_the_steam_window_is_a_cancel() {
        let u = assertion_url(|p| set(p, "openid.mode", "cancel"));
        assert_eq!(parse_assertion(&u, NONCE), Err(AssertionError::Cancelled));
        assert_eq!(classify_navigation(&u, NONCE), SteamNav::BadReturn);
    }

    #[test]
    fn the_verification_form_repeats_every_field_with_the_mode_changed() {
        let a = parse_assertion(&assertion_url(|_| {}), NONCE).unwrap();
        let form = verification_form(&a);
        assert_eq!(form.len(), a.params.len());
        let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("openid.mode"), Some("check_authentication"));
        assert_eq!(get("openid.sig"), Some("c2ln+/="));
        assert_eq!(get("openid.claimed_id"), Some("https://steamcommunity.com/openid/id/76561198000000000"));
        assert!(form.iter().all(|(k, _)| k.starts_with("openid.")));
    }

    #[test]
    fn only_is_valid_true_counts() {
        assert!(reply_is_valid("ns:http://specs.openid.net/auth/2.0\nis_valid:true\n"));
        assert!(!reply_is_valid("ns:http://specs.openid.net/auth/2.0\nis_valid:false\n"));
        assert!(!reply_is_valid(""));
        assert!(!reply_is_valid("is_valid:true\nis_valid:false"));
        assert!(!reply_is_valid("<html>is_valid:true</html>"));
    }

    #[test]
    fn the_window_may_show_steam_and_its_captcha_and_nothing_else() {
        let allow = |s: &str| is_allowed_host(&Url::parse(s).unwrap());
        assert!(allow("https://steamcommunity.com/openid/login?x=1"));
        assert!(allow("https://community.cloudflare.steamstatic.com/public/css/x.css"));
        assert!(allow("https://newassets.hcaptcha.com/captcha"));
        assert!(allow("about:blank"));
        assert!(!allow("http://steamcommunity.com/"));
        assert!(!allow("https://steamcommunity.com.evil.example/"));
        assert!(!allow("https://evil.example/steamcommunity.com"));
        assert!(!allow("https://steamcommunity.com:8443/"));
        assert!(!allow("https://user@steamcommunity.com/"));
        assert!(!allow("https://127.0.0.1/"));
    }

    #[test]
    fn navigations_sort_into_allow_block_and_the_assertion() {
        assert_eq!(classify_navigation(&Url::parse("https://steamcommunity.com/openid/login").unwrap(), NONCE), SteamNav::Allow);
        assert_eq!(classify_navigation(&Url::parse("https://example.com/").unwrap(), NONCE), SteamNav::Block);
        assert!(matches!(classify_navigation(&assertion_url(|_| {}), NONCE), SteamNav::Assertion(a) if a.steam_id == ID));
        assert_eq!(classify_navigation(&Url::parse(&return_to(NONCE)).unwrap(), NONCE), SteamNav::BadReturn);
    }
}
