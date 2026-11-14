//! What a failed command tells the page (A24). The code lets the page tell "busy" from "not found"; the
//! message is wording that is safe to show; the detail is the raw text, which stays on this side and goes
//! to the developer log. `classify` turns the plain-string errors the command bodies still produce into
//! those three parts. See src-tauri/README.md "IPC errors".

use serde::{Deserialize, Serialize};

use crate::background::Refusal;
use crate::error_catalog::{classify as classify_catalog, CatalogKind, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotFound,
    Busy,
    Wiping,
    Locked,
    Invalid,
    Network,
    Internal,
    PictureGone,
}

impl ErrorCode {
    pub fn token(self) -> &'static str {
        match self {
            ErrorCode::NotFound => "not_found",
            ErrorCode::Busy => "busy",
            ErrorCode::Wiping => "wiping",
            ErrorCode::Locked => "locked",
            ErrorCode::Invalid => "invalid",
            ErrorCode::Network => "network",
            ErrorCode::Internal => "internal",
            ErrorCode::PictureGone => "picture_gone",
        }
    }
}

/// The three parts of a failure. `detail` is the raw text when the message was replaced; the page never
/// receives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classified {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

pub const SOMETHING_WENT_WRONG: &str = "Something went wrong. Try again, and if it keeps happening, send a problem report.";
pub const COULDNT_REACH: &str = "Moth couldn't reach the service. Check your internet connection and try again.";

const TECHNICAL: &[&str] = &[
    "os error",
    "sqlite",
    "rusqlite",
    "no such file",
    "permission denied",
    "access is denied",
    "error sending request",
    "error decoding",
    "expected value at line",
    "invalid type:",
    "missing field",
    "unknown variant",
    "unknown field",
    "called `",
    "panicked",
    "builder error",
    "hyper",
    "reqwest",
    "dns error",
    "connect error",
    "io error",
    "invalid utf-8",
    "invalid digit",
    "relative url without a base",
    "unexpected end of",
    "poisoned",
    "::",
    "{:?}",
    "{ ",
];

const NETWORK: &[&str] = &[
    "error sending request",
    "dns error",
    "failed to lookup address",
    "timed out",
    "connection refused",
    "connection reset",
    "connection closed",
    "network is unreachable",
    "no route to host",
    "certificate",
    "tls handshake",
    "couldn't reach",
    "could not reach",
    "can't reach",
];

const INVALID: &[&str] = &["isn't a valid", "is not a valid", "not a valid", "can't be empty", "cannot be empty", "must be ", "too long", "too short", "unknown store", "only gog/epic"];

const NOT_FOUND: &[&str] = &["not found", "no game with", "no such game", "isn't in your library", "is not in your library", "doesn't exist", "does not exist"];

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

fn looks_like_a_path(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | ':' | '`'));
        (word.starts_with('/') && word[1..].contains('/')) || word.contains(":\\") || word.starts_with("\\\\") || word.starts_with("~/")
    })
}

/// True when the text reads like a Rust or library error, a file path or a dump, not like a sentence
/// written for a person.
pub fn is_technical(text: &str) -> bool {
    let lower = text.to_lowercase();
    has_any(&lower, TECHNICAL) || looks_like_a_path(text)
}

/// Drops the query part of every web address, so a key in a link cannot reach a log line.
pub fn without_url_queries(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let (head, tail) = rest.split_at(i);
        out.push_str(head);
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | '>')).unwrap_or(tail.len());
        let (url, after) = tail.split_at(end);
        if url.starts_with("http://") || url.starts_with("https://") {
            let cut = url.find(['?', '#']).unwrap_or(url.len());
            out.push_str(&url[..cut]);
            if cut < url.len() {
                out.push_str("?...");
            }
        } else {
            out.push_str(url);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn catalog_words(kind: CatalogKind) -> String {
    kind.entry().sentence()
}

pub fn classify(text: &str) -> Classified {
    if text == crate::cover_view::PICTURE_GONE {
        return Classified { code: ErrorCode::PictureGone, message: text.to_string(), detail: None };
    }
    let lower = text.to_lowercase();
    for why in [Refusal::Wiping, Refusal::Paused, Refusal::Stopping] {
        if text == why.message() {
            let code = if why == Refusal::Wiping { ErrorCode::Wiping } else { ErrorCode::Busy };
            return Classified { code, message: text.to_string(), detail: None };
        }
    }
    if lower.starts_with("moth is still finishing") {
        return Classified { code: ErrorCode::Busy, message: text.to_string(), detail: None };
    }
    let detail = || Some(without_url_queries(text));
    match classify_catalog(text, Source::Other) {
        Some(kind @ (CatalogKind::DatabaseLocked | CatalogKind::SecretStoreLocked)) => {
            return Classified { code: ErrorCode::Locked, message: catalog_words(kind), detail: detail() };
        }
        Some(kind @ CatalogKind::DiskFull) => return Classified { code: ErrorCode::Internal, message: catalog_words(kind), detail: detail() },
        _ => {}
    }
    let technical = is_technical(text);
    if has_any(&lower, NETWORK) {
        return if technical {
            Classified { code: ErrorCode::Network, message: COULDNT_REACH.to_string(), detail: detail() }
        } else {
            Classified { code: ErrorCode::Network, message: text.to_string(), detail: None }
        };
    }
    if technical {
        return Classified { code: ErrorCode::Internal, message: SOMETHING_WENT_WRONG.to_string(), detail: detail() };
    }
    let code = if has_any(&lower, INVALID) {
        ErrorCode::Invalid
    } else if has_any(&lower, NOT_FOUND) {
        ErrorCode::NotFound
    } else {
        ErrorCode::Internal
    };
    Classified { code, message: text.to_string(), detail: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_written_for_people_pass_through() {
        let c = classify("Pick a name first.");
        assert_eq!(c.message, "Pick a name first.");
        assert_eq!(c.detail, None);
        assert_eq!(classify("Type DELETE to confirm.").message, "Type DELETE to confirm.");
    }

    #[test]
    fn raw_errors_are_replaced_and_kept_as_detail() {
        for raw in [
            "no such table: games (code 1)  rusqlite::Error",
            "Permission denied (os error 13)",
            "failed to open /home/alex/.local/share/com.shone93.moth/moth.sqlite3",
            "C:\\Users\\the maintainer\\AppData\\moth.sqlite3 is read-only",
            "expected value at line 1 column 1",
            "invalid type: string \"x\", expected u32",
        ] {
            let c = classify(raw);
            assert_eq!(c.code, ErrorCode::Internal, "{raw}");
            assert_eq!(c.message, SOMETHING_WENT_WRONG, "{raw}");
            assert_eq!(c.detail.as_deref(), Some(raw), "{raw}");
        }
    }

    #[test]
    fn locked_and_full_use_the_catalog_wording() {
        let locked = classify("database is locked");
        assert_eq!(locked.code, ErrorCode::Locked);
        assert_eq!(locked.message, CatalogKind::DatabaseLocked.entry().sentence());
        let full = classify("No space left on device (os error 28)");
        assert_eq!(full.message, CatalogKind::DiskFull.entry().sentence());
        assert!(full.detail.is_some());
        assert_eq!(classify("the secret store is locked: locked").code, ErrorCode::Locked);
    }

    #[test]
    fn network_failures_get_a_plain_sentence_unless_one_was_already_written() {
        let raw = classify("error sending request for url (https://api.example.com/x?key=SECRET)");
        assert_eq!(raw.code, ErrorCode::Network);
        assert_eq!(raw.message, COULDNT_REACH);
        let detail = raw.detail.unwrap();
        assert!(detail.contains("https://api.example.com/x?..."), "{detail}");
        assert!(!detail.contains("SECRET"));
        let kept = classify("Couldn't reach GOG. Check your connection.");
        assert_eq!((kept.code, kept.message.as_str(), kept.detail), (ErrorCode::Network, "Couldn't reach GOG. Check your connection.", None));
    }

    #[test]
    fn refusals_from_the_background_machinery_keep_their_words_and_get_their_codes() {
        assert_eq!(classify(Refusal::Wiping.message()).code, ErrorCode::Wiping);
        assert_eq!(classify(Refusal::Paused.message()).code, ErrorCode::Busy);
        assert_eq!(classify(Refusal::Stopping.message()).code, ErrorCode::Busy);
        let busy = crate::background::still_busy_message(&["library_sync".to_string()], "the delete");
        assert_eq!(classify(&busy).code, ErrorCode::Busy);
        assert_eq!(classify(&busy).message, busy);
    }

    #[test]
    fn plain_rejections_and_misses_are_told_apart() {
        assert_eq!(classify("Only gog/epic need a login url.").code, ErrorCode::Invalid);
        assert_eq!(classify("That game was not found.").code, ErrorCode::NotFound);
        assert_eq!(classify(crate::cover_view::PICTURE_GONE).code, ErrorCode::PictureGone);
    }

    #[test]
    fn urls_lose_their_query_but_not_the_rest() {
        assert_eq!(without_url_queries("GET https://a.b/c?k=1&x=2 failed (https://d.e/f)"), "GET https://a.b/c?... failed (https://d.e/f)");
        assert_eq!(without_url_queries("no links here"), "no links here");
        assert_eq!(without_url_queries("http is a word"), "http is a word");
    }
}
