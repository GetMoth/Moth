//! Moth starting games itself (Phase 14a). `moth_core::launch_plan` decides how a game starts; this
//! module gathers what the plan needs (the install's source, folder and program), checks the program
//! again right before starting it, starts it with no shell, keeps its output as the last-run log, and
//! tells the watcher which games it started so the session follows those processes exactly. A start
//! that ends within seconds is reported as a failure, with one sentence on why, and records nothing.
//! See src-tauri/README.md "Starting games (Phase 14)".

use std::time::Duration;

/// Set on every game Moth starts; children inherit it, so Moth can tell the game's processes apart
/// even after the program it started has handed over to another one.
pub const MARKER_ENV: &str = "MOTH_LAUNCH";
const LOG_CAP_BYTES: usize = 1024 * 1024;
const LOG_TAIL_BYTES: usize = 4096;
const LOG_TAIL_KEEP: usize = 64 * 1024;
const LOG_TRIM_EVERY: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(15) };
/// After the started program exits, how long Moth waits before deciding whether anything it started
/// is still running.
const HANDOVER_GRACE: Duration = Duration::from_secs(2);


mod facts;
mod follow;
mod logs;
mod spawn;
mod state;

pub use facts::*;
pub use follow::*;
pub use logs::*;
pub use spawn::*;
pub use state::*;

#[cfg(test)]
pub(super) mod test_support {
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;
    use crate::watch::Procs;

    pub(super) fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-launcher-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(super) fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !condition() {
            assert!(Instant::now() < deadline, "gave up waiting for: {what}");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Records a start that uses `prefix`, as if Moth had started the game; `forget_prefix` removes it.
    pub(crate) fn pretend_started(appid: &str, prefix: &str) {
        started().push(Started { appid: appid.into(), root_pid: u32::MAX, token: "t".into(), root_exited: false, root_exited_at: None, prefix: Some(prefix.into()), awaiting_game: false, job: None });
    }

    #[test]
    fn a_game_started_under_a_folded_copy_counts_as_started_for_the_main_game_only() {
        pretend_started("rekey-alias", "rekey-prefix");
        assert!(is_started("rekey-alias") && !is_started("rekey-main"));
        rekey_started("rekey-alias", "rekey-main");
        assert!(is_started("rekey-main") && !is_started("rekey-alias"));
        forget_prefix("rekey-prefix");
        assert!(!is_started("rekey-main"));
    }

    pub(crate) fn forget_prefix(prefix: &str) {
        started().retain(|s| s.prefix.as_deref() != Some(prefix));
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(super) fn ended(appid: &str) -> bool {
        !started_appids().contains_key(appid)
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(super) fn root_exited(appid: &str) -> bool {
        started().iter().any(|s| s.appid == appid && s.root_exited)
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(super) fn refreshed(sys: &mut Procs) {
        crate::watch::refresh_processes(sys);
    }

    pub(super) fn fact(pid: u32, parent: u32, marked: bool, helper: bool) -> Fact {
        Fact { pid, parent: Some(parent), marked, helper }
    }

    #[cfg(unix)]
    pub(super) fn view(pid: i32, parent: i32, cmdline: &str, marked: bool) -> ProcView {
        ProcView { pid, parent: Some(parent), cmdline: cmdline.to_lowercase(), marked }
    }

    impl ProcView {
        #[cfg_attr(windows, allow(dead_code))]
        pub(super) fn clone_view(&self) -> ProcView {
            ProcView { pid: self.pid, parent: self.parent, cmdline: self.cmdline.clone(), marked: self.marked }
        }
    }
}
