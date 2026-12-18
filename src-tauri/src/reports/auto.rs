//! Automatic problem reports (A77a). Off by default and per device (`auto_reports`, never synced or
//! backed up). When on, a crash, a repair pause or a sync problem sends its scrubbed bundle once per
//! kind per day; what was sent is listed in `logs/auto_report.json` and can be cleared. Nothing else
//! is sent here (no usage counts, no library copy). See src-tauri/README.md "Error catalog and reports".

use crate::ipc::IpcResult;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use moth_core::error_catalog::{CatalogKind, SendOutcome, SendResult};
use moth_core::problem_report::{CrashNote, ProblemKind};
use moth_core::report_bundle::{self as rb, ReportBundle, SentReport, Trigger};
use moth_core::report_preview::{self as rp, AutoReportsView};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;

pub const TOGGLE: &str = "auto_reports";
const FILE: &str = "auto_report.json";
const RETRY_AFTER: Duration = Duration::from_secs(3600);

static PATHS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
static TRIED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Serialize, Deserialize)]
struct Doc {
    confirmed: bool,
    history: Vec<SentReport>,
}

fn doc_path(state: &AppState) -> PathBuf {
    crate::problems::logs_dir_for(&state.repo_root).join(FILE)
}

fn load(path: &Path) -> Doc {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(path: &Path, doc: &Doc) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(value) = serde_json::to_value(doc) {
        let _ = crate::json_io::write_json(path, &value);
    }
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn enabled(state: &AppState) -> bool {
    let Ok(conn) = state.open() else { return false };
    let on = crate::repo::current_user(&conn).and_then(|u| crate::repo::load_settings_toggles(&conn, &u)).ok().and_then(|t| t.get(TOGGLE).copied()).unwrap_or(false);
    on && load(&doc_path(state)).confirmed
}

pub fn remember_sent(state: &AppState, bundle: &ReportBundle, automatic: bool, outcome: &SendOutcome) {
    let _one = FILE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let path = doc_path(state);
    let mut doc = load(&path);
    rb::remember(&mut doc.history, rb::sent_entry(bundle, &now(), automatic, outcome.report_id.clone(), outcome.issue_number));
    save(&path, &doc);
}

fn recently_tried(fingerprint: &str) -> bool {
    TRIED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|m| m.get(fingerprint)).is_some_and(|at| at.elapsed() < RETRY_AFTER)
}

fn mark_tried(fingerprint: &str) {
    TRIED.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).insert(fingerprint.to_string(), Instant::now());
}

fn send_if_allowed(state: &AppState, trigger: Trigger) {
    if !enabled(state) {
        return;
    }
    let Ok(bundle) = crate::reports::gather::bundle_for(state, trigger, None) else { return };
    let fp = rb::fingerprint(&bundle);
    if recently_tried(&fp) || !rb::may_send_automatically(&load(&doc_path(state)).history, &fp, &now()) {
        return;
    }
    mark_tried(&fp);
    let outcome = crate::reports::seam::post(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), &rb::to_json(&bundle));
    if outcome.result == SendResult::Sent {
        remember_sent(state, &bundle, true, &outcome);
    }
}

fn spawn(trigger: Trigger) {
    let Some((data_dir, repo_root)) = PATHS.get().cloned() else { return };
    std::thread::Builder::new()
        .name("moth-auto-report".into())
        .spawn(move || send_if_allowed(&AppState { data_dir, repo_root }, trigger))
        .ok();
}

/// A problem was just recorded. Only sync problems (including a repair pause) are reported on their own; a clock that is out of step and a file this device cannot open are the person's to fix, so they are not.
pub fn notify(kind: ProblemKind, catalog: Option<CatalogKind>, message: &str) {
    if kind != ProblemKind::Sync || matches!(catalog, Some(CatalogKind::ClockOutOfStep | CatalogKind::SyncFileUnreadable)) {
        return;
    }
    spawn(match catalog {
        Some(kind) => Trigger::Catalog { kind, step: None },
        None => Trigger::Problem { kind, message: message.to_string() },
    });
}

pub fn notify_crash(note: CrashNote) {
    spawn(Trigger::Crash { panic: note.panic });
}

/// Remembers where the data lives and looks at the crash found at start, if there was one.
pub fn init(data_dir: PathBuf, repo_root: PathBuf) {
    let _ = PATHS.set((data_dir, repo_root));
    if let Some(note) = crate::problems::take_auto_crash() {
        notify_crash(note);
    }
}

#[tauri::command(async)]
pub fn get_auto_reports_view(state: State<AppState>) -> IpcResult<AutoReportsView> {
    let conn = state.open_read()?;
    let uuid = crate::repo::current_user(&conn).map_err(|e| e.to_string())?;
    let on = crate::repo::load_settings_toggles(&conn, &uuid).map_err(|e| e.to_string())?.get(TOGGLE).copied().unwrap_or(false);
    let doc = load(&doc_path(&state));
    Ok(rp::auto_reports_view(crate::repo::language(&conn), on, doc.confirmed, &doc.history, local_offset_minutes()))
}

pub(crate) fn local_offset_minutes() -> i32 {
    chrono::Local::now().offset().local_minus_utc() / 60
}

/// One sent report and the bundle stored with it, found by the id the history row carries.
pub(crate) fn sent_report(state: &AppState, id: &str) -> Option<(SentReport, ReportBundle)> {
    let entry = load(&doc_path(state)).history.into_iter().find(|h| rp::row_id(h) == id)?;
    let bundle = serde_json::from_str(entry.copy.as_deref()?).ok()?;
    Some((entry, bundle))
}

/// The person read what is sent and agreed; asked once.
#[tauri::command(async)]
pub fn confirm_auto_reports(state: State<AppState>) {
    let _one = FILE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let path = doc_path(&state);
    let mut doc = load(&path);
    doc.confirmed = true;
    save(&path, &doc);
}

#[tauri::command(async)]
pub fn clear_report_history(state: State<AppState>) {
    let _one = FILE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let path = doc_path(&state);
    let mut doc = load(&path);
    doc.history.clear();
    save(&path, &doc);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> AppState {
        let dir = std::env::temp_dir().join(format!("moth-auto-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        AppState { data_dir: dir.clone(), repo_root: dir }
    }

    fn turn_on(state: &AppState, confirmed: bool) {
        let conn = state.open().unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, TOGGLE, true).unwrap();
        if confirmed {
            save(&doc_path(state), &Doc { confirmed: true, history: vec![] });
        }
    }

    #[test]
    fn it_is_off_until_turned_on_and_confirmed() {
        let state = scratch("off");
        assert!(!enabled(&state));
        turn_on(&state, false);
        assert!(!enabled(&state), "on but never confirmed");
        save(&doc_path(&state), &Doc { confirmed: true, history: vec![] });
        assert!(enabled(&state));
    }

    #[test]
    fn nothing_is_attempted_while_off() {
        let state = scratch("quiet");
        send_if_allowed(&state, Trigger::Catalog { kind: CatalogKind::DiskFull, step: None });
        assert!(load(&doc_path(&state)).history.is_empty());
        assert!(!recently_tried("disk_full|write|0.0.0"));
    }

    #[test]
    fn a_failed_attempt_is_not_repeated_within_the_hour_and_is_not_listed() {
        let state = scratch("tried");
        turn_on(&state, true);
        let trigger = || Trigger::Catalog { kind: CatalogKind::UnreadableChunk, step: Some("tried-test".into()) };
        let bundle = crate::reports::gather::bundle_for(&state, trigger(), None).unwrap();
        mark_tried(&rb::fingerprint(&bundle));
        send_if_allowed(&state, trigger());
        assert!(load(&doc_path(&state)).history.is_empty());
        assert!(recently_tried(&rb::fingerprint(&bundle)));
    }

    #[test]
    fn a_sent_report_is_remembered_and_the_history_can_be_cleared() {
        let state = scratch("history");
        let bundle = crate::reports::gather::bundle_for(&state, Trigger::Manual, None).unwrap();
        let outcome = moth_core::error_catalog::send_outcome(moth_core::i18n::Lang::English, Some(201), Some("r1".into()), Some(7));
        remember_sent(&state, &bundle, false, &outcome);
        let doc = load(&doc_path(&state));
        assert_eq!((doc.history.len(), doc.history[0].issue_number, doc.history[0].automatic, doc.history[0].report_id.as_deref()), (1, Some(7), false, Some("r1")));
        let mut doc = doc;
        doc.history.clear();
        save(&doc_path(&state), &doc);
        assert!(load(&doc_path(&state)).history.is_empty());
    }

    #[test]
    fn the_stored_copy_is_the_scrubbed_bundle_and_the_history_keeps_twenty() {
        let state = scratch("cap");
        let bundle = crate::reports::gather::bundle_for(&state, Trigger::Manual, Some("note".into())).unwrap();
        let outcome = moth_core::error_catalog::send_outcome(moth_core::i18n::Lang::English, Some(201), None, None);
        for _ in 0..(rb::MAX_HISTORY + 5) {
            remember_sent(&state, &bundle, true, &outcome);
        }
        let doc = load(&doc_path(&state));
        assert_eq!(doc.history.len(), 20);
        let raw = std::fs::read_to_string(doc_path(&state)).unwrap();
        assert!(!raw.contains(&state.data_dir.display().to_string()));
        let (entry, back) = sent_report(&state, &rp::row_id(&doc.history[0])).unwrap();
        assert_eq!((back, entry.automatic), (bundle, true));
        assert!(sent_report(&state, "nope").is_none());
    }

    #[test]
    fn an_entry_saved_before_copies_existed_still_loads_and_cannot_be_opened() {
        let state = scratch("legacy");
        std::fs::create_dir_all(doc_path(&state).parent().unwrap()).unwrap();
        std::fs::write(doc_path(&state), r#"{"confirmed":true,"history":[{"sent_at":"2026-10-20T08:00:00Z","fingerprint":"a|b|c","kind":"crash","summary":"s","automatic":true,"report_id":null,"issue_number":null}]}"#).unwrap();
        let doc = load(&doc_path(&state));
        assert_eq!(doc.history.len(), 1);
        assert!(sent_report(&state, &rp::row_id(&doc.history[0])).is_none());
        assert!(!rp::sent_row(moth_core::i18n::Lang::English, &doc.history[0], 0).can_open);
    }

    #[test]
    fn only_sync_problems_are_reported_on_their_own() {
        notify(ProblemKind::Frontend, None, "x");
        notify(ProblemKind::Watcher, None, "x");
    }
}
