//! Import and export: Rust opens the file dialogs and reads or writes the files itself, so the
//! webview never supplies a path. See src-tauri/README.md "Import, export and delete".

use moth_core::data_copy::ImportReport;
use serde::Serialize;

mod apply;
mod dispatch;
mod export;
mod picked;
mod quiet;
mod replace;
#[cfg(test)]
mod test_support;

pub use apply::{import_bottles, import_csv_text, import_named, import_text, undo_games, GameUndo, ImportFile, PendingCsvImports};
pub use dispatch::*;
pub use export::*;
pub use picked::{picked_label, picked_label_for, read_picked_text, read_text_capped_from, write_picked};

pub const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_EXPORT_BYTES: usize = MAX_IMPORT_BYTES as usize;

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportOutcome {
    /// False when the person closed the dialog.
    pub imported: bool,
    /// The counts, conflicts and skipped lines, already worded.
    pub report: Option<ImportReport>,
    pub toast: Option<String>,
    /// Undoes the whole import; each report item's own token undoes that game.
    pub undo: Option<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ResolveCsvMatchOutcome {
    /// True when the row was applied to a game; false when left out.
    pub applied: bool,
    pub toast: String,
    pub undo: Option<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ExportOutcome {
    /// False when the person closed the dialog.
    pub saved: bool,
    pub path: Option<String>,
    pub rows: u32,
    pub bytes: u32,
    /// "Saved 30 games to ..."; none when the dialog was closed.
    pub toast: Option<String>,
}
