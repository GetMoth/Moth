//! The "Moth is deleting its data" flag. Every background writer (library sync, cover fill, store
//! token refresh) checks it and stops, so nothing writes into the data folder while it is wiped
//! or brings a file back afterwards. See src-tauri/README.md "Import, export and delete".

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Wiping(Arc<AtomicBool>);

impl Wiping {
    pub fn begin(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Only when a delete was refused or failed before anything was removed.
    pub fn end(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    pub fn active(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.active() { Err(moth_core::background::Refusal::Wiping.message().to_string()) } else { Ok(()) }
    }
}

static DESTRUCTIVE: AtomicBool = AtomicBool::new(false);
static DELETE_RUNNING: AtomicBool = AtomicBool::new(false);
static EXIT_HELD: AtomicBool = AtomicBool::new(false);
static PARTLY_DELETED: AtomicBool = AtomicBool::new(false);
static WIPE_COMPLETE: AtomicBool = AtomicBool::new(false);

/// Set while the point of no return is passed: from the moment the database is refused to the end of the keychain removal.
pub struct Destructive<'a>(&'a AtomicBool);

impl<'a> Destructive<'a> {
    fn enter(flag: &'a AtomicBool) -> Destructive<'a> {
        flag.store(true, Ordering::SeqCst);
        Destructive(flag)
    }
}

impl Drop for Destructive<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Held for the whole of one Delete all, so a second request (the dialog reopened while busy, a retry) is refused
/// instead of pausing, then resuming the watcher on a folder the first one wiped.
#[derive(Debug)]
pub struct DeleteRun<'a>(&'a AtomicBool);

const DELETE_RUNNING_MESSAGE: &str = moth_core::i18n::i18n_key("Moth is already deleting its data. Wait for it to finish.");

impl<'a> DeleteRun<'a> {
    fn take(flag: &'a AtomicBool) -> Option<DeleteRun<'a>> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| DeleteRun(flag))
    }
}

impl Drop for DeleteRun<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn enter_destructive() -> Destructive<'static> {
    PARTLY_DELETED.store(true, Ordering::SeqCst);
    Destructive::enter(&DESTRUCTIVE)
}

/// Whether the point of no return has been passed (the database is refused and the keychain is being emptied).
pub fn destructive() -> bool {
    DESTRUCTIVE.load(Ordering::SeqCst)
}

pub const PARTLY_DELETED_MESSAGE: &str = moth_core::i18n::i18n_key("Part of your data is already deleted. Restart Moth, then delete again.");
pub const WIPE_DONE_MESSAGE: &str = moth_core::i18n::i18n_key("Your data was deleted. Restart Moth first.");

fn refuse_retry(partly: &AtomicBool, complete: &AtomicBool) -> Result<(), crate::ipc::IpcError> {
    let message = if complete.load(Ordering::SeqCst) {
        WIPE_DONE_MESSAGE
    } else if partly.load(Ordering::SeqCst) {
        PARTLY_DELETED_MESSAGE
    } else {
        return Ok(());
    };
    Err(crate::ipc::IpcError::new(moth_core::ipc_error::ErrorCode::Busy, message))
}

/// Takes the run guard first, then checks for an earlier wipe, so the check cannot race a run that is still going; a refusal releases the guard.
fn start_run<'a>(running: &'a AtomicBool, partly: &AtomicBool, complete: &AtomicBool) -> Result<DeleteRun<'a>, crate::ipc::IpcError> {
    let run = DeleteRun::take(running).ok_or_else(|| crate::ipc::IpcError::new(moth_core::ipc_error::ErrorCode::Busy, DELETE_RUNNING_MESSAGE))?;
    refuse_retry(partly, complete)?;
    Ok(run)
}

pub fn start_delete_run() -> Result<DeleteRun<'static>, crate::ipc::IpcError> {
    start_run(&DELETE_RUNNING, &PARTLY_DELETED, &WIPE_COMPLETE)
}

/// Called when the wipe finished: a retry is then told the data is gone, not that part of it is.
pub fn mark_wipe_complete() {
    WIPE_COMPLETE.store(true, Ordering::SeqCst);
}

/// A Delete all that got past the backup and then failed leaves the folder half wiped until restart; running it
/// again would pause, then resume, the watcher on that folder.
pub fn refuse_if_partly_deleted() -> Result<(), crate::ipc::IpcError> {
    refuse_retry(&PARTLY_DELETED, &WIPE_COMPLETE)
}

/// Whether an exit request must wait: only while the destructive phase runs and the request is not a restart (which Tauri does not let anyone prevent).
pub fn hold_exit(destructive: bool, code: Option<i32>) -> bool {
    destructive && code != Some(tauri::RESTART_EXIT_CODE)
}

/// Called for `RunEvent::ExitRequested`. `true` means the caller must `prevent_exit`; the exit is then
/// redone by `take_held_exit` once the wipe has ended.
pub fn hold_exit_now(code: Option<i32>) -> bool {
    EXIT_HELD.store(true, Ordering::SeqCst);
    let hold = hold_exit(DESTRUCTIVE.load(Ordering::SeqCst), code);
    if !hold {
        EXIT_HELD.store(false, Ordering::SeqCst);
    }
    hold
}

/// `true` when an exit was held back while the wipe ran: the caller exits now.
pub fn take_held_exit() -> bool {
    EXIT_HELD.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exit_waits_only_during_the_destructive_phase_and_never_for_a_restart() {
        assert!(!hold_exit(false, Some(0)));
        assert!(!hold_exit(false, None));
        assert!(hold_exit(true, Some(0)));
        assert!(hold_exit(true, None));
        assert!(!hold_exit(true, Some(tauri::RESTART_EXIT_CODE)));
    }

    #[test]
    fn the_destructive_guard_clears_when_dropped_even_on_an_early_return() {
        let flag = AtomicBool::new(false);
        {
            let _g = Destructive::enter(&flag);
            assert!(flag.load(Ordering::SeqCst));
        }
        assert!(!flag.load(Ordering::SeqCst));
    }

    #[test]
    fn clones_share_one_flag_and_check_refuses_while_it_is_set() {
        let a = Wiping::default();
        let b = a.clone();
        assert!(b.check().is_ok());
        a.begin();
        assert!(b.active() && b.check().is_err());
        b.end();
        assert!(!a.active());
    }

    /// The commands that write while the person may be deleting everything must refuse first.
    #[test]
    fn the_cover_folder_and_manual_game_commands_check_the_wipe_flag() {
        let sources = [
            include_str!("change_cover.rs"),
            include_str!("installed_run.rs"),
            include_str!("manual_game.rs"),
            include_str!("library_commands.rs"),
            include_str!("avatar.rs"),
            include_str!("sgdb_key.rs"),
            include_str!("igdb_key.rs"),
            include_str!("itad_commands.rs"),
        ];
        let commands = ["change_cover", "store_picked", "remove_custom_cover", "search_cover_options", "choose_cover", "add_game_folder", "remove_game_folder", "library_add_manual_game", "library_hide", "library_set_main_time", "library_set_length_choice", "choose_avatar", "clear_avatar", "search_sgdb_cover_options", "get_sgdb_key_saved", "set_sgdb_key", "clear_sgdb_key", "get_igdb_key_saved", "set_igdb_key", "clear_igdb_key", "refresh_deals", "set_itad_key", "clear_itad_key", "set_prices_country", "set_prices_shops"];
        for name in commands {
            let (now, plain) = (format!("fn {name}_now("), format!("fn {name}("));
            let body = sources.iter().find_map(|s| s.find(&now).or_else(|| s.find(&plain)).map(|i| &s[i..])).unwrap_or_else(|| panic!("{name} not found"));
            let head: String = body.lines().take(8).collect::<Vec<_>>().join("\n");
            assert!(head.contains("check()") || head.contains("checked_key("), "{name} must check the wipe flag in its first lines");
        }
        let change = include_str!("change_cover.rs");
        let body = crate::test_support::body_of(change, "fn change_cover(");
        let queued = &body[body.find("writer::run(").expect("change_cover must queue its store step on the writer")..];
        let queued = &queued[..queued.find(".await").unwrap_or(queued.len())];
        assert!(queued.contains("store_picked("), "change_cover must store through the scanned store_picked, inside the queued step");
    }

    #[test]
    fn a_retry_is_told_apart_for_a_half_wipe_and_a_finished_one() {
        let (partly, complete) = (AtomicBool::new(false), AtomicBool::new(false));
        assert!(refuse_retry(&partly, &complete).is_ok());
        partly.store(true, Ordering::SeqCst);
        let e = refuse_retry(&partly, &complete).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (moth_core::ipc_error::ErrorCode::Busy, PARTLY_DELETED_MESSAGE));
        assert!(!moth_core::ipc_error::is_technical(&e.message));
        complete.store(true, Ordering::SeqCst);
        let e = refuse_retry(&partly, &complete).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (moth_core::ipc_error::ErrorCode::Busy, WIPE_DONE_MESSAGE));
    }

    #[test]
    fn a_refused_start_releases_the_run_guard() {
        let (running, partly, complete) = (AtomicBool::new(false), AtomicBool::new(true), AtomicBool::new(false));
        assert!(start_run(&running, &partly, &complete).is_err());
        assert!(!running.load(Ordering::SeqCst), "the refusal must not leave the guard held");
        partly.store(false, Ordering::SeqCst);
        let run = start_run(&running, &partly, &complete).unwrap();
        assert!(running.load(Ordering::SeqCst));
        assert_eq!(start_run(&running, &partly, &complete).unwrap_err().message, DELETE_RUNNING_MESSAGE);
        drop(run);
        assert!(!running.load(Ordering::SeqCst));
    }
}
