//! The browser sign-in's way back (RFC 8252 loopback redirect), shared by Google Drive and the Microsoft
//! sign-in for Xbox: a PKCE pair, and a one-shot listener on 127.0.0.1 that answers the browser with a
//! short page and hands over the code. A request carrying another `state` is not ours and is ignored, so
//! a stray local request can't end the sign-in.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use sha2::{Digest, Sha256};

pub fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A PKCE verifier and its S256 challenge.
pub fn pkce() -> (String, String) {
    let verifier = b64url(&crate::device_sync::random_bytes::<48>());
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// A fresh `state` for one sign-in.
pub fn state() -> String {
    b64url(&crate::device_sync::random_bytes::<16>())
}

/// What the browser sent to the loopback address: the code, or `who`'s refusal, when the state matches.
pub fn code_from_request(head: &str, state: &str, who: &str) -> Option<Result<String>> {
    let target = head.lines().next()?.split_whitespace().nth(1)?;
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    let got_state = get("state")?;
    if got_state != state {
        return None;
    }
    if let Some(e) = get("error") {
        return Some(Err(anyhow!("{who} refused the sign-in: {e}")));
    }
    get("code").map(Ok)
}

/// The words the browser tab shows once the sign-in came back, or did not.
pub struct Pages<'a> {
    pub ok: &'a str,
    pub not_ours: &'a str,
}

/// Waits up to `wait` for the browser; `stopped` ends the wait early (Delete all began).
pub fn wait_for_code(listener: &TcpListener, state: &str, who: &str, pages: &Pages, wait: Duration, stopped: &dyn Fn() -> bool) -> Result<String> {
    listener.set_nonblocking(true)?;
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if stopped() {
            bail!("the sign-in was stopped");
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let outcome = code_from_request(&String::from_utf8_lossy(&buf[..n]), state, who);
        let page = if matches!(outcome, Some(Ok(_))) { pages.ok } else { pages.not_ours };
        let body = format!("<!doctype html><meta charset=utf-8><title>Moth</title><body style=\"font-family:sans-serif;padding:2rem\">{page}");
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        if let Some(result) = outcome {
            return result;
        }
    }
    bail!("sign-in timed out")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_the_hash_of_the_verifier() {
        let (verifier, challenge) = pkce();
        assert_eq!(challenge, b64url(&Sha256::digest(verifier.as_bytes())));
        assert!(verifier.len() >= 43);
        assert_ne!(state(), state());
    }

    #[test]
    fn only_a_request_with_the_right_state_gives_a_code() {
        assert_eq!(code_from_request("GET /?code=abc&state=st HTTP/1.1\r\n", "st", "X").unwrap().unwrap(), "abc");
        assert!(code_from_request("GET /?code=abc&state=other HTTP/1.1\r\n", "st", "X").is_none());
        let refused = code_from_request("GET /?error=access_denied&state=st HTTP/1.1\r\n", "st", "Microsoft").unwrap().unwrap_err();
        assert_eq!(refused.to_string(), "Microsoft refused the sign-in: access_denied");
        assert!(code_from_request("GET /favicon.ico HTTP/1.1\r\n", "st", "X").is_none());
    }

    #[test]
    fn a_stopped_wait_ends_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let started = Instant::now();
        let pages = Pages { ok: "ok", not_ours: "no" };
        assert!(wait_for_code(&listener, "st", "X", &pages, Duration::from_secs(30), &|| true).is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
