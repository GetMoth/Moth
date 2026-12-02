//! What this run knows about itself that a report may mention: the migration step that was skipped
//! when the database opened. Held in memory only; see src-tauri/README.md "Error catalog and reports".

use std::sync::Mutex;

static FAILING_STEP: Mutex<Option<String>> = Mutex::new(None);

pub fn set_failing_step(step: &str) {
    *FAILING_STEP.lock().unwrap_or_else(|p| p.into_inner()) = Some(step.to_string());
}

pub fn failing_step() -> Option<String> {
    FAILING_STEP.lock().unwrap_or_else(|p| p.into_inner()).clone()
}
