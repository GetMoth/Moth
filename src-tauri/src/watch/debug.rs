use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use chrono::Local;
use serde::Serialize;

use moth_core::watcher_health::{WatcherHealth, WatcherState};

const MAX_DEBUG_LOG_LINES: usize = 400;
pub(super) const HEARTBEAT_ALERT_AFTER: u32 = 6;

/// Live watcher state for the in-app debug console. See README.md "Session watcher".
#[derive(Debug, Clone, Default, Serialize)]
pub struct RunningMatch {
    pub appid: String,
    pub cmdline: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct UnrecognizedProc {
    pub key: String,
    pub cmdline: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct OpenSessionView {
    pub appid: String,
    pub started_at: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct WatchSnapshot {
    pub last_poll: String,
    pub focus_backend_ok: bool,
    pub focus_backend_reason: String,
    pub process_count: usize,
    pub tracked_count: usize,
    pub running: Vec<RunningMatch>,
    pub unrecognized: Vec<UnrecognizedProc>,
    pub open_sessions: Vec<OpenSessionView>,
    pub focused_appid: Option<String>,
    pub tie_break: Option<String>,
    pub cpu_scores: Vec<(String, f32)>,
}

/// Told whenever the watcher's health changes (the app publishes it to the tray and Settings).
pub type HealthHook = Arc<dyn Fn(&WatcherHealth) + Send + Sync>;

#[derive(Default)]
pub struct WatchDebug {
    snapshot: Mutex<WatchSnapshot>,
    log: Mutex<VecDeque<(String, String)>>,
    health: Mutex<WatcherHealth>,
    logs_dir: Mutex<Option<PathBuf>>,
    on_health: Mutex<Option<HealthHook>>,
    heartbeat_failures: std::sync::atomic::AtomicU32,
}

impl WatchDebug {
    pub(crate) fn log_line(&self, text: impl Into<String>) {
        let text = text.into();
        if text.contains("fail") || text.contains("could not") || text.contains("unreadable") || text.contains("restarting") {
            log::warn!("watch {text}");
        } else {
            log::info!("watch {text}");
        }
        let ts = Local::now().format("%H:%M:%S").to_string();
        if let Some(dir) = self.logs_dir.lock().ok().and_then(|d| d.clone()) {
            crate::watch_log::append(&dir, &text);
        }
        let Ok(mut log) = self.log.lock() else { return };
        if log.len() >= MAX_DEBUG_LOG_LINES {
            log.pop_front();
        }
        log.push_back((ts, text));
    }

    pub(super) fn set_snapshot(&self, snapshot: WatchSnapshot) {
        if let Ok(mut s) = self.snapshot.lock() {
            *s = snapshot;
        }
    }

    pub fn lines(&self) -> Vec<(String, String)> {
        self.log.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> WatchSnapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Writes of the status file that failed since the last one that worked. A missed heartbeat
    /// only makes crash recovery's bound older, so it is counted and logged, never a failed poll.
    pub fn heartbeat_failures(&self) -> u32 {
        self.heartbeat_failures.load(Ordering::SeqCst)
    }

    pub(crate) fn heartbeat_failed(&self, e: &anyhow::Error) {
        let n = self.heartbeat_failures.fetch_add(1, Ordering::SeqCst) + 1;
        if n == 1 || n.is_multiple_of(30) {
            self.log_line(format!("could not write the status file ({n} in a row): {e:#}"));
        }
    }

    pub(crate) fn heartbeat_ok(&self) {
        self.heartbeat_failures.store(0, Ordering::SeqCst);
    }

    pub fn health(&self) -> WatcherHealth {
        self.health.lock().map(|h| h.clone()).unwrap_or_default()
    }

    pub(crate) fn attach_logs(&self, dir: PathBuf) {
        if let Ok(mut d) = self.logs_dir.lock() {
            *d = Some(dir);
        }
    }

    pub(crate) fn on_health(&self, hook: HealthHook) {
        if let Ok(mut h) = self.on_health.lock() {
            *h = Some(hook);
        }
    }

    /// Stores the new health and tells the hook when it differs from the last one.
    pub(crate) fn set_health(&self, new: WatcherHealth) {
        let changed = self.health.lock().is_ok_and(|mut h| std::mem::replace(&mut *h, new.clone()) != new);
        if !changed {
            return;
        }
        if let Some(hook) = self.on_health.lock().ok().and_then(|h| h.clone()) {
            hook(&new);
        }
    }

    /// A poll went through. Recording is on, but when the status file has not been writable for
    /// `HEARTBEAT_ALERT_AFTER` polls the Needs-you notice says so (a crash now would end the session at
    /// an old heartbeat); the count alone is shown, never a path.
    pub(crate) fn mark_running_or_degraded(&self) {
        let n = self.heartbeat_failures();
        if n < HEARTBEAT_ALERT_AFTER {
            return self.mark_running();
        }
        let now = self.health();
        self.set_health(WatcherHealth { state: WatcherState::Failed, error: Some(format!("Moth is recording but cannot save its status file ({n} checks in a row), so a crash could lose recent play.")), retry_in_secs: None, restarts: now.restarts });
    }

    /// A poll went through: the watcher is recording.
    pub(crate) fn mark_running(&self) {
        let now = self.health();
        if now.state != WatcherState::Running {
            self.set_health(WatcherHealth { state: WatcherState::Running, error: None, retry_in_secs: None, restarts: now.restarts });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::test_support::scratch_dir;

    #[test]
    fn mark_running_flips_health_once_and_keeps_the_restart_count() {
        let debug = WatchDebug::default();
        debug.set_health(WatcherHealth { state: WatcherState::Failed, error: Some("x".into()), retry_in_secs: Some(5), restarts: 2 });
        debug.mark_running();
        let h = debug.health();
        assert_eq!((h.state, h.error, h.retry_in_secs, h.restarts), (WatcherState::Running, None, None, 2));
    }

    #[test]
    fn log_lines_reach_the_log_file_without_command_lines() {
        let (root, debug) = (scratch_dir(), WatchDebug::default());
        debug.attach_logs(root.join("logs"));
        debug.log_line("started: local:zenless-zone-zero");
        let text = std::fs::read_to_string(root.join("logs").join(crate::watch_log::LOG_NAME)).unwrap();
        assert!(text.contains("started: local:zenless-zone-zero"));
    }
}
