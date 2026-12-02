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
    /// The "How to export from …" panels, one per import that needs steps outside Moth.
    pub import_help: Vec<ImportHelp>,
}

/// A "How to export from …" panel: a title and one step per line.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ImportHelp {
    pub kind: ImportKind,
    pub title: String,
    pub steps: Vec<String>,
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
        head: head(lang, "data", "Data", "Back up, export, or import games from another app."),
        exports: vec![
            row("export_full", "Full backup", tr(lang, "Everything except your profile picture, as JSON."), "file-arrow-down", None),
            row("export_sessions", "Sessions CSV", tr_with(lang, "{} with date, start, game, store, device and hours.", &[&plural(lang, input.session_count, "{} session", "{} sessions")]), "table", None),
            row("export_library", "Library CSV", tr_with(lang, "{} with status, hours, store and finish estimate.", &[&plural(lang, input.game_count, "{} game", "{} games")]), "books", None),
        ],
        import: row("import", "Import", tr(lang, "A Moth backup, a Playnite, RAWG or Infinite Backlog library, or a CSV with a Name or Title column. Can be undone."), "upload-simple", None),
        import_choices: [
            (ImportKind::MothJson, "Moth backup (.json)"),
            (ImportKind::Csv, "CSV"),
            (ImportKind::Playnite, "Playnite export (.json)"),
            (ImportKind::Rawg, "RAWG (.json, .csv)"),
            (ImportKind::InfiniteBacklog, "Infinite Backlog (.csv)"),
            (ImportKind::Bottles, "Bottles"),
            (ImportKind::Faugus, "Faugus Launcher"),
        ]
        .into_iter()
        .map(|(kind, label)| ImportChoice { kind, label: tr(lang, label) })
        .collect(),
        links: crate::support::available()
            .then(|| DataLink { id: "support".into(), label: tr(lang, "Support Moth"), icon: "heart".into() })
            .into_iter()
            .chain([DataLink { id: "replay_setup".into(), label: tr(lang, "Replay setup"), icon: "arrow-counter-clockwise".into() }])
            .collect(),
        backups_note: tr(lang, "Moth also backs up daily and keeps the last 7 copies."),
        import_help: import_help(lang),
    }
}

impl DataSection {
    /// Drops the imports that read a Linux launcher's files, for a phone or a Windows computer.
    pub fn without_linux_imports(&mut self) {
        self.import_choices.retain(|c| !c.kind.linux_only());
        self.import_help.retain(|h| !h.kind.linux_only());
    }
}

fn help(kind: ImportKind, title: String, steps: Vec<String>) -> ImportHelp {
    ImportHelp { kind, title, steps }
}

fn import_help(lang: Lang) -> Vec<ImportHelp> {
    vec![
        help(
            ImportKind::Playnite,
            tr(lang, "How to export from Playnite"),
            vec![
                tr(lang, "Playnite has no export button of its own. Install a JSON export add-on from Playnite's Add-ons window (Browse, Generic), for example \"playnite-json\", and run it from the Playnite menu."),
                tr(lang, "It saves a games_export.json file. Pick that file with Playnite export (.json) above."),
                tr(lang, "A list with a completion status brings Completed and Beaten over as Finished, Abandoned as Dropped and On Hold as Set aside. Other lists bring hours only."),
                tr(lang, "Moth only reads the file. It never opens Playnite's own library, and Undo import removes everything the file added."),
            ],
        ),
        help(
            ImportKind::Rawg,
            tr(lang, "How to export from RAWG"),
            vec![
                tr(lang, "If RAWG's export page gave you a CSV, pick it with RAWG (.json, .csv) above."),
                tr(lang, "Otherwise open rawg.io/api/users/YOUR-NAME/games?statuses=beaten&page_size=40 in a browser, with your RAWG user name, and save the page as beaten.json."),
                tr(lang, "Do the same for dropped, toplay (your wishlist), playing and owned, saving each under its status name, and pick each file. The report says when a list has a next page to save as well."),
                tr(lang, "Beaten comes over as Finished, Dropped as Dropped and To play as Wishlist. RAWG keeps no play time of yours, so no hours come over."),
            ],
        ),
        help(
            ImportKind::InfiniteBacklog,
            tr(lang, "How to export from Infinite Backlog"),
            vec![
                tr(lang, "In Infinite Backlog, export your game collection as CSV. The file is named like InfiniteBacklog_GameCollection_2025-12-20.csv."),
                tr(lang, "Pick that file with Infinite Backlog (.csv) above."),
                tr(lang, "Completed and Beaten come over as Finished, Dropped as Dropped and Continuous as Endless. Play time comes over as hours before Moth, unless a store already counts that game's time."),
                tr(lang, "A game listed once per platform becomes one game in Moth, with the larger play time."),
            ],
        ),
        help(
            ImportKind::Bottles,
            tr(lang, "What Bottles brings"),
            vec![
                tr(lang, "Moth reads Bottles' own files in its folder (~/.local/share/bottles, or ~/.var/app/com.usebottles.bottles/data/bottles for the Flatpak): library.yml and each bottle's bottle.yml."),
                tr(lang, "Each program in a bottle and each game in Bottles' Library becomes a game. Launchers, installers and programs removed in Bottles are left out."),
                tr(lang, "Play time Bottles counted comes over as hours before Moth, unless a store already counts that game's time."),
                tr(lang, "If Moth can't find the folder, it asks for Bottles' library.yml; the bottles next to it are read too."),
            ],
        ),
        help(
            ImportKind::Faugus,
            tr(lang, "What Faugus Launcher brings"),
            vec![
                tr(lang, "Moth reads Faugus Launcher's games.json (~/.local/share/faugus-launcher, or the Flatpak's folder under ~/.var/app/io.github.Faugus.faugus-launcher)."),
                tr(lang, "Each game becomes a game in Moth, with the play time Faugus counted as hours before Moth unless a store already counts that game's time. Launchers such as Battle.net or the EA app are left out."),
                tr(lang, "If Moth can't find games.json, it asks for the file."),
            ],
        ),
    ]
}

pub(super) fn keeps(lang: Lang) -> KeepsSection {
    let synced = tr(lang, "Encrypted, and only if you set up sync under Devices.");
    let row = |icon: &str, title: &str, sub: &str| KeepRow { icon: icon.into(), title: tr(lang, title), sub: tr(lang, sub) };
    KeepsSection {
        head: head(lang, "keeps", "What Moth keeps", "And how to remove all of it."),
        rows: vec![
            row("game-controller", "Play sessions", "Game, start time, length and device. Used for estimates, Suggestions and Stats."),
            row("books", "Library and play time", "Pulled from connected stores. Moth never sees payment details, and store sign-ins stay on this device."),
            row("cloud", "Synced copy", &synced),
        ],
        delete: DeleteBlock { title: tr(lang, "Delete all data"), sub: tr(lang, "Removes everything on this device. Store accounts are kept."), cta: tr(lang, "Delete…") },
        dialog: DeleteDialog {
            title: tr(lang, "Delete all your data?"),
            body: tr(lang, "This removes everything Moth keeps on this device: sessions, lists, hour fixes, settings and store sign-ins, and the Proton files of Windows games Moth started. Game saves in those Proton prefixes are moved to a folder next to the safety backup, not deleted. Moth saves a full backup first and tells you where both are. Your store accounts aren't touched. This can't be undone."),
            backup_link: tr(lang, "Download a backup first"),
            confirm_label: tr(lang, "Type DELETE to confirm"),
            confirm_word: "DELETE".into(),
            cancel: tr(lang, "Cancel"),
            go: tr(lang, "Delete everything"),
        },
    }
}
