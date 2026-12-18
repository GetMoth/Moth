//! Gathers what a problem report is made of and runs its commands (A76, A77a). The rules (what is
//! scrubbed, the shape, the limits) live in `moth_core::report_bundle`; this module only reads the
//! install and the log files, and hands the pure code plain data. See src-tauri/README.md
//! "Error catalog and reports".

use crate::ipc::IpcResult;
use std::collections::BTreeMap;
use std::path::Path;

use moth_core::error_catalog::{CatalogKind, SendOutcome, SendResult};
use moth_core::problem_list::{self, ProblemsView, RepairBanner};
use moth_core::problem_report::{self as pr, HealthSnapshot, ProblemRecord};
use moth_core::report_bundle::{self as rb, BundleInput, ReportBundle, StateInput, Trigger};
use moth_core::report_preview::{self as rp, ReportPreview, SentPreview};
use rusqlite::Connection;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;

const LOG_FILE_LINES: usize = 400;
const COUNTED_TABLES: [&str; 8] = ["owned_games", "local_games", "sessions", "event_log", "shelves", "store_deltas", "settings_toggles", "prefs_hidden"];

fn day() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn count(conn: &Connection, table: &str) -> Option<u64> {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).ok().map(|n| n as u64)
}

pub(crate) fn event_log_heads(conn: &Connection) -> Vec<(String, u64)> {
    conn.prepare("SELECT device, max(seq) FROM event_log GROUP BY device")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?.collect::<rusqlite::Result<Vec<_>>>())
        .unwrap_or_default()
}

pub(crate) fn state_input(state: &AppState, conn: &Connection) -> StateInput {
    let row_counts: BTreeMap<String, u64> = COUNTED_TABLES.iter().filter_map(|t| count(conn, t).map(|n| (t.to_string(), n))).collect();
    let mut transports = vec![];
    if crate::device_sync::chosen_folder(conn).ok().flatten().is_some() {
        transports.push("folder".to_string());
    }
    if crate::drive_sync::connected(&state.data_dir) {
        transports.push("drive".to_string());
    }
    if crate::lan_sync::listening(conn).unwrap_or(false) || !crate::lan_sync::peers(conn).unwrap_or_default().is_empty() {
        transports.push("lan".to_string());
    }
    let key_fingerprint = secrets_fingerprint(&state.data_dir);
    let heads = event_log_heads(conn);
    StateInput {
        db_schema_version: Some(crate::schema::VERSION as u32),
        row_counts,
        sync_transports: transports,
        key_fingerprint,
        event_log_heads: heads,
        own_device: crate::session_events::device_id(conn).ok().map(|d| d.as_str().to_string()),
        needs_repair: crate::needs_repair::is_set(conn),
        failing_migration_step: crate::reports::state::failing_step(),
    }
}

pub(crate) fn secrets_fingerprint(data_dir: &Path) -> Option<String> {
    let path = crate::device_sync::key_path(data_dir);
    let bytes = crate::secrets::load(&path).ok().flatten()?;
    let text = String::from_utf8(bytes).ok()?;
    moth_core::events::chunk::SyncKey::from_code(text.trim()).ok().map(|k| k.fingerprint())
}

/// The newest lines of the app log (the current file and, if it is short, the one before it).
pub(crate) fn log_lines(logs_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(logs_dir) else { return vec![] };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("moth") && e.file_name().to_string_lossy().ends_with(".log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let mut lines: Vec<String> = vec![];
    for (_, path) in files.iter().rev().take(2) {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut mine: Vec<String> = text.lines().map(String::from).collect();
        mine.extend(lines);
        lines = mine;
        if lines.len() >= LOG_FILE_LINES {
            break;
        }
    }
    let skip = lines.len().saturating_sub(LOG_FILE_LINES);
    lines.split_off(skip)
}

pub(crate) fn trigger_for(state: &AppState, problem: Option<&str>, conn: &Connection) -> Trigger {
    let dir = crate::problems::logs_dir_for(&state.repo_root);
    if problem == Some("crash") {
        return Trigger::Crash { panic: crate::problems::pending().and_then(|c| c.panic) };
    }
    if let Some(id) = problem {
        if let Some(r) = crate::problems::recent(&dir).into_iter().find(|r| pr::signature(r.kind, &r.message) == id) {
            return trigger_of(&r);
        }
    }
    if crate::needs_repair::is_set(conn) {
        return Trigger::Catalog { kind: CatalogKind::SyncPausedForRepair, step: crate::reports::state::failing_step() };
    }
    Trigger::Manual
}

pub(crate) fn trigger_of(r: &ProblemRecord) -> Trigger {
    match r.catalog {
        Some(kind) => Trigger::Catalog { kind, step: None },
        None => Trigger::Problem { kind: r.kind, message: r.message.clone() },
    }
}

pub(crate) fn bundle_for(state: &AppState, trigger: Trigger, note: Option<String>) -> Result<ReportBundle, String> {
    let conn = state.open()?;
    let dir = crate::problems::logs_dir_for(&state.repo_root);
    let lines = log_lines(&dir);
    let input = BundleInput {
        trigger,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        sync_trace: moth_core::diag_log::sync_trace(&lines),
        log_lines: lines,
        state: state_input(state, &conn),
        note,
    };
    Ok(rb::build(&input, &crate::problems::scrub_context(state)))
}

fn bundle_from_request(state: &AppState, note: Option<String>, problem: Option<String>) -> Result<ReportBundle, String> {
    let conn = state.open()?;
    let trigger = trigger_for(state, problem.as_deref(), &conn);
    bundle_for(state, trigger, note)
}

#[tauri::command(async)]
pub fn get_repair_banner(state: State<AppState>) -> IpcResult<Option<RepairBanner>> {
    let conn = state.open_read()?;
    Ok(crate::needs_repair::is_set(&conn).then(|| problem_list::repair_banner(crate::repo::language(&conn))))
}

#[tauri::command(async)]
pub fn get_problems_view(state: State<AppState>) -> ProblemsView {
    if state.open_read().is_ok_and(|conn| !crate::needs_repair::is_set(&conn)) {
        crate::problems::mark_fixed(CatalogKind::SyncPausedForRepair, None);
    }
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let since = (chrono::Utc::now() - chrono::Duration::days(30)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let dir = crate::problems::logs_dir_for(&state.repo_root);
    problem_list::problems_view(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), &crate::problems::recent(&dir), &since, &now)
}

#[tauri::command(async)]
pub fn build_report_preview(state: State<AppState>, note: Option<String>, problem: Option<String>) -> IpcResult<ReportPreview> {
    Ok(rp::preview(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), &bundle_from_request(&state, note, problem)?))
}

async fn save_text(app: &AppHandle, text: String) -> IpcResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let dialog = app.dialog().file().set_file_name(rp::file_name(&day())).add_filter("Text", &["txt"]);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else { return Ok(None) };
    let shown = crate::data_io::picked_label_for(app, &picked);
    crate::data_io::write_picked(app, picked, text.as_bytes())?;
    Ok(Some(pr::saved_toast(crate::steam_login_window::app_lang(app), &shown)))
}

/// The bundle the last send could not deliver, with the note and problem it was built for, kept in
/// memory for `UNSENT_FOR`: "Save to file" after a failed send writes that same scrubbed bundle, not
/// one gathered again (which could hold later log lines than the one that was going to be sent).
struct Unsent {
    note: Option<String>,
    problem: Option<String>,
    bundle: ReportBundle,
    at: std::time::Instant,
}

static UNSENT: std::sync::Mutex<Option<Unsent>> = std::sync::Mutex::new(None);
const UNSENT_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);

fn unsent() -> std::sync::MutexGuard<'static, Option<Unsent>> {
    UNSENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// After a send: a failed one keeps its bundle for saving, a delivered one clears it.
fn note_send(note: &Option<String>, problem: &Option<String>, bundle: &ReportBundle, sent: bool) {
    *unsent() = (!sent).then(|| Unsent { note: note.clone(), problem: problem.clone(), bundle: bundle.clone(), at: std::time::Instant::now() });
}

/// What "Save to file" writes: the bundle a send just failed with for this same note and problem, else
/// a newly gathered one.
fn bundle_to_save(note: Option<String>, problem: Option<String>, gather: impl FnOnce(Option<String>, Option<String>) -> Result<ReportBundle, String>) -> Result<ReportBundle, String> {
    let kept = unsent().as_ref().filter(|u| u.note == note && u.problem == problem && u.at.elapsed() < UNSENT_FOR).map(|u| u.bundle.clone());
    match kept {
        Some(bundle) => Ok(bundle),
        None => gather(note, problem),
    }
}

#[tauri::command]
pub async fn save_report_to_file(app: AppHandle, note: Option<String>, problem: Option<String>) -> IpcResult<Option<String>> {
    let state = app.state::<AppState>();
    let bundle = bundle_to_save(note, problem, |n, p| bundle_from_request(&state, n, p))?;
    save_text(&app, rp::text(&bundle)).await
}

#[tauri::command]
pub async fn send_report(app: AppHandle, note: Option<String>, problem: Option<String>) -> IpcResult<SendOutcome> {
    let lang = crate::steam_login_window::app_lang(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let bundle = bundle_from_request(&state, note.clone(), problem.clone())?;
        let outcome = crate::reports::seam::post(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), &rb::to_json(&bundle));
        note_send(&note, &problem, &bundle, outcome.result == SendResult::Sent);
        if outcome.result == SendResult::Sent {
            crate::reports::auto::remember_sent(&state, &bundle, false, &outcome);
        }
        Ok(outcome)
    })
    .await
    .map_err(|e| crate::ipc::IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(lang, "The report did not finish."), e.to_string()))?
}

#[tauri::command(async)]
pub fn get_sent_report_preview(state: State<AppState>, id: String) -> IpcResult<SentPreview> {
    let (entry, bundle) = crate::reports::auto::sent_report(&state, &id).ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "That report is no longer on this device."))?;
    Ok(rp::sent_preview(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), &entry, &bundle, crate::reports::auto::local_offset_minutes()))
}

#[tauri::command]
pub async fn save_sent_report_to_file(app: AppHandle, id: String) -> IpcResult<Option<String>> {
    let state = app.state::<AppState>();
    let (_, bundle) = crate::reports::auto::sent_report(&state, &id).ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "That report is no longer on this device."))?;
    save_text(&app, rp::text(&bundle)).await
}

#[tauri::command(async)]
pub fn open_report_issue(state: State<AppState>, problem: Option<String>) -> IpcResult<()> {
    let bundle = bundle_from_request(&state, None, problem)?;
    let health = HealthSnapshot { version: bundle.app_version.clone(), os: bundle.os.clone(), ..Default::default() };
    let title: String = bundle.summary.chars().take(70).collect();
    let (url, _) = pr::bug_url(&title, &bundle.summary, None, &health);
    Ok(crate::outer_env::open_url(&url)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-gather-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn bundle(line: &str) -> ReportBundle {
        let input = BundleInput { trigger: Trigger::Manual, app_version: "1".into(), os: "linux".into(), log_lines: vec![line.to_string()], state: StateInput::default(), sync_trace: vec![], note: None };
        rb::build(&input, &moth_core::problem_report::ScrubContext::default())
    }

    /// The only test that touches `UNSENT`.
    #[test]
    fn saving_after_a_failed_send_writes_the_bundle_that_failed_and_nothing_gathered_later() {
        let failed = bundle("the line that was going to be sent");
        let later = bundle("a line logged after the send failed");
        let note = Some("it crashed".to_string());
        note_send(&note, &None, &failed, false);
        assert_eq!(bundle_to_save(note.clone(), None, |_, _| Ok(later.clone())), Ok(failed.clone()), "the same bundle, not a new one");
        assert_eq!(bundle_to_save(Some("another note".into()), None, |_, _| Ok(later.clone())), Ok(later.clone()), "another report gathers its own");
        note_send(&note, &None, &failed, true);
        assert_eq!(bundle_to_save(note, None, |_, _| Ok(later.clone())), Ok(later), "a delivered send leaves nothing kept");
        assert!(rp::text(&failed).contains("the line that was going to be sent"));
    }

    #[test]
    fn saving_after_a_failed_send_is_wired_into_both_commands() {
        let src = include_str!("gather.rs");
        let send = crate::test_support::body_of(src, "pub async fn send_report(");
        assert!(send.contains("note_send(&note, &problem, &bundle"), "send_report must keep a failed bundle");
        let save = crate::test_support::body_of(src, "pub async fn save_report_to_file(");
        assert!(save.contains("bundle_to_save("), "save_report_to_file must save the failed bundle");
    }

    #[test]
    fn the_log_tail_reads_only_app_log_files_newest_last() {
        let dir = scratch("tail");
        std::fs::write(dir.join("moth.log"), "a\nb\nc\n").unwrap();
        std::fs::write(dir.join("problems.json"), "[]").unwrap();
        std::fs::write(dir.join("watcher.log"), "secret watcher line\n").unwrap();
        assert_eq!(log_lines(&dir), ["a", "b", "c"]);
        let long: String = (0..1000).map(|n| format!("l{n}\n")).collect();
        std::fs::write(dir.join("moth.log"), long).unwrap();
        let tail = log_lines(&dir);
        assert_eq!((tail.len(), tail.last().map(String::as_str)), (LOG_FILE_LINES, Some("l999")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_sync_trace_follows_the_module_and_not_the_word() {
        let lines = vec!["t INFO [moth_lib::watch] sync word".to_string(), "t WARN [moth_lib::device_sync] run=r boom".to_string()];
        assert_eq!(moth_core::diag_log::sync_trace(&lines), ["t WARN [moth_lib::device_sync] run=r boom"]);
    }

    #[test]
    fn a_recorded_catalog_problem_becomes_a_catalog_trigger_and_a_plain_one_a_problem_trigger() {
        let mut list = vec![];
        pr::add_catalog(&mut list, pr::ProblemKind::Sync, CatalogKind::DiskFull, None, "1", "2026-10-20T00:00:00Z");
        pr::add(&mut list, pr::ProblemKind::Watcher, "Recording stopped: x", None, "1", "2026-10-20T00:00:00Z");
        assert_eq!(trigger_of(&list[0]), Trigger::Catalog { kind: CatalogKind::DiskFull, step: None });
        assert!(matches!(trigger_of(&list[1]), Trigger::Problem { .. }));
    }

    #[test]
    fn the_state_snapshot_reads_counts_heads_and_the_repair_flag_without_the_key() {
        let dir = scratch("state");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let conn = state.open().unwrap();
        let key = crate::device_sync::load_or_create_key(&crate::device_sync::key_path(&dir)).unwrap();
        let s = state_input(&state, &conn);
        assert_eq!(s.key_fingerprint, Some(key.fingerprint()));
        assert!(s.row_counts.contains_key("sessions") && s.own_device.is_some() && !s.needs_repair);
        let bundle = bundle_for(&state, Trigger::Manual, Some("note".into())).unwrap();
        let json = rb::to_json(&bundle);
        assert!(!json.contains(&key.to_code()) && json.contains(&key.fingerprint()));
        assert!(!json.contains(&dir.display().to_string()));
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
