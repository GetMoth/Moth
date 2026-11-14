//! Import and export: Rust opens the file dialogs and reads or writes the files itself, so the
//! webview never supplies a path. See src-tauri/README.md "Import, export and delete".

use crate::ipc::IpcResult;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use moth_core::data_copy::{export_toast, import_report, import_toast, ImportReport};
use moth_core::data_export::{library_csv, sessions_csv, ExportKind, LibraryCsvRow, SessionCsvRow};
use moth_core::data_io::{decode_text, plan_import, read_import_table, ImportKind, ImportPlan, ImportRow, PlannedRow, ImportStatus, ImportSummary, KnownGame, Target};
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::commands::AppState;
use crate::imported_hours::{self, ImportedRow};
use crate::undo::{UndoEntry, UndoStore};
use crate::{backup, repo, views};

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
    /// Undoes the whole import.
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

/// Reads text from `reader`, refusing anything over the size cap (one byte past it is enough to know).
pub fn read_text_capped_from(reader: impl std::io::Read) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    reader.take(MAX_IMPORT_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "That file could not be read.".to_string())?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(format!("That file is over {} MB; Moth reads files up to {} MB.", MAX_IMPORT_BYTES / (1024 * 1024), MAX_IMPORT_BYTES / (1024 * 1024)));
    }
    Ok(decode_text(&bytes))
}

/// Reads a file the system picker returned (a path, or an Android `content://` URI) as text, capped.
pub fn read_picked_text(app: &AppHandle, picked: &FilePath) -> Result<String, String> {
    let file = app.fs().open(picked.clone(), OpenOptions::new().read(true).to_owned()).map_err(|_| "That file could not be opened.".to_string())?;
    read_text_capped_from(file)
}

/// What to call a picked file in a message: the full path on a PC, its name on the phone.
pub fn picked_label(picked: &FilePath) -> String {
    match picked {
        FilePath::Path(p) if !cfg!(target_os = "android") => p.display().to_string(),
        FilePath::Path(p) => name_or_generic(&p.to_string_lossy()),
        FilePath::Url(u) => name_or_generic(u.as_str()),
    }
}

fn name_or_generic(raw: &str) -> String {
    moth_core::data_copy::picked_display_name(raw).unwrap_or_else(|| moth_core::data_copy::GENERIC_FILE_NAME.to_string())
}

/// The provider's own display name for a phone `content://` file, when it has one.
fn provider_name(app: &AppHandle, picked: &FilePath) -> Option<String> {
    #[cfg(target_os = "android")]
    if let FilePath::Url(u) = picked {
        return app.path().file_name(u.as_str()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    }
    let _ = (app, picked);
    None
}

/// `picked_label`, but on a phone the provider's own display name wins over parsing the URI.
pub fn picked_label_for(app: &AppHandle, picked: &FilePath) -> String {
    provider_name(app, picked).unwrap_or_else(|| picked_label(picked))
}

#[cfg(any(target_os = "android", test))]
fn old_tail_left(meta: Option<(bool, u64)>, expected: u64) -> bool {
    matches!(meta, Some((true, len)) if len > expected)
}

/// Writes to the place the system picker returned. A PC path is created and truncated; a phone's
/// `content://` URI is opened for writing and truncated.
pub fn write_picked(app: &AppHandle, picked: FilePath, bytes: &[u8]) -> Result<(), String> {
    let saved = |e: std::io::Error| format!("could not save: {e}");
    #[cfg(target_os = "android")]
    {
        use std::io::Write;
        let (mut file, truncated) = match app.fs().open(picked.clone(), OpenOptions::new().write(true).truncate(true).to_owned()) {
            Ok(file) => (file, true),
            Err(_) => {
                let file = app.fs().open(picked, OpenOptions::new().write(true).to_owned()).map_err(saved)?;
                let truncated = file.set_len(bytes.len() as u64).is_ok();
                (file, truncated)
            }
        };
        if !truncated {
            let meta = file.metadata().ok();
            if old_tail_left(meta.as_ref().map(|m| (m.is_file(), m.len())), bytes.len() as u64) {
                return Err("could not save: the old file could not be replaced".into());
            }
        }
        file.write_all(bytes).map_err(saved)?;
        file.flush().map_err(saved)?;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        let path = picked.into_path().map_err(|e| e.to_string())?;
        replace_file(&path, bytes).map_err(saved)
    }
}

/// Writes to a fresh, randomly named file next to the target and renames it over the target, so a
/// failed write leaves the old file whole. A symlinked target is written through, the old file's
/// permissions carry over, and leftovers of an earlier crashed save are cleared first.
#[cfg(not(target_os = "android"))]
fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    remove_stale_temps(&target, &name);
    let mut attempts = 0;
    let (temp, mut file) = loop {
        let suffix: String = crate::device_sync::random_bytes::<8>().iter().map(|b| format!("{b:02x}")).collect();
        let temp = target.with_file_name(format!(".{name}.{suffix}.moth-tmp"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempts < 8 => attempts += 1,
            Err(e) => return Err(e),
        }
    };
    let written = file
        .write_all(bytes)
        .and_then(|()| match std::fs::metadata(&target) {
            Ok(old) => copy_old_permissions(&file, &old),
            Err(_) => shared_mode(&file),
        })
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            std::fs::rename(&temp, &target)
        });
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

#[cfg(all(unix, not(target_os = "android")))]
fn copy_old_permissions(file: &std::fs::File, old: &std::fs::Metadata) -> std::io::Result<()> {
    file.set_permissions(old.permissions())
}

#[cfg(all(not(unix), not(target_os = "android")))]
fn copy_old_permissions(file: &std::fs::File, old: &std::fs::Metadata) -> std::io::Result<()> {
    let mut perm = file.metadata()?.permissions();
    perm.set_readonly(old.permissions().readonly());
    file.set_permissions(perm)
}

#[cfg(all(unix, not(target_os = "android")))]
fn shared_mode(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(std::fs::Permissions::from_mode(0o644))
}

#[cfg(all(not(unix), not(target_os = "android")))]
fn shared_mode(_: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(not(target_os = "android"))]
fn remove_stale_temps(target: &Path, name: &str) {
    let Some(dir) = target.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let (prefix, legacy) = (format!(".{name}."), format!(".{name}.moth-tmp"));
    for entry in entries.flatten() {
        let found = entry.file_name().to_string_lossy().into_owned();
        let ours = found == legacy || (found.starts_with(&prefix) && found.ends_with(".moth-tmp"));
        let old_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if ours && old_enough && entry.file_type().map(|t| t.is_file() || t.is_symlink()).unwrap_or(false) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Local games and every connected store account's library (Steam, itch.io, Xbox): the same set the views show.
fn known_games(conn: &Connection) -> Result<Vec<KnownGame>> {
    let mut games = conn
        .prepare("SELECT appid, name, 0 FROM local_games")?
        .query_map([], |r| Ok(KnownGame { appid: r.get(0)?, name: r.get(1)?, store_reports: false }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut owned = conn.prepare("SELECT appid, name, CASE WHEN MAX(playtime_minutes) > 0 THEN 1 ELSE 0 END FROM owned_games WHERE store_account = ?1 GROUP BY appid")?;
    for account in repo::current_shown_buckets(conn)? {
        games.extend(owned.query_map([account], |r| Ok(KnownGame { appid: r.get(0)?, name: r.get(1)?, store_reports: r.get::<_, i64>(2)? == 1 }))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    games.extend(repo::load_shared_only_games(conn)?.into_iter().map(|(appid, (name, minutes))| KnownGame { appid, name, store_reports: minutes > 0 }));
    Ok(games)
}

struct Applied {
    summary: ImportSummary,
    undo: UndoEntry,
}

/// What an import wrote, kept so the undo can take it back.
#[derive(Default)]
struct Ledger {
    created: Vec<String>,
    written: Vec<String>,
    replaced: Vec<ImportedRow>,
}

/// The state an import reads from and adds to while it runs.
struct Run<'a> {
    uuid: &'a str,
    today: &'a str,
    had: HashSet<String>,
    created: HashSet<String>,
    added: Vec<(String, String)>,
    before_hours: HashMap<String, f64>,
    summary: ImportSummary,
    ledger: Ledger,
}

fn io_err(e: impl ToString) -> String {
    e.to_string()
}

/// The game a row is about, creating it when it is new. Returns its appid and whether a store reports its hours.
fn resolve_target(conn: &Connection, run: &mut Run, item: &PlannedRow) -> Result<(String, bool), String> {
    match &item.target {
        Target::Existing { appid, store_reports } => {
            run.summary.matched_existing += 1;
            Ok((appid.clone(), *store_reports))
        }
        Target::New => {
            let appid = crate::commands::resolve_or_create_appid(conn, &item.name, None)?;
            if !run.had.contains(&appid) && run.created.insert(appid.clone()) {
                run.ledger.created.push(appid.clone());
                run.added.push((appid.clone(), item.name.clone()));
            }
            run.summary.added_games += 1;
            Ok((appid, false))
        }
    }
}

/// Stores a row's hours as pre-Moth hours, unless the store already reports the game's.
fn write_hours(conn: &Connection, run: &mut Run, appid: &str, item: &PlannedRow, store_reports: bool) -> Result<(), String> {
    let Some(hours) = item.hours.filter(|h| *h > 0.0) else { return Ok(()) };
    if store_reports {
        run.summary.hours_kept_from_store += 1;
        return Ok(());
    }
    let row = |hours: f64| ImportedRow { appid: appid.to_string(), hours, source: "csv".into(), imported_at: run.today.into() };
    let old = run.before_hours.get(appid).map(|old| row(*old));
    imported_hours::upsert(conn, run.uuid, &row(hours)).map_err(io_err)?;
    run.ledger.replaced.extend(old);
    run.ledger.written.push(appid.to_string());
    run.summary.hours_imported += hours;
    Ok(())
}

/// Writes a plan: new games, pre-Moth hours (store-reported games keep the store's), and the
/// Finished / Dropped / Wishlist statuses a file carried.
fn apply_plan(conn: &Connection, plan: &ImportPlan, today: &str) -> Result<Applied, String> {
    let uuid = repo::current_user(conn).map_err(io_err)?;
    let mut run = Run {
        uuid: &uuid,
        today,
        had: repo::load_local_games(conn).map_err(io_err)?.into_keys().collect(),
        created: HashSet::new(),
        added: Vec::new(),
        before_hours: imported_hours::load_by_appid(conn, &uuid).map_err(io_err)?,
        summary: ImportSummary { kind: Some(ImportKind::Csv), duplicates: plan.duplicates, ..Default::default() },
        ledger: Ledger::default(),
    };
    let prefs_before = repo::load_prefs(conn, &uuid).map_err(io_err)?;
    let mut prefs = prefs_before.clone();
    let mut wished: HashSet<String> = prefs.wishlist.iter().cloned().collect();
    for item in &plan.items {
        let (appid, store_reports) = resolve_target(conn, &mut run, item)?;
        write_hours(conn, &mut run, &appid, item, store_reports)?;
        apply_status(&mut prefs, &mut wished, &appid, item.status, matches!(item.target, Target::New), today);
    }
    run.summary.hours_imported = moth_core::numeric::round(run.summary.hours_imported, 2);
    let before: Vec<(String, String)> = known_games(conn).map_err(io_err)?.into_iter().filter(|g| !run.created.contains(&g.appid)).map(|g| (g.appid, g.name)).collect();
    run.summary.maybe_same = moth_core::same_guess::guess_same(&run.added, &before);
    let undo = finish(conn, &uuid, (prefs_before, prefs), run.ledger)?;
    Ok(Applied { summary: run.summary, undo })
}

/// Saves the changed preferences and builds the one undo for the whole import.
fn finish(conn: &Connection, uuid: &str, (before, after): (crate::prefs::Prefs, crate::prefs::Prefs), ledger: Ledger) -> Result<UndoEntry, String> {
    let changed = serde_json::to_value(&before).ok() != serde_json::to_value(&after).ok();
    if changed {
        repo::save_prefs(conn, uuid, &after).map_err(io_err)?;
    }
    Ok(UndoEntry::Many(vec![
        UndoEntry::Import { session_ids: vec![], local_games: ledger.created },
        UndoEntry::ImportedHours { uuid: uuid.to_string(), written: ledger.written, before: ledger.replaced },
        UndoEntry::Prefs { uuid: uuid.to_string(), before: Box::new(before), after: Box::new(after) },
    ]))
}

/// A file's status only fills in what you haven't set: it never overrides a choice you made.
fn apply_status(prefs: &mut crate::prefs::Prefs, wished: &mut HashSet<String>, appid: &str, status: Option<ImportStatus>, is_new: bool, today: &str) {
    match status {
        Some(ImportStatus::Finished) => {
            if !prefs.completed.contains_key(appid) {
                prefs.completed.insert(appid.to_string(), today.to_string());
                if !prefs.finished_before_moth.iter().any(|a| a == appid) {
                    prefs.finished_before_moth.push(appid.to_string());
                }
            }
        }
        Some(ImportStatus::Dropped) => {
            prefs.dropped.entry(appid.to_string()).or_insert_with(|| today.to_string());
        }
        Some(ImportStatus::Aside) => {
            if !prefs.completed.contains_key(appid) && !prefs.dropped.contains_key(appid) {
                prefs.set_aside.entry(appid.to_string()).or_insert_with(|| today.to_string());
            }
        }
        Some(ImportStatus::Wishlist) if is_new && wished.insert(appid.to_string()) => prefs.wishlist.push(appid.to_string()),
        _ => {}
    }
}

/// A spreadsheet's rows as pre-Moth hours; shared by the file import and the legacy `import_csv`.
pub fn import_rows(conn: &mut Connection, rows: &[ImportRow], today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    import_rows_held(conn, rows, today).map(|(summary, undo, _)| (summary, undo))
}

/// As `import_rows`, also answering the rows held back because their name fits several games.
fn import_rows_held(conn: &mut Connection, rows: &[ImportRow], today: &str) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::SkippedRow>), String> {
    crate::db::write_msg(conn, |conn| {
        let known = known_games(conn).map_err(|e| e.to_string())?;
        let first = plan_import(rows, &known, &HashMap::new());
        let settled = crate::choice_csv::settled(conn, &first.held).map_err(io_err)?;
        let plan = if settled.is_empty() { first } else { plan_import(rows, &known, &settled) };
        crate::choice_csv::ask(conn, &plan.held).map_err(io_err)?;
        let held: Vec<_> = plan
            .held
            .iter()
            .map(|h| moth_core::data_io::SkippedRow { line: h.line as u32, name: h.row.name.clone(), reason: "This name fits more than one game you own, so its hours were not added. Answer the question, then import the file again.".into() })
            .collect();
        let applied = apply_plan(conn, &plan, today)?;
        Ok((ImportSummary { rows_read: rows.len() as u32, ..applied.summary }, applied.undo, held))
    })
}

/// An older Library file's `hours` already include what Moth recorded, so a game that has recorded
/// sessions keeps them and takes no hours from the file.
fn drop_hours_already_recorded(conn: &Connection, parsed: &mut moth_core::data_io::ParsedImport) -> Result<(), String> {
    let recorded: HashSet<String> = repo::load_sessions(conn).map_err(io_err)?.into_iter().map(|s| s.appid).collect();
    let mut by_name: HashMap<String, bool> = HashMap::new();
    for g in known_games(conn).map_err(io_err)? {
        *by_name.entry(moth_core::data_io::name_key(&g.name)).or_default() |= recorded.contains(&g.appid);
    }
    for row in parsed.rows.iter_mut().filter(|r| r.hours.is_some() && by_name.get(&moth_core::data_io::name_key(&r.name)).copied().unwrap_or(false)) {
        parsed.skipped.push(moth_core::data_io::SkippedRow {
            line: row.line as u32,
            name: row.name.clone(),
            reason: "This file's hours already include the time Moth recorded for this game, so they were not added again.".into(),
        });
        row.hours = None;
    }
    Ok(())
}

pub fn import_csv_text(conn: &mut Connection, text: &str, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    let mut parsed = read_import_table(text)?;
    if parsed.hours_are_totals {
        drop_hours_already_recorded(conn, &mut parsed)?;
    }
    let rows_read = (parsed.rows.len() + parsed.skipped.iter().filter(|s| s.reason.starts_with("No game name")).count()) as u32;
    let (summary, undo, held) = import_rows_held(conn, &parsed.rows, today)?;
    parsed.skipped.extend(held);
    Ok((ImportSummary { rows_read, skipped: backup::cap_skipped(parsed.skipped), ..summary }, undo))
}

pub fn import_text(conn: &mut Connection, kind: ImportKind, text: &str, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    match kind {
        ImportKind::Csv => import_csv_text(conn, text, today),
        ImportKind::Playnite => {
            let parsed = moth_core::playnite::parse(text)?;
            let rows_read = (parsed.rows.len() + parsed.skipped.len()) as u32;
            let (summary, undo, held) = import_rows_held(conn, &parsed.rows, today)?;
            let mut skipped = parsed.skipped;
            skipped.extend(held);
            Ok((ImportSummary { kind: Some(ImportKind::Playnite), rows_read, skipped: backup::cap_skipped(skipped), ..summary }, undo))
        }
        ImportKind::MothJson => {
            let doc = backup::parse(text).map_err(|e| e.to_string())?;
            crate::db::write_msg(conn, |conn| backup::restore(conn, &doc, today).map_err(|e| e.to_string()))
        }
    }
}

fn dialog_filter(kind: ImportKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        ImportKind::Csv => ("Spreadsheet (CSV)", &["csv", "txt"]),
        ImportKind::MothJson => ("Moth backup (JSON)", &["json"]),
        ImportKind::Playnite => ("Playnite export (JSON)", &["json"]),
    }
}

/// How long a restore waits for passes in flight to settle before it gives up with nothing changed.
const RESTORE_QUIET_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);

#[allow(dead_code)]
enum Quiet {
    Pause(crate::tasks::Pause),
    Work(crate::tasks::Work),
    Nothing,
}

/// A restore replaces the whole library, so background passes are parked and waited for first; a spreadsheet import only adds rows, so it registers as work and a delete or exit waits for it. Both refuse while a delete runs.
fn admit_import(tasks: Option<&crate::tasks::Tasks>, wiping: &crate::wiping::Wiping, kind: ImportKind) -> Result<Quiet, String> {
    wiping.check()?;
    match (kind, tasks) {
        (ImportKind::MothJson, Some(tasks)) => tasks.pause(crate::tasks::Scope::Passes, RESTORE_QUIET_WITHIN).map(Quiet::Pause).map_err(|s| moth_core::background::still_busy_message(&s.0, "the restore")),
        (ImportKind::Csv | ImportKind::Playnite, Some(tasks)) => tasks.enter("import").map(Quiet::Work).map_err(|refusal| match refusal {
            moth_core::background::Refusal::Wiping => wiping.check().err().unwrap_or_else(|| moth_core::background::Refusal::Wiping.message().to_string()),
            _ => "Moth is restoring or closing, so this import was not started.".to_string(),
        }),
        _ => Ok(Quiet::Nothing),
    }
}

fn fills_after_import(kind: ImportKind, result: &Result<(ImportSummary, UndoEntry), String>) -> bool {
    match kind {
        ImportKind::MothJson => true,
        ImportKind::Csv | ImportKind::Playnite => result.as_ref().is_ok_and(|(summary, _)| summary.added_games > 0),
    }
}

fn import_quietly(app: &AppHandle, kind: ImportKind, text: &str, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    let result = admit_import(crate::tasks::Tasks::of(app).as_ref(), &app.state::<crate::wiping::Wiping>(), kind).and_then(|quiet| {
        let mut conn = app.state::<AppState>().open()?;
        let result = import_text(&mut conn, kind, text, today);
        drop(conn);
        drop(quiet);
        result
    });
    if fills_after_import(kind, &result) {
        crate::covers::spawn_fill(app.clone());
    }
    result
}

/// Opens the native Open dialog, reads the chosen file and imports it. The whole import is one undo.
#[tauri::command]
pub async fn import_file(app: AppHandle, kind: ImportKind) -> IpcResult<ImportOutcome> {
    app.state::<crate::wiping::Wiping>().check()?;
    let (name, extensions) = dialog_filter(kind);
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || dialog_app.dialog().file().add_filter(name, extensions).blocking_pick_file()).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(ImportOutcome { imported: false, report: None, toast: None, undo: None });
    };
    let (read_app, read_from) = (app.clone(), picked.clone());
    let text = tauri::async_runtime::spawn_blocking(move || read_picked_text(&read_app, &read_from)).await.map_err(|e| e.to_string())??;
    let today = views::today().to_string();
    let work_app = app.clone();
    let text_for_covers = if kind == ImportKind::Playnite { text.clone() } else { String::new() };
    let (summary, undo) = tauri::async_runtime::spawn_blocking(move || import_quietly(&work_app, kind, &text, &today)).await.map_err(|e| format!("The import did not finish: {e}"))??;
    let file_name = provider_name(&app, &picked).unwrap_or_else(|| name_or_generic(&picked_label(&picked)));
    if kind == ImportKind::Playnite && summary.added_games > 0 {
        add_playnite_covers(&app, &picked, &text_for_covers);
    }
    let lang = app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default();
    let token = app.state::<UndoStore>().push(undo);
    let summary = ImportSummary { kind: Some(kind), file_name, ..summary };
    Ok(ImportOutcome { imported: true, report: Some(import_report(lang, &summary)), toast: Some(import_toast(lang, &summary)), undo: Some(token) })
}

/// A Playnite export on a PC names covers next to itself; a phone `content://` file has no folder to read.
fn add_playnite_covers(app: &AppHandle, picked: &FilePath, text: &str) {
    let FilePath::Path(file) = picked else { return };
    let Some(dir) = file.parent() else { return };
    let Ok(parsed) = moth_core::playnite::parse(text) else { return };
    if parsed.covers.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    let Ok(conn) = state.open() else { return };
    let Ok(known) = known_games(&conn) else { return };
    if crate::playnite_covers::apply(&state.data_dir.join("art"), dir, &known, &parsed.covers) > 0 {
        let _ = tauri::Emitter::emit(app, crate::events::COVERS_CHANGED, ());
    }
}

fn store_status_label(c: &views::GameCard) -> String {
    use moth_core::status::{derive, StatusFlags};
    derive(StatusFlags { wishlist: c.ownership == "wishlist", dropped: c.dropped, finished: c.completed_at.is_some(), endless: c.endless, set_aside: c.set_aside, started: c.started }).label().to_string()
}

fn sessions_text<Tz: chrono::TimeZone>(conn: &Connection, tz: &Tz) -> Result<(String, usize)> {
    let names: std::collections::HashMap<String, String> = backup::all_games(conn)?.into_iter().map(|g| (g.appid, g.name)).collect();
    let rows: Vec<SessionCsvRow> = repo::load_sessions(conn)?
        .into_iter()
        .map(|s| {
            let store = moth_core::stores::store_of(&s.appid);
            SessionCsvRow {
                game: names.get(&s.appid).cloned().unwrap_or_else(|| s.appid.clone()),
                store: store.to_string(),
                device: s.device.unwrap_or_else(|| moth_core::devices::store_default_device(store).to_string()),
                minutes: s.minutes.unwrap_or(0.0),
                start: s.start,
            }
        })
        .collect();
    Ok((sessions_csv(&rows, tz), rows.len()))
}

fn library_text(conn: &Connection, data_dir: &Path) -> Result<(String, usize)> {
    let user = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &user)?;
    let sessions = repo::load_sessions(conn)?;
    let steam_id = repo::linked_steam_id(conn)?;
    let cards = views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, &prefs)?;
    let mut recorded: HashMap<&str, f64> = HashMap::new();
    for s in &sessions {
        *recorded.entry(s.appid.as_str()).or_default() += s.minutes.unwrap_or(0.0) / 60.0;
    }
    let rows: Vec<LibraryCsvRow> = cards
        .iter()
        .map(|c| LibraryCsvRow {
            name: c.name.clone(),
            status: store_status_label(c),
            hours: c.played_hours,
            recorded_hours: recorded.get(c.appid.as_str()).copied().unwrap_or(0.0),
            adjusted_hours: c.hour_fix,
            store: moth_core::stores::store_of(&c.appid).to_string(),
            estimate_hours: c.target_hours,
        })
        .collect();
    Ok((library_csv(&rows), rows.len()))
}

/// The text of an export and how many rows it holds.
pub fn build_export(conn: &Connection, data_dir: &Path, kind: ExportKind, now: &str) -> Result<(String, usize)> {
    match kind {
        ExportKind::Backup => {
            let doc = backup::build(conn, now)?;
            let rows = doc.sessions.len();
            Ok((backup::to_json(&doc)?, rows))
        }
        ExportKind::Sessions => sessions_text(conn, &views::local_tz()),
        ExportKind::Library => library_text(conn, data_dir),
    }
}

/// Opens the native Save dialog and writes the export there.
#[tauri::command]
pub async fn export_file(app: AppHandle, kind: ExportKind) -> IpcResult<ExportOutcome> {
    let now = chrono::Local::now();
    let (build_app, stamp) = (app.clone(), now.to_rfc3339());
    let (text, rows) = tauri::async_runtime::spawn_blocking(move || {
        let state = build_app.state::<AppState>();
        let conn = state.open()?;
        build_export(&conn, &state.data_dir, kind, &stamp).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    if text.len() > MAX_EXPORT_BYTES {
        return Err(format!("That export is over {} MB, more than Moth can read back in, so it was not saved.", MAX_IMPORT_BYTES / (1024 * 1024)).into());
    }
    let name = kind.file_name(&now.format("%Y-%m-%d").to_string());
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || dialog_app.dialog().file().set_file_name(name).add_filter(kind.filter_name(), &[kind.extension()]).blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(ExportOutcome { saved: false, path: None, rows: 0, bytes: 0, toast: None });
    };
    let shown = picked_label_for(&app, &picked);
    let bytes = text.len() as u32;
    let write_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || write_picked(&write_app, picked, text.as_bytes())).await.map_err(|e| e.to_string())??;
    Ok(ExportOutcome { saved: true, toast: Some(export_toast(app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), kind, rows as u32, &shown)), path: Some(shown), rows: rows as u32, bytes })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_finished_status_in_a_file_is_finished_before_moth_and_never_overrides_a_set_date() {
        use super::*;
        let mut prefs = crate::prefs::Prefs::default();
        let mut wished = HashSet::new();
        apply_status(&mut prefs, &mut wished, "1", Some(ImportStatus::Finished), false, "2026-10-29");
        assert_eq!((prefs.completed["1"].as_str(), prefs.finished_before_moth.clone()), ("2026-10-29", vec!["1".to_string()]));
        prefs.completed.insert("2".into(), "2026-01-01".into());
        apply_status(&mut prefs, &mut wished, "2", Some(ImportStatus::Finished), false, "2026-10-29");
        assert_eq!(prefs.completed["2"], "2026-01-01");
        assert!(!prefs.finished_before_moth.contains(&"2".to_string()));
    }

    #[test]
    fn only_a_restore_or_a_csv_import_that_added_games_asks_for_a_fill() {
        use super::*;
        let done = |added| Ok((ImportSummary { added_games: added, ..Default::default() }, UndoEntry::Many(vec![])));
        let failed = || Err("no".to_string());
        assert!(fills_after_import(ImportKind::MothJson, &done(0)));
        assert!(fills_after_import(ImportKind::MothJson, &failed()));
        assert!(fills_after_import(ImportKind::Csv, &done(2)));
        assert!(!fills_after_import(ImportKind::Csv, &done(0)));
        assert!(!fills_after_import(ImportKind::Csv, &failed()));
    }

    #[test]
    fn an_import_asks_for_a_cover_fill_only_after_its_quiet_period_ends() {
        let src = include_str!("data_io.rs");
        let body = crate::test_support::body_of(src, "fn import_quietly(");
        let (dropped, spawned) = (body.find("drop(quiet)").expect("quiet pause not dropped"), body.find("spawn_fill(").expect("restore must spawn a cover fill"));
        assert!(dropped < spawned, "the fill is spawned after the pause is dropped");
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn replacing_a_file_keeps_its_mode_writes_through_a_symlink_and_never_follows_a_planted_temp_name() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("moth-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();

        let plain = dir.join("export.json");
        std::fs::write(&plain, "old").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o640)).unwrap();
        super::replace_file(&plain, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "new");
        assert_eq!(std::fs::metadata(&plain).unwrap().permissions().mode() & 0o777, 0o640);

        let real = dir.join("real").join("data.json");
        std::fs::write(&real, "old").unwrap();
        let link = dir.join("link.json");
        symlink(&real, &link).unwrap();
        super::replace_file(&link, b"through").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "through");

        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "keep").unwrap();
        symlink(&victim, dir.join(".export.json.moth-tmp")).unwrap();
        std::fs::write(dir.join(".export.json.abc.moth-tmp"), "stale").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        let stale = std::fs::OpenOptions::new().write(true).open(dir.join(".export.json.abc.moth-tmp")).unwrap();
        stale.set_modified(old).unwrap();
        super::replace_file(&plain, b"third").unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "third");
        let leftovers = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".moth-tmp")).count();
        assert_eq!(leftovers, 1, "only the fresh planted symlink survives; the stale temp is swept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn a_new_export_is_shared_mode_an_owner_only_old_file_stays_owner_only_and_a_fresh_temp_survives() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("moth-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fresh = dir.join("new.json");
        super::replace_file(&fresh, b"x").unwrap();
        assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o644);
        let private = dir.join("private.json");
        std::fs::write(&private, "old").unwrap();
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
        let live = dir.join(".private.json.live.moth-tmp");
        std::fs::write(&live, "in progress").unwrap();
        super::replace_file(&private, b"new").unwrap();
        assert_eq!(std::fs::metadata(&private).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "in progress");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_longer_regular_file_after_a_failed_truncate_is_an_old_tail() {
        assert!(super::old_tail_left(Some((true, 10)), 5));
        assert!(!super::old_tail_left(Some((true, 5)), 5));
        assert!(!super::old_tail_left(Some((false, 10)), 5));
        assert!(!super::old_tail_left(None, 5));
    }

    use super::*;

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn a_failed_export_write_leaves_the_old_file_and_a_good_one_replaces_it() {
        let dir = std::env::temp_dir().join(format!("moth-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("out.csv");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("inside"), "old contents").unwrap();
        assert!(replace_file(&target, b"new").is_err());
        assert_eq!(std::fs::read_to_string(target.join("inside")).unwrap(), "old contents");
        let temps = |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".moth-tmp")).count();
        assert_eq!(temps(&dir), 0, "a failed save removes its temp file");
        std::fs::remove_dir_all(&target).unwrap();
        std::fs::write(&target, "old contents").unwrap();
        replace_file(&target, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(temps(&dir), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_spreadsheet_import_registers_as_work_and_is_refused_while_the_background_is_paused() {
        let tasks = crate::tasks::Tasks::new(crate::wiping::Wiping::default());
        let wiping = crate::wiping::Wiping::default();
        let work = admit_import(Some(&tasks), &wiping, ImportKind::Csv).unwrap();
        assert_eq!(tasks.running(), vec!["import"]);
        drop(work);
        assert!(tasks.running().is_empty());
        let _pause = tasks.pause(crate::tasks::Scope::Passes, std::time::Duration::from_secs(1)).unwrap();
        assert!(admit_import(Some(&tasks), &wiping, ImportKind::Csv).is_err());
    }

    #[test]
    fn a_long_skipped_list_is_cut_to_the_conflict_cap() {
        let rows: Vec<_> = (0..45).map(|i| moth_core::data_io::SkippedRow { line: i, name: String::new(), reason: "x".into() }).collect();
        assert_eq!(backup::cap_skipped(rows).len(), 20);
    }

    fn db() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn today() -> &'static str {
        "2026-10-14"
    }

    fn played(conn: &Connection) -> std::collections::HashMap<String, f64> {
        let user = repo::current_user(conn).unwrap();
        let prefs = repo::load_prefs(conn, &user).unwrap();
        let tmp = std::env::temp_dir().join(format!("moth-dataio-played-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let sessions = repo::load_sessions(conn).unwrap();
        let cards = views::compute_games(conn, &tmp, None, &sessions, &prefs).unwrap();
        std::fs::remove_dir_all(&tmp).ok();
        cards.into_iter().map(|c| (c.appid, c.played_hours)).collect()
    }

    #[test]
    fn csv_hours_become_pre_moth_hours_not_sessions_and_count_in_totals() {
        let mut conn = db();
        let csv = "Title,Hours,Status\nCeleste,12.5,Completed\nHades,3,Dropped\nWish,,Wishlist\n,4,\n";
        let (s, _) = import_csv_text(&mut conn, csv, today()).unwrap();
        assert_eq!((s.added_games, s.matched_existing, s.hours_imported, s.rows_read), (3, 0, 15.5, 4));
        assert_eq!(s.skipped.len(), 1);
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        let totals = played(&conn);
        assert_eq!((totals["local:celeste"], totals["local:hades"]), (12.5, 3.0));
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:celeste") && prefs.dropped.contains_key("local:hades") && prefs.wishlist == vec!["local:wish"]);
    }

    #[test]
    fn a_name_that_fits_two_local_games_is_held_asked_about_and_added_after_the_answer() {
        let mut conn = db();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Hades'), ('local:b', 'HADES')", []).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nHades,4\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games, s.hours_imported, s.skipped.len()), (0, 0, 0.0, 1));
        assert_eq!(crate::choice_questions::pending(&conn).unwrap().items.len(), 1);
        let answered = crate::choice_questions::answer(&conn, "csv_match:hades", "local:b", None).unwrap();
        crate::choice_apply::apply(&conn, &answered).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nHades,4\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.hours_imported), (1, 4.0));
        assert_eq!(played(&conn)["local:b"], 4.0);
        assert!(crate::choice_questions::pending(&conn).unwrap().items.is_empty());
    }

    #[test]
    fn a_reimport_replaces_the_number_instead_of_adding_it() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,5\n", today()).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nceleste,8\n", today()).unwrap();
        assert_eq!((s.added_games, s.matched_existing), (0, 1));
        assert_eq!(played(&conn)["local:celeste"], 8.0);
    }

    #[test]
    fn only_the_current_store_accounts_games_are_matched() {
        let mut conn = db();
        let mut owned = std::collections::HashMap::new();
        owned.insert("570".to_string(), repo::OwnedGame { name: "Dota 2".into(), playtime_minutes: 600, installed: None });
        repo::replace_owned_games(&conn, "76561198999999999", &owned).unwrap();
        repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) SELECT uuid, 'steam', '76561198000000000' FROM profiles", []).unwrap();
        let names: Vec<String> = known_games(&conn).unwrap().into_iter().map(|g| g.name).collect();
        assert!(!names.contains(&"Dota 2".to_string()), "{names:?}");
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nDota 2,200\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games), (0, 1));
    }

    #[test]
    fn a_csv_row_matches_a_game_from_a_connected_itch_or_xbox_account() {
        let mut conn = db();
        for (account, appid, name, minutes) in [("itch:4242", "itch:1", "Celeste Classic", 0), ("xbox:2533", "xbox:1001", "Halo Infinite", 600), ("itch:other", "itch:2", "Unlinked Game", 0)] {
            let games = [(appid.to_string(), repo::OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None })].into();
            repo::replace_owned_games(&conn, account, &games).unwrap();
        }
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Itch, "4242").unwrap();
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        let known: Vec<(String, bool)> = known_games(&conn).unwrap().into_iter().map(|g| (g.appid, g.store_reports)).collect();
        assert!(known.contains(&("itch:1".to_string(), false)) && known.contains(&("xbox:1001".to_string(), true)), "{known:?}");
        assert!(!known.iter().any(|(a, _)| a == "itch:2"));
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nHalo Infinite,200\nCeleste Classic,3\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games, s.hours_kept_from_store), (2, 0, 1));
    }

    #[test]
    fn a_gog_or_epic_only_library_is_known_to_the_import() {
        let conn = db();
        let games = [("gog:1".to_string(), repo::OwnedGame { name: "Witcher".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, repo::CLOUD_BUCKET, &games).unwrap();
        let known: Vec<String> = known_games(&conn).unwrap().into_iter().map(|g| g.appid).collect();
        assert!(known.contains(&"gog:1".to_string()), "{known:?}");
    }

    #[test]
    fn store_hours_win_over_imported_hours_for_a_reported_game() {
        let mut conn = db();
        let mut owned = std::collections::HashMap::new();
        owned.insert("570".to_string(), repo::OwnedGame { name: "Dota 2".into(), playtime_minutes: 600, installed: None });
        owned.insert("620".to_string(), repo::OwnedGame { name: "Portal 2".into(), playtime_minutes: 0, installed: None });
        repo::replace_owned_games(&conn, "76561198000000000", &owned).unwrap();
        repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) SELECT uuid, 'steam', '76561198000000000' FROM profiles", []).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nDota 2,200\nPortal 2,7\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.hours_kept_from_store, s.hours_imported), (2, 1, 7.0));
        let totals = {
            let user = repo::current_user(&conn).unwrap();
            let prefs = repo::load_prefs(&conn, &user).unwrap();
            let dir = std::env::temp_dir().join(format!("moth-dataio-store-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let cards = views::compute_games(&conn, &dir, Some("76561198000000000"), &[], &prefs).unwrap();
            std::fs::remove_dir_all(&dir).ok();
            cards.into_iter().map(|c| (c.appid, c.played_hours)).collect::<std::collections::HashMap<_, _>>()
        };
        assert_eq!((totals["570"], totals["620"]), (10.0, 7.0));
    }

    #[test]
    fn undo_removes_the_whole_csv_import() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,5\n", today()).unwrap();
        let (_, undo) = import_csv_text(&mut conn, "Name,Hours,Status\nCeleste,9,Completed\nHades,3,\n", today()).unwrap();
        crate::undo::apply(&mut conn, undo).unwrap();
        let totals = played(&conn);
        assert_eq!(totals.len(), 1);
        assert_eq!(totals["local:celeste"], 5.0);
        let user = repo::current_user(&conn).unwrap();
        assert!(repo::load_prefs(&conn, &user).unwrap().completed.is_empty());
    }

    #[test]
    fn a_playnite_export_adds_games_hours_and_statuses_and_undoes_as_one() {
        let mut conn = db();
        let text = r#"[{"Name":"Hades","Playtime":7200,"CompletionStatus":"Completed"},{"Name":"Tunic","Playtime":3600,"CompletionStatus":"On Hold"}]"#;
        let (summary, undo) = import_text(&mut conn, ImportKind::Playnite, text, today()).unwrap();
        assert_eq!((summary.kind, summary.added_games, summary.hours_imported), (Some(ImportKind::Playnite), 2, 3.0));
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:hades"));
        assert!(prefs.set_aside.contains_key("local:tunic"));
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(played(&conn).is_empty());
        assert!(repo::load_prefs(&conn, &user).unwrap().set_aside.is_empty());
    }

    #[test]
    fn a_close_name_is_added_as_its_own_game_and_listed_as_maybe_the_same() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nThe Witcher 3: Wild Hunt,5\n", today()).unwrap();
        let text = r#"[{"Name":"Witcher 3 Wild Hunt GOTY Edition","Playtime":3600},{"Name":"Tunic"}]"#;
        let (summary, _) = import_text(&mut conn, ImportKind::Playnite, text, today()).unwrap();
        assert_eq!(summary.added_games, 2);
        let pairs: Vec<_> = summary.maybe_same.iter().map(|p| (p.new_appid.as_str(), p.existing_appid.as_str())).collect();
        assert_eq!(pairs, [("local:witcher-3-wild-hunt-goty-edition", "local:the-witcher-3-wild-hunt")]);
    }

    #[test]
    fn a_bad_file_is_a_readable_error() {
        let mut conn = db();
        assert!(import_csv_text(&mut conn, "Foo,Bar\n1,2\n", today()).err().unwrap().contains("Name, Title or Game"));
        assert!(import_text(&mut conn, ImportKind::MothJson, "{}", today()).err().unwrap().contains("not a Moth backup"));
    }

    #[test]
    fn the_reader_stops_one_byte_past_the_cap() {
        use std::io::Read;
        let over = std::io::repeat(b'a');
        assert!(read_text_capped_from(over).unwrap_err().contains("up to 64 MB"));
        let exactly = std::io::repeat(b'a').take(MAX_IMPORT_BYTES);
        assert_eq!(read_text_capped_from(exactly).unwrap().len() as u64, MAX_IMPORT_BYTES);
        assert_eq!(read_text_capped_from(&b"Name\nA\n"[..]).unwrap(), "Name\nA\n");
    }

    #[test]
    fn a_reader_that_fails_is_a_readable_error() {
        struct Broken;
        impl std::io::Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("gone"))
            }
        }
        assert_eq!(read_text_capped_from(Broken).unwrap_err(), "That file could not be read.");
    }

    #[test]
    fn a_pc_path_is_shown_in_full_and_a_content_uri_by_name() {
        assert_eq!(picked_label(&FilePath::Path("/home/me/a.csv".into())), "/home/me/a.csv");
        let uri = FilePath::Url("content://com.android.externalstorage.documents/document/primary%3ADownload%2Fa.csv".parse().unwrap());
        assert_eq!(picked_label(&uri), "a.csv");
    }

    #[test]
    fn exports_have_the_documented_shape_and_guard_formulas() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\n=EVIL(),4\n", today()).unwrap();
        repo::insert_local_game(&conn, "local:ok", "Ok, Game").unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:ok", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T21:30:00+02:00", minutes: 90.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-dataio-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (sessions, n) = sessions_text(&conn, &chrono::FixedOffset::east_opt(2 * 3600).unwrap()).unwrap();
        assert_eq!(n, 1);
        assert_eq!(sessions, "date,start,utc_offset,game,store,device,hours\n2026-08-01,20:00:00,+02:00,\"Ok, Game\",Local,PC,1.50\n");
        assert_eq!(build_export(&conn, &dir, ExportKind::Sessions, "t").unwrap().1, 1);
        let (library, n) = build_export(&conn, &dir, ExportKind::Library, "t").unwrap();
        assert_eq!(n, 2);
        assert!(library.starts_with("name,status,hours,hours_recorded,hours_before_moth,store,estimate_hours\n"));
        assert!(library.contains("'=EVIL(),Playing,4.00,0.00,4.00,Local,"), "{library}");
        let (json, _) = build_export(&conn, &dir, ExportKind::Backup, "t").unwrap();
        assert!(backup::parse(&json).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn export_library(conn: &Connection) -> String {
        let dir = std::env::temp_dir().join(format!("moth-dataio-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = build_export(conn, &dir, ExportKind::Library, "t").unwrap().0;
        std::fs::remove_dir_all(&dir).ok();
        text
    }

    #[test]
    fn a_gog_or_epic_only_library_is_in_the_export() {
        let conn = db();
        let games = [("gog:1".to_string(), repo::OwnedGame { name: "Witcher".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, repo::CLOUD_BUCKET, &games).unwrap();
        assert!(export_library(&conn).contains("Witcher"));
    }

    #[test]
    fn exporting_a_library_and_importing_it_again_changes_no_total() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\nHades,6\n", today()).unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:celeste", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T22:00:00+02:00", minutes: 120.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let before = played(&conn);
        assert_eq!((before["local:celeste"], before["local:hades"]), (6.0, 6.0));
        let file = export_library(&conn);
        assert!(file.contains("Celeste,Playing,6.00,2.00,4.00,Local,"), "{file}");
        import_csv_text(&mut conn, &file, today()).unwrap();
        assert_eq!(played(&conn), before);
        import_csv_text(&mut conn, &file, today()).unwrap();
        assert_eq!(played(&conn), before);
    }

    #[test]
    fn an_older_library_file_adds_no_hours_to_a_game_with_recorded_sessions() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\nHades,6\n", today()).unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:celeste", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T22:00:00+02:00", minutes: 120.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let before = played(&conn);
        let old = "name,status,hours,store,estimate_hours\nCeleste,Playing,6.00,Local,\nHades,Playing,6.00,Local,\n";
        let (summary, _) = import_csv_text(&mut conn, old, today()).unwrap();
        assert_eq!(played(&conn), before, "Celeste kept its 4h + 2h, Hades its 6h");
        assert_eq!(summary.skipped.len(), 1);
        assert_eq!(summary.skipped[0].name, "Celeste");
    }

    #[test]
    fn a_sessions_export_is_refused_by_the_importer() {
        let mut conn = db();
        let err = import_csv_text(&mut conn, "date,start,utc_offset,game,store,device,hours\n2026-08-01,20:00:00,+02:00,Hades,Steam,PC,1.50\n", today()).err().unwrap();
        assert!(err.contains("Sessions"), "{err}");
    }

    #[test]
    fn no_export_holds_a_store_secret() {
        let root = std::env::temp_dir().join(format!("moth-dataio-secrets-{}", std::process::id()));
        let data = root.join("files").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let secrets = ["SECRETSTEAMKEY0123456789ABCDEF12", "gog-refresh-token-xyz", "epic-access-token-abc", "ITCHSECRETKEY0123456789abcdefgh", "xbl-secret-0123456789-abcdefghijkl"];
        std::fs::write(root.join("files").join("config.json"), format!(r#"{{"steam_api_key":"{}","steam_id":"76561198000000000"}}"#, secrets[0])).unwrap();
        crate::secrets::save(&crate::steam_setup::key_path(&data), secrets[0].as_bytes()).unwrap();
        std::fs::write(data.join("gog_auth.json"), format!(r#"{{"refresh_token":"{}"}}"#, secrets[1])).unwrap();
        std::fs::write(data.join("epic_auth.json"), format!(r#"{{"access_token":"{}"}}"#, secrets[2])).unwrap();
        for (store, secret, id) in [("itch", secrets[3], "4242"), ("xbox", secrets[4], "2533")] {
            std::fs::write(data.join(format!("{store}_auth.json")), format!(r#"{{"api_key":"{secret}","user_id":"{id}","username":"name"}}"#)).unwrap();
        }
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\n", today()).unwrap();
        for (store, id) in [(moth_core::stores::Store::Itch, "4242"), (moth_core::stores::Store::Xbox, "2533")] {
            crate::key_connector::link_account(&conn, store, id).unwrap();
            let games = [(store.appid("1"), repo::OwnedGame { name: format!("{} Game", store.name()), playtime_minutes: 60, installed: None })].into();
            repo::replace_owned_games(&conn, &moth_core::api_key::bucket(store, id), &games).unwrap();
        }
        for kind in [ExportKind::Backup, ExportKind::Sessions, ExportKind::Library] {
            let (text, _) = build_export(&conn, &data, kind, "t").unwrap();
            for secret in secrets {
                assert!(!text.contains(secret), "{kind:?} leaked a secret");
            }
        }
        let (backup_json, _) = build_export(&conn, &data, ExportKind::Backup, "t").unwrap();
        assert!(backup_json.contains("Xbox Game") && backup_json.contains("itch:1"), "the connector's games are in the backup, its key is not");
        std::fs::remove_dir_all(&root).ok();
    }
}
