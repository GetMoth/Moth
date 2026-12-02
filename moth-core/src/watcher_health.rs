//! Whether Moth is really recording, and the words for when it is not. Pure: the watcher's state in,
//! the restart schedule and the Needs-you / Settings wording out. See src-tauri/README.md "Watcher supervisor".

use serde::{Deserialize, Serialize};

/// Waits between restarts after a failure: 5 s, 15 s, 1 min, then every 5 min.
const BACKOFF_SECS: [u64; 4] = [5, 15, 60, 300];
/// A run at least this long counts as stable: the next failure starts the schedule over.
pub const STABLE_RUN_SECS: u64 = 120;
const ERROR_CAP: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum WatcherState {
    /// Just launched, no poll yet; nothing to report.
    #[default]
    Starting,
    Running,
    /// Stopped by an error; the supervisor retries after `retry_in_secs`.
    Failed,
    /// Paused on purpose (a backup, a wipe, an import).
    Stopped,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WatcherHealth {
    pub state: WatcherState,
    /// Why it stopped, one line.
    pub error: Option<String>,
    pub retry_in_secs: Option<u32>,
    /// How many times it has been restarted since the app started.
    pub restarts: u32,
}

/// The Needs-you item: a title, a line under it and the button.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WatcherNotice {
    pub title: String,
    pub sub: String,
    pub action: String,
}

impl WatcherHealth {
    pub fn failed(&self) -> bool {
        self.state == WatcherState::Failed
    }

    /// Whether games can be recorded right now.
    pub fn recording(&self) -> bool {
        matches!(self.state, WatcherState::Starting | WatcherState::Running)
    }
}

/// The wait before restart number `failures` (1-based).
pub fn backoff_secs(failures: u32) -> u64 {
    let i = (failures.max(1) as usize - 1).min(BACKOFF_SECS.len() - 1);
    BACKOFF_SECS[i]
}

/// The failure count after a run that lasted `ran_secs`: a stable run restarts the schedule.
pub fn failures_after_run(previous: u32, ran_secs: u64) -> u32 {
    if ran_secs >= STABLE_RUN_SECS {
        1
    } else {
        previous.saturating_add(1)
    }
}

/// An error as one short line: first line only, capped.
pub fn one_line(error: &str) -> String {
    let first = error.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("unknown error");
    if first.chars().count() <= ERROR_CAP {
        return first.to_string();
    }
    let cut: String = first.chars().take(ERROR_CAP).collect();
    format!("{}…", cut.trim_end())
}

fn reason(h: &WatcherHealth) -> String {
    h.error.clone().unwrap_or_else(|| "unknown error".to_string())
}

pub fn notice(h: &WatcherHealth) -> Option<WatcherNotice> {
    h.failed().then(|| WatcherNotice {
        title: "Recording isn't running".to_string(),
        sub: format!("{} Moth keeps trying; restart it now if you're about to play.", reason(h)),
        action: "Restart".to_string(),
    })
}

/// "Detect games automatically" as it really is: the switch and the watcher together.
#[derive(Debug, Clone, PartialEq)]
pub struct Detecting {
    pub effective: bool,
    /// Why it is off, when it is; `restartable` says a Restart button helps.
    pub reason: Option<String>,
    pub restartable: bool,
}

pub fn detecting(h: &WatcherHealth, switch_on: bool) -> Detecting {
    let off = |reason: String, restartable: bool| Detecting { effective: false, reason: Some(reason), restartable };
    if !switch_on {
        return off("Off: this switch is off, so Moth will not start recording by itself.".to_string(), false);
    }
    match h.state {
        WatcherState::Failed => off(format!("Off right now: recording isn't running. {}", reason(h)), true),
        WatcherState::Stopped => off("Off for the moment: Moth paused recording while it works on your data.".to_string(), false),
        WatcherState::Starting | WatcherState::Running => Detecting { effective: true, reason: None, restartable: false },
    }
}

/// The tray tooltip line while the watcher is down.
pub fn tray_line(h: &WatcherHealth) -> Option<String> {
    h.failed().then(|| "Recording isn't running".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(error: &str) -> WatcherHealth {
        WatcherHealth { state: WatcherState::Failed, error: Some(error.into()), retry_in_secs: Some(5), restarts: 1 }
    }

    #[test]
    fn the_restart_schedule_is_5s_15s_1min_then_every_5min() {
        let waits: Vec<u64> = (1..=7).map(backoff_secs).collect();
        assert_eq!(waits, vec![5, 15, 60, 300, 300, 300, 300]);
        assert_eq!(backoff_secs(0), 5);
    }

    #[test]
    fn a_stable_run_resets_the_schedule_and_a_short_one_climbs_it() {
        assert_eq!(failures_after_run(3, STABLE_RUN_SECS), 1);
        assert_eq!(failures_after_run(3, STABLE_RUN_SECS - 1), 4);
        assert_eq!(failures_after_run(u32::MAX, 0), u32::MAX);
    }

    #[test]
    fn an_error_becomes_one_capped_line() {
        assert_eq!(one_line("parsing x.json\n\nCaused by:\n  EOF"), "parsing x.json");
        assert_eq!(one_line("  \n"), "unknown error");
        let long = "e".repeat(500);
        assert_eq!(one_line(&long).chars().count(), ERROR_CAP + 1);
    }

    #[test]
    fn only_a_failed_watcher_raises_a_notice_and_it_carries_the_reason() {
        assert_eq!(notice(&WatcherHealth::default()), None);
        assert_eq!(notice(&WatcherHealth { state: WatcherState::Stopped, ..Default::default() }), None);
        let n = notice(&failed("database is locked")).unwrap();
        assert_eq!(n.title, "Recording isn't running");
        assert!(n.sub.contains("database is locked"));
        assert_eq!(n.action, "Restart");
    }

    #[test]
    fn detecting_is_off_with_a_reason_when_the_switch_is_off_or_the_watcher_is_down() {
        let ok = detecting(&WatcherHealth { state: WatcherState::Running, ..Default::default() }, true);
        assert!(ok.effective && ok.reason.is_none());
        let switch = detecting(&WatcherHealth::default(), false);
        assert!(!switch.effective && !switch.restartable);
        assert!(switch.reason.unwrap().contains("switch is off"));
        let down = detecting(&failed("boom"), true);
        assert!(!down.effective && down.restartable);
        assert!(down.reason.unwrap().contains("boom"));
        assert!(!detecting(&WatcherHealth { state: WatcherState::Stopped, ..Default::default() }, true).effective);
    }

    #[test]
    fn the_tray_only_speaks_up_when_recording_is_down() {
        assert_eq!(tray_line(&failed("x")).as_deref(), Some("Recording isn't running"));
        assert_eq!(tray_line(&WatcherHealth::default()), None);
    }
}
