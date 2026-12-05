//! The words around Settings -> Your data: the import report's count labels, the toasts that
//! answer an export or an import, and the "your data is gone" screen after Delete. The screen
//! renders these strings and decides nothing.

use serde::Serialize;

use crate::data_export::ExportKind;
use crate::data_io::ImportSummary;
use crate::format::fh;
use crate::i18n::{self, tr, tr_plural, tr_plural_grouped_with, tr_plural_with, tr_with, Lang};
use crate::same_guess::SameGuess;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReportCount {
    pub label: String,
    pub value: String,
}

/// What an import did, ready to print: only non-zero counts, then conflicts and skipped lines.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ImportReport {
    pub file_name: String,
    pub counts: Vec<ReportCount>,
    pub conflicts: Vec<String>,
    /// `Line 4 (Hades): not a number of hours`.
    pub skipped: Vec<String>,
    pub same: Option<SameBlock>,
    /// "games_export.json · 1,284 rows read"
    pub headline: String,
    /// What the import did and did not touch.
    pub note: String,
    /// The button that undoes the whole import.
    pub undo_label: String,
    /// Set when the file held nothing new: the report shows this instead of the tiles.
    pub nothing_new: Option<NothingNew>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NothingNew {
    pub title: String,
    pub body: String,
    pub done: String,
}

fn nothing_new(lang: Lang, s: &ImportSummary) -> Option<NothingNew> {
    let changed = s.added_games + s.sessions_added + s.settings_restored + s.library_items_restored;
    (s.rows_read > 0 && changed == 0 && s.hours_imported <= 0.0 && s.maybe_same.is_empty()).then(|| NothingNew {
        title: tr(lang, "Nothing new in this file"),
        body: tr_plural_grouped_with(lang, i64::from(s.rows_read), "All {} row in {} is already in Moth. Nothing changed.", "All {} rows in {} are already in Moth. Nothing changed.", &[&s.file_name]),
        done: tr(lang, "Done"),
    })
}

/// The "Maybe the same game" block: its words and the pairs to check.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameBlock {
    pub title: String,
    pub count: String,
    pub note: String,
    pub merge_all: String,
    pub keep_all: String,
    pub merge: String,
    pub keep: String,
    pub merged: String,
    pub undo: String,
    pub kept: String,
    pub new_sub: String,
    pub existing_sub: String,
    pub pairs: Vec<SameGuess>,
}

fn same_block(lang: Lang, pairs: &[SameGuess]) -> Option<SameBlock> {
    (!pairs.is_empty()).then(|| SameBlock {
        title: tr(lang, "Maybe the same game"),
        count: tr_plural(lang, pairs.len() as i64, "{} to decide", "{} to decide"),
        note: tr(lang, "These names are close to games already in Moth. Merge the ones that are the same game. The rest are imported as new games."),
        merge_all: tr(lang, "Merge all"),
        keep_all: tr(lang, "Keep all separate"),
        merge: tr(lang, "Merge"),
        keep: tr(lang, "Keep separate"),
        merged: tr(lang, "Merged"),
        undo: tr(lang, "Undo"),
        kept: tr(lang, "Kept separate · won't ask again"),
        new_sub: tr(lang, "Added by this import"),
        existing_sub: tr(lang, "Already in your library"),
        pairs: pairs.to_vec(),
    })
}

/// What the import did and did not touch: earlier imported hours it replaced are named.
fn import_note(lang: Lang, s: &ImportSummary) -> String {
    if s.hours_replaced == 0 {
        return tr(lang, "Nothing you had was changed. Where a store counts time, the store's time is kept. Undo removes everything this import added.");
    }
    tr_plural_with(
        lang,
        i64::from(s.hours_replaced),
        "Hours you imported earlier for {} game were replaced. Where a store counts time, the store's time is kept. Undo puts the earlier hours back and removes everything this import added.",
        "Hours you imported earlier for {} games were replaced. Where a store counts time, the store's time is kept. Undo puts the earlier hours back and removes everything this import added.",
        &[],
    )
}

pub fn import_report(lang: Lang, s: &ImportSummary) -> ImportReport {
    let count = |label: &str, n: u32| (n > 0).then(|| ReportCount { label: tr(lang, label), value: n.to_string() });
    let counts = [
        count("Rows read", s.rows_read),
        count("Games added", s.added_games),
        count("Matched to your library", s.matched_existing),
        count("Duplicates", s.duplicates),
        (s.hours_imported > 0.0).then(|| ReportCount { label: tr(lang, "Hours imported"), value: fh(s.hours_imported) }),
        count("Kept the store's hours", s.hours_kept_from_store),
        count("Sessions added", s.sessions_added),
        count("Sessions already there", s.sessions_duplicate),
        count("Settings restored", s.settings_restored),
        count("Library items restored", s.library_items_restored),
    ];
    ImportReport {
        file_name: s.file_name.clone(),
        counts: counts.into_iter().flatten().collect(),
        conflicts: s.conflicts.clone(),
        skipped: s
            .skipped
            .iter()
            .map(|r| match (r.line, r.name.is_empty()) {
                (0, true) => r.reason.clone(),
                (0, false) => tr_with(lang, "{}: {}", &[&r.name, &r.reason]),
                (_, true) => tr_with(lang, "Line {}: {}", &[&r.line.to_string(), &r.reason]),
                (_, false) => tr_with(lang, "Line {} ({}): {}", &[&r.line.to_string(), &r.name, &r.reason]),
            })
            .collect(),
        same: same_block(lang, &s.maybe_same),
        headline: if s.rows_read > 0 { tr_plural_grouped_with(lang, i64::from(s.rows_read), "{2} · {1} row read", "{2} · {1} rows read", &[&s.file_name]) } else { s.file_name.clone() },
        note: import_note(lang, s),
        undo_label: tr(lang, "Undo import"),
        nothing_new: nothing_new(lang, s),
    }
}

pub fn import_toast(lang: Lang, s: &ImportSummary) -> String {
    tr_with(lang, "Imported {}.", &[&s.file_name])
}

/// A file's name for a toast, from a path or a URI the system picker gave (an Android `content://`
/// one is percent-encoded and ends in `primary:Download/name.csv`); never the URI itself. `None`
/// when there is no name or only a number (a downloads-provider id such as `msf:1234`), so the
/// caller can say "the file" instead.
pub fn picked_display_name(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(h), Some(l)) => {
                decoded.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                decoded.push(b);
                i += 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&decoded);
    let name = text.rsplit(['/', '\\', ':']).next().unwrap_or("").trim();
    if name.is_empty() || name.bytes().all(|b| b.is_ascii_digit()) { None } else { Some(name.to_string()) }
}

/// What a message calls a picked file whose name could not be worked out.
pub const GENERIC_FILE_NAME: &str = "the file";

pub fn export_toast(lang: Lang, kind: ExportKind, rows: u32, path: &str) -> String {
    match kind {
        ExportKind::Backup => tr_with(lang, "Saved a full backup to {}.", &[path]),
        ExportKind::Sessions => tr_with(lang, "Saved {} to {}.", &[&i18n::tr_plural(lang, i64::from(rows), "{} session", "{} sessions"), path]),
        ExportKind::Library => tr_with(lang, "Saved {} to {}.", &[&i18n::tr_plural(lang, i64::from(rows), "{} game", "{} games"), path]),
    }
}

/// The screen that replaces the Delete dialog once the data is gone.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeleteDone {
    pub message: String,
    /// Shown above the names Moth left alone; none when the list is empty.
    pub left_alone_lead: String,
    /// Shown above the saved sign-ins Moth could not remove from the keychain; none when the list is empty.
    pub keychain_left_lead: String,
    pub restart_label: String,
}

/// What became of the Proton prefixes, where Windows games keep their saves.
#[derive(Debug, Clone, PartialEq)]
pub enum SavesKept {
    Nothing,
    Moved(String),
    Left(String),
}

pub fn delete_done(lang: Lang, backup_dir: &str, saves: &SavesKept) -> DeleteDone {
    let saves_line = match saves {
        SavesKept::Nothing => String::new(),
        SavesKept::Moved(folder) => tr_with(lang, " Game saves in Proton prefixes are moved to {}, not deleted.", &[folder]),
        SavesKept::Left(why) => tr_with(lang, " Game saves in Proton prefixes weren't moved ({}) or deleted.", &[why]),
    };
    DeleteDone {
        message: format!("{}{saves_line}", tr_with(lang, "Your data is deleted. A safety backup is in {}.", &[backup_dir])),
        left_alone_lead: tr(lang, "Moth left these alone because they aren't Moth's:"),
        keychain_left_lead: tr(lang, "These sign-ins weren't removed from your keyring. Remove them by hand (entry names start with moth:):"),
        restart_label: tr(lang, "Restart Moth"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_io::SkippedRow;

    #[test]
    fn the_report_lists_only_what_happened() {
        let s = ImportSummary {
            file_name: "backloggd.csv".into(),
            rows_read: 4,
            added_games: 2,
            hours_imported: 12.5,
            skipped: vec![SkippedRow { line: 4, name: "Hades".into(), reason: "not a number of hours".into() }, SkippedRow { line: 7, name: String::new(), reason: "no name".into() }],
            ..ImportSummary::default()
        };
        let r = import_report(Lang::English, &s);
        let shown: Vec<_> = r.counts.iter().map(|c| (c.label.as_str(), c.value.as_str())).collect();
        assert_eq!(shown, [("Rows read", "4"), ("Games added", "2"), ("Hours imported", "12.5h")]);
        assert_eq!(r.skipped, ["Line 4 (Hades): not a number of hours", "Line 7: no name"]);
        let lineless = ImportSummary { skipped: vec![SkippedRow { line: 0, name: "Battle.net".into(), reason: "a launcher".into() }, SkippedRow { line: 0, name: String::new(), reason: "no name".into() }], ..s.clone() };
        assert_eq!(import_report(Lang::English, &lineless).skipped, ["Battle.net: a launcher", "no name"], "a launcher's file has no lines to point at");
        assert_eq!(import_toast(Lang::English, &s), "Imported backloggd.csv.");
        assert_eq!(r.headline, "backloggd.csv · 4 rows read");
        assert!(r.nothing_new.is_none());
    }

    #[test]
    fn the_note_names_earlier_imported_hours_only_when_some_were_replaced() {
        let none = ImportSummary { rows_read: 3, matched_existing: 3, hours_imported: 4.0, ..ImportSummary::default() };
        assert_eq!(import_report(Lang::English, &none).note, "Nothing you had was changed. Where a store counts time, the store's time is kept. Undo removes everything this import added.");
        let one = ImportSummary { hours_replaced: 1, ..none.clone() };
        assert_eq!(import_report(Lang::English, &one).note, "Hours you imported earlier for 1 game were replaced. Where a store counts time, the store's time is kept. Undo puts the earlier hours back and removes everything this import added.");
        let three = ImportSummary { hours_replaced: 3, ..none };
        assert_eq!(import_report(Lang::English, &three).note, "Hours you imported earlier for 3 games were replaced. Where a store counts time, the store's time is kept. Undo puts the earlier hours back and removes everything this import added.");
    }

    #[test]
    fn a_file_with_nothing_new_says_so_and_big_counts_get_commas() {
        let s = ImportSummary { file_name: "games_export.json".into(), rows_read: 1284, matched_existing: 1284, ..ImportSummary::default() };
        let r = import_report(Lang::English, &s);
        let n = r.nothing_new.expect("nothing new");
        assert!(n.body.starts_with("All 1,284 rows in games_export.json"));
        assert_eq!(r.headline, "games_export.json · 1,284 rows read");
        let added = ImportSummary { rows_read: 3, added_games: 1, ..s };
        assert!(import_report(Lang::English, &added).nothing_new.is_none());
    }

    #[test]
    fn a_picked_files_name_is_shown_not_its_uri() {
        assert_eq!(picked_display_name("content://com.android.providers.downloads.documents/document/msf%3A1234"), None);
        assert_eq!(picked_display_name("content://com.android.externalstorage.documents/document/primary%3ADownload%2Fmoth%20backup.json"), Some("moth backup.json".to_string()));
        assert_eq!(picked_display_name("/home/me/games.csv"), Some("games.csv".to_string()));
        assert_eq!(picked_display_name("content://x/tree/"), None);
        assert_eq!(picked_display_name("100%zz.csv"), Some("100%zz.csv".to_string()));
    }

    #[test]
    fn export_toasts_name_the_thing_saved() {
        assert_eq!(export_toast(Lang::English, ExportKind::Backup, 9, "/b.json"), "Saved a full backup to /b.json.");
        assert_eq!(export_toast(Lang::English, ExportKind::Sessions, 1, "/s.csv"), "Saved 1 session to /s.csv.");
        assert_eq!(export_toast(Lang::English, ExportKind::Library, 30, "/l.csv"), "Saved 30 games to /l.csv.");
        assert!(delete_done(Lang::English, "/x", &SavesKept::Nothing).message.ends_with("/x."));
        assert!(delete_done(Lang::English, "/x", &SavesKept::Moved("/p".into())).message.ends_with("moved to /p, not deleted."));
    }
}
