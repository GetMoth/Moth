//! The licence service's addresses (`worker-licences/`): sealed theme packs, redeem codes and membership renewal. https only, a size cap and a
//! timeout on every call, and nothing at all while Moth's manifest pauses `licences` (`updates::remote_off`).
//! What the answers mean for the app is decided in `licence_upkeep.rs`.

use std::io::Read;
use std::time::Duration;

/// Signed format-2 packs; 0.1.1-0.1.4 keep reading their format-1 packs from `/v1/packs/`.
pub const PACKS_URL: &str = "https://licences.getmoth.app/v1/packs/";
/// Format-2 packs sit beside the format-1 ones under their own name, so 0.1.1-0.1.3 keep getting `<theme>.moththeme`.
pub const PACK_SUFFIX: &str = "-v2.moththeme";
/// The name Moth's update manifest uses to pause every call to the licence service.
pub const PAUSE: &str = "licences";
pub const MAX_PACK_BYTES: u64 = moth_core::theme_pack::MAX_PACK as u64;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// Moth's manifest asked every copy to leave the licence service alone for now.
    Paused,
    NotHttps,
    Unreachable,
    Status(u16),
    TooLarge,
}

pub fn paused() -> bool {
    crate::updates::remote_off(PAUSE)
}

fn client() -> Result<reqwest::blocking::Client, NetError> {
    let follow = reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && a.url().scheme() == "https" { a.follow() } else { a.stop() });
    reqwest::blocking::Client::builder()
        .redirect(follow)
        .https_only(true)
        .timeout(TIMEOUT)
        .user_agent(format!("Moth/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| NetError::Unreachable)
}

/// Reads at most `max` bytes of a body; one byte more is `TooLarge`.
fn capped(response: reqwest::blocking::Response, max: u64) -> Result<Vec<u8>, NetError> {
    if response.content_length().is_some_and(|n| n > max) {
        return Err(NetError::TooLarge);
    }
    let mut body = Vec::new();
    response.take(max + 1).read_to_end(&mut body).map_err(|_| NetError::Unreachable)?;
    if body.len() as u64 > max {
        return Err(NetError::TooLarge);
    }
    Ok(body)
}

/// The sealed pack at `url`, as served; it is opened and checked by `theme_packs::import`.
pub fn fetch_pack_from(url: &str) -> Result<Vec<u8>, NetError> {
    if paused() {
        return Err(NetError::Paused);
    }
    if !url.starts_with("https://") {
        return Err(NetError::NotHttps);
    }
    let response = client()?.get(url).send().map_err(|_| NetError::Unreachable)?;
    if !response.status().is_success() {
        return Err(NetError::Status(response.status().as_u16()));
    }
    capped(response, MAX_PACK_BYTES)
}

/// One theme's sealed pack from the licence service. The id was checked by `theme_packs` before it got here.
pub fn fetch_pack(theme: &str) -> Result<Vec<u8>, NetError> {
    fetch_pack_from(&format!("{PACKS_URL}{theme}{PACK_SUFFIX}"))
}

pub const REDEEM_URL: &str = "https://licences.getmoth.app/v1/redeem";
/// A licence token is at most 8 KB (`moth_core::licence`); the answer around it is small.
const MAX_ANSWER_BYTES: u64 = 16 * 1024;

/// What the service said about a redeem code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redeemed {
    Token(String),
    Unknown,
    UsedUp,
}

#[derive(serde::Deserialize)]
struct TokenAnswer {
    token: String,
}

/// Posts `{"token"|"code": …}`-style JSON and reads a capped JSON answer's `token`; other statuses come back as `Status`.
fn post_for_token(url: &str, body: &serde_json::Value) -> Result<String, NetError> {
    if paused() {
        return Err(NetError::Paused);
    }
    if !url.starts_with("https://") {
        return Err(NetError::NotHttps);
    }
    let response = client()?.post(url).json(body).send().map_err(|_| NetError::Unreachable)?;
    if !response.status().is_success() {
        return Err(NetError::Status(response.status().as_u16()));
    }
    let bytes = capped(response, MAX_ANSWER_BYTES)?;
    serde_json::from_slice::<TokenAnswer>(&bytes).map(|a| a.token).map_err(|_| NetError::Unreachable)
}

/// One use of a redeem code (already normalised by `moth_core::licence::redeem_code`): the licence it gives, or why not.
pub fn redeem_at(url: &str, code: &str) -> Result<Redeemed, NetError> {
    match post_for_token(url, &serde_json::json!({ "code": code })) {
        Ok(token) => Ok(Redeemed::Token(token)),
        Err(NetError::Status(404)) => Ok(Redeemed::Unknown),
        Err(NetError::Status(410)) => Ok(Redeemed::UsedUp),
        Err(e) => Err(e),
    }
}

pub fn redeem(code: &str) -> Result<Redeemed, NetError> {
    redeem_at(REDEEM_URL, code)
}

pub const REFRESH_URL: &str = "https://licences.getmoth.app/v1/refresh";

/// What the service said about renewing a membership key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refreshed {
    /// A newer copy of the same key (same id).
    Token(String),
    /// 402: the membership was not paid again, or the key cannot be renewed (one from a redeem code).
    Lapsed,
}

pub fn refresh_at(url: &str, token: &str) -> Result<Refreshed, NetError> {
    match post_for_token(url, &serde_json::json!({ "token": token })) {
        Ok(token) => Ok(Refreshed::Token(token)),
        Err(NetError::Status(402)) => Ok(Refreshed::Lapsed),
        Err(e) => Err(e),
    }
}

pub fn refresh(token: &str) -> Result<Refreshed, NetError> {
    refresh_at(REFRESH_URL, token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_http_address_is_never_asked() {
        assert_eq!(fetch_pack_from("http://licences.getmoth.app/v1/packs/void-v2.moththeme"), Err(NetError::NotHttps));
        assert!(PACKS_URL.starts_with("https://"));
        assert_eq!(redeem_at("http://licences.getmoth.app/v1/redeem", "MOTH-0000-0000-0000-0000"), Err(NetError::NotHttps));
        assert!(REDEEM_URL.starts_with("https://"));
        assert_eq!(refresh_at("http://licences.getmoth.app/v1/refresh", "MOTH-LICENCE-1.a.b"), Err(NetError::NotHttps));
        assert!(REFRESH_URL.starts_with("https://"));
    }
}
