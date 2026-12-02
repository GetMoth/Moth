use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use moth_core::watcher_health::{WatcherHealth, WatcherState};

use super::debug::WatchDebug;
use super::poll::run;

/// One running watcher thread and the flag that asks it to finish.
struct Running {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Sets the flag and wakes the thread if it is waiting between polls.
    fn ask_to_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = &self.join {
            join.thread().unpark();
        }
    }
}

/// Starts a watcher thread; kept so a stopped watcher can be started again.
type Launch = Box<dyn Fn() -> Running + Send + Sync>;

pub struct WatchHandle {
    running: Mutex<Running>,
    /// Held for the whole of a stop, resume or restart so two of them never interleave; `running` is
    /// held only for an instant, so `stop()` and the tray never wait behind a join.
    lifecycle: Mutex<()>,
    launch: Launch,
}

impl WatchHandle {
    /// Asks the watcher to finish. Returns at once; use `stop_and_join` before touching its files.
    pub fn stop(&self) {
        if let Ok(r) = self.running.lock() {
            r.ask_to_stop();
        }
    }

    fn take_join(&self) -> Option<std::thread::JoinHandle<()>> {
        let mut r = self.running.lock().ok()?;
        r.ask_to_stop();
        r.join.take()
    }

    fn lifecycle(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lifecycle.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stops the watcher and waits until its thread has ended (its last write is done).
    pub fn stop_and_join(&self) {
        let _serial = self.lifecycle();
        if let Some(join) = self.take_join() {
            let _ = join.join();
        }
    }

    /// Like `stop_and_join`, but gives up waiting after `limit` (a hung watcher must not hang the caller).
    /// Returns whether the thread had ended; when it had not, the thread stays the handle's watcher
    /// (told to stop) so nothing starts beside it.
    pub fn stop_and_join_within(&self, limit: Duration) -> bool {
        let _serial = self.lifecycle();
        self.join_within(limit)
    }

    fn join_within(&self, limit: Duration) -> bool {
        let Some(join) = self.take_join() else { return true };
        let deadline = std::time::Instant::now() + limit;
        while !join.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if join.is_finished() {
            let _ = join.join();
            return true;
        }
        if let Ok(mut r) = self.running.lock() {
            r.join = Some(join);
        }
        false
    }

    /// Starts the watcher again after `stop_and_join`; does nothing while one is running.
    pub fn resume(&self) {
        let _serial = self.lifecycle();
        let Ok(mut r) = self.running.lock() else { return };
        let ended = r.join.as_ref().is_some_and(|j| j.is_finished());
        if r.join.is_none() || ended {
            if let Some(join) = r.join.take() {
                let _ = join.join();
            }
            *r = (self.launch)();
        }
    }

    /// Stops whatever is running and starts a fresh watcher. When the old thread is still busy after
    /// `RESTART_WAIT` nothing is started (it would race the old one on the live session) and this
    /// answers false: try again in a moment.
    pub fn restart(&self) -> bool {
        self.restart_within(RESTART_WAIT)
    }

    fn restart_within(&self, limit: Duration) -> bool {
        let _serial = self.lifecycle();
        if !self.join_within(limit) {
            return false;
        }
        let Ok(mut r) = self.running.lock() else { return false };
        *r = (self.launch)();
        true
    }

    /// Starts a fresh watcher when the one held has ended on its own after being told to stop (a
    /// restart that was refused because it was busy). Returns whether it did.
    pub fn revive_if_exited(&self) -> bool {
        let _serial = self.lifecycle();
        let Ok(mut r) = self.running.lock() else { return false };
        let exited = r.stop.load(Ordering::SeqCst) && r.join.as_ref().is_some_and(|j| j.is_finished());
        if exited {
            if let Some(join) = r.join.take() {
                let _ = join.join();
            }
            *r = (self.launch)();
        }
        exited
    }

    /// Whether the held watcher has been told to stop but has not ended yet.
    pub fn stopping(&self) -> bool {
        self.running.lock().is_ok_and(|r| r.stop.load(Ordering::SeqCst) && r.join.is_some())
    }

    /// After a refused restart: waits (up to `total`) for the busy watcher to end and starts the new
    /// one then, so recording does not stay off until the next click.
    pub fn heal_after_refused_restart(&self, total: Duration, step: Duration) -> bool {
        let deadline = std::time::Instant::now() + total;
        while self.stopping() && std::time::Instant::now() < deadline {
            if self.revive_if_exited() {
                return true;
            }
            std::thread::sleep(step);
        }
        self.revive_if_exited()
    }

    #[cfg(test)]
    fn from_launch(launch: Launch) -> WatchHandle {
        WatchHandle { running: Mutex::new(launch()), lifecycle: Mutex::new(()), launch }
    }
}

const RESTART_WAIT: Duration = Duration::from_secs(3);

/// `app_handle` is `None` in the standalone smoke-test binary, `Some` in the real app.
pub fn spawn(db_path: PathBuf, data_dir: PathBuf, repo_root: PathBuf, app_handle: Option<tauri::AppHandle>) -> (WatchHandle, Arc<WatchDebug>) {
    let debug = Arc::new(WatchDebug::default());
    debug.attach_logs(repo_root.join("logs"));
    if let Some(app) = app_handle.clone() {
        debug.on_health(Arc::new(move |h: &WatcherHealth| publish_health(&app, h)));
    }
    let debug_for_launch = debug.clone();
    let launch: Launch = Box::new(move || {
        if !crate::platform::DESKTOP_LOOPS {
            debug_for_launch.set_health(WatcherHealth { state: WatcherState::Stopped, ..WatcherHealth::default() });
            debug_for_launch.log_line("no process watcher on this device");
            return Running { stop: Arc::new(AtomicBool::new(false)), join: None };
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (stop_for_thread, debug_for_thread) = (stop.clone(), debug_for_launch.clone());
        let (db_path, data_dir, repo_root, app_handle) = (db_path.clone(), data_dir.clone(), repo_root.clone(), app_handle.clone());
        let join = std::thread::spawn(move || {
            debug_for_thread.set_health(WatcherHealth::default());
            debug_for_thread.log_line(format!("watcher starting (Moth {})", env!("CARGO_PKG_VERSION")));
            let mut attempt = || run(&db_path, &data_dir, &repo_root, &stop_for_thread, &debug_for_thread, app_handle.as_ref());
            crate::watch_supervisor::supervise(&stop_for_thread, &debug_for_thread, &data_dir, &crate::watch_supervisor::real_delay, &mut attempt);
            debug_for_thread.log_line("watcher stopped");
        });
        Running { stop, join: Some(join) }
    });
    let running = Mutex::new(launch());
    (WatchHandle { running, lifecycle: Mutex::new(()), launch }, debug)
}

/// The app-side reaction to a health change: Settings and the tray read it from here.
fn publish_health(app: &tauri::AppHandle, health: &WatcherHealth) {
    use tauri::Manager;
    crate::watch_health::publish(health);
    let Some(state) = app.try_state::<crate::commands::AppState>() else { return };
    if let Ok(live) = state.open().map_err(anyhow::Error::msg).and_then(|c| crate::live::read_state(&c)) {
        crate::platform::tray_refresh(app, &live);
    }
}

/// Waits `total` on the watcher's own thread, or until `stop` is set: `ask_to_stop` unparks the thread.
pub(crate) fn sleep_checking_stop(stop: &AtomicBool, total: Duration) {
    let deadline = std::time::Instant::now() + total;
    while !stop.load(Ordering::SeqCst) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::park_timeout(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_handle(log: Arc<Mutex<Vec<&'static str>>>) -> WatchHandle {
        WatchHandle::from_launch(Box::new(move || {
            let stop = Arc::new(AtomicBool::new(false));
            let (flag, log) = (stop.clone(), log.clone());
            let join = std::thread::spawn(move || {
                while !flag.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(80));
                log.lock().unwrap().push("watcher last write");
            });
            Running { stop, join: Some(join) }
        }))
    }

    #[cfg(target_os = "linux")]
    fn sleeps_taken(total: Duration) -> u64 {
        let switches = || {
            let status = std::fs::read_to_string("/proc/thread-self/status").unwrap();
            status.lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:")).unwrap().trim().parse::<u64>().unwrap()
        };
        std::thread::spawn(move || {
            let before = switches();
            sleep_checking_stop(&AtomicBool::new(false), total);
            switches() - before
        })
        .join()
        .unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_wait_between_polls_wakes_once_not_twice_a_second() {
        let woke = sleeps_taken(Duration::from_secs(2));
        eprintln!("wakeups in a 2 s wait: {woke}");
        assert!(woke <= 2, "{woke} wakeups in a 2 s wait");
    }

    #[test]
    fn a_stop_ends_the_wait_between_polls_at_once() {
        let handle = WatchHandle::from_launch(Box::new(|| {
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let join = std::thread::spawn(move || sleep_checking_stop(&flag, Duration::from_secs(60)));
            Running { stop, join: Some(join) }
        }));
        std::thread::sleep(Duration::from_millis(120));
        let began = std::time::Instant::now();
        assert!(handle.stop_and_join_within(Duration::from_secs(5)));
        eprintln!("stop took {} ms", began.elapsed().as_millis());
        assert!(began.elapsed() < Duration::from_millis(200), "stop took {:?}", began.elapsed());
    }

    #[test]
    fn stop_and_join_returns_only_after_the_watchers_last_write() {
        let log = Arc::new(Mutex::new(vec![]));
        let handle = stub_handle(log.clone());
        handle.stop_and_join();
        log.lock().unwrap().push("backup");
        assert_eq!(*log.lock().unwrap(), vec!["watcher last write", "backup"]);
        handle.stop_and_join();
    }

    #[test]
    fn a_stopped_watcher_can_be_resumed_and_a_running_one_is_left_alone() {
        let log = Arc::new(Mutex::new(vec![]));
        let handle = stub_handle(log.clone());
        handle.resume();
        assert!(handle.running.lock().unwrap().join.is_some() && log.lock().unwrap().is_empty());
        handle.stop_and_join();
        assert!(handle.running.lock().unwrap().join.is_none());
        handle.resume();
        assert!(handle.running.lock().unwrap().join.is_some());
        handle.stop_and_join();
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[test]
    fn restart_replaces_a_running_watcher_with_a_fresh_one() {
        let log = Arc::new(Mutex::new(vec![]));
        let handle = stub_handle(log.clone());
        assert!(handle.restart());
        assert_eq!(*log.lock().unwrap(), vec!["watcher last write"], "the old one finished first");
        handle.stop_and_join();
        assert_eq!(log.lock().unwrap().len(), 2, "and a new one ran");
    }

    fn blocked_handle(gate: Arc<AtomicBool>, launches: Arc<std::sync::atomic::AtomicUsize>) -> WatchHandle {
        WatchHandle::from_launch(Box::new(move || {
            launches.fetch_add(1, Ordering::SeqCst);
            let stop = Arc::new(AtomicBool::new(false));
            let (flag, gate) = (stop.clone(), gate.clone());
            let join = std::thread::spawn(move || {
                while !flag.load(Ordering::SeqCst) || !gate.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            Running { stop, join: Some(join) }
        }))
    }

    #[test]
    fn restart_does_not_start_a_second_watcher_beside_one_that_is_still_busy() {
        let (gate, launches) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let handle = blocked_handle(gate.clone(), launches.clone());
        assert!(!handle.restart_within(Duration::from_millis(100)), "the old thread is blocked: refuse");
        assert_eq!(launches.load(Ordering::SeqCst), 1, "no second watcher");
        assert!(handle.running.lock().unwrap().join.is_some(), "the busy thread is still the handle's watcher");
        handle.resume();
        assert_eq!(launches.load(Ordering::SeqCst), 1, "resume does not start one beside it either");
        gate.store(true, Ordering::SeqCst);
        assert!(handle.restart_within(Duration::from_secs(5)));
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        handle.stop_and_join();
    }

    #[test]
    fn resume_replaces_a_watcher_that_ended_after_a_timed_out_stop() {
        let (gate, launches) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let handle = blocked_handle(gate.clone(), launches.clone());
        assert!(!handle.stop_and_join_within(Duration::from_millis(50)));
        gate.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !handle.running.lock().unwrap().join.as_ref().is_some_and(|j| j.is_finished()) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        handle.resume();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        handle.stop_and_join();
    }

    #[test]
    fn a_restart_waiting_on_a_busy_watcher_does_not_hold_up_stop() {
        let (gate, launches) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let handle = Arc::new(blocked_handle(gate.clone(), launches));
        let waiting = { let h = handle.clone(); std::thread::spawn(move || h.restart_within(Duration::from_millis(600))) };
        std::thread::sleep(Duration::from_millis(100));
        let began = std::time::Instant::now();
        handle.stop();
        assert!(began.elapsed() < Duration::from_millis(300), "stop() must not queue behind the join");
        assert!(!waiting.join().unwrap());
        gate.store(true, Ordering::SeqCst);
        handle.stop_and_join();
    }

    #[test]
    fn a_watcher_that_ended_after_a_refused_restart_is_replaced_without_another_click() {
        let (gate, launches) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let handle = Arc::new(blocked_handle(gate.clone(), launches.clone()));
        assert!(!handle.restart_within(Duration::from_millis(50)));
        assert!(handle.stopping() && !handle.revive_if_exited(), "still busy: nothing yet");
        let releasing = { let g = gate.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(150)); g.store(true, Ordering::SeqCst); }) };
        assert!(handle.heal_after_refused_restart(Duration::from_secs(5), Duration::from_millis(10)));
        releasing.join().unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert!(!handle.stopping() && !handle.revive_if_exited(), "the new one is left alone");
        handle.stop_and_join();
    }
}
