//! What each kind of answered question does. A conversion adds its arm here (and an undo arm when
//! its decision can be reversed); the plumbing around it is in `choice_questions`.

use anyhow::Result;
use moth_core::choices::ChoiceKind;
use rusqlite::Connection;
use serde_json::Value;

use crate::choice_questions::Answered;

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    match answered.kind {
        ChoiceKind::SeveralRunning => crate::choice_several::apply(conn, answered),
        ChoiceKind::RestoreConflict => crate::choice_restore::apply(conn, answered),
        ChoiceKind::PlacedVsRecorded => crate::choice_placed::apply(conn, answered),
        ChoiceKind::StreamVsPsn => crate::choice_stream::apply(conn, answered),
        ChoiceKind::GapCounts => crate::choice_gap::apply(conn, answered),
        ChoiceKind::FolderName => crate::choice_folder::apply(conn, answered),
        ChoiceKind::CsvMatch => crate::choice_csv::apply(conn, answered),
        ChoiceKind::LogOverlap => crate::choice_overlap::apply(conn, answered),
        ChoiceKind::ProtonKeep => crate::choice_proton::apply(conn, answered),
        ChoiceKind::ExitBlock => crate::choice_exit::apply(conn, answered),
        ChoiceKind::LauncherOverwrite => crate::choice_launcher::apply(conn, answered),
        ChoiceKind::PsnCap => crate::choice_cap::apply(conn, answered),
        ChoiceKind::PsnAccount => crate::choice_psn::apply(conn, answered),
        ChoiceKind::LostPlayCopy => crate::lost_play::apply(conn, answered),
        _ => Ok("Saved.".to_string()),
    }
}

pub fn undo(conn: &Connection, kind: ChoiceKind, payload: &Value) -> Result<()> {
    match kind {
        ChoiceKind::RestoreConflict => crate::choice_restore::undo(conn, payload),
        ChoiceKind::SyncConflict => crate::choice_synced::undo(conn, payload),
        _ => Ok(()),
    }
}
