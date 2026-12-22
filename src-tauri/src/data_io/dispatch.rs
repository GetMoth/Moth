use crate::ipc::IpcResult;

use moth_core::data_copy::{import_report, import_toast};
use moth_core::data_io::{ImportKind, ImportSummary};
use moth_core::library_import::bottles::BottlesFiles;
use moth_core::i18n::Lang;
use rusqlite::Connection;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_fs::{FsExt, OpenOptions};

use super::apply::{import_bottles_with_held, import_named_with_held, known_games, resolve_held_rows, ImportFile, PendingCsvImports, PendingImport};
use super::picked::{name_or_generic, picked_label, provider_name};
use super::quiet::import_quietly;
use super::picked::read_picked_text;
use super::{ImportOutcome, ResolveCsvMatchOutcome};
use crate::commands::AppState;
use crate::undo::{UndoEntry, UndoStore};
use crate::views;

/// What an import reads: a file's text, or a launcher's files Moth read from their folder.
enum Source {
    Text(String),
    Bottles(BottlesFiles),
}

fn import_source(conn: &mut Connection, kind: ImportKind, lang: Lang, name: &str, source: &Source, today: &str) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    match source {
        Source::Text(text) => import_named_with_held(conn, ImportFile { kind, lang, name, text }, today),
        Source::Bottles(files) => import_bottles_with_held(conn, lang, files, today),
    }
}

/// A launcher's files in the place it keeps them, read without asking, with a label for the
/// report; `None` when they are not there (Moth then asks for a file).
fn read_default_place(kind: ImportKind) -> Option<Result<(String, Source), String>> {
    match kind {
        ImportKind::Bottles => crate::launcher_imports::default_bottles().map(|dir| crate::launcher_imports::read_bottles_folder(&dir).map(|f| (dir.display().to_string(), Source::Bottles(f)))),
        ImportKind::Faugus => crate::launcher_imports::default_faugus().map(|file| crate::launcher_imports::read_text(&file).map(|t| (file.display().to_string(), Source::Text(t)))),
        _ => None,
    }
}

/// A picked file: Bottles' `library.yml` brings the bottles next to it; anything else is text.
fn read_picked(app: &AppHandle, kind: ImportKind, picked: &FilePath) -> Result<Source, String> {
    match (kind, picked) {
        (ImportKind::Bottles, FilePath::Path(path)) => crate::launcher_imports::read_picked_bottles(path).map(Source::Bottles),
        (ImportKind::Bottles, _) => {
            let file = app.fs().open(picked.clone(), OpenOptions::new().read(true).to_owned()).map_err(|_| moth_core::i18n::i18n_key("That file could not be opened.").to_string())?;
            let files = match crate::launcher_imports::read_bottles_from(file)? {
                Some(text) => crate::launcher_imports::single_bottles_file(text, String::new()),
                None => crate::launcher_imports::too_large_bottle(String::new()),
            };
            Ok(Source::Bottles(files))
        }
        _ => read_picked_text(app, picked).map(Source::Text),
    }
}

fn dialog_filter(lang: Lang, kind: ImportKind) -> (String, &'static [&'static str]) {
    use moth_core::i18n::tr;
    match kind {
        ImportKind::Csv => (tr(lang, "Spreadsheet (CSV)"), &["csv", "txt"]),
        ImportKind::MothJson => (tr(lang, "Moth backup (JSON)"), &["json"]),
        ImportKind::Playnite => (tr(lang, "Playnite export (JSON)"), &["json"]),
        ImportKind::Rawg => (tr(lang, "RAWG library (JSON or CSV)"), &["json", "csv", "txt"]),
        ImportKind::InfiniteBacklog => (tr(lang, "Infinite Backlog collection (CSV)"), &["csv", "txt"]),
        ImportKind::Bottles => (tr(lang, "Bottles library (library.yml)"), &["yml", "yaml"]),
        ImportKind::Faugus => (tr(lang, "Faugus Launcher games (games.json)"), &["json"]),
    }
}

/// Imports a library. Bottles and Faugus are read from their own folders when Moth finds them
/// there; everything else (and those two when not found, or when `pick` asks for another file)
/// goes through the native Open dialog. The whole import is one undo, and each game it added or changed has its own.
#[tauri::command]
pub async fn import_file(app: AppHandle, kind: ImportKind, pick: Option<bool>) -> IpcResult<ImportOutcome> {
    let outcome = import_file_in(app.clone(), kind, pick).await.map_err(|e| crate::ipc::IpcError { message: super::picked::localized(crate::steam_login_window::app_lang(&app), &e.message), ..e })?;
    if outcome.imported && kind == ImportKind::MothJson {
        crate::settings::refresh_tray(&app);
    }
    Ok(outcome)
}

async fn import_file_in(app: AppHandle, kind: ImportKind, pick: Option<bool>) -> IpcResult<ImportOutcome> {
    app.state::<crate::wiping::Wiping>().check()?;
    let found = if kind.reads_default_place() && !pick.unwrap_or(false) { tauri::async_runtime::spawn_blocking(move || read_default_place(kind)).await.map_err(|e| e.to_string())?.transpose()? } else { None };
    let (file_name, source, picked) = match found {
        Some((label, source)) => (label, source, None),
        None => {
            let (name, extensions) = dialog_filter(crate::steam_login_window::app_lang(&app), kind);
            let dialog_app = app.clone();
            let picked = tauri::async_runtime::spawn_blocking(move || dialog_app.dialog().file().add_filter(&name, extensions).blocking_pick_file()).await.map_err(|e| e.to_string())?;
            let Some(picked) = picked else {
                return Ok(ImportOutcome { imported: false, report: None, toast: None, undo: None });
            };
            let (read_app, read_from) = (app.clone(), picked.clone());
            let source = tauri::async_runtime::spawn_blocking(move || read_picked(&read_app, kind, &read_from)).await.map_err(|e| e.to_string())??;
            (provider_name(&app, &picked).unwrap_or_else(|| name_or_generic(&picked_label(&picked))), source, Some(picked))
        }
    };
    let today = views::today().to_string();
    let lang = app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default();
    let text_for_covers = match (&source, kind) {
        (Source::Text(text), ImportKind::Playnite) => text.clone(),
        _ => String::new(),
    };
    let (work_app, work_name, work_today) = (app.clone(), file_name.clone(), today.clone());
    let (mut summary, (undo, held_rows)) = tauri::async_runtime::spawn_blocking(move || {
        import_quietly(&work_app, kind, |conn| {
            let (summary, undo, held_rows) = import_source(conn, kind, lang, &work_name, &source, &work_today)?;
            if let (ImportKind::Playnite, true, Some(picked)) = (kind, summary.added_games > 0, &picked) {
                add_playnite_covers(&work_app, conn, picked, &text_for_covers);
            }
            Ok((summary, (undo, held_rows)))
        })
    })
    .await
    .map_err(|e| crate::ipc::IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(lang, "The import did not finish."), e.to_string()))??;
    // Remove held rows from the Skipped list for the interactive report since HeldBlock renders them inline.
    if !held_rows.is_empty() {
        let held_lines: std::collections::HashSet<u32> = held_rows.iter().map(|h| h.line as u32).collect();
        summary.skipped.retain(|s| !held_lines.contains(&s.line));
    }
    let one_by_one: Vec<String> = undo.imported_games().into_iter().map(str::to_string).collect();
    let token = app.state::<UndoStore>().push(undo);
    let summary = ImportSummary { kind: Some(kind), file_name, ..summary };
    let mut report = import_report(lang, &summary);
    if !held_rows.is_empty() {
        let held_token = app.state::<PendingCsvImports>().insert(PendingImport { today, held: held_rows });
        if let Some(block) = report.held.as_mut() {
            block.token = held_token;
        }
    }
    for item in report.groups.iter_mut().flat_map(|g| g.items.iter_mut()) {
        item.undo = item.appid.as_ref().filter(|a| one_by_one.contains(a)).map(|a| format!("{token}:{a}"));
    }
    Ok(ImportOutcome { imported: true, report: Some(report), toast: Some(import_toast(lang, &summary)), undo: Some(token) })
}

/// Resolves one ambiguous row from a recent import inline without requiring the file to be re-imported.
#[tauri::command]
pub async fn resolve_csv_import_match(app: AppHandle, token: String, key: String, choice: String, remember: Option<String>) -> IpcResult<ResolveCsvMatchOutcome> {
    crate::writer::run(&app, "resolve_csv_import_match", move |app| {
        app.state::<crate::wiping::Wiping>().check()?;
        let Some((today, rows)) = app.state::<PendingCsvImports>().get(&token, &key) else {
            return Err("that import row is no longer waiting".to_string());
        };
        let mut conn = app.state::<AppState>().open()?;
        let (applied, toast, undo_entry) = resolve_held_rows(&mut conn, &rows, &choice, remember.as_deref(), &today)?;
        let undo = undo_entry.map(|u| app.state::<UndoStore>().push(u));
        if applied {
            crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Sessions, moth_core::data_changed::DataArea::Library]);
        }
        Ok(ResolveCsvMatchOutcome { applied, toast, undo })
    })
    .await
}

/// A Playnite export on a PC names covers next to itself; a phone `content://` file has no folder to read.
fn add_playnite_covers(app: &AppHandle, conn: &Connection, picked: &FilePath, text: &str) {
    let FilePath::Path(file) = picked else { return };
    let Some(dir) = file.parent() else { return };
    let Ok(parsed) = moth_core::playnite::parse(text) else { return };
    if parsed.covers.is_empty() {
        return;
    }
    let Ok(known) = known_games(conn) else { return };
    if crate::playnite_covers::apply(&app.state::<AppState>().data_dir.join("art"), dir, &known, &parsed.covers) > 0 {
        let _ = tauri::Emitter::emit(app, crate::events::COVERS_CHANGED, ());
    }
}
