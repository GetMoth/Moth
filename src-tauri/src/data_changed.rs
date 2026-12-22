use moth_core::data_changed::{DataArea, DataChanged, DataNotice};
use tauri::Emitter;

static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    static HEARD: std::cell::RefCell<Vec<Vec<DataArea>>> = const { std::cell::RefCell::new(Vec::new()) };
    static HEARD_NOTICES: std::cell::RefCell<Vec<DataNotice>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn install(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

/// The running app, for work a sync pass starts after it has saved (none in tests and before start-up).
pub fn app() -> Option<tauri::AppHandle> {
    APP.get().cloned()
}

/// Whether a notice can reach the person: Android's background job runs without the app.
pub fn can_notify() -> bool {
    cfg!(test) || APP.get().is_some()
}

/// Tells the page which areas a background pass changed. Nothing is sent for an empty list.
pub fn announce(areas: Vec<DataArea>) {
    announce_with(areas, Vec::new());
}

/// Tells the page which areas changed and any background notices (such as auto-merged identical sessions).
pub fn announce_with(areas: Vec<DataArea>, notices: Vec<DataNotice>) {
    if areas.is_empty() && notices.is_empty() {
        return;
    }
    #[cfg(test)]
    {
        if !areas.is_empty() {
            HEARD.with(|h| h.borrow_mut().push(areas.clone()));
        }
        if !notices.is_empty() {
            HEARD_NOTICES.with(|h| h.borrow_mut().extend(notices.clone()));
        }
    }
    if let Some(app) = APP.get() {
        let notices = (!notices.is_empty()).then_some(notices);
        let _ = app.emit(crate::events::DATA_CHANGED, DataChanged { areas, notices });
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

#[cfg(test)]
pub fn heard_notices() -> Vec<DataNotice> {
    HEARD_NOTICES.with(|h| std::mem::take(&mut *h.borrow_mut()))
}
