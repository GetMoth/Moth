//! Words and shapes for a library sync: the progress line, the summary toast and the
//! "synced 4 min ago" text. The caller counts; this decides what is said (Phase 12).

use serde::Serialize;

use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};
use crate::stores::Store;

pub const SYNCING_CHIP: &str = "Refreshing…";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncPhase {
    Library,
    Achievements,
    Rarity,
    Art,
}

/// The `sync-progress` event.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncProgress {
    /// A store id (`steam`, `gog`, `epic`, `local`) or `all`.
    pub store: String,
    pub phase: SyncPhase,
    pub done: u32,
    pub total: u32,
    /// "Rarity 31 of 72".
    pub text: String,
    /// "Refreshing…", the store row's health chip while this runs.
    pub chip: String,
    /// The import so far in the person's language, cut at its numbers (`first_run::progress_line`): what a loading page
    /// shows. Filled by `ImportLines` as the event leaves for the webview; empty before that.
    pub line: Vec<String>,
}

/// Remembers, for one sync run, how many games each store has sent, so every progress event can carry the whole import line.
#[derive(Debug, Default)]
pub struct ImportLines {
    read: Vec<(String, u32)>,
}

impl ImportLines {
    pub fn fill(&mut self, lang: Lang, mut p: SyncProgress) -> SyncProgress {
        if p.phase == SyncPhase::Library && p.done > 0 && p.store != "all" {
            match self.read.iter_mut().find(|(id, _)| *id == p.store) {
                Some(entry) => entry.1 = p.done,
                None => self.read.push((p.store.clone(), p.done)),
            }
        }
        let named: Vec<(String, u32)> = self.read.iter().map(|(id, n)| (Store::ALL.iter().find(|s| s.id() == id).map_or_else(|| id.clone(), |s| s.name().to_string()), *n)).collect();
        p.line = crate::first_run::progress_line(lang, p.phase, p.done, p.total, &named);
        p.text = progress_text(lang, &p.store, p.phase, p.done, p.total);
        p.chip = tr(lang, SYNCING_CHIP);
        p
    }
}

/// The progress text in `lang`: "Reading GOG", "Rarity 31 of 72".
fn progress_text(lang: Lang, store: &str, phase: SyncPhase, done: u32, total: u32) -> String {
    let (done, total) = (crate::i18n::group(lang, done.into()), crate::i18n::group(lang, total.into()));
    match phase {
        SyncPhase::Library => match store {
            "local" => tr(lang, "Reading this PC"),
            other => match Store::ALL.iter().find(|s| s.id() == other) {
                Some(s) => tr_with(lang, "Reading {}", &[s.name()]),
                None => tr(lang, "Reading your stores"),
            },
        },
        SyncPhase::Achievements => tr_with(lang, "Achievements {} of {}", &[&done, &total]),
        SyncPhase::Rarity => tr_with(lang, "Rarity {} of {}", &[&done, &total]),
        SyncPhase::Art => tr_with(lang, "Art {} of {}", &[&done, &total]),
    }
}

/// The event in English; `ImportLines::fill` puts it in the reader's language as it leaves.
pub fn progress(store: &str, phase: SyncPhase, done: u32, total: u32) -> SyncProgress {
    let text = progress_text(Lang::English, store, phase, done, total);
    SyncProgress { store: store.into(), phase, done, total, text, chip: SYNCING_CHIP.into(), line: vec![] }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncOutcome {
    Done,
    /// Stopped by Cancel; what was fetched so far is kept.
    Cancelled,
    /// Another sync was already running, so nothing was started.
    AlreadyRunning,
}

/// What a sync counted. All plain numbers; `Default` is a sync that found nothing.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncCounts {
    pub games: u32,
    pub games_added: u32,
    pub total_hours: f64,
    pub achievements_checked: u32,
    pub achievements_private: u32,
    pub achievements_none: u32,
    pub achievements_failed: u32,
    pub rarity_filled: u32,
    pub art_checked: u32,
    /// Entries this sync newly kept out of the Library because they are not games.
    pub non_games_hidden: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncSummary {
    pub outcome: SyncOutcome,
    pub store: String,
    pub toast: String,
    /// Things worth knowing that are not failures ("12 games have private achievements").
    pub notes: Vec<String>,
    /// One line per thing that went wrong, already free of keys.
    pub failures: Vec<String>,
    pub counts: SyncCounts,
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn notes(lang: Lang, c: &SyncCounts) -> Vec<String> {
    let mut out = vec![];
    if c.achievements_private > 0 {
        out.push(tr_plural(lang, c.achievements_private.into(), "{} game has private achievements", "{} games have private achievements"));
    }
    if c.non_games_hidden > 0 {
        out.push(tr_plural(lang, c.non_games_hidden.into(), "Hid {} non-game", "Hid {} non-games"));
    }
    if c.achievements_failed > 0 {
        out.push(tr_plural(
            lang,
            c.achievements_failed.into(),
            "Couldn't load achievements for {} game; Moth tries again at the next refresh",
            "Couldn't load achievements for {} games; Moth tries again at the next refresh",
        ));
    }
    out
}

fn store_title(id: &str) -> Option<&'static str> {
    Store::ALL.iter().find(|s| s.id() == id).map(|s| s.name())
}

fn headline(lang: Lang, store: &str, c: &SyncCounts) -> String {
    let games = i64::from(c.games);
    let head = if store == Store::Local.id() {
        tr_plural(lang, games, "This PC refreshed: {} game", "This PC refreshed: {} games")
    } else if let Some(title) = store_title(store) {
        tr_plural_with(lang, games, "{2} refreshed: {1} game", "{2} refreshed: {1} games", &[&tr(lang, title)])
    } else {
        tr_plural(lang, games, "Refreshed: {} game", "Refreshed: {} games")
    };
    if c.games_added > 0 { tr_plural_with(lang, c.games_added.into(), "{2}, {1} new", "{2}, {1} new", &[&head]) } else { head }
}

fn rarity_tail(lang: Lang, c: &SyncCounts) -> String {
    if c.rarity_filled > 0 { format!(" · {}", tr_plural(lang, c.rarity_filled.into(), "rarity for {} game", "rarity for {} games")) } else { String::new() }
}

/// The summary in `lang`. A sync builds it in English; the command rebuilds it in the reader's language with `in_lang`.
pub fn summary(lang: Lang, status: SyncOutcome, store: &str, counts: SyncCounts, failures: Vec<String>) -> SyncSummary {
    let toast = match status {
        SyncOutcome::AlreadyRunning => tr(lang, "A refresh is already running."),
        SyncOutcome::Cancelled => format!("{}{}", tr(lang, "Refresh stopped. What was fetched is kept, and the next refresh picks up from there."), rarity_tail(lang, &counts)),
        SyncOutcome::Done if failures.is_empty() => format!("{}{}", headline(lang, store, &counts), rarity_tail(lang, &counts)),
        SyncOutcome::Done => tr_plural_with(lang, failures.len() as i64, "{2} \u{b7} {1} failed", "{2} \u{b7} {1} failed", &[&format!("{}{}", headline(lang, store, &counts), rarity_tail(lang, &counts))]),
    };
    let notes = if status == SyncOutcome::AlreadyRunning { vec![] } else { notes(lang, &counts) };
    SyncSummary { outcome: status, store: store.into(), toast, notes, failures, counts }
}

impl SyncSummary {
    /// The same summary with its toast and notes in `lang`.
    pub fn in_lang(self, lang: Lang) -> SyncSummary {
        summary(lang, self.outcome, &self.store, self.counts, self.failures)
    }
}

/// "just now", "4 min ago", "3 hours ago", then days like the rest of Moth.
pub fn ago(seconds: i64) -> String {
    match seconds {
        s if s < 90 => "just now".to_string(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} ago", plural((s / 3600) as u32, "hour", "hours")),
        s => crate::format::ago_text(Some(s / 86_400)),
    }
}

/// Short, key-free reason for the chip. Only the first line of the message, trimmed to fit.
pub fn short_reason(message: &str) -> String {
    let line = message.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_text_names_the_phase() {
        assert_eq!(progress("steam", SyncPhase::Rarity, 31, 72).text, "Rarity 31 of 72");
        assert_eq!(progress("gog", SyncPhase::Library, 0, 0).text, "Reading GOG");
        assert_eq!(progress("all", SyncPhase::Library, 0, 0).text, "Reading your stores");
        assert_eq!(progress("steam", SyncPhase::Art, 1, 2).chip, SYNCING_CHIP);
        assert_eq!(progress("local", SyncPhase::Library, 0, 0).text, "Reading this PC");
    }

    #[test]
    fn the_progress_text_and_chip_leave_in_the_readers_language() {
        let de = Lang::German;
        for (store, phase, english) in [("local", SyncPhase::Library, "Reading this PC"), ("all", SyncPhase::Library, "Reading your stores"), ("gog", SyncPhase::Library, "Reading GOG"), ("steam", SyncPhase::Rarity, "Rarity 31 of 72")] {
            let p = ImportLines::default().fill(de, progress(store, phase, 31, 72));
            assert_ne!(p.text, english);
            assert_ne!(p.chip, SYNCING_CHIP);
        }
        let gog = ImportLines::default().fill(de, progress("gog", SyncPhase::Library, 0, 0)).text;
        assert!(gog.contains("GOG"), "{gog}");
        let art = ImportLines::default().fill(de, progress("steam", SyncPhase::Art, 31, 72)).text;
        assert!(art.contains("31") && art.contains("72") && art != "Art 31 of 72", "{art}");
        assert_eq!(progress("steam", SyncPhase::Achievements, 1180, 1412).text, "Achievements 1,180 of 1,412");
        let hu = ImportLines::default().fill(crate::i18n::Lang::Hungarian, progress("steam", SyncPhase::Achievements, 1180, 1412)).text;
        assert!(hu.contains(&crate::i18n::group(crate::i18n::Lang::Hungarian, 1180)), "{hu}");
    }

    #[test]
    fn the_import_line_keeps_each_stores_games_across_phases_then_counts_covers() {
        let mut lines = ImportLines::default();
        let line = |lines: &mut ImportLines, store: &str, phase, done, total| lines.fill(crate::i18n::Lang::English, progress(store, phase, done, total)).line;
        assert_eq!(line(&mut lines, "all", SyncPhase::Library, 0, 0), ["Reading your games"]);
        assert_eq!(line(&mut lines, "steam", SyncPhase::Library, 412, 0), ["", "412", " games read from Steam"]);
        assert_eq!(line(&mut lines, "gog", SyncPhase::Library, 3, 0), ["", "415", " games read from Steam and GOG"]);
        assert_eq!(line(&mut lines, "steam", SyncPhase::Achievements, 3, 9), ["", "415", " games read from Steam and GOG"]);
        assert_eq!(line(&mut lines, "steam", SyncPhase::Art, 1180, 1412), ["", "1,180", " / ", "1,412", " covers stored"]);
        let hu = ImportLines::default().fill(crate::i18n::Lang::Hungarian, progress("steam", SyncPhase::Library, 1250, 0)).line;
        assert_eq!(hu.len(), 3, "{hu:?}");
        assert_eq!(hu[1], crate::i18n::group(crate::i18n::Lang::Hungarian, 1250));
    }

    #[test]
    fn done_summary_says_what_changed_and_notes_private_games() {
        let counts = SyncCounts { games: 902, games_added: 3, rarity_filled: 72, achievements_private: 12, ..Default::default() };
        let s = summary(Lang::English, SyncOutcome::Done, "steam", counts, vec![]);
        assert_eq!(s.toast, "Steam refreshed: 902 games, 3 new · rarity for 72 games");
        assert_eq!(s.notes, vec!["12 games have private achievements"]);
    }

    #[test]
    fn new_non_games_are_noted_with_the_count() {
        let note = |n| summary(Lang::English, SyncOutcome::Done, "all", SyncCounts { non_games_hidden: n, ..Default::default() }, vec![]).notes;
        assert_eq!(note(3), vec!["Hid 3 non-games"]);
        assert_eq!(note(1), vec!["Hid 1 non-game"]);
        assert!(note(0).is_empty());
    }

    #[test]
    fn cancelled_and_refused_summaries_have_their_own_words() {
        let c = summary(Lang::English, SyncOutcome::Cancelled, "all", SyncCounts { rarity_filled: 5, ..Default::default() }, vec![]);
        assert!(c.toast.starts_with("Refresh stopped.") && c.toast.ends_with("rarity for 5 games"));
        let r = summary(Lang::English, SyncOutcome::AlreadyRunning, "all", SyncCounts { achievements_private: 3, ..Default::default() }, vec![]);
        assert_eq!((r.toast.as_str(), r.notes.len()), ("A refresh is already running.", 0));
        let f = summary(Lang::English, SyncOutcome::Done, "gog", SyncCounts { games: 1, ..Default::default() }, vec!["GOG: sign-in expired".into()]);
        assert_eq!(f.toast, "GOG refreshed: 1 game · 1 failed");
        let all = summary(Lang::English, SyncOutcome::Done, "all", SyncCounts { games: 2, ..Default::default() }, vec![]);
        assert_eq!(all.toast, "Refreshed: 2 games");
        let pc = summary(Lang::English, SyncOutcome::Done, "local", SyncCounts { games: 1, ..Default::default() }, vec![]);
        assert_eq!(pc.toast, "This PC refreshed: 1 game");
        let german = summary(Lang::German, SyncOutcome::Done, "local", SyncCounts { games: 3, ..Default::default() }, vec![]);
        assert!(german.toast.starts_with(char::is_uppercase) && german.toast.contains('3'), "{}", german.toast);
    }

    #[test]
    fn the_new_and_failed_counts_take_the_plural_form() {
        let toast = |lang, added, failed: usize| summary(lang, SyncOutcome::Done, "all", SyncCounts { games: 40, games_added: added, ..Default::default() }, vec!["x".to_string(); failed]).toast;
        assert!(toast(Lang::German, 1, 0).ends_with(", 1 neu"), "{}", toast(Lang::German, 1, 0));
        assert!(toast(Lang::Estonian, 1, 0).ends_with(", 1 uus"), "{}", toast(Lang::Estonian, 1, 0));
        assert!(toast(Lang::Estonian, 2, 0).ends_with(", 2 uut"), "{}", toast(Lang::Estonian, 2, 0));
        assert!(toast(Lang::Finnish, 1, 0).ends_with(", 1 uusi"), "{}", toast(Lang::Finnish, 1, 0));
        assert!(toast(Lang::Latvian, 21, 0).ends_with(", 21 jauna"), "{}", toast(Lang::Latvian, 21, 0));
        assert!(toast(Lang::Latvian, 2, 0).ends_with(", 2 jaunas"), "{}", toast(Lang::Latvian, 2, 0));
        assert!(toast(Lang::Hebrew, 1, 0).ends_with(", 1 \u{5d7}\u{5d3}\u{5e9}"), "{}", toast(Lang::Hebrew, 1, 0));
        assert!(toast(Lang::Hebrew, 0, 1).ends_with(" \u{b7} \u{5e0}\u{5db}\u{5e9}\u{5dc}: 1"), "{}", toast(Lang::Hebrew, 0, 1));
        assert!(toast(Lang::Hebrew, 0, 3).ends_with(" \u{b7} \u{5e0}\u{5db}\u{5e9}\u{5dc}\u{5d5}: 3"), "{}", toast(Lang::Hebrew, 0, 3));
        assert_eq!(toast(Lang::English, 1, 2), "Refreshed: 40 games, 1 new \u{b7} 2 failed");
    }

    #[test]
    fn achievements_that_did_not_load_are_counted_in_the_readers_language() {
        let note = |lang, n| summary(lang, SyncOutcome::Done, "all", SyncCounts { achievements_failed: n, ..Default::default() }, vec![]).notes;
        assert_eq!(note(Lang::English, 1), vec!["Couldn't load achievements for 1 game; Moth tries again at the next refresh"]);
        assert_eq!(note(Lang::English, 4), vec!["Couldn't load achievements for 4 games; Moth tries again at the next refresh"]);
        let de = note(Lang::German, 4);
        assert!(!de[0].contains("Couldn't") && de[0].contains('4'), "{de:?}");
    }

    #[test]
    fn ago_steps_through_minutes_hours_days() {
        assert_eq!([ago(10), ago(240), ago(7200), ago(86_400 * 3)], ["just now", "4 min ago", "2 hours ago", "3 days ago"]);
    }

    #[test]
    fn reasons_are_one_short_line() {
        assert_eq!(short_reason("token expired\nmore"), "token expired");
        assert_eq!(short_reason(&"x".repeat(200)).chars().count(), 81);
    }
}
