//! The words for installed games: the scan summary, the Settings row and its folder list, and the
//! messages for a game added by hand. Written here so no screen words them.

use serde::Serialize;

use crate::i18n::{tr, tr_plural, tr_with, Lang};

use super::{ScanOutcome, ScanSummary, Source, SourceCount};

pub const UNMATCHED_SHOWN: usize = 12;
pub const MAX_NAME_CHARS: usize = 100;

fn counts(by_source: &[(Source, u32)]) -> Vec<SourceCount> {
    let mut rows: Vec<SourceCount> = Source::ALL
        .iter()
        .filter_map(|s| {
            let count: u32 = by_source.iter().filter(|(src, _)| src == s).map(|(_, n)| *n).sum();
            (count > 0).then(|| SourceCount { id: s.id().into(), label: s.label().into(), count })
        })
        .collect();
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    rows
}

pub struct ScanIn<'a> {
    pub found: u32,
    pub matched_by_source: &'a [(Source, u32)],
    pub unmatched: &'a [String],
    pub took_ms: u32,
}

/// "28 installed games found", with how many of the installs matched no game in the Library.
pub fn scan_summary(lang: Lang, i: &ScanIn) -> ScanSummary {
    let matched: u32 = i.matched_by_source.iter().map(|(_, n)| n).sum();
    let line = if i.found == 0 {
        tr(lang, "No installed games found. Moth looked in Steam, Epic, GOG, itch.io, Xbox, Heroic, Lutris and your game folders.")
    } else if matched == 0 {
        tr_plural(lang, i.found.into(), "1 install found, but it isn't in your Library yet.", "{} installs found, but none are in your Library yet.")
    } else {
        tr_plural(lang, matched.into(), "1 installed game found.", "{} installed games found.")
    };
    ScanSummary {
        outcome: ScanOutcome::Done,
        found: i.found,
        matched,
        unmatched: i.unmatched.iter().take(UNMATCHED_SHOWN).cloned().collect(),
        sources: counts(i.matched_by_source),
        took_ms: i.took_ms,
        line,
    }
}

pub fn refused_summary(lang: Lang, outcome: ScanOutcome) -> ScanSummary {
    let line = match outcome {
        ScanOutcome::AlreadyRunning => tr(lang, "Moth is already looking for installed games."),
        ScanOutcome::Stopped => tr(lang, "Moth is deleting its data, so the scan was stopped."),
        ScanOutcome::Done => String::new(),
    };
    ScanSummary { outcome, found: 0, matched: 0, unmatched: vec![], sources: vec![], took_ms: 0, line }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FolderRow {
    pub path: String,
    /// The folder's own name, for the list.
    pub label: String,
    pub remove_label: String,
}

/// Settings -> Tracking: "Installed games: 31 found · Scan now · Game folders…".
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct InstalledView {
    pub label: String,
    pub sub: String,
    /// "31 found · last scan 3 min ago"
    pub status: String,
    pub sources: Vec<SourceCount>,
    pub scan_label: String,
    pub scanning_label: String,
    pub folders_label: String,
    pub folders_sub: String,
    pub empty_folders: String,
    pub add_label: String,
    pub folders: Vec<FolderRow>,
}

pub struct ViewIn<'a> {
    pub installed: u32,
    pub by_source: &'a [(Source, u32)],
    pub minutes_since_scan: Option<u64>,
    pub folders: &'a [String],
}

fn ago(lang: Lang, minutes: u64) -> String {
    let n = i64::try_from(minutes).unwrap_or(i64::MAX);
    match minutes {
        0 => tr(lang, "scanned just now"),
        1..=59 => tr_plural(lang, n, "scanned 1 min ago", "scanned {} min ago"),
        60..=1439 => tr_plural(lang, n / 60, "scanned 1 h ago", "scanned {} h ago"),
        _ => tr_plural(lang, n / 1440, "scanned 1 day ago", "scanned {} days ago"),
    }
}

pub fn installed_view(lang: Lang, i: &ViewIn) -> InstalledView {
    let found = if i.installed == 0 { tr(lang, "none found yet") } else { tr_plural(lang, i.installed.into(), "1 found", "{} found") };
    let status = match i.minutes_since_scan {
        Some(m) => tr_with(lang, "{} · {}", &[&found, &ago(lang, m)]),
        None => tr_with(lang, "{} · not scanned yet", &[&found]),
    };
    InstalledView {
        label: tr(lang, "Installed games"),
        sub: tr(lang, "Puts games your launchers installed first. Moth never changes their files."),
        status,
        sources: counts(i.by_source),
        scan_label: tr(lang, "Scan now"),
        scanning_label: tr(lang, "Scanning…"),
        folders_label: tr(lang, "Game folders"),
        folders_sub: tr(lang, "Folders with one folder per game. Moth matches the names and records them when they run."),
        empty_folders: tr(lang, "No folders added."),
        add_label: tr(lang, "Add folder…"),
        folders: i.folders.iter().map(|p| FolderRow { path: p.clone(), label: super::folders::label(p), remove_label: tr(lang, "Remove") }).collect(),
    }
}

pub fn folder_added(lang: Lang, label: &str) -> String {
    tr_with(lang, "Added {} to your game folders.", &[label])
}

pub fn folder_removed(lang: Lang, label: &str) -> String {
    tr_with(lang, "Removed {} from your game folders.", &[label])
}

pub fn folder_known(lang: Lang, label: &str) -> String {
    tr_with(lang, "{} is already one of your game folders.", &[label])
}

/// The name of a game added by hand: trimmed, one space between words, 1 to 100 characters, with a letter or digit in it.
pub fn manual_name(lang: Lang, raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(tr(lang, "Type the game's name first."));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(tr_with(lang, "Game names can be up to {} characters.", &[&MAX_NAME_CHARS.to_string()]));
    }
    if name.chars().any(char::is_control) || !name.chars().any(char::is_alphanumeric) {
        return Err(tr(lang, "That name needs some letters or numbers."));
    }
    Ok(name)
}

pub fn manual_added(lang: Lang, name: &str, with_location: bool) -> String {
    if with_location { tr_with(lang, "{} added to your Library, and counted as installed.", &[name]) } else { tr_with(lang, "{} added to your Library.", &[name]) }
}

/// The program (`program`) or folder the person chose is no longer there.
pub fn program_problem(lang: Lang, program: bool) -> String {
    if program { tr(lang, "Choose an existing program on this computer.") } else { tr(lang, "Choose an existing folder on this computer.") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: Lang = Lang::English;

    #[test]
    fn the_summary_names_matches_sources_and_leftovers() {
        let unmatched: Vec<String> = (0..20).map(|i| format!("G{i}")).collect();
        let s = scan_summary(E, &ScanIn { found: 33, matched_by_source: &[(Source::Steam, 20), (Source::Heroic, 8), (Source::Steam, 3)], unmatched: &unmatched, took_ms: 41 });
        assert_eq!((s.matched, s.found, s.line.as_str()), (31, 33, "31 installed games found."));
        assert_eq!(s.sources.iter().map(|c| (c.id.as_str(), c.count)).collect::<Vec<_>>(), [("steam", 23), ("heroic", 8)]);
        assert_eq!(s.unmatched.len(), UNMATCHED_SHOWN);
    }

    #[test]
    fn nothing_found_and_nothing_matched_say_so() {
        assert!(scan_summary(E, &ScanIn { found: 0, matched_by_source: &[], unmatched: &[], took_ms: 1 }).line.starts_with("No installed games found."));
        assert_eq!(scan_summary(E, &ScanIn { found: 1, matched_by_source: &[], unmatched: &["X".into()], took_ms: 1 }).line, "1 install found, but it isn't in your Library yet.");
        assert_eq!(scan_summary(E, &ScanIn { found: 1, matched_by_source: &[(Source::Gog, 1)], unmatched: &[], took_ms: 1 }).line, "1 installed game found.");
    }

    #[test]
    fn refusals_are_worded() {
        assert_eq!(refused_summary(E, ScanOutcome::AlreadyRunning).line, "Moth is already looking for installed games.");
        assert!(refused_summary(E, ScanOutcome::Stopped).line.contains("deleting"));
    }

    #[test]
    fn the_settings_row_reads_found_and_when() {
        let folders = ["/home/mira/Games".to_string()];
        let v = installed_view(E, &ViewIn { installed: 31, by_source: &[(Source::Steam, 31)], minutes_since_scan: Some(3), folders: &folders });
        assert_eq!(v.status, "31 found · scanned 3 min ago");
        assert_eq!((v.folders[0].label.as_str(), v.scan_label.as_str(), v.add_label.as_str()), ("Games", "Scan now", "Add folder…"));
        assert_eq!(installed_view(E, &ViewIn { installed: 0, by_source: &[], minutes_since_scan: None, folders: &[] }).status, "none found yet · not scanned yet");
        assert_eq!(ago(E, 0), "scanned just now");
        assert_eq!(ago(E, 130), "scanned 2 h ago");
        assert_eq!(ago(E, 3000), "scanned 2 days ago");
    }

    #[test]
    fn a_hand_added_name_is_cleaned_and_bounded() {
        assert_eq!(manual_name(E, "  Dwarf   Fortress ").unwrap(), "Dwarf Fortress");
        assert!(manual_name(E, "   ").is_err() && manual_name(E, "!!!").is_err() && manual_name(E, "a\u{7}b").is_err());
        assert!(manual_name(E, &"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(manual_name(E, &"x".repeat(MAX_NAME_CHARS)).is_ok());
        assert_eq!(manual_name(E, "2048").unwrap(), "2048");
    }

    #[test]
    fn folder_messages_name_the_folder() {
        assert_eq!(folder_added(E, "Games"), "Added Games to your game folders.");
        assert!(folder_known(E, "Games").contains("already"));
        assert!(folder_removed(E, "Games").starts_with("Removed"));
        assert!(manual_added(E, "X", true).contains("installed"));
    }

    #[test]
    fn the_settings_row_and_messages_are_in_german_for_a_german_reader() {
        let v = installed_view(Lang::German, &ViewIn { installed: 31, by_source: &[], minutes_since_scan: Some(3), folders: &[] });
        assert!(!v.status.contains("found") && !v.status.contains("scanned") && v.status.contains("31"), "{}", v.status);
        assert_ne!(v.scan_label, "Scan now");
        assert!(!folder_added(Lang::German, "Games").contains("your game folders"));
        assert!(!manual_name(Lang::German, " ").unwrap_err().contains("name first"));
    }
}
