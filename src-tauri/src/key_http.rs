//! One authenticated GET for the key-based connectors (itch.io, OpenXBL). The key travels only in
//! a header marked sensitive, never in the URL, and no error carries reqwest's text: every failure
//! is a variant that becomes a fixed sentence. Redirects are not followed, so a custom header like
//! `X-Authorization` can never be forwarded to another host. See src-tauri/README.md "itch.io and
//! Xbox connectors".

use std::time::Duration;

use moth_core::i18n::Lang;
use moth_core::api_key::{explain_status, unreachable_text, unreadable_text};
use moth_core::stores::Store;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION};
use serde_json::Value;

/// Where the connectors send their calls. Tests point both at a local stub server.
#[derive(Clone)]
pub struct ConnectorNet {
    pub itch: String,
    pub xbox: String,
    pub timeout: Duration,
}

impl Default for ConnectorNet {
    fn default() -> Self {
        ConnectorNet { itch: "https://api.itch.io".into(), xbox: "https://xbl.io/api/v2".into(), timeout: Duration::from_secs(30) }
    }
}

impl ConnectorNet {
    pub fn base(&self, store: Store) -> &str {
        if store == Store::Xbox { &self.xbox } else { &self.itch }
    }
}

/// Why a call produced no JSON. Never holds a URL, a header or a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Status(u16),
    Unreachable,
    Unreadable,
    /// The key could not be put in a header (it was checked first, so this should not happen).
    BadKey,
}

impl Failure {
    pub fn sentence(self, lang: Lang, store: Store) -> String {
        match self {
            Failure::Status(code) => explain_status(lang, store, code),
            Failure::Unreachable => unreachable_text(lang, store),
            Failure::Unreadable => unreadable_text(lang, store),
            Failure::BadKey => explain_status(lang, store, 401),
        }
    }
}

fn auth_headers(store: Store, key: &str) -> Result<HeaderMap, Failure> {
    let (name, value) = if store == Store::Xbox { (HeaderName::from_static("x-authorization"), key.to_string()) } else { (AUTHORIZATION, format!("Bearer {key}")) };
    let mut secret = HeaderValue::from_str(&value).map_err(|_| Failure::BadKey)?;
    secret.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(name, secret);
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    Ok(headers)
}

pub fn client(timeout: Duration) -> Result<reqwest::blocking::Client, Failure> {
    reqwest::blocking::Client::builder().timeout(timeout).redirect(reqwest::redirect::Policy::none()).build().map_err(|_| Failure::Unreachable)
}

fn host_and_path(url: &str) -> String {
    reqwest::Url::parse(url).map(|u| format!("{}{}", u.host_str().unwrap_or("?"), u.path())).unwrap_or_else(|_| "?".into())
}

pub fn get_json(client: &reqwest::blocking::Client, store: Store, url: &str, key: &str) -> Result<Value, Failure> {
    get_json_capped(client, store, url, key, crate::bounded::PAGE)
}

/// `get_json` for an answer that holds a whole library (OpenXBL's title list), read under `cap`.
pub fn get_json_capped(client: &reqwest::blocking::Client, store: Store, url: &str, key: &str, cap: u64) -> Result<Value, Failure> {
    let started = std::time::Instant::now();
    let call = host_and_path(url);
    let resp = client.get(url).headers(auth_headers(store, key)?).send().map_err(|_| {
        log::warn!("request failed store={} call={call} ms={} reason=unreachable", store.name(), started.elapsed().as_millis());
        Failure::Unreachable
    })?;
    let status = resp.status();
    log::info!("request store={} call={call} status={} ms={}", store.name(), status.as_u16(), started.elapsed().as_millis());
    if !status.is_success() {
        return Err(Failure::Status(status.as_u16()));
    }
    crate::bounded::json(resp, cap).map_err(|_| {
        log::warn!("request answer unreadable store={} call={call}", store.name());
        Failure::Unreadable
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::serve;

    const KEY: &str = "SECRETKEY0123456789abcdef0123456789";

    #[test]
    fn itch_sends_a_bearer_header_and_xbox_an_x_authorization_header_and_neither_puts_the_key_in_the_url() {
        let stub = serve(|_| (200, r#"{"ok":true}"#.into()));
        let c = client(Duration::from_secs(5)).unwrap();
        get_json(&c, Store::Itch, &format!("{}/profile", stub.base), KEY).unwrap();
        get_json(&c, Store::Xbox, &format!("{}/account", stub.base), KEY).unwrap();
        let (requests, heads) = (stub.requests(), stub.heads());
        assert!(requests.iter().all(|r| !r.contains(KEY)));
        let lower = |i: usize| heads[i].to_lowercase();
        assert!(lower(0).contains(&format!("authorization: bearer {}", KEY.to_lowercase())));
        assert!(lower(1).contains(&format!("x-authorization: {}", KEY.to_lowercase())) && !lower(1).contains("bearer"));
    }

    #[test]
    fn failures_are_fixed_sentences_without_the_key_or_the_address() {
        let stub = serve(|t| match t {
            "/401" => (401, "{}".into()),
            "/429" => (429, "{}".into()),
            "/redirect" => (302, "{}".into()),
            _ => (200, "not json".into()),
        });
        let c = client(Duration::from_secs(5)).unwrap();
        let go = |path: &str| get_json(&c, Store::Itch, &format!("{}{path}", stub.base), KEY).unwrap_err();
        assert_eq!(go("/401"), Failure::Status(401));
        assert_eq!(go("/429").sentence(Lang::English, Store::Itch), "itch.io got too many requests. Try again later.");
        assert_eq!(go("/redirect"), Failure::Status(302));
        assert_eq!(go("/junk"), Failure::Unreadable);
        let huge = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(vec![b' '; crate::bounded::PAGE as usize + 1], "application/json"));
        assert_eq!(get_json(&c, Store::Itch, &format!("{}/profile", huge.base), KEY).unwrap_err(), Failure::Unreadable, "an answer over 8 MB");
        let dead = get_json(&c, Store::Xbox, &format!("http://127.0.0.1:1/x?k={KEY}"), KEY).unwrap_err();
        assert_eq!(dead, Failure::Unreachable);
        for f in [dead, Failure::Unreadable, Failure::Status(500), Failure::BadKey] {
            let text = f.sentence(Lang::English, Store::Xbox);
            assert!(!text.contains(KEY) && !text.contains("127.0.0.1") && !format!("{f:?}").contains(KEY), "{text}");
        }
        assert!(Failure::Unreachable.sentence(Lang::English, Store::Xbox).contains("OpenXBL"));
    }

    #[test]
    fn a_title_list_over_8_mb_is_read_under_the_library_cap() {
        let mut body = br#"{"titles":[],"pad":""#.to_vec();
        body.resize(crate::bounded::PAGE as usize + 1, b'x');
        body.extend_from_slice(br#""}"#);
        let stub = crate::stub_http::serve_raw(move |_| crate::stub_http::Answer::bytes(body.clone(), "application/json"));
        let c = client(Duration::from_secs(30)).unwrap();
        let url = format!("{}/achievements", stub.base);
        assert_eq!(get_json(&c, Store::Xbox, &url, KEY).unwrap_err(), Failure::Unreadable, "a page cap refuses it");
        assert_eq!(get_json_capped(&c, Store::Xbox, &url, KEY, crate::bounded::LIBRARY).unwrap()["titles"], serde_json::json!([]));
    }
}
