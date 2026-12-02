use moth_core::data_changed::{DataArea, DataChanged};
use tauri::Emitter;

static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    static HEARD: std::cell::RefCell<Vec<Vec<DataArea>>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn install(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

/// The running app, for work a sync pass starts after it has saved (none in tests and before start-up).
pub fn app() -> Option<tauri::AppHandle> {
    APP.get().cloned()
}

/// Tells the page which areas a background pass changed. Nothing is sent for an empty list.
pub fn announce(areas: Vec<DataArea>) {
    if areas.is_empty() {
        return;
    }
    #[cfg(test)]
    HEARD.with(|h| h.borrow_mut().push(areas.clone()));
    if let Some(app) = APP.get() {
        let _ = app.emit(crate::events::DATA_CHANGED, DataChanged { areas });
        crate::phone_glance::nudge(app);
    }
}

/// Fills covers for games a pass brought in; a fill already running runs once more.
pub fn refill_covers() {
    if let Some(app) = APP.get() {
        crate::covers::spawn_fill(app.clone());
    }
}

#[cfg(test)]
pub fn heard() -> Vec<Vec<DataArea>> {
    HEARD.with(|h| std::mem::take(&mut *h.borrow_mut()))
}
