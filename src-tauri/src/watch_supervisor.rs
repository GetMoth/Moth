//! Keeps the watcher alive: runs it, and when it stops on an error or a panic records why (debug
//! log, `logs/watcher.log`, the status file, the in-app health) and starts it again after a growing
//! wait. See src-tauri/README.md "Watcher supervisor".

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use moth_core::watcher_health::{self, WatcherHealth, WatcherState};

use crate::watch::{sleep_checking_stop, WatchDebug};

pub fn real_delay(failures: u32) -> Duration {
    Duration::from_secs(watcher_health::backoff_secs(failures))
}

/// Runs `attempt` until `stop` is set. `delay(n)` is the wait after the n-th failure in a row.
pub fn supervise(stop: &AtomicBool, debug: &WatchDebug, data_dir: &std::path::Path, delay: &dyn Fn(u32) -> Duration, attempt: &mut dyn FnMut() -> anyhow::Result<()>) {
    let (mut failures, mut restarts) = (0u32, 0u32);
    while !stop.load(Ordering::SeqCst) {
        let started = Instant::now();
        let reason = failure_reason(std::panic::catch_unwind(AssertUnwindSafe(&mut *attempt)), stop);
        let Some(reason) = reason else { break };
        failures = watcher_health::failures_after_run(failures, started.elapsed().as_secs());
        restarts += 1;
        let wait = delay(failures);
        record_failure(debug, data_dir, &reason, wait, restarts);
        sleep_checking_stop(stop, wait);
    }
    debug.set_health(WatcherHealth { state: WatcherState::Stopped, error: None, retry_in_secs: None, restarts, status_file_failures: None });
}

/// Why the attempt ended, or `None` when it ended because it was asked to.
fn failure_reason(result: std::thread::Result<anyhow::Result<()>>, stop: &AtomicBool) -> Option<String> {
    match result {
        Ok(Ok(())) if stop.load(Ordering::SeqCst) => None,
        Ok(Ok(())) => Some("the watcher ended without being asked to".to_string()),
        Ok(Err(e)) => Some(format!("{e:#}")),
        Err(payload) => Some(format!("the watcher crashed: {}", panic_text(payload.as_ref()))),
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "unknown panic".to_string())
}

fn record_failure(debug: &WatchDebug, data_dir: &std::path::Path, reason: &str, wait: Duration, restarts: u32) {
    let short = watcher_health::one_line(reason);
    eprintln!("watcher stopped: {reason}");
    crate::problems::record(moth_core::problem_report::ProblemKind::Watcher, moth_core::i18n::i18n_key("Recording stopped. Moth starts it again by itself."), Some(reason));
    debug.log_line(format!("watcher stopped: {reason}; restarting in {}s", wait.as_secs()));
    if let Err(e) = crate::bridge::write_watch_failure(data_dir, &chrono::Utc::now().to_rfc3339(), std::process::id(), &short) {
        debug.log_line(format!("could not write the status file: {e:#}"));
    }
    debug.set_health(WatcherHealth { state: WatcherState::Failed, error: Some(short), retry_in_secs: Some(wait.as_secs() as u32), restarts, status_file_failures: None });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn scratch() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-supervisor-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn quick(_: u32) -> Duration {
        Duration::from_millis(1)
    }

    #[test]
    fn a_failing_watcher_is_restarted_and_every_failure_is_recorded() {
        let (dir, stop, debug) = (scratch(), Arc::new(AtomicBool::new(false)), WatchDebug::default());
        debug.attach_logs(dir.join("logs"));
        let mut calls = 0;
        supervise(&stop, &debug, &dir, &quick, &mut || {
            calls += 1;
            match calls {
                1 => anyhow::bail!("database is locked"),
                2 => panic!("boom"),
                _ => {
                    stop.store(true, Ordering::SeqCst);
                    Ok(())
                }
            }
        });
        assert_eq!(calls, 3);
        let log: Vec<String> = debug.lines().into_iter().map(|(_, l)| l).collect();
        assert!(log.iter().any(|l| l.starts_with("watcher stopped: database is locked; restarting in 0s")), "{log:?}");
        assert!(log.iter().any(|l| l.contains("the watcher crashed: boom")), "{log:?}");
        let file = std::fs::read_to_string(dir.join("logs").join(crate::watch_log::LOG_NAME)).unwrap();
        assert!(file.contains("database is locked") && file.contains("boom"));
        let h = debug.health();
        assert_eq!((h.state, h.restarts), (WatcherState::Stopped, 2));
    }

    #[test]
    fn the_error_is_stored_in_the_status_file_for_other_readers() {
        let (dir, stop, debug) = (scratch(), AtomicBool::new(false), WatchDebug::default());
        let mut calls = 0;
        supervise(&stop, &debug, &dir, &quick, &mut || {
            calls += 1;
            if calls == 1 {
                anyhow::bail!("parsing watch_status.json\n\nCaused by:\n    EOF")
            }
            stop.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(crate::bridge::read_watch_error(&dir).unwrap().as_deref(), Some("parsing watch_status.json"));
        assert!(crate::bridge::read_watch_status(&dir).unwrap().unwrap().open_sessions.is_empty());
    }

    #[test]
    fn health_says_failed_with_the_wait_between_attempts() {
        let (dir, stop, debug) = (scratch(), Arc::new(AtomicBool::new(false)), Arc::new(WatchDebug::default()));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        debug.on_health(Arc::new(move |h: &WatcherHealth| sink.lock().unwrap().push(h.clone())));
        let mut calls = 0;
        supervise(&stop, &debug, &dir, &quick, &mut || {
            calls += 1;
            if calls == 1 {
                anyhow::bail!("no database")
            }
            stop.store(true, Ordering::SeqCst);
            Ok(())
        });
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].state, WatcherState::Failed);
        assert_eq!(seen[0].error.as_deref(), Some("no database"));
        assert_eq!(seen[0].retry_in_secs, Some(0));
        assert_eq!(seen.last().unwrap().state, WatcherState::Stopped);
    }

    #[test]
    fn a_stop_request_ends_supervision_without_a_failure() {
        let (dir, stop, debug) = (scratch(), AtomicBool::new(true), WatchDebug::default());
        supervise(&stop, &debug, &dir, &quick, &mut || panic!("never runs"));
        assert!(debug.lines().is_empty());
        assert_eq!(debug.health().state, WatcherState::Stopped);
    }

    #[test]
    fn the_real_schedule_waits_5_then_15_then_60_then_300_seconds() {
        let waits: Vec<u64> = (1..=5).map(|n| real_delay(n).as_secs()).collect();
        assert_eq!(waits, vec![5, 15, 60, 300, 300]);
    }
}
