use moth_core::data_io::{ImportKind, ImportSummary};
use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::undo::UndoEntry;

/// How long a restore waits for passes in flight to settle before it gives up with nothing changed.
const RESTORE_QUIET_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);

#[allow(dead_code)]
enum Quiet {
    Pause(crate::tasks::Pause),
    Work(crate::tasks::Work),
    Nothing,
}

/// A restore replaces the whole library, so background passes are parked and waited for first; every other import only adds rows, so it registers as work and a delete or exit waits for it. Both refuse while a delete runs.
fn admit_import(tasks: Option<&crate::tasks::Tasks>, wiping: &crate::wiping::Wiping, kind: ImportKind) -> Result<Quiet, String> {
    wiping.check()?;
    match (kind, tasks) {
        (ImportKind::MothJson, Some(tasks)) => tasks.pause(crate::tasks::Scope::Passes, RESTORE_QUIET_WITHIN).map(Quiet::Pause).map_err(|s| {
            log::info!("restore: still finishing {}", moth_core::diag_log::value(&s.0.join(",")));
            moth_core::background::still_busy_message(true)
        }),
        (_, Some(tasks)) => tasks.enter("import").map(Quiet::Work).map_err(|refusal| match refusal {
            moth_core::background::Refusal::Wiping => wiping.check().err().unwrap_or_else(|| moth_core::background::Refusal::Wiping.message().to_string()),
            _ => moth_core::i18n::i18n_key("Moth is restoring or closing, so this import was not started.").to_string(),
        }),
        _ => Ok(Quiet::Nothing),
    }
}

fn fills_after_import(kind: ImportKind, result: &Result<(ImportSummary, UndoEntry), String>) -> bool {
    match kind {
        ImportKind::MothJson => true,
        _ => result.as_ref().is_ok_and(|(summary, _)| summary.added_games > 0),
    }
}

pub(super) fn import_quietly(app: &AppHandle, kind: ImportKind, run: impl FnOnce(&mut Connection) -> Result<(ImportSummary, UndoEntry), String>) -> Result<(ImportSummary, UndoEntry), String> {
    let result = admit_import(crate::tasks::Tasks::of(app).as_ref(), &app.state::<crate::wiping::Wiping>(), kind).and_then(|quiet| {
        let mut conn = app.state::<AppState>().open()?;
        let result = run(&mut conn);
        drop(conn);
        drop(quiet);
        result
    });
    if fills_after_import(kind, &result) {
        crate::covers::spawn_fill(app.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let src = include_str!("quiet.rs");
        let body = crate::test_support::body_of(src, "fn import_quietly(");
        let (dropped, spawned) = (body.find("drop(quiet)").expect("quiet pause not dropped"), body.find("spawn_fill(").expect("restore must spawn a cover fill"));
        assert!(dropped < spawned, "the fill is spawned after the pause is dropped");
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
}
