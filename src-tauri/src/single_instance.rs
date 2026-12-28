//! One Moth per data folder, newest wins: a second Moth asks the running one to quit and takes over.
//! See src-tauri/README.md "One Moth at a time (newest wins)".

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const LOCK_NAME: &str = "instance.lock";
pub const PID_NAME: &str = "instance.pid";
pub const TAKEOVER_NAME: &str = "instance.takeover";
/// Files of this module, never part of a backup, export or wipe.
pub const RUNTIME_FILES: [&str; 3] = [LOCK_NAME, PID_NAME, TAKEOVER_NAME];

const STALE_REQUEST_SECS: i64 = 60;
const POLL: Duration = Duration::from_millis(100);
pub const KILL_WAIT: Duration = Duration::from_secs(5);
pub const TAKEOVER_WAIT: Duration = Duration::from_secs(15);
pub const WATCH_INTERVAL: Duration = Duration::from_millis(300);
/// Whether `claim` starts the takeover watch on this platform.
pub const WATCHES_FOR_TAKEOVER: bool = watches_for_takeover(cfg!(target_os = "android"));

/// No watch on Android: the OS keeps one process per app, so no second Moth can ask.
pub const fn watches_for_takeover(android: bool) -> bool {
    !android
}

/// What the module needs to know about processes; faked in tests.
pub trait Processes {
    fn is_alive(&self, pid: u32) -> bool;
    /// The executable file name of `pid`, `None` when unknown or unreadable.
    fn exe_name(&self, pid: u32) -> Option<String>;
    fn own_exe_name(&self) -> Option<String>;
    fn kill(&self, pid: u32) -> bool;
}

/// The lock; dropping it (or the process ending) releases it.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    dir: PathBuf,
}

impl InstanceLock {
    pub fn release(self) {
        let _ = std::fs::remove_file(self.dir.join(PID_NAME));
    }
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    Io(String),
    /// The old Moth never let go and could not be verified as Moth, so nothing was touched.
    HeldByUnverified,
    /// The old Moth was verified and told to end, but still holds the lock.
    StillHeld,
}

impl Failure {
    pub fn message(&self, lang: moth_core::i18n::Lang) -> String {
        use moth_core::i18n::{tr, tr_with};
        match self {
            Failure::Io(e) => tr_with(lang, "Moth couldn't tell whether another Moth is already open ({}). Open Moth again.", &[e]),
            Failure::HeldByUnverified => tr(lang, "Another Moth is already open and isn't responding. Close it, then open Moth again."),
            Failure::StillHeld => tr(lang, "The other Moth didn't close in time. Close it, then open Moth again."),
        }
    }
}

fn open_lock_file(dir: &Path) -> std::io::Result<File> {
    std::fs::create_dir_all(dir)?;
    OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK_NAME))
}

/// `Ok(None)` when someone else holds the lock.
pub fn try_acquire(dir: &Path, own_pid: u32) -> std::io::Result<Option<InstanceLock>> {
    let file = open_lock_file(dir)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    std::fs::write(dir.join(PID_NAME), own_pid.to_string())?;
    Ok(Some(InstanceLock { _file: file, dir: dir.to_path_buf() }))
}

pub fn parse_request(text: &str) -> Option<(u32, i64)> {
    let mut parts = text.split_whitespace();
    let (pid, ts) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    parts.next().is_none().then_some((pid, ts))
}

pub fn request_takeover(dir: &Path, own_pid: u32, now: i64) -> std::io::Result<()> {
    let mut f = File::create(dir.join(TAKEOVER_NAME))?;
    write!(f, "{own_pid} {now}")
}

fn read_request(dir: &Path) -> Option<(u32, i64)> {
    parse_request(&std::fs::read_to_string(dir.join(TAKEOVER_NAME)).ok()?)
}

fn is_stale(ts: i64, now: i64) -> bool {
    (now - ts).abs() > STALE_REQUEST_SECS
}

/// True when a fresh request from another, living Moth is waiting. Stale or dead-pid requests are deleted.
pub fn takeover_requested(dir: &Path, own_pid: u32, now: i64, procs: &dyn Processes) -> bool {
    let path = dir.join(TAKEOVER_NAME);
    if !path.exists() {
        return false;
    }
    match read_request(dir) {
        Some((pid, _)) if pid == own_pid => false,
        Some((pid, ts)) if !is_stale(ts, now) && procs.is_alive(pid) => true,
        _ => {
            let _ = std::fs::remove_file(path);
            false
        }
    }
}

/// Removes the takeover file only if it is this process's own request (or unreadable/stale).
fn clear_own_request(dir: &Path, own_pid: u32, now: i64) {
    let ours_or_junk = match read_request(dir) {
        Some((pid, ts)) => pid == own_pid || is_stale(ts, now),
        None => true,
    };
    if ours_or_junk {
        let _ = std::fs::remove_file(dir.join(TAKEOVER_NAME));
    }
}

fn strip_deleted(name: &str) -> &str {
    name.strip_suffix(" (deleted)").unwrap_or(name)
}

/// A pid may be ended only if its executable name equals ours.
pub fn pid_is_this_app(pid: u32, own_pid: u32, procs: &dyn Processes) -> bool {
    if pid == own_pid || pid == 0 {
        return false;
    }
    match (procs.exe_name(pid), procs.own_exe_name()) {
        (Some(theirs), Some(ours)) => strip_deleted(&theirs) == strip_deleted(&ours),
        _ => false,
    }
}

fn read_holder_pid(dir: &Path) -> Option<u32> {
    std::fs::read_to_string(dir.join(PID_NAME)).ok()?.trim().parse().ok()
}

fn wait_for_lock(dir: &Path, own_pid: u32, limit: Duration) -> Result<Option<InstanceLock>, Failure> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(lock) = try_acquire(dir, own_pid).map_err(|e| Failure::Io(e.to_string()))? {
            return Ok(Some(lock));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
}

/// Newest wins. Free lock: take it. Held: ask the holder to quit, wait, and only after the timeout
/// end the holder if (and only if) it verifiably is this app. Nothing is ever deleted on failure
/// except this process's own request file.
pub fn acquire(dir: &Path, own_pid: u32, now: i64, wait: Duration, kill_wait: Duration, procs: &dyn Processes) -> Result<InstanceLock, Failure> {
    if let Some(lock) = try_acquire(dir, own_pid).map_err(|e| Failure::Io(e.to_string()))? {
        clear_own_request(dir, own_pid, now);
        return Ok(lock);
    }
    request_takeover(dir, own_pid, now).map_err(|e| Failure::Io(e.to_string()))?;
    if let Some(lock) = wait_for_lock(dir, own_pid, wait)? {
        clear_own_request(dir, own_pid, now);
        return Ok(lock);
    }
    log::warn!("the running Moth did not quit within {wait:?}");
    let outcome = end_verified_holder(dir, own_pid, kill_wait, procs);
    if outcome.is_err() {
        let _ = std::fs::remove_file(dir.join(TAKEOVER_NAME));
    }
    outcome
}

fn end_verified_holder(dir: &Path, own_pid: u32, kill_wait: Duration, procs: &dyn Processes) -> Result<InstanceLock, Failure> {
    let Some(pid) = read_holder_pid(dir).filter(|p| pid_is_this_app(*p, own_pid, procs)) else {
        return Err(Failure::HeldByUnverified);
    };
    log::warn!("ending the unresponsive Moth (pid {pid})");
    procs.kill(pid);
    match wait_for_lock(dir, own_pid, kill_wait)? {
        Some(lock) => {
            let _ = std::fs::remove_file(dir.join(TAKEOVER_NAME));
            Ok(lock)
        }
        None => Err(Failure::StillHeld),
    }
}

/// Polls for a takeover request; on the first one calls `on_takeover` once and stops. One `exists`
/// check per tick while idle.
pub fn watch_for_takeover(dir: PathBuf, own_pid: u32, interval: Duration, procs: impl Processes + Send + 'static, on_takeover: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || loop {
        std::thread::sleep(interval);
        if takeover_requested(&dir, own_pid, chrono::Utc::now().timestamp(), &procs) {
            let _ = std::fs::remove_file(dir.join(TAKEOVER_NAME));
            on_takeover();
            return;
        }
    })
}

/// Holds the lock for the process lifetime; managed by Tauri so `release` can run after the watcher has stopped.
#[derive(Default)]
pub struct InstanceHolder(std::sync::Mutex<Option<InstanceLock>>);

/// Takes the lock (taking over from a running Moth), then starts the thread that quits this Moth
/// when a newer one asks. `false` means startup must not continue; the error dialog is already up.
pub fn claim(app: &tauri::AppHandle, data_dir: &Path) -> bool {
    use tauri::Manager;
    let (pid, now) = (std::process::id(), chrono::Utc::now().timestamp());
    match acquire(data_dir, pid, now, TAKEOVER_WAIT, KILL_WAIT, &SystemProcesses) {
        Ok(lock) => {
            let holder = InstanceHolder::default();
            *holder.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(lock);
            app.manage(holder);
            if WATCHES_FOR_TAKEOVER {
                let handle = app.clone();
                watch_for_takeover(data_dir.to_path_buf(), pid, WATCH_INTERVAL, SystemProcesses, move || handle.exit(0));
            }
            true
        }
        Err(failure) => {
            log::error!("not starting: {failure:?}");
            show_failure(app, &failure, stored_language(data_dir));
            false
        }
    }
}

/// The dialog is not blocking: setup runs on the main thread, which the dialog needs. Closing it ends the process.
fn show_failure(app: &tauri::AppHandle, failure: &Failure, lang: moth_core::i18n::Lang) {
    show_fatal(app, failure.message(lang));
}

/// The language saved in the database, read before anything else is open; English when it can't be read.
fn stored_language(data_dir: &Path) -> moth_core::i18n::Lang {
    rusqlite::Connection::open_with_flags(data_dir.join("moth.sqlite3"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map(|conn| crate::repo::language(&conn))
        .unwrap_or_default()
}

/// An error dialog whose closing ends the process, for a start that cannot go on.
pub fn show_fatal(app: &tauri::AppHandle, message: impl Into<String>) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    app.dialog().message(message.into()).title("Moth").kind(MessageDialogKind::Error).show(|_| std::process::exit(1));
}

/// After the watcher has stopped: lets a waiting newer Moth start.
pub fn release(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(holder) = app.try_state::<InstanceHolder>() else { return };
    let taken = holder.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(lock) = taken {
        lock.release();
    }
}

pub struct SystemProcesses;

impl SystemProcesses {
    fn refreshed(pid: u32) -> Option<sysinfo::System> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        let mut sys = sysinfo::System::new().ok()?;
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true, kind);
        Some(sys)
    }
}

impl Processes for SystemProcesses {
    fn is_alive(&self, pid: u32) -> bool {
        Self::refreshed(pid).is_some_and(|sys| sys.process(sysinfo::Pid::from_u32(pid)).is_some())
    }

    fn exe_name(&self, pid: u32) -> Option<String> {
        let sys = Self::refreshed(pid)?;
        let exe = sys.process(sysinfo::Pid::from_u32(pid))?.exe()?;
        Some(exe.file_name()?.to_string_lossy().into_owned())
    }

    fn own_exe_name(&self) -> Option<String> {
        Some(std::env::current_exe().ok()?.file_name()?.to_string_lossy().into_owned())
    }

    fn kill(&self, pid: u32) -> bool {
        Self::refreshed(pid).is_some_and(|sys| sys.process(sysinfo::Pid::from_u32(pid)).is_some_and(|p| p.kill()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Fake {
        table: Arc<Mutex<HashMap<u32, String>>>,
        killed: Arc<Mutex<Vec<u32>>>,
        own: Option<String>,
    }

    impl Fake {
        fn with(pids: &[(u32, &str)]) -> Fake {
            let table = pids.iter().map(|(p, n)| (*p, n.to_string())).collect();
            Fake { table: Arc::new(Mutex::new(table)), killed: Arc::default(), own: Some("moth".to_string()) }
        }
    }

    impl Processes for Fake {
        fn is_alive(&self, pid: u32) -> bool {
            self.table.lock().unwrap().contains_key(&pid)
        }
        fn exe_name(&self, pid: u32) -> Option<String> {
            self.table.lock().unwrap().get(&pid).cloned()
        }
        fn own_exe_name(&self) -> Option<String> {
            self.own.clone()
        }
        fn kill(&self, pid: u32) -> bool {
            self.killed.lock().unwrap().push(pid);
            false
        }
    }

    #[test]
    fn the_failure_is_worded_in_the_saved_language_or_english_without_a_database() {
        let dir = scratch("lang");
        assert_eq!(stored_language(&dir), moth_core::i18n::Lang::English);
        assert_eq!(Failure::StillHeld.message(stored_language(&dir)), "The other Moth didn't close in time. Close it, then open Moth again.");
        {
            let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
            crate::repo::set_settings_value(&conn, &crate::repo::current_user(&conn).unwrap(), "language", "de").unwrap();
        }
        let de = stored_language(&dir);
        assert_eq!(de, moth_core::i18n::Lang::German);
        let io = Failure::Io("os error 5".into()).message(de);
        assert!(io.contains("os error 5") && !io.contains("couldn't tell"), "{io}");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-single-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_free_lock_is_taken_and_records_the_pid() {
        let dir = scratch("free");
        let lock = try_acquire(&dir, 11).unwrap().expect("free");
        assert_eq!(read_holder_pid(&dir), Some(11));
        drop(lock);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_lock_is_released_when_the_holder_drops() {
        let dir = scratch("drop");
        let first = try_acquire(&dir, 1).unwrap().unwrap();
        assert!(try_acquire(&dir, 2).unwrap().is_none());
        drop(first);
        assert!(try_acquire(&dir, 2).unwrap().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_acquire_while_held_requests_a_takeover_and_gets_the_lock_when_the_holder_leaves() {
        let dir = scratch("takeover");
        let holder = try_acquire(&dir, 1).unwrap().unwrap();
        let fake = Fake::with(&[(2, "moth")]);
        let now = chrono::Utc::now().timestamp();
        let quit = Arc::new(AtomicBool::new(false));
        let (quit_flag, holder_dir) = (quit.clone(), dir.clone());
        let slot = Arc::new(Mutex::new(Some(holder)));
        let slot_for_thread = slot.clone();
        let watcher = watch_for_takeover(holder_dir, 1, Duration::from_millis(20), fake.clone(), move || {
            quit_flag.store(true, Ordering::SeqCst);
            slot_for_thread.lock().unwrap().take();
        });
        let lock = acquire(&dir, 2, now, Duration::from_secs(5), Duration::ZERO, &fake).expect("takes over");
        watcher.join().unwrap();
        assert!(quit.load(Ordering::SeqCst));
        assert_eq!(read_holder_pid(&dir), Some(2));
        assert!(!dir.join(TAKEOVER_NAME).exists());
        drop(lock);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_request_from_the_holders_own_pid_is_ignored() {
        let dir = scratch("own");
        request_takeover(&dir, 7, 1000).unwrap();
        assert!(!takeover_requested(&dir, 7, 1000, &Fake::with(&[(7, "moth")])));
        assert!(dir.join(TAKEOVER_NAME).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_fresh_request_from_a_living_other_pid_is_honoured() {
        let dir = scratch("fresh");
        request_takeover(&dir, 8, 1000).unwrap();
        assert!(takeover_requested(&dir, 7, 1030, &Fake::with(&[(8, "moth")])));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_stale_or_dead_pid_request_is_ignored_and_removed() {
        let dir = scratch("stale");
        request_takeover(&dir, 8, 1000).unwrap();
        assert!(!takeover_requested(&dir, 7, 1000 + 61, &Fake::with(&[(8, "moth")])));
        assert!(!dir.join(TAKEOVER_NAME).exists());
        request_takeover(&dir, 9, 1000).unwrap();
        assert!(!takeover_requested(&dir, 7, 1000, &Fake::with(&[])));
        assert!(!dir.join(TAKEOVER_NAME).exists());
        std::fs::write(dir.join(TAKEOVER_NAME), "garbage").unwrap();
        assert!(!takeover_requested(&dir, 7, 1000, &Fake::with(&[])));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_takeover_watch_runs_on_desktop_and_not_on_android() {
        assert!(watches_for_takeover(false));
        assert!(!watches_for_takeover(true));
        assert_eq!(WATCHES_FOR_TAKEOVER, !cfg!(target_os = "android"));
    }

    #[test]
    fn request_text_parses_strictly() {
        assert_eq!(parse_request("12 345"), Some((12, 345)));
        assert_eq!(parse_request("12"), None);
        assert_eq!(parse_request("12 345 6"), None);
        assert_eq!(parse_request("x 1"), None);
    }

    #[test]
    fn pid_verification_refuses_a_different_executable_unknown_pids_and_itself() {
        let fake = Fake::with(&[(5, "moth"), (6, "firefox"), (7, "moth (deleted)")]);
        assert!(pid_is_this_app(5, 1, &fake));
        assert!(pid_is_this_app(7, 1, &fake));
        assert!(!pid_is_this_app(6, 1, &fake));
        assert!(!pid_is_this_app(99, 1, &fake));
        assert!(!pid_is_this_app(5, 5, &fake));
        assert!(!pid_is_this_app(0, 1, &fake));
        let no_own = Fake { own: None, ..Fake::with(&[(5, "moth")]) };
        assert!(!pid_is_this_app(5, 1, &no_own));
    }

    #[test]
    fn a_holder_that_never_quits_and_is_not_moth_is_left_alone_and_nothing_is_deleted() {
        let dir = scratch("timeout");
        let holder = try_acquire(&dir, 4242).unwrap().unwrap();
        std::fs::write(dir.join("moth.sqlite3"), "data").unwrap();
        let fake = Fake::with(&[(4242, "firefox")]);
        let err = acquire(&dir, 2, 1000, Duration::from_millis(250), Duration::ZERO, &fake).unwrap_err();
        assert_eq!(err, Failure::HeldByUnverified);
        assert!(fake.killed.lock().unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(dir.join("moth.sqlite3")).unwrap(), "data");
        assert_eq!(read_holder_pid(&dir), Some(4242));
        assert!(!dir.join(TAKEOVER_NAME).exists());
        drop(holder);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_verified_hung_holder_is_ended_but_a_kill_that_does_nothing_reports_still_held() {
        let dir = scratch("kill");
        let holder = try_acquire(&dir, 4242).unwrap().unwrap();
        let fake = Fake::with(&[(4242, "moth")]);
        let err = acquire(&dir, 2, 1000, Duration::from_millis(150), Duration::from_millis(150), &fake).unwrap_err();
        assert_eq!(err, Failure::StillHeld);
        assert_eq!(*fake.killed.lock().unwrap(), vec![4242]);
        drop(holder);
        let _ = std::fs::remove_dir_all(dir);
    }
}
