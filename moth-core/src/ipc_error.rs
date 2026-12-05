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

pub const SOMETHING_WENT_WRONG: &str = crate::i18n::i18n_key("Something went wrong. Try again, and if it keeps happening, send a problem report.");
pub const COULDNT_REACH: &str = crate::i18n::i18n_key("Moth couldn't reach the service. Make sure you're online, then try again.");
/// A command's worker stopped before it answered (connecting a store, saving a key).
pub const INTERRUPTED: &str = crate::i18n::i18n_key("Moth couldn't finish this. Try again.");
/// Moth couldn't set up the connection for a call (the HTTP client didn't start).
pub const NO_CONNECTION: &str = crate::i18n::i18n_key("Moth couldn't open a connection. Try again.");
/// A key a service turned away; `{}` is the service. Its sentences get `ErrorCode::Invalid` where they are made.
pub const KEY_REFUSED: &str = crate::i18n::i18n_key("{} didn't accept this key. Copy the whole key and paste it again.");
/// A service, store or site that didn't answer; `{}` is its name. Its sentences get `ErrorCode::Network` where they are made.
pub const UNREACHABLE: &str = crate::i18n::i18n_key("Couldn't reach {}. Make sure you're online, then try again.");
/// A service answered, but not in a shape Moth can read.
pub const ANSWER_UNREADABLE: &str = crate::i18n::i18n_key("{} sent an answer Moth couldn't read.");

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

/// `classify` on the English text, then the message in `lang`. Translated text never goes to `classify`.
pub fn classify_in(lang: crate::i18n::Lang, english: &str) -> Classified {
    let c = classify(english);
    let message = match classify_catalog(english, Source::Other) {
        Some(kind @ (CatalogKind::DatabaseLocked | CatalogKind::SecretStoreLocked | CatalogKind::DiskFull)) if c.message == catalog_words(kind) => kind.entry_in(lang).sentence_in(lang),
        _ => crate::i18n::tr(lang, &c.message),
    };
    Classified { message, ..c }
}

/// A sentence made with its code known, so nothing has to read it back.
pub fn written(code: ErrorCode, message: impl Into<String>) -> Classified {
    Classified { code, message: message.into(), detail: None }
}

/// `UNREACHABLE` for `name`, in `lang`, as a network failure.
pub fn unreachable(lang: crate::i18n::Lang, name: &str) -> Classified {
    written(ErrorCode::Network, crate::i18n::tr_with(lang, UNREACHABLE, &[name]))
}

/// `ANSWER_UNREADABLE` for `name`, in `lang`, as a network failure.
pub fn unreadable(lang: crate::i18n::Lang, name: &str) -> Classified {
    written(ErrorCode::Network, crate::i18n::tr_with(lang, ANSWER_UNREADABLE, &[name]))
}

/// `KEY_REFUSED` for `service`, in `lang`, as an invalid input.
pub fn key_refused(lang: crate::i18n::Lang, service: &str) -> Classified {
    written(ErrorCode::Invalid, crate::i18n::tr_with(lang, KEY_REFUSED, &[service]))
}

/// `template` (`UNREACHABLE`, `KEY_REFUSED`) filled with `name` in English, for code that returns English text.
pub fn english(template: &str, name: &str) -> String {
    crate::i18n::tr_with(crate::i18n::Lang::English, template, &[name])
}

/// `classify_in` for a command whose English errors may name one of `names` in a `UNREACHABLE`, `ANSWER_UNREADABLE` or `KEY_REFUSED`
/// sentence: those get their code and are rebuilt in `lang`, the rest are classified and translated as usual.
pub fn classify_named(lang: crate::i18n::Lang, english_text: &str, names: &[&str]) -> Classified {
    for name in names {
        if english_text == english(UNREACHABLE, name) {
            return unreachable(lang, name);
        }
        if english_text == english(ANSWER_UNREADABLE, name) {
            return unreadable(lang, name);
        }
        if english_text == english(KEY_REFUSED, name) {
            return key_refused(lang, name);
        }
    }
    classify_in(lang, english_text)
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
            "failed to open /home/nenad/.local/share/app.getmoth.moth/moth.sqlite3",
            "C:\\Users\\Nenad\\AppData\\moth.sqlite3 is read-only",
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
    fn catalog_sentences_are_built_in_the_asked_language() {
        use crate::i18n::Lang;
        for (raw, kind) in [("database is locked", CatalogKind::DatabaseLocked), ("No space left on device (os error 28)", CatalogKind::DiskFull), ("the secret store is locked: locked", CatalogKind::SecretStoreLocked)] {
            let german = classify_in(Lang::German, raw);
            assert_eq!(german.message, kind.entry_in(Lang::German).sentence_in(Lang::German), "{raw}");
            assert_ne!(german.message, kind.entry().sentence(), "{raw}");
            assert_eq!(german.code, classify(raw).code);
        }
    }

    #[test]
    fn a_japanese_catalog_sentence_has_no_ascii_full_stop() {
        let ja = classify_in(crate::i18n::Lang::Japanese, "the secret store is locked: locked");
        assert!(!ja.message.contains(". ") && !ja.message.contains("。 "), "{}", ja.message);
        assert!(ja.message.contains('。'), "{}", ja.message);
    }

    #[test]
    fn network_failures_get_a_plain_sentence_unless_one_was_already_written() {
        let raw = classify("error sending request for url (https://api.example.com/x?key=SECRET)");
        assert_eq!(raw.code, ErrorCode::Network);
        assert_eq!(raw.message, COULDNT_REACH);
        let detail = raw.detail.unwrap();
        assert!(detail.contains("https://api.example.com/x?..."), "{detail}");
        assert!(!detail.contains("SECRET"));
        let kept = classify("Couldn't reach GOG. Make sure you're online, then try again.");
        assert_eq!((kept.code, kept.message.as_str(), kept.detail), (ErrorCode::Network, "Couldn't reach GOG. Make sure you're online, then try again.", None));
    }

    #[test]
    fn classified_in_english_then_translated_so_codes_survive_another_language() {
        use crate::i18n::{tr, Lang};
        let raw = classify_in(Lang::German, "error sending request for url (https://api.example.com/x)");
        assert_eq!(raw.code, ErrorCode::Network);
        assert_eq!(raw.message, tr(Lang::German, COULDNT_REACH));
        assert_ne!(raw.message, COULDNT_REACH);
        let named = unreachable(Lang::Japanese, "Steam");
        assert_eq!(named.code, ErrorCode::Network);
        assert!(named.message.contains("Steam") && !named.message.contains("Couldn't"), "{}", named.message);
        assert_eq!(classify(&named.message).code, ErrorCode::Internal, "translated text read back by classify would lose the code");
        let refused = key_refused(Lang::Russian, "SteamGridDB");
        assert_eq!(refused.code, ErrorCode::Invalid);
        assert!(refused.message.contains("SteamGridDB") && !refused.message.contains("didn't"), "{}", refused.message);
        assert_eq!(classify_in(Lang::English, "Pick a name first.").message, "Pick a name first.");
        let named = classify_named(Lang::Arabic, &english(UNREACHABLE, "getmoth.app"), &["getmoth.app"]);
        assert_eq!((named.code, named.message), (ErrorCode::Network, crate::i18n::tr_with(Lang::Arabic, UNREACHABLE, &["getmoth.app"])));
        assert_eq!(classify_named(Lang::German, &english(KEY_REFUSED, "SteamGridDB"), &["SteamGridDB"]).code, ErrorCode::Invalid);
        let unreadable = classify_named(Lang::German, &english(ANSWER_UNREADABLE, "Steam"), &["Steam"]);
        assert_eq!((unreadable.code, unreadable.message), (ErrorCode::Network, crate::i18n::tr_with(Lang::German, ANSWER_UNREADABLE, &["Steam"])));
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
