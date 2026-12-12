use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use moth_core::stores::Store;
use serde_json::Value;

use crate::bounded;

/// Runs one connector call under its own operation id and leaves one line: store, call template (host and
/// path, never the query), time, items counted. No items counted is a warning.
pub(crate) fn traced<T>(store: &str, call: &str, count: fn(&T) -> usize, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let _op = crate::diag::op("fetch");
    let started = std::time::Instant::now();
    let result = run();
    let ms = started.elapsed().as_millis();
    match &result {
        Ok(found) if count(found) == 0 => log::warn!("request store={store} call={call} ms={ms} items=0"),
        Ok(found) => log::info!("request store={store} call={call} ms={ms} items={}", count(found)),
        Err(e) => log::warn!("request failed store={store} call={call} ms={ms} reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
    }
    result
}

pub(crate) const USER_AGENT: &str = concat!("Moth/", env!("CARGO_PKG_VERSION"), " (+https://github.com/", moth_core::public_repo!(), ")");

pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static TOKEN_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
static HTTP_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
static PLAIN_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();

/// The sign-in client: never follows a redirect. Built once and shared, so connections are pooled.
pub(crate) fn token_client() -> Result<reqwest::blocking::Client> {
    if let Some(c) = TOKEN_CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::blocking::Client::builder().user_agent(USER_AGENT).connect_timeout(CONNECT_TIMEOUT).redirect(reqwest::redirect::Policy::none()).build().context("could not set up a safe connection for the sign-in")?;
    Ok(TOKEN_CLIENT.get_or_init(|| built).clone())
}

/// The client for GOG and Epic calls: it names itself, as GOG's bot filter expects of a client.
pub(crate) fn http_client() -> reqwest::blocking::Client {
    HTTP_CLIENT.get_or_init(|| reqwest::blocking::Client::builder().user_agent(USER_AGENT).connect_timeout(CONNECT_TIMEOUT).build().unwrap_or_else(|_| reqwest::blocking::Client::new())).clone()
}

/// The client for Steam's Web API and store calls (no user agent of ours, as before).
fn plain_client() -> reqwest::blocking::Client {
    PLAIN_CLIENT.get_or_init(|| reqwest::blocking::Client::builder().connect_timeout(CONNECT_TIMEOUT).build().unwrap_or_else(|_| reqwest::blocking::Client::new())).clone()
}

/// A network error without its URL: reqwest puts the whole request URL, query string included,
/// in its text, and ours carry the Steam key and GOG codes. Everything that can reach the
/// webview goes through this.
pub(crate) fn scrub(e: reqwest::Error) -> anyhow::Error {
    anyhow!("{}", e.without_url())
}

/// The text of a library answer, for `moth_core::store_answer` to judge. An answer that ended at another
/// address (the store sent its sign-in page instead) is a sign-in problem, never a changed format.
fn library_body(resp: reqwest::blocking::Response, asked: &str, store: Store) -> Result<String> {
    let moved = reqwest::Url::parse(asked).is_ok_and(|a| a.host_str() != resp.url().host_str() || a.path() != resp.url().path());
    if moved {
        bail!("{} sent another page instead of the library. Sign in again if it keeps happening.", store.name());
    }
    Ok(bounded::text(resp, bounded::LIBRARY)?)
}

fn access_token<'a>(auth: &'a Value, store: &str) -> Result<&'a str> {
    auth.get("access_token").and_then(Value::as_str).ok_or_else(|| anyhow!("{store} auth missing access_token"))
}

pub(crate) fn read_map(path: &Path) -> Result<serde_json::Map<String, Value>> {
    Ok(crate::json_io::read_json(path)?.as_object().cloned().unwrap_or_default())
}

mod steam;
mod auth;
mod gog;
mod epic;
mod appdetails;
mod art;

pub use steam::*;
pub use auth::*;
pub use gog::*;
pub use epic::*;
pub use appdetails::*;
pub use art::*;

#[cfg(test)]
#[path = "../fetch_answer_tests.rs"]
mod answer_tests;

#[cfg(test)]
#[path = "../fetch_cap_tests.rs"]
mod cap_tests;

#[cfg(test)]
mod tests;
