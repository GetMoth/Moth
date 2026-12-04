//! Words and shapes for a library sync: the progress line, the summary toast and the
//! "synced 4 min ago" text. The caller counts; this decides what is said (Phase 12).

use serde::Serialize;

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
    pub fn fill(&mut self, lang: crate::i18n::Lang, mut p: SyncProgress) -> SyncProgress {
        if p.phase == SyncPhase::Library && p.done > 0 && p.store != "all" {
            match self.read.iter_mut().find(|(id, _)| *id == p.store) {
                Some(entry) => entry.1 = p.done,
                None => self.read.push((p.store.clone(), p.done)),
            }
        }
        let named: Vec<(String, u32)> = self.read.iter().map(|(id, n)| (Store::ALL.iter().find(|s| s.id() == id).map_or_else(|| id.clone(), |s| s.name().to_string()), *n)).collect();
        p.line = crate::first_run::progress_line(lang, p.phase, p.done, p.total, &named);
        p
    }
}

fn store_name(id: &str) -> &'static str {
    match id {
        "all" => "your stores",
        "local" => "this PC",
        other => Store::ALL.iter().find(|s| s.id() == other).map_or("your stores", |s| s.name()),
    }
}

pub fn progress(store: &str, phase: SyncPhase, done: u32, total: u32) -> SyncProgress {
    let text = match phase {
        SyncPhase::Library => format!("Reading {}", store_name(store)),
        SyncPhase::Achievements => format!("Achievements {done} of {total}"),
        SyncPhase::Rarity => format!("Rarity {done} of {total}"),
        SyncPhase::Art => format!("Art {done} of {total}"),
    };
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

fn notes(c: &SyncCounts) -> Vec<String> {
    let mut out = vec![];
    if c.achievements_private > 0 {
        let has = if c.achievements_private == 1 { "has" } else { "have" };
        out.push(format!("{} {has} private achievements", plural(c.achievements_private, "game", "games")));
    }
    if c.non_games_hidden > 0 {
        out.push(format!("Hid {}", plural(c.non_games_hidden, "non-game", "non-games")));
    }
    if c.achievements_failed > 0 {
        out.push(format!("{} couldn't be checked and will be tried again next refresh", plural(c.achievements_failed, "game", "games")));
    }
    out
}

fn headline(store: &str, c: &SyncCounts) -> String {
    let whose = if store == "all" { String::new() } else { format!("{} ", store_name(store)) };
    let added = if c.games_added > 0 { format!(", {} new", c.games_added) } else { String::new() };
    format!("{whose}refreshed: {}{added}", plural(c.games, "game", "games"))
}

fn rarity_tail(c: &SyncCounts) -> String {
    if c.rarity_filled > 0 { format!(" · rarity for {}", plural(c.rarity_filled, "game", "games")) } else { String::new() }
}

pub fn summary(status: SyncOutcome, store: &str, counts: SyncCounts, failures: Vec<String>) -> SyncSummary {
    let toast = match status {
        SyncOutcome::AlreadyRunning => "A refresh is already running.".to_string(),
        SyncOutcome::Cancelled => format!("Refresh stopped. What was fetched is kept, and the next refresh picks up from there.{}", rarity_tail(&counts)),
        SyncOutcome::Done if failures.is_empty() => format!("{}{}", headline(store, &counts), rarity_tail(&counts)),
        SyncOutcome::Done => format!("{}{} · {} failed", headline(store, &counts), rarity_tail(&counts), failures.len()),
    };
    let notes = if status == SyncOutcome::AlreadyRunning { vec![] } else { notes(&counts) };
    SyncSummary { outcome: status, store: store.into(), toast, notes, failures, counts }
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
        let s = summary(SyncOutcome::Done, "steam", counts, vec![]);
        assert_eq!(s.toast, "Steam refreshed: 902 games, 3 new · rarity for 72 games");
        assert_eq!(s.notes, vec!["12 games have private achievements"]);
    }

    #[test]
    fn new_non_games_are_noted_with_the_count() {
        let note = |n| summary(SyncOutcome::Done, "all", SyncCounts { non_games_hidden: n, ..Default::default() }, vec![]).notes;
        assert_eq!(note(3), vec!["Hid 3 non-games"]);
        assert_eq!(note(1), vec!["Hid 1 non-game"]);
        assert!(note(0).is_empty());
    }

    #[test]
    fn cancelled_and_refused_summaries_have_their_own_words() {
        let c = summary(SyncOutcome::Cancelled, "all", SyncCounts { rarity_filled: 5, ..Default::default() }, vec![]);
        assert!(c.toast.starts_with("Refresh stopped.") && c.toast.ends_with("rarity for 5 games"));
        let r = summary(SyncOutcome::AlreadyRunning, "all", SyncCounts { achievements_private: 3, ..Default::default() }, vec![]);
        assert_eq!((r.toast.as_str(), r.notes.len()), ("A refresh is already running.", 0));
        let f = summary(SyncOutcome::Done, "gog", SyncCounts { games: 1, ..Default::default() }, vec!["GOG: sign-in expired".into()]);
        assert_eq!(f.toast, "GOG refreshed: 1 game · 1 failed");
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
