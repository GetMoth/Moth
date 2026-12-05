//! The Deals panel's status line: what the last price refresh did, stored as data and worded in the reader's language.
//! See src-tauri/README.md, "Wishlist prices (ITAD)".

use chrono::{DateTime, Datelike};
use serde::{Deserialize, Serialize};

use crate::i18n::{day_label, tr, tr_plural, tr_with, Lang};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    NoKey,
    WishlistUnreadable { detail: String },
    Failed { detail: String },
    Done { looked_at: u32, matched: u32, unmatched: u32, priced: u32, failed: u32, stopped: bool, refused: bool, paused: bool },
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
        Outcome::WishlistUnreadable { detail } => tr_with(lang, "Couldn't read the wishlist: {}", &[detail]),
        Outcome::Failed { detail } => tr_with(lang, "Price refresh failed: {}", &[detail]),
        Outcome::Done { looked_at, matched, unmatched, priced, failed, stopped, refused, paused } => {
            let mut parts = vec![
                tr_plural(lang, (*looked_at).into(), "{} game looked at", "{} games looked at"),
                tr_plural(lang, (*matched).into(), "{} matched", "{} matched"),
                tr_plural(lang, (*unmatched).into(), "{} unmatched", "{} unmatched"),
                tr_plural(lang, (*priced).into(), "{} priced", "{} priced"),
            ];
            if *failed > 0 {
                parts.push(tr_plural(lang, (*failed).into(), "{} failed", "{} failed"));
            }
            if *stopped {
                parts.push(tr(lang, "stopped early"));
            }
            if *refused {
                parts.push(tr(lang, "the key was refused"));
            }
            if *paused {
                parts.push(tr(lang, "prices are paused for now"));
            }
            parts.join(", ")
        }
    }
}

/// "5 Dec 21:00 · 12 games looked at, 3 matched, …" in `lang`; just the outcome when the time can't be read.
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
        assert_eq!(line(Lang::English, &note(Outcome::Failed { detail: "timed out".into() })), "5 Dec 21:04 \u{b7} Price refresh failed: timed out");
        let done = Outcome::Done { looked_at: 12, matched: 10, unmatched: 2, priced: 9, failed: 1, stopped: true, refused: false, paused: true };
        assert_eq!(line(Lang::English, &note(done)), "5 Dec 21:04 \u{b7} 12 games looked at, 10 matched, 2 unmatched, 9 priced, 1 failed, stopped early, prices are paused for now");
        let one = Outcome::Done { looked_at: 1, matched: 1, unmatched: 0, priced: 1, failed: 0, stopped: false, refused: true, paused: false };
        assert_eq!(line(Lang::English, &note(one)), "5 Dec 21:04 \u{b7} 1 game looked at, 1 matched, 0 unmatched, 1 priced, the key was refused");
    }

    #[test]
    fn the_line_follows_the_readers_language() {
        let de = line(Lang::German, &note(Outcome::NoKey));
        assert!(de.contains("IsThereAnyDeal") && !de.contains("saved") && !de.contains("Dec"), "{de}");
        let ru = line(Lang::Russian, &note(Outcome::Done { looked_at: 5, matched: 5, unmatched: 0, priced: 5, failed: 0, stopped: false, refused: false, paused: false }));
        assert!(!ru.contains("looked at"), "{ru}");
    }

    #[test]
    fn an_old_plain_text_note_is_not_read() {
        assert_eq!(parse("Dec 5, 21:04 · No key to check prices with."), None);
        let stored = serde_json::to_string(&note(Outcome::WishlistUnreadable { detail: "x".into() })).unwrap();
        assert_eq!(parse(&stored), Some(note(Outcome::WishlistUnreadable { detail: "x".into() })));
    }
}
