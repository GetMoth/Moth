use serde::Serialize;

use super::{head, SectionHead, SettingsInput};
use crate::data_io::ImportKind;
use crate::i18n::{helpers::plural, tr, tr_with, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DataRow {
    /// `export_full`, `export_sessions`, `export_library` or `import`.
    pub id: String,
    pub label: String,
    pub sub: String,
    pub icon: String,
    /// The button, for rows that have one ("Choose file").
    pub cta: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DataLink {
    /// `support` or `replay_setup`.
    pub id: String,
    pub label: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ImportChoice {
    pub kind: ImportKind,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DataSection {
    pub head: SectionHead,
    pub exports: Vec<DataRow>,
    pub import: DataRow,
    /// One button per file kind the Import row accepts.
    pub import_choices: Vec<ImportChoice>,
    pub links: Vec<DataLink>,
    /// The automatic daily copies (Phase 12g).
    pub backups_note: String,
    /// The "How to export from Playnite" panel: a title and one step per line.
    pub playnite_help_title: String,
    pub playnite_help: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KeepRow {
    pub icon: String,
    pub title: String,
    pub sub: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeleteBlock {
    pub title: String,
    pub sub: String,
    pub cta: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeleteDialog {
    pub title: String,
    pub body: String,
    pub backup_link: String,
    pub confirm_label: String,
    /// The word to type; Rust checks it again before deleting.
    pub confirm_word: String,
    pub cancel: String,
    pub go: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KeepsSection {
    pub head: SectionHead,
    pub rows: Vec<KeepRow>,
    pub delete: DeleteBlock,
    pub dialog: DeleteDialog,
}

fn row(lang: Lang, id: &str, label: &str, sub: String, icon: &str, cta: Option<&str>) -> DataRow {
    DataRow { id: id.into(), label: tr(lang, label), sub, icon: icon.into(), cta: cta.map(|c| tr(lang, c)) }
}

pub(super) fn data(input: &SettingsInput) -> DataSection {
    let lang = input.lang;
    let row = |id: &str, label: &str, sub: String, icon: &str, cta: Option<&str>| row(lang, id, label, sub, icon, cta);
    DataSection {
        head: head(lang, "data", "Your data", "Back up, export, or bring games in from another tracker."),
        exports: vec![
            row("export_full", "Full backup", tr(lang, "Everything except your profile picture, as JSON."), "file-arrow-down", None),
            row("export_sessions", "Sessions CSV", tr_with(lang, "{} with date, start, game, store, device and hours.", &[&plural(lang, input.session_count, "{} session", "{} sessions")]), "table", None),
            row("export_library", "Library CSV", tr_with(lang, "{} with status, hours, store and finish estimate.", &[&plural(lang, input.game_count, "{} game", "{} games")]), "books", None),
        ],
        import: row("import", "Import", tr(lang, "A Moth backup, a Playnite library export (JSON), or a CSV from Backloggd, HowLongToBeat or any sheet with a Name or Title column. Can be undone."), "upload-simple", None),
        import_choices: vec![ImportChoice { kind: ImportKind::MothJson, label: tr(lang, "Moth backup (.json)") }, ImportChoice { kind: ImportKind::Csv, label: tr(lang, "CSV") }, ImportChoice { kind: ImportKind::Playnite, label: tr(lang, "Playnite export (.json)") }],
        links: crate::support::available()
            .then(|| DataLink { id: "support".into(), label: tr(lang, "Support Moth"), icon: "heart".into() })
            .into_iter()
            .chain([DataLink { id: "replay_setup".into(), label: tr(lang, "Replay setup"), icon: "arrow-counter-clockwise".into() }])
            .collect(),
        backups_note: tr(lang, "Moth also copies your data once a day and keeps the last 7 copies."),
        playnite_help_title: tr(lang, "How to export from Playnite"),
        playnite_help: [
            "Playnite has no export button of its own. Install a JSON export add-on from Playnite's Add-ons window (Browse, Generic), for example \"playnite-json\", and run it from the Playnite menu.",
            "It saves a games_export.json file. Pick that file with Playnite export (.json) above.",
            "A list with a completion status brings Completed and Beaten over as Finished, Abandoned as Dropped and On Hold as Set aside. Other lists bring hours only.",
            "Moth only reads the file. It never opens Playnite's own library, and Undo import removes everything the file added.",
        ]
        .map(|t| tr(lang, t))
        .to_vec(),
    }
}

pub(super) fn keeps(lang: Lang) -> KeepsSection {
    let synced = tr(lang, "Encrypted, and only when you set up sync under Devices.");
    let row = |icon: &str, title: &str, sub: &str| KeepRow { icon: icon.into(), title: tr(lang, title), sub: tr(lang, sub) };
    KeepsSection {
        head: head(lang, "keeps", "What Moth keeps", "And how to remove all of it."),
        rows: vec![
            row("game-controller", "Play sessions", "Game, start time, length and device. Used for estimates, Tonight's picks and your Year."),
            row("books", "Library and playtime", "Pulled from the stores you connect. Moth never sees payment details, and store logins stay on this device."),
            row("cloud", "Synced copy", &synced),
        ],
        delete: DeleteBlock { title: tr(lang, "Delete all data"), sub: tr(lang, "Removes everything on this device. Store accounts aren't touched."), cta: tr(lang, "Delete…") },
        dialog: DeleteDialog {
            title: tr(lang, "Delete all your data?"),
            body: tr(lang, "This removes everything Moth keeps on this device: sessions, shelves, hour fixes, settings and store logins, and the Proton files of Windows games Moth started. Game saves in those Proton prefixes are moved to a folder next to the safety backup, not deleted. Moth saves a full backup first and tells you where both are. Your store accounts aren't touched. This can't be undone."),
            backup_link: tr(lang, "Download a backup first"),
            confirm_label: tr(lang, "Type DELETE to confirm"),
            confirm_word: "DELETE".into(),
            cancel: tr(lang, "Cancel"),
            go: tr(lang, "Delete everything"),
        },
    }
}
