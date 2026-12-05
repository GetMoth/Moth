//! The pure rules for background work (A22, A09): who may start, when work counts as settled, how long a
//! wait may still run, what the developer log says about a loop and how a refusal reads. The registry that
//! owns the threads is `src-tauri/src/tasks.rs`; see src-tauri/README.md "Background work".

use crate::diag_log;

/// What the registry knows at one instant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ledger {
    pub in_flight: u32,
    pub pauses: u32,
    pub stopping: bool,
    pub wiping: bool,
}

/// Why new work was not started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Wiping,
    Stopping,
    Paused,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Wiping => crate::i18n::i18n_key("Moth is deleting its data, so this was stopped."),
            Refusal::Paused => crate::i18n::i18n_key("Moth is restoring a backup, so this was not saved. Try again in a moment."),
            Refusal::Stopping => crate::i18n::i18n_key("Moth is closing, so this was not saved."),
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Refusal::Wiping => "wiping",
            Refusal::Stopping => "stopping",
            Refusal::Paused => "paused",
        }
    }
}

impl Ledger {
    /// A pass or job may start only when nothing asks the background to be quiet.
    pub fn admit(&self) -> Result<(), Refusal> {
        if self.wiping {
            Err(Refusal::Wiping)
        } else if self.stopping {
            Err(Refusal::Stopping)
        } else if self.pauses > 0 {
            Err(Refusal::Paused)
        } else {
            Ok(())
        }
    }

    /// Work in flight should wind down at its next check.
    pub fn cancelled(&self) -> bool {
        self.admit().is_err()
    }

    /// Nothing is running, so a delete, a restore or an exit may go on.
    pub fn settled(&self) -> bool {
        self.in_flight == 0
    }
}

/// Milliseconds left of a wait that began at `started_ms`, never below zero.
pub fn remaining_ms(started_ms: u64, limit_ms: u64, now_ms: u64) -> u64 {
    limit_ms.saturating_sub(now_ms.saturating_sub(started_ms))
}

/// How long a loop waits before pass number `done` (0 is the first): the head start, then the interval.
pub fn wait_before(done: u64, first_ms: u64, every_ms: u64) -> u64 {
    if done == 0 {
        first_ms
    } else {
        every_ms
    }
}

/// One line of the developer log about a loop. Pass lines are counted by the loop's own tally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopEvent<'a> {
    Started { every_s: u64 },
    PassEnd { ms: u64 },
    PassSkipped { reason: &'a str },
    PassPanicked,
    Stopped { passes: u64, skipped: u64 },
}

pub fn loop_line(name: &str, event: &LoopEvent) -> String {
    match event {
        LoopEvent::Started { every_s } => format!("loop started {}", diag_log::fields(&[("loop", name), ("every_s", &every_s.to_string())])),
        LoopEvent::PassEnd { ms } => format!("loop pass end {}", diag_log::fields(&[("loop", name), ("ms", &ms.to_string())])),
        LoopEvent::PassSkipped { reason } => format!("loop pass skipped {}", diag_log::fields(&[("loop", name), ("reason", reason)])),
        LoopEvent::PassPanicked => format!("loop pass failed {}", diag_log::fields(&[("loop", name), ("reason", "panic")])),
        LoopEvent::Stopped { passes, skipped } => format!("loop stopped {}", diag_log::fields(&[("loop", name), ("passes", &passes.to_string()), ("skipped", &skipped.to_string())])),
    }
}

/// The line for a quiet-down: who asked, how many things ran, how long it took and whether it settled.
pub fn quiesce_line(scope: &str, waited_ms: u64, stuck: &[String]) -> String {
    let stuck = stuck.join(",");
    diag_log::fields(&[("scope", scope), ("ms", &waited_ms.to_string()), ("stuck", if stuck.is_empty() { "none" } else { &stuck })])
}

/// What the person reads when a delete or a restore cannot go on because work is still running.
/// `restore` says which was refused (a restore, else Delete all). The English stays a catalogue key so the error
/// is classified first and translated after; which work is still running is the caller's to log.
pub fn still_busy_message(restore: bool) -> String {
    if restore {
        crate::i18n::i18n_key("Moth is still finishing background work, so the restore was not started and nothing was changed. Try again in a moment.").to_string()
    } else {
        crate::i18n::i18n_key("Moth is still finishing background work, so the delete was not started and nothing was changed. Try again in a moment.").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_starts_while_the_background_is_asked_to_be_quiet() {
        let idle = Ledger::default();
        assert_eq!(idle.admit(), Ok(()));
        assert!(!idle.cancelled() && idle.settled());
        assert_eq!(Ledger { pauses: 1, ..idle }.admit(), Err(Refusal::Paused));
        assert_eq!(Ledger { stopping: true, ..idle }.admit(), Err(Refusal::Stopping));
        assert_eq!(Ledger { wiping: true, pauses: 2, stopping: true, ..idle }.admit(), Err(Refusal::Wiping), "wiping is named first");
    }

    #[test]
    fn work_in_flight_is_told_to_stop_and_the_ledger_settles_when_it_is_gone() {
        let busy = Ledger { in_flight: 2, pauses: 1, ..Ledger::default() };
        assert!(busy.cancelled() && !busy.settled());
        assert!(Ledger { in_flight: 0, ..busy }.settled());
    }

    #[test]
    fn a_wait_never_runs_below_zero() {
        assert_eq!(remaining_ms(1_000, 5_000, 2_000), 4_000);
        assert_eq!(remaining_ms(1_000, 5_000, 9_000), 0);
        assert_eq!(remaining_ms(5_000, 5_000, 1_000), 5_000, "a clock that went back does not extend the wait");
    }

    #[test]
    fn the_first_pass_waits_the_head_start_and_the_rest_the_interval() {
        assert_eq!((wait_before(0, 5_000, 900_000), wait_before(1, 5_000, 900_000), wait_before(40, 5_000, 900_000)), (5_000, 900_000, 900_000));
    }

    #[test]
    fn loop_lines_are_counted_key_value_lines() {
        assert_eq!(loop_line("routines", &LoopEvent::Started { every_s: 60 }), "loop started loop=routines every_s=60");
        assert_eq!(loop_line("routines", &LoopEvent::PassEnd { ms: 12 }), "loop pass end loop=routines ms=12");
        assert_eq!(loop_line("routines", &LoopEvent::PassSkipped { reason: "paused" }), "loop pass skipped loop=routines reason=paused");
        assert_eq!(loop_line("routines", &LoopEvent::PassPanicked), "loop pass failed loop=routines reason=panic");
        assert_eq!(loop_line("routines", &LoopEvent::Stopped { passes: 3, skipped: 1 }), "loop stopped loop=routines passes=3 skipped=1");
    }

    #[test]
    fn a_quiet_down_line_names_what_did_not_settle() {
        assert_eq!(quiesce_line("everything", 40, &[]), "scope=everything ms=40 stuck=none");
        assert_eq!(quiesce_line("passes", 5000, &["folder_sync".into(), "routines".into()]), "scope=passes ms=5000 stuck=folder_sync,routines");
    }

    #[test]
    fn the_busy_sentence_says_what_is_running_and_that_nothing_changed() {
        let text = still_busy_message(false);
        assert!(text.contains("the delete was not started") && text.contains("nothing was changed") && !text.contains("folder"));
        assert!(still_busy_message(true).contains("the restore"));
    }
}
