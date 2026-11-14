//! The one HTTP helper every cover download goes through (Steam, GOG, Lutris.net, SteamGridDB). It
//! refuses any address that is not on the allow-list in `moth_core::art_hosts` before sending,
//! follows at most three redirects and only to listed hosts, identifies Moth by name and version,
//! caps the body and checks the content type. The SteamGridDB key is attached only to a call that
//! asks for it (`Want::ApiJson`) and only for the API address. A failure carries no address and no
//! error text: callers learn only "nothing there" or "try again later". See src-tauri/README.md
//! "Art for every game".

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use moth_core::art_hosts::is_allowed_art_url;
use moth_core::art_image::MAX_ART_BYTES;

const MAX_JSON_BYTES: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub enum Reply {
    Body(Vec<u8>),
    /// The server answered 404 or 410: there is nothing at this address.
    NotFound,
    /// The server refused this one request (400, 414 or 422): about this address only, not about the caller.
    Declined,
    /// The server answered but not with a usable body (wrong type such as a sign-in page, too large, a 401/403 refusal, a redirect or an address off the list).
    Unusable,
    /// The network failed or the server is busy; try again another time.
    Transient,
}

/// What the caller expects back, which decides the size cap and the content types accepted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    Json,
    /// A JSON call to the SteamGridDB API: the only kind that carries the person's key.
    ApiJson,
    Image,
}

impl Want {
    fn limit(self) -> usize {
        match self {
            Want::Json | Want::ApiJson => MAX_JSON_BYTES,
            Want::Image => MAX_ART_BYTES,
        }
    }

    fn accepts(self, content_type: &str) -> bool {
        let ct = content_type.to_ascii_lowercase();
        match self {
            Want::Json | Want::ApiJson => ct.contains("json") || ct.starts_with("text/plain"),
            Want::Image => ct.starts_with("image/") || ct.contains("octet-stream"),
        }
    }
}

pub trait Fetcher: Sync {
    fn get(&self, url: &str, want: Want) -> Reply;

    /// True once SteamGridDB answered 401 to the person's key: the key is wrong or revoked,
    /// so asking again this run is pointless and nothing may be remembered as "no cover".
    fn key_rejected(&self) -> bool {
        false
    }
}

pub struct HttpFetcher {
    client: Option<reqwest::blocking::Client>,
    /// Tests only: extra origins (local stub servers) count as allowed; the first one plays the API host.
    extra_origins: Vec<String>,
    /// The person's SteamGridDB key. Sent as a Bearer header only by a `Want::ApiJson` call to the API
    /// address (`sgdb_may_send_key`), and marked sensitive so it is not printed.
    sgdb_key: Option<String>,
    rejected: AtomicBool,
}

fn allowed(extra_origins: &[String], url: &str) -> bool {
    is_allowed_art_url(url) || extra_origins.iter().any(|o| url == o || url.starts_with(&format!("{o}/")))
}

fn build_client(extra_origins: Vec<String>) -> Option<reqwest::blocking::Client> {
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS || !allowed(&extra_origins, attempt.url().as_str()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    reqwest::blocking::Client::builder()
        .user_agent(concat!("Moth/", env!("CARGO_PKG_VERSION")))
        .timeout(TOTAL_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .redirect(policy)
        .build()
        .ok()
}

impl HttpFetcher {
    pub fn new() -> Self {
        HttpFetcher { client: build_client(Vec::new()), extra_origins: Vec::new(), sgdb_key: None, rejected: AtomicBool::new(false) }
    }

    #[cfg(test)]
    pub fn for_stub(origin: &str) -> Self {
        Self::for_stubs(&[origin])
    }

    #[cfg(test)]
    pub fn for_stubs(origins: &[&str]) -> Self {
        let origins: Vec<String> = origins.iter().map(|o| o.to_string()).collect();
        HttpFetcher { client: build_client(origins.clone()), extra_origins: origins, sgdb_key: None, rejected: AtomicBool::new(false) }
    }

    pub fn with_sgdb_key(mut self, key: Option<String>) -> Self {
        self.sgdb_key = key.filter(|k| !k.is_empty());
        self
    }

    pub(crate) fn key_goes_to(&self, url: &str) -> bool {
        moth_core::art_sources::sgdb_may_send_key(url) || self.extra_origins.first().is_some_and(|o| url.starts_with(&format!("{o}/api/v2/")))
    }
}

impl Default for HttpFetcher {
    fn default() -> Self {
        Self::new()
    }
}

fn read_capped(resp: reqwest::blocking::Response, limit: usize) -> Reply {
    if resp.content_length().is_some_and(|n| n > limit as u64) {
        return Reply::Unusable;
    }
    let mut body = Vec::new();
    match resp.take(limit as u64 + 1).read_to_end(&mut body) {
        Ok(_) if body.len() > limit => Reply::Unusable,
        Ok(_) => Reply::Body(body),
        Err(_) => Reply::Transient,
    }
}

fn classify(status: reqwest::StatusCode) -> Option<Reply> {
    if status.is_success() {
        None
    } else if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() || status == reqwest::StatusCode::REQUEST_TIMEOUT {
        Some(Reply::Transient)
    } else if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
        Some(Reply::NotFound)
    } else if matches!(status.as_u16(), 400 | 414 | 422) {
        Some(Reply::Declined)
    } else {
        Some(Reply::Unusable)
    }
}

impl Fetcher for HttpFetcher {
    fn get(&self, url: &str, want: Want) -> Reply {
        if !allowed(&self.extra_origins, url) {
            return Reply::Unusable;
        }
        let Some(client) = &self.client else { return Reply::Transient };
        let mut request = client.get(url);
        let keyed = want == Want::ApiJson && self.key_goes_to(url);
        if let Some(key) = self.sgdb_key.as_deref().filter(|_| keyed) {
            if let Ok(mut value) = reqwest::header::HeaderValue::from_str(&format!("Bearer {key}")) {
                value.set_sensitive(true);
                request = request.header(reqwest::header::AUTHORIZATION, value);
            }
        }
        let Ok(resp) = request.send() else { return Reply::Transient };
        if keyed && resp.status() == reqwest::StatusCode::UNAUTHORIZED && self.key_goes_to(resp.url().as_str()) {
            self.rejected.store(true, Ordering::SeqCst);
        }
        if let Some(reply) = classify(resp.status()) {
            return reply;
        }
        let content_type = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        if !content_type.is_empty() && !want.accepts(content_type) {
            return Reply::Unusable;
        }
        read_capped(resp, want.limit())
    }

    fn key_rejected(&self) -> bool {
        self.rejected.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_raw, Answer};

    fn fetch(stub: &crate::stub_http::Stub, path: &str, want: Want) -> Reply {
        HttpFetcher::for_stub(&stub.base).get(&format!("{}{path}", stub.base), want)
    }

    fn body(r: Reply) -> Option<Vec<u8>> {
        match r {
            Reply::Body(b) => Some(b),
            _ => None,
        }
    }

    #[test]
    fn a_listed_server_answers_and_moth_names_itself() {
        let stub = serve_raw(|_| Answer::json("{}"));
        assert_eq!(body(fetch(&stub, "/a", Want::Json)), Some(b"{}".to_vec()));
        let head = stub.heads().remove(0).to_lowercase();
        assert!(head.contains(&format!("user-agent: moth/{}", env!("CARGO_PKG_VERSION"))), "{head}");
    }

    #[test]
    fn addresses_off_the_list_are_never_requested() {
        let stub = serve_raw(|_| Answer::json("{}"));
        let net = HttpFetcher::for_stub(&stub.base);
        for url in [format!("{}.evil.example/a", stub.base), "http://lutris.net/a".to_string(), "https://evil.example/a".to_string(), "file:///etc/passwd".to_string()] {
            assert!(matches!(net.get(&url, Want::Json), Reply::Unusable), "{url}");
        }
        assert!(stub.requests().is_empty());
    }

    #[test]
    fn a_redirect_to_an_unlisted_host_is_not_followed() {
        let stub = serve_raw(|t| if t == "/go" { Answer::redirect("http://127.0.0.2:9/elsewhere") } else { Answer::json("{}") });
        assert!(matches!(fetch(&stub, "/go", Want::Json), Reply::Unusable | Reply::NotFound));
        assert_eq!(stub.requests(), ["/go"]);
    }

    #[test]
    fn a_redirect_inside_the_list_is_followed_up_to_three_times() {
        let stub = serve_raw(|t| match t {
            "/a" => Answer::redirect("/b"),
            "/b" => Answer::redirect("/c"),
            "/c" => Answer::json("{\"ok\":1}"),
            "/loop" => Answer::redirect("/loop"),
            _ => Answer::status(404),
        });
        let origin = &stub.base;
        let net = HttpFetcher::for_stub(origin);
        let relative = |p: &str| net.get(&format!("{origin}{p}"), Want::Json);
        assert!(matches!(relative("/a"), Reply::Body(_)));
        assert!(matches!(relative("/loop"), Reply::Transient | Reply::NotFound | Reply::Unusable), "a redirect loop ends");
    }

    #[test]
    fn statuses_become_nothing_there_or_try_later() {
        let stub = serve_raw(|t| Answer::status(t.trim_start_matches('/').parse().unwrap_or(500)));
        for (path, expect_missing) in [("/404", true), ("/403", false), ("/410", true), ("/429", false), ("/500", false), ("/503", false)] {
            let r = fetch(&stub, path, Want::Json);
            assert_eq!(matches!(r, Reply::NotFound), expect_missing, "{path}");
            assert!(matches!(r, Reply::NotFound | Reply::Transient | Reply::Unusable | Reply::Declined));
        }
        assert!(matches!(fetch(&stub, "/403", Want::Json), Reply::Unusable));
        for path in ["/400", "/414", "/422"] {
            assert!(matches!(fetch(&stub, path, Want::Json), Reply::Declined), "{path}");
        }
        for path in ["/402", "/405", "/407", "/411", "/413", "/415", "/421", "/426", "/428", "/431", "/451"] {
            assert!(matches!(fetch(&stub, path, Want::Json), Reply::Unusable), "{path}");
        }
        assert!(matches!(fetch(&stub, "/401", Want::Json), Reply::Unusable));
        assert!(matches!(HttpFetcher::new().get("https://api.gog.com.invalid./x", Want::Json), Reply::Unusable));
    }

    #[test]
    fn the_wrong_content_type_or_too_large_a_body_is_unusable() {
        let stub = serve_raw(|t| match t {
            "/html" => Answer { content_type: "text/html", ..Answer::image(vec![0xff, 0xd8, 0xff]) },
            "/big" => Answer::image(vec![7; MAX_ART_BYTES + 1]),
            "/edge" => Answer::image(vec![7; MAX_ART_BYTES]),
            "/json-as-image" => Answer::json("{}"),
            _ => Answer::image(vec![1, 2, 3]),
        });
        assert!(matches!(fetch(&stub, "/html", Want::Image), Reply::Unusable));
        assert!(matches!(fetch(&stub, "/big", Want::Image), Reply::Unusable));
        assert_eq!(body(fetch(&stub, "/edge", Want::Image)).map(|b| b.len()), Some(MAX_ART_BYTES));
        assert!(matches!(fetch(&stub, "/json-as-image", Want::Image), Reply::Unusable));
        assert_eq!(body(fetch(&stub, "/ok", Want::Image)), Some(vec![1, 2, 3]));
        assert!(matches!(fetch(&stub, "/ok", Want::Json), Reply::Unusable), "an image is not JSON");
    }

    #[test]
    fn an_unreachable_server_is_a_transient_failure() {
        let net = HttpFetcher::for_stub("http://127.0.0.1:1");
        assert!(matches!(net.get("http://127.0.0.1:1/x", Want::Json), Reply::Transient));
    }

    fn sees_authorization(head: &str) -> bool {
        head.to_lowercase().contains("authorization:")
    }

    #[test]
    fn the_key_is_sent_only_by_an_api_call_and_never_to_an_image_or_plain_json_call() {
        let stub = serve_raw(|_| Answer::json("{}"));
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("secret".into()));
        net.get(&format!("{}/api/v2/x", stub.base), Want::ApiJson);
        net.get(&format!("{}/api/v2/x", stub.base), Want::Json);
        net.get(&format!("{}/api/v2/x", stub.base), Want::Image);
        net.get(&format!("{}/other", stub.base), Want::ApiJson);
        let seen: Vec<bool> = stub.heads().iter().map(|h| sees_authorization(h)).collect();
        assert_eq!(seen, [true, false, false, false], "only the API call that asked for it carried the key");
        assert!(stub.heads()[0].to_lowercase().contains("authorization: bearer secret"));
    }

    #[test]
    fn a_401_to_the_key_is_remembered_but_other_refusals_are_not() {
        for (path, rejected) in [("/api/v2/401", true), ("/api/v2/403", false), ("/api/v2/404", false), ("/api/v2/500", false)] {
            let stub = serve_raw(|t| Answer::status(t.rsplit('/').next().and_then(|s| s.parse().ok()).unwrap_or(500)));
            let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
            net.get(&format!("{}{path}", stub.base), Want::ApiJson);
            assert_eq!(net.key_rejected(), rejected, "{path}");
        }
        let stub = serve_raw(|_| Answer::status(403));
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        net.get(&format!("{}/img.png", stub.base), Want::Image);
        assert!(!net.key_rejected(), "a refusal of a keyless call says nothing about the key");
    }

    #[test]
    fn a_401_from_another_server_after_a_redirect_is_not_the_keys_fault() {
        let elsewhere = serve_raw(|_| Answer::status(401));
        let target = format!("{}/api/v2/landing", elsewhere.base);
        let api = serve_raw(move |_| Answer::redirect(&target));
        let net = HttpFetcher::for_stubs(&[&api.base, &elsewhere.base]).with_sgdb_key(Some("secret".into()));
        net.get(&format!("{}/api/v2/start", api.base), Want::ApiJson);
        assert!(!net.key_rejected());
    }

    #[test]
    fn the_key_does_not_follow_a_redirect_to_another_server() {
        let image_host = serve_raw(|_| Answer::json("{}"));
        let target = format!("{}/api/v2/landing", image_host.base);
        let api = serve_raw(move |_| Answer::redirect(&target));
        let net = HttpFetcher::for_stubs(&[&api.base, &image_host.base]).with_sgdb_key(Some("secret".into()));
        assert!(matches!(net.get(&format!("{}/api/v2/start", api.base), Want::ApiJson), Reply::Body(_)));
        assert!(sees_authorization(&api.heads()[0]), "the first request carried the key");
        assert_eq!(image_host.heads().len(), 1, "the redirect was followed");
        assert!(!sees_authorization(&image_host.heads()[0]), "reqwest drops Authorization when the host or port changes");
    }
}
