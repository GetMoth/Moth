//! The real app's view of the watcher's health for code that has no handle to the watcher: the
//! Settings view and the tray. The watcher publishes here only when it runs inside the app, so tests
//! and smoke binaries never see each other's state. See src-tauri/README.md "Watcher supervisor".

use std::sync::Mutex;

use moth_core::watcher_health::{WatcherHealth, WatcherNotice, WatcherState};

static HEALTH: Mutex<WatcherHealth> = Mutex::new(WatcherHealth { state: WatcherState::Starting, error: None, retry_in_secs: None, restarts: 0, status_file_failures: None });

pub fn publish(health: &WatcherHealth) {
    let mut h = HEALTH.lock().unwrap_or_else(|p| p.into_inner());
    *h = health.clone();
}

pub fn current() -> WatcherHealth {
    HEALTH.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// The Needs-you item while recording is down; `None` when it is fine. Polled, so the language (a
/// database read) is looked up only when there is a notice to word.
#[tauri::command(async)]
pub fn get_watcher_notice(state: tauri::State<crate::commands::AppState>) -> Option<WatcherNotice> {
    notice_with(&current(), || crate::change_cover::lang_of(&state))
}

fn notice_with(health: &WatcherHealth, lang: impl FnOnce() -> moth_core::i18n::Lang) -> Option<WatcherNotice> {
    health.failed().then(|| moth_core::watcher_health::notice(lang(), health)).flatten()
}

/// Restart now instead of waiting for the next automatic try; answers with the notice that still applies.
/// Runs off the UI thread: the old watcher's last health report refreshes the tray, which waits for
/// that thread, so waiting for the join on it would stall both until the join gave up.
#[tauri::command]
pub async fn restart_watcher(app: tauri::AppHandle) -> Option<WatcherNotice> {
    let lang = crate::steam_login_window::app_lang(&app);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let debug = app.state::<std::sync::Arc<crate::watch::WatchDebug>>();
        debug.log_line("restart requested");
        let restarted = app.state::<crate::watch::WatchHandle>().restart();
        if !restarted {
            debug.log_line("the old recorder is still stopping; it will be replaced when it ends");
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                use tauri::Manager;
                let healed = app.state::<crate::watch::WatchHandle>().heal_after_refused_restart(std::time::Duration::from_secs(600), std::time::Duration::from_secs(2));
                app.state::<std::sync::Arc<crate::watch::WatchDebug>>().log_line(if healed { "the old recorder ended; a new one started" } else { "gave up waiting for the old recorder" });
            });
        }
        restart_answer(lang, restarted, &current())
    })
    .await
    .ok()
    .flatten()
}

fn restart_answer(lang: moth_core::i18n::Lang, restarted: bool, health: &WatcherHealth) -> Option<WatcherNotice> {
    use moth_core::i18n::tr;
    if restarted {
        return moth_core::watcher_health::notice(lang, health);
    }
    Some(WatcherNotice {
        title: tr(lang, "Recording isn't running"),
        sub: tr(lang, "The old recorder is still stopping. Moth will start a new one as soon as it ends; Restart tries again now."),
        action: tr(lang, "Restart"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_restart_says_to_try_again_and_a_done_one_reports_the_health() {
        let en = moth_core::i18n::Lang::English;
        let down = WatcherHealth { state: WatcherState::Failed, error: Some("x".into()), retry_in_secs: Some(5), restarts: 1, status_file_failures: None };
        assert!(restart_answer(en, false, &WatcherHealth::default()).unwrap().sub.contains("Restart tries again"));
        assert!(restart_answer(en, true, &WatcherHealth::default()).is_none());
        assert!(restart_answer(en, true, &down).is_some());
    }

    #[test]
    fn a_healthy_poll_does_not_look_up_the_language() {
        let en = moth_core::i18n::Lang::English;
        let asked = std::cell::Cell::new(0);
        let lang = || {
            asked.set(asked.get() + 1);
            en
        };
        assert!(notice_with(&WatcherHealth { state: WatcherState::Running, ..Default::default() }, lang).is_none());
        assert_eq!(asked.get(), 0);
        let down = WatcherHealth { state: WatcherState::Failed, error: Some("x".into()), retry_in_secs: Some(5), restarts: 1, status_file_failures: None };
        assert_eq!(notice_with(&down, lang), moth_core::watcher_health::notice(en, &down));
        assert_eq!(asked.get(), 1);
    }
}
