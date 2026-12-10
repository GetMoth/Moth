//! The one place commands that change data run (A15). The webview's change commands used to run on the
//! main thread, so a slow write or a held lock froze the window. They now queue here: one thread, first in
//! first out, so changes land in the order they were made. See src-tauri/README.md "Background work".

use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::Pin;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use crate::tasks::{Service, Tasks};

const SLOW_AFTER: Duration = Duration::from_secs(1);
const DEEP_QUEUE: usize = 8;

type Job = Box<dyn FnOnce() + Send>;

struct Slot<T> {
    value: Option<Result<T, String>>,
    waker: Option<Waker>,
}

/// The answer of a queued job. Resolves with an error if the job is dropped without running.
pub struct Answer<T>(Arc<Mutex<Slot<T>>>);

struct Completion<T>(Arc<Mutex<Slot<T>>>);

impl<T> Completion<T> {
    fn finish(self, value: Result<T, String>) {
        self.put(value);
    }

    fn put(&self, value: Result<T, String>) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.value.is_none() {
            slot.value = Some(value);
        }
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
    }
}

impl<T> Drop for Completion<T> {
    fn drop(&mut self) {
        self.put(Err(moth_core::background::Refusal::Stopping.message().to_string()));
    }
}

impl<T> Future for Answer<T> {
    type Output = Result<T, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match slot.value.take() {
            Some(value) => Poll::Ready(value),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Tauri state. Cheap to share.
pub struct Writer {
    queue: Arc<Mutex<Option<Sender<Job>>>>,
    depth: Arc<std::sync::atomic::AtomicUsize>,
    tasks: Tasks,
}

impl Writer {
    pub fn start(tasks: &Tasks) -> Writer {
        let (tx, rx) = mpsc::channel::<Job>();
        let depth = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = depth.clone();
        tasks.start_thread("writer", move || {
            for job in rx {
                job();
                seen.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        let queue = Arc::new(Mutex::new(Some(tx)));
        let closing = queue.clone();
        tasks.add_service(Service {
            name: "writer",
            pause: Box::new(|_| true),
            resume: Box::new(|| {}),
            shutdown: Box::new(move |_| {
                closing.lock().unwrap_or_else(|e| e.into_inner()).take();
                true
            }),
        });
        Writer { queue, depth, tasks: tasks.clone() }
    }

    /// Queues `job`; the answer arrives when it has run, in the order jobs were queued. A job that is
    /// asked to run while a delete or a restore is under way, or while Moth closes, answers with why not.
    pub fn submit<T: Send + 'static>(&self, name: &'static str, job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Answer<T> {
        let slot = Arc::new(Mutex::new(Slot { value: None, waker: None }));
        let completion = Completion(slot.clone());
        let tasks = self.tasks.clone();
        let depth = self.depth.clone();
        let queued = depth.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        if queued > DEEP_QUEUE {
            log::warn!("writer queue is deep {}", moth_core::diag_log::fields(&[("name", name), ("queued", &queued.to_string())]));
        }
        let run: Job = Box::new(move || {
            let work = match tasks.enter(name) {
                Ok(work) => work,
                Err(why) => {
                    log::info!("writer job refused {}", moth_core::diag_log::fields(&[("name", name), ("reason", why.reason())]));
                    completion.finish(Err(why.message().to_string()));
                    return;
                }
            };
            let started = Instant::now();
            let outcome = catch_unwind(AssertUnwindSafe(job));
            drop(work);
            if started.elapsed() >= SLOW_AFTER {
                log::warn!("writer job was slow {}", moth_core::diag_log::fields(&[("name", name), ("ms", &started.elapsed().as_millis().to_string())]));
            }
            completion.finish(outcome.unwrap_or_else(|_| {
                log::warn!("writer job panicked {}", moth_core::diag_log::fields(&[("name", name)]));
                Err(moth_core::i18n::i18n_key("Something went wrong saving this. Nothing was changed.").to_string())
            }));
        });
        let sent = self.queue.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|tx| tx.send(run));
        if !matches!(sent, Some(Ok(()))) {
            depth.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
        Answer(slot)
    }
}

/// What a change command calls: refuses at once while Moth is deleting its data, then queues the job
/// with the app handle.
pub async fn run<T: Send + 'static>(app: &tauri::AppHandle, name: &'static str, job: impl FnOnce(&tauri::AppHandle) -> Result<T, String> + Send + 'static) -> crate::ipc::IpcResult<T> {
    use tauri::Manager;
    app.state::<crate::wiping::Wiping>().check().map_err(|e| crate::ipc::IpcError::from(e).translated(crate::steam_login_window::app_lang(app)))?;
    let handle = app.clone();
    app.state::<Writer>().submit(name, move || job(&handle)).await.map_err(|e| crate::ipc::IpcError::from(e).translated(crate::steam_login_window::app_lang(app)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::Scope;
    use crate::wiping::Wiping;
    use std::task::Wake;

    struct Unpark(std::thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        let give_up = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
                return v;
            }
            assert!(Instant::now() < give_up, "the answer never came");
            std::thread::park_timeout(Duration::from_millis(50));
        }
    }

    fn rig() -> (Tasks, Writer, Wiping) {
        let wiping = Wiping::default();
        let tasks = Tasks::new(wiping.clone());
        let writer = Writer::start(&tasks);
        (tasks, writer, wiping)
    }

    #[test]
    fn jobs_run_one_at_a_time_in_the_order_they_were_queued() {
        let (tasks, writer, _) = rig();
        let seen: Arc<Mutex<Vec<u32>>> = Arc::default();
        let answers: Vec<_> = (0..20u32)
            .map(|n| {
                let seen = seen.clone();
                writer.submit("order", move || {
                    seen.lock().unwrap().push(n);
                    Ok(n)
                })
            })
            .collect();
        let got: Vec<u32> = answers.into_iter().map(|a| block_on(a).unwrap()).collect();
        assert_eq!(got, (0..20).collect::<Vec<_>>());
        assert_eq!(*seen.lock().unwrap(), (0..20).collect::<Vec<_>>());
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
    }

    #[test]
    fn a_job_that_fails_or_panics_answers_and_the_next_job_still_runs() {
        let (tasks, writer, _) = rig();
        let failed = writer.submit::<()>("fails", || Err("no".to_string()));
        let panicked = writer.submit::<()>("panics", || panic!("boom"));
        let fine = writer.submit("fine", || Ok(7));
        assert_eq!(block_on(failed), Err("no".to_string()));
        assert!(block_on(panicked).unwrap_err().contains("Nothing was changed"));
        assert_eq!(block_on(fine), Ok(7));
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
    }

    #[test]
    fn a_job_queued_during_a_wipe_or_a_restore_is_refused_and_does_not_run() {
        let (tasks, writer, wiping) = rig();
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        wiping.begin();
        let r = ran.clone();
        let answer = writer.submit("late", move || {
            r.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        assert!(block_on(answer).unwrap_err().contains("deleting its data"));
        wiping.end();
        let pause = tasks.pause(Scope::Passes, Duration::from_secs(2)).unwrap();
        let r = ran.clone();
        let answer = writer.submit("during_restore", move || {
            r.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        assert!(block_on(answer).unwrap_err().contains("restoring"));
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
        drop(pause);
        assert_eq!(block_on(writer.submit("after", || Ok(1))), Ok(1));
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
    }

    #[test]
    fn a_pause_waits_for_the_job_in_flight_and_the_writer_thread_ends_at_shutdown() {
        let (tasks, writer, _) = rig();
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, d) = (started.clone(), done.clone());
        let answer = writer.submit("slow", move || {
            s.store(true, std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(100));
            d.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        while !started.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let pause = tasks.pause(Scope::Everything, Duration::from_secs(2)).unwrap();
        assert!(done.load(std::sync::atomic::Ordering::SeqCst), "the job finished before the pause returned");
        block_on(answer).unwrap();
        drop(pause);
        let asked = Instant::now();
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
        assert!(asked.elapsed() < Duration::from_secs(2));
        assert!(tasks.threads().is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_idle_writer_sleeps_until_a_job_or_the_exit() {
        let (tasks, writer, _) = rig();
        let task = block_on(writer.submit("where", || std::fs::read_link("/proc/thread-self").map_err(|e| e.to_string()))).unwrap();
        let status = std::path::Path::new("/proc").join(task).join("status");
        let switches = || std::fs::read_to_string(&status).unwrap().lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:").map(|v| v.trim().parse::<u64>().unwrap())).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let before = switches();
        std::thread::sleep(Duration::from_secs(1));
        let woke = switches() - before;
        eprintln!("idle writer wakeups in 1 s: {woke}");
        assert!(woke <= 1, "{woke} wakeups in 1 s");
        let asked = Instant::now();
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
        assert!(asked.elapsed() < Duration::from_millis(200), "shutdown took {:?}", asked.elapsed());
    }

    #[test]
    fn a_job_queued_after_shutdown_answers_instead_of_hanging() {
        let (tasks, writer, _) = rig();
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
        assert!(block_on(writer.submit("late", || Ok(()))).is_err());
    }

    const ON_THE_MAIN_THREAD: &[&str] = &[
        "restart_app",
        "clear_game_location",
        "cancel_sync",
        "keep_undo_tokens",
    ];

    fn sources(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(std::fs::read_to_string(&path).unwrap());
            }
        }
    }

    #[test]
    fn a_change_command_runs_on_the_writer_unless_it_is_on_the_short_list_of_main_thread_commands() {
        let mut all = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let mut plain = Vec::new();
        for text in &all {
            let mut lines = text.lines().peekable();
            while let Some(line) = lines.next() {
                if line.trim() == "#[tauri::command]" {
                    if let Some(next) = lines.peek() {
                        let after_vis = next.trim_start().trim_start_matches("pub(crate) ").trim_start_matches("pub ");
                        if let Some(name) = after_vis.strip_prefix("fn ") {
                            plain.push(name.split('(').next().unwrap().to_string());
                        }
                    }
                }
            }
        }
        plain.sort();
        let mut expected: Vec<String> = ON_THE_MAIN_THREAD.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(plain, expected, "a plain command runs on the UI thread: queue it on the writer, or add it to the list with a reason in the README");
    }
}
