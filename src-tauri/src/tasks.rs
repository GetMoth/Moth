//! The registry of background work (A22, A09 full quiesce). Every loop, one-shot job and in-flight pass is
//! named here, so delete-all, a restore and the exit can ask all of it to be quiet and wait for it. The
//! rules (who may start, when work counts as settled, the log lines, the wording) are
//! `moth_core::background`. See src-tauri/README.md "Background work".

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use moth_core::background::{loop_line, quiesce_line, remaining_ms, wait_before, Ledger, LoopEvent, Refusal};

use crate::wiping::Wiping;

/// How far a quiet-down reaches. `Passes` parks the loops and waits for passes and jobs in flight (a
/// restore); `Everything` also pauses the services such as the watcher and the writer (delete-all).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Passes,
    Everything,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::Passes => "passes",
            Scope::Everything => "everything",
        }
    }
}

/// Something with its own thread and its own stop, such as the watcher: it is told to pause and to shut
/// down, and answers whether it settled within the time given.
pub struct Service {
    pub name: &'static str,
    pub pause: Box<dyn Fn(Duration) -> bool + Send + Sync>,
    pub resume: Box<dyn Fn() + Send + Sync>,
    pub shutdown: Box<dyn Fn(Duration) -> bool + Send + Sync>,
}

#[derive(Default)]
struct State {
    in_flight: Vec<&'static str>,
    alive: Vec<&'static str>,
    pauses: u32,
    stopping: bool,
    handles: Vec<std::thread::JoinHandle<()>>,
    services: Vec<Arc<Service>>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    wiping: Wiping,
}

/// Cheap to clone; one per process, kept as Tauri state.
#[derive(Clone)]
pub struct Tasks(Arc<Shared>);

/// Held while a pass or job runs. Dropping it tells whoever waits that this piece of work is done.
pub struct Work {
    tasks: Tasks,
    name: &'static str,
}

impl Work {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// True once a pause, the exit or a delete asks background work to wind down; check it between steps.
    pub fn cancelled(&self) -> bool {
        self.tasks.cancelled()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let mut state = self.tasks.lock();
        if let Some(at) = state.in_flight.iter().position(|n| *n == self.name) {
            state.in_flight.swap_remove(at);
        }
        drop(state);
        self.tasks.0.changed.notify_all();
    }
}

/// A quiet-down that settled. Dropping it lets the loops run again and resumes the services;
/// `keep` leaves everything quiet until the process ends.
pub struct Pause {
    tasks: Tasks,
    scope: Scope,
    paused: Vec<Arc<Service>>,
}

impl Pause {
    pub fn keep(self) {
        let mut this = std::mem::ManuallyDrop::new(self);
        this.paused.clear();
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        let mut state = self.tasks.lock();
        state.pauses = state.pauses.saturating_sub(1);
        drop(state);
        for service in self.paused.drain(..) {
            (service.resume)();
        }
        log::info!("resumed {}", moth_core::diag_log::fields(&[("scope", self.scope.name())]));
        self.tasks.0.changed.notify_all();
    }
}

/// Names of the work that did not settle in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck(pub Vec<String>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shutdown {
    pub stuck: Vec<String>,
}

struct Alive {
    tasks: Tasks,
    name: &'static str,
}

impl Drop for Alive {
    fn drop(&mut self) {
        let mut state = self.tasks.lock();
        if let Some(at) = state.alive.iter().position(|n| *n == self.name) {
            state.alive.swap_remove(at);
        }
        drop(state);
        self.tasks.0.changed.notify_all();
    }
}

impl Tasks {
    /// The registry kept as Tauri state.
    pub fn of(app: &tauri::AppHandle) -> Option<Tasks> {
        use tauri::Manager;
        app.try_state::<Tasks>().map(|t| t.inner().clone())
    }

    pub fn new(wiping: Wiping) -> Tasks {
        Tasks(Arc::new(Shared { state: Mutex::new(State::default()), changed: Condvar::new(), wiping }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn ledger(&self, state: &State) -> Ledger {
        Ledger { in_flight: state.in_flight.len() as u32, pauses: state.pauses, stopping: state.stopping, wiping: self.0.wiping.active() }
    }

    pub fn cancelled(&self) -> bool {
        let state = self.lock();
        self.ledger(&state).cancelled()
    }

    /// Starts a piece of work if nothing asks the background to be quiet. The state lock is never held
    /// while the work runs, so entering is always quick.
    pub fn enter(&self, name: &'static str) -> Result<Work, Refusal> {
        let mut state = self.lock();
        self.ledger(&state).admit()?;
        state.in_flight.push(name);
        Ok(Work { tasks: self.clone(), name })
    }

    pub fn running(&self) -> Vec<&'static str> {
        self.lock().in_flight.clone()
    }

    pub fn threads(&self) -> Vec<&'static str> {
        self.lock().alive.clone()
    }

    pub fn add_service(&self, service: Service) {
        self.lock().services.push(Arc::new(service));
    }

    fn sleep(&self, wait: Duration) -> bool {
        let state = self.lock();
        let (state, _) = self.0.changed.wait_timeout_while(state, wait, |s| !s.stopping).unwrap_or_else(|p| p.into_inner());
        !state.stopping
    }

    pub fn is_stopping(&self) -> bool {
        self.lock().stopping
    }

    pub(crate) fn start_thread(&self, name: &'static str, run: impl FnOnce() + Send + 'static) -> bool {
        {
            let mut state = self.lock();
            if state.stopping {
                return false;
            }
            state.alive.push(name);
        }
        let guard = Alive { tasks: self.clone(), name };
        let spawned = std::thread::Builder::new().name(format!("moth-{name}")).spawn(move || {
            let _alive = guard;
            run();
        });
        match spawned {
            Ok(handle) => {
                let mut state = self.lock();
                state.handles.retain(|h| !h.is_finished());
                state.handles.push(handle);
                true
            }
            Err(e) => {
                log::warn!("cannot start a thread {}", moth_core::diag_log::fields(&[("loop", name), ("reason", &e.to_string())]));
                false
            }
        }
    }

    /// A loop: waits `first`, runs the body, waits `every`, and so on until the exit. A pass that is not
    /// admitted (paused, wiping) is skipped and logged; a pass that panics is logged and the loop goes on.
    pub fn spawn_loop(&self, name: &'static str, first: Duration, every: Duration, mut body: impl FnMut(&Work) + Send + 'static) -> bool {
        let tasks = self.clone();
        self.start_thread(name, move || {
            log::info!("{}", loop_line(name, &LoopEvent::Started { every_s: every.as_secs() }));
            let (mut done, mut passes, mut skipped) = (0u64, 0u64, 0u64);
            loop {
                let wait = wait_before(done, first.as_millis() as u64, every.as_millis() as u64);
                if !tasks.sleep(Duration::from_millis(wait)) {
                    break;
                }
                done += 1;
                match tasks.enter(name) {
                    Err(Refusal::Stopping) => break,
                    Err(why) => {
                        skipped += 1;
                        log::info!("{}", loop_line(name, &LoopEvent::PassSkipped { reason: why.reason() }));
                    }
                    Ok(work) => {
                        let started = Instant::now();
                        match catch_unwind(AssertUnwindSafe(|| body(&work))) {
                            Ok(()) => log::debug!("{}", loop_line(name, &LoopEvent::PassEnd { ms: started.elapsed().as_millis() as u64 })),
                            Err(_) => log::warn!("{}", loop_line(name, &LoopEvent::PassPanicked)),
                        }
                        passes += 1;
                    }
                }
            }
            log::info!("{}", loop_line(name, &LoopEvent::Stopped { passes, skipped }));
        })
    }

    /// A one-shot job on its own thread, counted as in flight from the moment it is asked for. False when
    /// the background is quiet (the skip is logged) or the thread could not start.
    pub fn spawn_job(&self, name: &'static str, body: impl FnOnce(&Work) + Send + 'static) -> bool {
        let work = match self.enter(name) {
            Ok(work) => work,
            Err(why) => {
                log::info!("{}", loop_line(name, &LoopEvent::PassSkipped { reason: why.reason() }));
                return false;
            }
        };
        self.start_thread(name, move || {
            if catch_unwind(AssertUnwindSafe(|| body(&work))).is_err() {
                log::warn!("{}", loop_line(name, &LoopEvent::PassPanicked));
            }
        })
    }

    /// Asks the background to be quiet and waits, up to `limit`, until nothing is in flight. On time-out
    /// nothing stays paused and the names of what was still running come back.
    pub fn pause(&self, scope: Scope, limit: Duration) -> Result<Pause, Stuck> {
        let started = Instant::now();
        let limit_ms = limit.as_millis() as u64;
        let services: Vec<Arc<Service>> = if scope == Scope::Everything { self.lock().services.clone() } else { Vec::new() };
        {
            let mut state = self.lock();
            state.pauses += 1;
        }
        self.0.changed.notify_all();
        let mut paused = Vec::new();
        let mut stuck: Vec<String> = Vec::new();
        for service in &services {
            let left = remaining_ms(0, limit_ms, started.elapsed().as_millis() as u64);
            paused.push(service.clone());
            if !(service.pause)(Duration::from_millis(left)) {
                stuck.push(service.name.to_string());
            }
        }
        let mut state = self.lock();
        loop {
            if state.in_flight.is_empty() {
                break;
            }
            let left = remaining_ms(0, limit_ms, started.elapsed().as_millis() as u64);
            if left == 0 {
                stuck.extend(state.in_flight.iter().map(|n| n.to_string()));
                break;
            }
            state = self.0.changed.wait_timeout(state, Duration::from_millis(left)).unwrap_or_else(|p| p.into_inner()).0;
        }
        let waited = started.elapsed().as_millis() as u64;
        stuck.sort();
        stuck.dedup();
        log::info!("quiesce {}", quiesce_line(scope.name(), waited, &stuck));
        if stuck.is_empty() {
            drop(state);
            return Ok(Pause { tasks: self.clone(), scope, paused });
        }
        state.pauses = state.pauses.saturating_sub(1);
        drop(state);
        for service in paused {
            (service.resume)();
        }
        self.0.changed.notify_all();
        Err(Stuck(stuck))
    }

    /// The exit: no new work starts, loops end at once, passes in flight see `cancelled`, services shut
    /// down. Waits up to `limit` for every thread to end and reports the names of those that did not.
    pub fn shutdown(&self, limit: Duration) -> Shutdown {
        let started = Instant::now();
        let limit_ms = limit.as_millis() as u64;
        let services = {
            let mut state = self.lock();
            state.stopping = true;
            state.services.clone()
        };
        self.0.changed.notify_all();
        let mut stuck: Vec<String> = Vec::new();
        for service in &services {
            let left = remaining_ms(0, limit_ms, started.elapsed().as_millis() as u64);
            if !(service.shutdown)(Duration::from_millis(left)) {
                stuck.push(service.name.to_string());
            }
        }
        let mut state = self.lock();
        let handles = loop {
            if state.alive.is_empty() && state.in_flight.is_empty() {
                break Some(std::mem::take(&mut state.handles));
            }
            let left = remaining_ms(0, limit_ms, started.elapsed().as_millis() as u64);
            if left == 0 {
                stuck.extend(state.alive.iter().map(|n| n.to_string()));
                stuck.extend(state.in_flight.iter().map(|n| n.to_string()));
                break None;
            }
            state = self.0.changed.wait_timeout(state, Duration::from_millis(left)).unwrap_or_else(|p| p.into_inner()).0;
        };
        drop(state);
        for handle in handles.into_iter().flatten() {
            let _ = handle.join();
        }
        stuck.sort();
        stuck.dedup();
        log::info!("quiesce {}", quiesce_line("shutdown", started.elapsed().as_millis() as u64, &stuck));
        Shutdown { stuck }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    const BOUND: Duration = Duration::from_secs(2);

    fn tasks() -> Tasks {
        Tasks::new(Wiping::default())
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let give_up = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < give_up, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_loop_runs_passes_on_its_interval_and_ends_on_shutdown_within_a_bound() {
        let tasks = tasks();
        let count = Arc::new(AtomicU32::new(0));
        let c = count.clone();
        assert!(tasks.spawn_loop("test_loop", Duration::from_millis(5), Duration::from_millis(10), move |_| {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        until("passes ran", || count.load(Ordering::SeqCst) >= 3);
        let asked = Instant::now();
        let report = tasks.shutdown(BOUND);
        assert!(report.stuck.is_empty(), "{report:?}");
        assert!(asked.elapsed() < BOUND);
        assert!(tasks.threads().is_empty());
        let after = count.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(count.load(Ordering::SeqCst), after, "no pass starts after the exit");
    }

    #[test]
    fn a_loop_waiting_out_a_long_interval_still_stops_at_once() {
        let tasks = tasks();
        assert!(tasks.spawn_loop("sleepy", Duration::from_secs(3600), Duration::from_secs(3600), |_| panic!("never runs")));
        let asked = Instant::now();
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
        assert!(asked.elapsed() < Duration::from_secs(1), "the wait is woken, not waited out");
    }

    #[test]
    fn shutdown_tells_a_pass_in_flight_to_stop_and_waits_for_it() {
        let tasks = tasks();
        let saw_cancel = Arc::new(AtomicBool::new(false));
        let started = Arc::new(AtomicBool::new(false));
        let (saw, go) = (saw_cancel.clone(), started.clone());
        tasks.spawn_loop("long_pass", Duration::ZERO, Duration::from_secs(60), move |work| {
            go.store(true, Ordering::SeqCst);
            while !work.cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(30));
            saw.store(true, Ordering::SeqCst);
        });
        until("pass began", || started.load(Ordering::SeqCst));
        let report = tasks.shutdown(BOUND);
        assert!(report.stuck.is_empty());
        assert!(saw_cancel.load(Ordering::SeqCst), "the pass finished its wind-down before shutdown returned");
    }

    #[test]
    fn a_pause_parks_the_loops_waits_for_a_pass_in_flight_and_resume_lets_them_go_on() {
        let tasks = tasks();
        let count = Arc::new(AtomicU32::new(0));
        let inside = Arc::new(AtomicBool::new(false));
        let (c, i) = (count.clone(), inside.clone());
        tasks.spawn_loop("parked", Duration::from_millis(5), Duration::from_millis(10), move |work| {
            i.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(60));
            if !work.cancelled() {
                c.fetch_add(1, Ordering::SeqCst);
            }
            i.store(false, Ordering::SeqCst);
        });
        until("a pass is running", || inside.load(Ordering::SeqCst));
        let pause = tasks.pause(Scope::Passes, BOUND).expect("settles once the pass ends");
        assert!(!inside.load(Ordering::SeqCst), "the pause returned only after the pass ended");
        assert!(tasks.running().is_empty());
        let frozen = count.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(count.load(Ordering::SeqCst), frozen, "no pass runs while paused");
        drop(pause);
        until("passes resume", || count.load(Ordering::SeqCst) > frozen);
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
    }

    #[test]
    fn a_pause_that_cannot_settle_gives_up_in_time_names_the_work_and_leaves_nothing_paused() {
        let tasks = tasks();
        let work = tasks.enter("stubborn").unwrap();
        let asked = Instant::now();
        let stuck = tasks.pause(Scope::Passes, Duration::from_millis(100)).err().expect("cannot settle");
        assert_eq!(stuck, Stuck(vec!["stubborn".into()]));
        assert!(asked.elapsed() < Duration::from_secs(1));
        drop(work);
        assert!(tasks.enter("again").is_ok(), "a failed pause leaves the background free");
    }

    #[test]
    fn nothing_new_starts_while_paused_wiping_or_stopping_and_the_reason_is_named() {
        let wiping = Wiping::default();
        let tasks = Tasks::new(wiping.clone());
        let pause = tasks.pause(Scope::Passes, BOUND).unwrap();
        assert_eq!(tasks.enter("a").err(), Some(Refusal::Paused));
        assert!(!tasks.spawn_job("job", |_| panic!("must not run")));
        drop(pause);
        wiping.begin();
        assert_eq!(tasks.enter("a").err(), Some(Refusal::Wiping));
        wiping.end();
        tasks.shutdown(BOUND);
        assert_eq!(tasks.enter("a").err(), Some(Refusal::Stopping));
        assert!(!tasks.spawn_loop("late", Duration::ZERO, Duration::ZERO, |_| {}), "no loop is started after the exit");
    }

    #[test]
    fn a_job_counts_as_in_flight_from_the_moment_it_is_asked_for() {
        let tasks = tasks();
        let release = Arc::new(AtomicBool::new(false));
        let r = release.clone();
        assert!(tasks.spawn_job("slow_job", move |_| {
            while !r.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        assert_eq!(tasks.running(), ["slow_job"]);
        assert!(tasks.pause(Scope::Passes, Duration::from_millis(50)).is_err());
        release.store(true, Ordering::SeqCst);
        assert!(tasks.pause(Scope::Passes, BOUND).is_ok());
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
    }

    #[test]
    fn a_pass_that_panics_is_logged_and_the_loop_goes_on() {
        let tasks = tasks();
        let count = Arc::new(AtomicU32::new(0));
        let c = count.clone();
        tasks.spawn_loop("brittle", Duration::from_millis(1), Duration::from_millis(5), move |_| {
            if c.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("first pass fails");
            }
        });
        until("a second pass ran", || count.load(Ordering::SeqCst) >= 2);
        assert!(tasks.running().is_empty() || tasks.running() == ["brittle"]);
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
    }

    #[test]
    fn a_pass_asking_for_a_pause_does_not_deadlock_but_gives_up_in_time() {
        let tasks = tasks();
        let outcome: Arc<Mutex<Option<bool>>> = Arc::default();
        let (t, o) = (tasks.clone(), outcome.clone());
        tasks.spawn_loop("selfish", Duration::ZERO, Duration::from_secs(60), move |_| {
            let result = t.pause(Scope::Passes, Duration::from_millis(100));
            *o.lock().unwrap() = Some(result.is_err());
        });
        until("the pass finished", || outcome.lock().unwrap().is_some());
        assert_eq!(*outcome.lock().unwrap(), Some(true));
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
    }

    #[test]
    fn services_are_paused_for_everything_only_resumed_when_the_pause_ends_and_shut_down_at_exit() {
        let tasks = tasks();
        let log: Arc<Mutex<Vec<&'static str>>> = Arc::default();
        let (a, b, c) = (log.clone(), log.clone(), log.clone());
        tasks.add_service(Service {
            name: "watcher",
            pause: Box::new(move |_| {
                a.lock().unwrap().push("pause");
                true
            }),
            resume: Box::new(move || b.lock().unwrap().push("resume")),
            shutdown: Box::new(move |_| {
                c.lock().unwrap().push("shutdown");
                true
            }),
        });
        drop(tasks.pause(Scope::Passes, BOUND).unwrap());
        assert!(log.lock().unwrap().is_empty(), "a restore leaves the watcher alone");
        drop(tasks.pause(Scope::Everything, BOUND).unwrap());
        assert_eq!(*log.lock().unwrap(), ["pause", "resume"]);
        tasks.pause(Scope::Everything, BOUND).unwrap().keep();
        assert_eq!(log.lock().unwrap().len(), 3, "a kept pause does not resume");
        assert!(tasks.shutdown(BOUND).stuck.is_empty());
        assert_eq!(log.lock().unwrap().last(), Some(&"shutdown"));
    }

    #[test]
    fn a_service_that_will_not_pause_makes_the_pause_fail_and_the_others_are_resumed() {
        let tasks = tasks();
        let resumed = Arc::new(AtomicU32::new(0));
        let r = resumed.clone();
        tasks.add_service(Service { name: "stuck_service", pause: Box::new(|_| false), resume: Box::new(move || { r.fetch_add(1, Ordering::SeqCst); }), shutdown: Box::new(|_| true) });
        let err = tasks.pause(Scope::Everything, Duration::from_millis(100)).err().unwrap();
        assert_eq!(err, Stuck(vec!["stuck_service".into()]));
        assert_eq!(resumed.load(Ordering::SeqCst), 1);
        assert_eq!(tasks.enter("free").map(|_| ()).err(), None);
    }

    fn rs_files(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                rs_files(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn every_lock_in_the_source_is_in_the_lock_table() {
        let readme = include_str!("../README.md");
        let mut files = Vec::new();
        rs_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut missing = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for line in text.lines() {
                let line = line.trim_start();
                let Some(rest) = line.strip_prefix("pub(crate) static ").or_else(|| line.strip_prefix("pub static ")).or_else(|| line.strip_prefix("static ")) else { continue };
                let Some((name, kind)) = rest.split_once(':') else { continue };
                if ["Mutex", "RwLock", "LazyLock"].iter().any(|k| kind.contains(k)) && !readme.contains(&format!("| `{}` |", name.trim())) {
                    missing.push(format!("{} in {}", name.trim(), file.display()));
                }
            }
        }
        assert!(missing.is_empty(), "add these to the lock table in src-tauri/README.md: {missing:?}");
    }
}
