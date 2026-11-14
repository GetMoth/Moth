//! Who may sync, and how a running sync is stopped. One sync runs at a time; Cancel and the
//! `Wiping` flag are both read between network calls through a `Gate`. See src-tauri/README.md
//! "Background sync".

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::wiping::Wiping;

/// Why a step stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    /// Moth is deleting its data: write nothing more.
    Wiping,
}

/// What the network steps check between calls. Clones share the same flags.
#[derive(Clone, Default)]
pub struct Gate {
    wiping: Wiping,
    cancel: Arc<AtomicBool>,
    background: Option<crate::tasks::Tasks>,
}

impl Gate {
    /// A pause or the exit then stops the sync between calls, like Cancel.
    pub fn with_background(mut self, tasks: Option<crate::tasks::Tasks>) -> Gate {
        self.background = tasks;
        self
    }

    pub fn check(&self) -> Result<(), Stop> {
        if self.wiping.active() {
            Err(Stop::Wiping)
        } else if self.cancel.load(Ordering::SeqCst) || self.background.as_ref().is_some_and(|t| t.cancelled()) {
            Err(Stop::Cancelled)
        } else {
            Ok(())
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn wiping(&self) -> bool {
        self.wiping.active()
    }

    pub fn wiping_flag(&self) -> &Wiping {
        &self.wiping
    }
}

/// Tauri state: at most one sync at a time.
#[derive(Clone, Default)]
pub struct SyncControl {
    cancel: Arc<AtomicBool>,
    running: Arc<Mutex<Option<String>>>,
}

/// Held for the length of a sync; dropping it frees the slot and clears Cancel.
pub struct RunGuard {
    control: SyncControl,
}

impl SyncControl {
    /// `None` when a sync is already running. `scope` is a store id or `all`.
    pub fn begin(&self, scope: &str) -> Option<RunGuard> {
        let mut running = self.running.lock().ok()?;
        if running.is_some() {
            return None;
        }
        self.cancel.store(false, Ordering::SeqCst);
        *running = Some(scope.to_string());
        Some(RunGuard { control: self.clone() })
    }

    /// Asks the running sync to stop; false when none is running.
    /// The check and the flag are set under one lock, so a Cancel can never land on the next sync.
    pub fn cancel(&self) -> bool {
        match self.running.lock() {
            Ok(running) if running.is_some() => {
                self.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    pub fn running_scope(&self) -> Option<String> {
        self.running.lock().ok().and_then(|r| r.clone())
    }

    pub fn gate(&self, wiping: &Wiping) -> Gate {
        Gate { wiping: wiping.clone(), cancel: self.cancel.clone(), background: None }
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Ok(mut running) = self.control.running.lock() {
            *running = None;
            self.control.cancel.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_sync_is_refused_until_the_first_ends() {
        let control = SyncControl::default();
        let first = control.begin("all").expect("free");
        assert!(control.begin("steam").is_none());
        assert_eq!(control.running_scope().as_deref(), Some("all"));
        drop(first);
        assert!(control.begin("steam").is_some());
    }

    #[test]
    fn cancel_stops_the_gate_only_while_running_and_is_cleared_for_the_next_run() {
        let control = SyncControl::default();
        let gate = control.gate(&Wiping::default());
        assert!(!control.cancel(), "nothing to cancel");
        assert_eq!(gate.check(), Ok(()));
        let run = control.begin("all").unwrap();
        assert!(control.cancel());
        assert_eq!(gate.check(), Err(Stop::Cancelled));
        drop(run);
        assert_eq!(gate.check(), Ok(()));
    }

    #[test]
    fn a_late_cancel_never_marks_the_sync_that_follows() {
        let control = SyncControl::default();
        let gate = control.gate(&Wiping::default());
        let stop = Arc::new(AtomicBool::new(false));
        let canceller = {
            let (control, stop) = (control.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    control.cancel();
                }
            })
        };
        for _ in 0..5000 {
            drop(control.begin("all").expect("free"));
        }
        stop.store(true, Ordering::SeqCst);
        canceller.join().unwrap();
        assert_eq!(gate.check(), Ok(()), "no run is active, so nothing may stay cancelled");
        let _next = control.begin("all").unwrap();
        assert_eq!(gate.check(), Ok(()));
    }

    #[test]
    fn wiping_beats_cancel() {
        let wiping = Wiping::default();
        let control = SyncControl::default();
        let gate = control.gate(&wiping);
        let _run = control.begin("all");
        control.cancel();
        wiping.begin();
        assert_eq!(gate.check(), Err(Stop::Wiping));
        assert!(gate.wiping());
    }
}
