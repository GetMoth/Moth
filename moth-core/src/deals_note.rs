//! The Deals panel's status line: what the last price refresh did, stored as data and worded in the reader's language.
//! See src-tauri/README.md, "Wishlist prices (ITAD)".

use chrono::{DateTime, Datelike};
use serde::{Deserialize, Serialize};

use crate::i18n::{day_label, tr, tr_plural, tr_with, Lang};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    NoKey,
    /// The keychain could not say whether a key is saved.
    KeyLocked,
    /// The refresh could not be set up on this device.
    CouldNotStart,
    CouldNotOpenLibrary,
    WishlistUnreadable,
    /// The refresh itself failed; the reason goes to the log only. Records from before carry a `detail`, which is ignored.
    Failed,
    Done { looked_at: u32, matched: u32, unmatched: u32, priced: u32, failed: u32, stopped: bool, refused: bool, paused: bool },
    /// A kind written by a newer version; it reads as a plain failure.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DealsNote {
    /// RFC 3339 with the device's offset, so the line shows the local time it ran.
    pub at: String,
    pub outcome: Outcome,
}

/// Reads a stored note; anything else (an older plain-text note, a damaged file) is `None`.
pub fn parse(text: &str) -> Option<DealsNote> {
    serde_json::from_str(text).ok()
}

fn outcome_text(lang: Lang, outcome: &Outcome) -> String {
    match outcome {
        Outcome::NoKey => tr(lang, "No IsThereAnyDeal key saved."),
        Outcome::KeyLocked => crate::error_catalog::CatalogKind::SecretStoreLocked.entry_in(lang).sentence_in(lang),
        Outcome::CouldNotStart => tr(lang, "Couldn't start the price refresh on this device."),
        Outcome::CouldNotOpenLibrary => tr(lang, "Couldn't open the library to refresh prices."),
        Outcome::WishlistUnreadable => tr(lang, "Couldn't read the wishlist."),
        Outcome::Failed | Outcome::Unknown => tr(lang, "Price refresh failed. Moth tries again later."),
        Outcome::Done { looked_at, matched, unmatched, priced, failed, stopped, refused, paused } => {
            let mut parts = vec![tr_plural(lang, (*looked_at).into(), "{} wishlist game", "{} wishlist games")];
            let counts = [
                (*matched, tr_plural(lang, (*matched).into(), "{} found", "{} found")),
                (*unmatched, tr_plural(lang, (*unmatched).into(), "{} not found", "{} not found")),
                (*priced, tr_plural(lang, (*priced).into(), "{} price refreshed", "{} prices refreshed")),
                (*failed, tr_plural(lang, (*failed).into(), "{} failed", "{} failed")),
            ];
            parts.extend(counts.into_iter().filter(|(n, _)| *n > 0).map(|(_, text)| text));
            if *stopped {
                parts.push(tr(lang, "stopped early"));
            }
            if *refused {
                parts.push(tr(lang, "IsThereAnyDeal didn't accept the key"));
            }
            if *paused {
                parts.push(tr(lang, "prices are paused for now"));
            }
            parts.into_iter().reduce(|a, b| tr_with(lang, "{}, {}", &[&a, &b])).unwrap_or_default()
        }
    }
}

/// "5 Dec 21:00 · 12 wishlist games, 10 found, …" in `lang`; just the outcome when the time can't be read.
pub fn line(lang: Lang, note: &DealsNote) -> String {
    let text = outcome_text(lang, &note.outcome);
    match DateTime::parse_from_rfc3339(&note.at) {
        Ok(at) => {
            let local = at.naive_local();
            format!("{} {} \u{b7} {text}", day_label(lang, local.date(), local.date().year()), local.format("%H:%M"))
        }
        Err(_) => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(outcome: Outcome) -> DealsNote {
        DealsNote { at: "2026-12-05T21:04:00+01:00".into(), outcome }
    }

    #[test]
    fn each_outcome_reads_as_a_line_with_its_local_time() {
        assert_eq!(line(Lang::English, &note(Outcome::NoKey)), "5 Dec 21:04 \u{b7} No IsThereAnyDeal key saved.");
        assert_eq!(line(Lang::English, &note(Outcome::Failed)), "5 Dec 21:04 \u{b7} Price refresh failed. Moth tries again later.");
        assert_eq!(line(Lang::English, &note(Outcome::CouldNotOpenLibrary)), "5 Dec 21:04 \u{b7} Couldn't open the library to refresh prices.");
        let done = Outcome::Done { looked_at: 12, matched: 10, unmatched: 2, priced: 9, failed: 1, stopped: true, refused: false, paused: true };
        assert_eq!(line(Lang::English, &note(done)), "5 Dec 21:04 \u{b7} 12 wishlist games, 10 found, 2 not found, 9 prices refreshed, 1 failed, stopped early, prices are paused for now");
        let one = Outcome::Done { looked_at: 1, matched: 1, unmatched: 0, priced: 1, failed: 0, stopped: false, refused: true, paused: false };
        assert_eq!(line(Lang::English, &note(one)), "5 Dec 21:04 \u{b7} 1 wishlist game, 1 found, 1 price refreshed, IsThereAnyDeal didn't accept the key");
        let none = Outcome::Done { looked_at: 3, matched: 0, unmatched: 0, priced: 0, failed: 0, stopped: false, refused: false, paused: false };
        assert_eq!(line(Lang::English, &note(none)), "5 Dec 21:04 \u{b7} 3 wishlist games");
    }

    #[test]
    fn the_line_follows_the_readers_language() {
        let de = line(Lang::German, &note(Outcome::NoKey));
        assert!(de.contains("IsThereAnyDeal") && !de.contains("saved") && !de.contains("Dec"), "{de}");
        let ru = line(Lang::Russian, &note(Outcome::Done { looked_at: 5, matched: 5, unmatched: 0, priced: 5, failed: 0, stopped: false, refused: false, paused: false }));
        assert!(!ru.contains("wishlist") && !ru.contains("found"), "{ru}");
        for outcome in [Outcome::KeyLocked, Outcome::CouldNotStart, Outcome::CouldNotOpenLibrary, Outcome::WishlistUnreadable, Outcome::Failed] {
            let en = line(Lang::English, &note(outcome.clone()));
            let ja = line(Lang::Japanese, &note(outcome));
            assert_ne!(en.split(" \u{b7} ").nth(1), ja.split(" \u{b7} ").nth(1), "{ja}");
        }
    }

    #[test]
    fn an_old_plain_text_note_is_not_read() {
        assert_eq!(parse("Dec 5, 21:04 · No key to check prices with."), None);
        let stored = serde_json::to_string(&note(Outcome::WishlistUnreadable)).unwrap();
        assert_eq!(parse(&stored), Some(note(Outcome::WishlistUnreadable)));
    }

    #[test]
    fn a_kind_from_a_newer_version_reads_as_a_failure() {
        let newer = parse(r#"{"at":"2026-12-05T21:04:00+01:00","outcome":{"kind":"something_new","extra":1}}"#).expect("reads");
        assert_eq!(newer.outcome, Outcome::Unknown);
        assert_eq!(line(Lang::German, &newer), line(Lang::German, &note(Outcome::Failed)));
    }

    #[test]
    fn japanese_counts_and_sentences_use_japanese_punctuation() {
        let done = Outcome::Done { looked_at: 12, matched: 10, unmatched: 2, priced: 9, failed: 1, stopped: true, refused: false, paused: false };
        let ja = line(Lang::Japanese, &note(done));
        assert!(ja.contains('、') && !ja.contains(", "), "{ja}");
        let locked = line(Lang::Japanese, &note(Outcome::KeyLocked));
        assert!(!locked.contains(". ") && !locked.contains("。 "), "{locked}");
    }

    #[test]
    fn a_record_with_the_old_detail_still_reads_and_shows_no_detail() {
        for kind in ["failed", "wishlist_unreadable"] {
            let old = format!(r#"{{"at":"2026-12-05T21:04:00+01:00","outcome":{{"kind":"{kind}","detail":"error sending request for url"}}}}"#);
            let read = parse(&old).unwrap_or_else(|| panic!("{kind} did not read"));
            assert!(!line(Lang::English, &read).contains("error sending"), "{kind}");
        }
    }
}
