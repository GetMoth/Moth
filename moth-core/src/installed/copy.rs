//! The words for installed games: the scan summary, the Settings row and its folder list, and the
//! messages for a game added by hand. Written here so no screen words them.

use serde::Serialize;

use super::{ScanOutcome, ScanSummary, Source, SourceCount};

pub const UNMATCHED_SHOWN: usize = 12;
pub const MAX_NAME_CHARS: usize = 100;

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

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
pub fn scan_summary(i: &ScanIn) -> ScanSummary {
    let matched: u32 = i.matched_by_source.iter().map(|(_, n)| n).sum();
    let line = if i.found == 0 {
        "No installed games found. Moth looked in Steam, Epic, GOG, itch.io, Xbox, Heroic, Lutris and your game folders.".to_string()
    } else if matched == 0 {
        format!("{} found, but none are in your Library yet.", plural(i.found, "install", "installs"))
    } else {
        format!("{} found.", plural(matched, "installed game", "installed games"))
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

pub fn refused_summary(outcome: ScanOutcome) -> ScanSummary {
    let line = match outcome {
        ScanOutcome::AlreadyRunning => "Moth is already looking for installed games.",
        ScanOutcome::Stopped => "Moth is deleting its data, so the scan was stopped.",
        ScanOutcome::Done => "",
    };
    ScanSummary { outcome, found: 0, matched: 0, unmatched: vec![], sources: vec![], took_ms: 0, line: line.to_string() }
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

fn ago(minutes: u64) -> String {
    match minutes {
        0 => "just now".to_string(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}

pub fn installed_view(i: &ViewIn) -> InstalledView {
    let found = if i.installed == 0 { "none found yet".to_string() } else { format!("{} found", i.installed) };
    let status = match i.minutes_since_scan {
        Some(m) => format!("{found} · scanned {}", ago(m)),
        None => format!("{found} · not scanned yet"),
    };
    InstalledView {
        label: "Installed games".into(),
        sub: "Puts games your launchers installed first. Moth never changes their files.".into(),
        status,
        sources: counts(i.by_source),
        scan_label: "Scan now".into(),
        scanning_label: "Scanning…".into(),
        folders_label: "Game folders".into(),
        folders_sub: "Folders with one folder per game. Moth matches the names and records them when they run.".into(),
        empty_folders: "No folders added.".into(),
        add_label: "Add folder…".into(),
        folders: i.folders.iter().map(|p| FolderRow { path: p.clone(), label: super::folders::label(p), remove_label: "Remove".into() }).collect(),
    }
}

pub fn folder_added(label: &str) -> String {
    format!("Added {label} to your game folders.")
}

pub fn folder_removed(label: &str) -> String {
    format!("Removed {label} from your game folders.")
}

pub fn folder_known(label: &str) -> String {
    format!("{label} is already one of your game folders.")
}

/// The name of a game added by hand: trimmed, one space between words, 1 to 100 characters, with a letter or digit in it.
pub fn manual_name(raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("Type the game's name first.".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Game names can be up to {MAX_NAME_CHARS} characters."));
    }
    if name.chars().any(char::is_control) || !name.chars().any(char::is_alphanumeric) {
        return Err("That name needs some letters or numbers.".to_string());
    }
    Ok(name)
}

pub fn manual_added(name: &str, with_location: bool) -> String {
    if with_location { format!("{name} added to your Library, and counted as installed.") } else { format!("{name} added to your Library.") }
}

pub fn program_problem(kind: &str) -> String {
    format!("Choose an existing {kind} on this computer.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_matches_sources_and_leftovers() {
        let unmatched: Vec<String> = (0..20).map(|i| format!("G{i}")).collect();
        let s = scan_summary(&ScanIn { found: 33, matched_by_source: &[(Source::Steam, 20), (Source::Heroic, 8), (Source::Steam, 3)], unmatched: &unmatched, took_ms: 41 });
        assert_eq!((s.matched, s.found, s.line.as_str()), (31, 33, "31 installed games found."));
        assert_eq!(s.sources.iter().map(|c| (c.id.as_str(), c.count)).collect::<Vec<_>>(), [("steam", 23), ("heroic", 8)]);
        assert_eq!(s.unmatched.len(), UNMATCHED_SHOWN);
    }

    #[test]
    fn nothing_found_and_nothing_matched_say_so() {
        assert!(scan_summary(&ScanIn { found: 0, matched_by_source: &[], unmatched: &[], took_ms: 1 }).line.starts_with("No installed games found."));
        assert_eq!(scan_summary(&ScanIn { found: 1, matched_by_source: &[], unmatched: &["X".into()], took_ms: 1 }).line, "1 install found, but none are in your Library yet.");
        assert_eq!(scan_summary(&ScanIn { found: 1, matched_by_source: &[(Source::Gog, 1)], unmatched: &[], took_ms: 1 }).line, "1 installed game found.");
    }

    #[test]
    fn refusals_are_worded() {
        assert_eq!(refused_summary(ScanOutcome::AlreadyRunning).line, "Moth is already looking for installed games.");
        assert!(refused_summary(ScanOutcome::Stopped).line.contains("deleting"));
    }

    #[test]
    fn the_settings_row_reads_found_and_when() {
        let folders = ["/home/mira/Games".to_string()];
        let v = installed_view(&ViewIn { installed: 31, by_source: &[(Source::Steam, 31)], minutes_since_scan: Some(3), folders: &folders });
        assert_eq!(v.status, "31 found · scanned 3 min ago");
        assert_eq!((v.folders[0].label.as_str(), v.scan_label.as_str(), v.add_label.as_str()), ("Games", "Scan now", "Add folder…"));
        assert_eq!(installed_view(&ViewIn { installed: 0, by_source: &[], minutes_since_scan: None, folders: &[] }).status, "none found yet · not scanned yet");
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(130), "2 h ago");
        assert_eq!(ago(3000), "2 days ago");
    }

    #[test]
    fn a_hand_added_name_is_cleaned_and_bounded() {
        assert_eq!(manual_name("  Dwarf   Fortress ").unwrap(), "Dwarf Fortress");
        assert!(manual_name("   ").is_err() && manual_name("!!!").is_err() && manual_name("a\u{7}b").is_err());
        assert!(manual_name(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(manual_name(&"x".repeat(MAX_NAME_CHARS)).is_ok());
        assert_eq!(manual_name("2048").unwrap(), "2048");
    }

    #[test]
    fn folder_messages_name_the_folder() {
        assert_eq!(folder_added("Games"), "Added Games to your game folders.");
        assert!(folder_known("Games").contains("already"));
        assert!(folder_removed("Games").starts_with("Removed"));
        assert!(manual_added("X", true).contains("installed"));
    }
}
