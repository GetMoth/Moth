mod chores;
mod debug;
mod handle;
mod matching;
mod poll;
mod session;

pub use debug::{OpenSessionView, RunningMatch, UnrecognizedProc, WatchDebug, WatchSnapshot};
pub use handle::{spawn, WatchHandle};
pub(crate) use handle::sleep_checking_stop;
pub(crate) use session::track_other_accounts_enabled;
pub use matching::{is_other_account, refresh_processes, running_processes, trackable_processes, Proc, Procs};

pub const POLL_SECONDS: u64 = 10;
pub const LONG_SESSION_HOURS: f64 = 6.0;
pub const MIN_SESSION_SECONDS: f64 = 60.0;

#[cfg(test)]
mod test_support {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use rusqlite::Connection;
    use uuid::Uuid;

    use super::WatchDebug;

    pub fn debug_lines(debug: &WatchDebug) -> Vec<String> {
        debug.lines().into_iter().map(|(_, l)| l).collect()
    }

    pub fn scratch_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-watch-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    pub fn emu_db() -> Connection {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('local:chrono', 'snes', '/roms/snes', 'Chrono Trigger (USA).sfc', 'Chrono Trigger')", []).unwrap();
        conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('local:mario', 'n64', '/roms/n64', 'Super Mario 64 (USA).z64', 'Super Mario 64')", []).unwrap();
        conn
    }

    pub fn running_for(conn: &Connection, cmdlines: &[&str]) -> Vec<String> {
        let map: HashMap<i32, String> = cmdlines.iter().enumerate().map(|(i, c)| (i as i32 + 100, c.to_string())).collect();
        let exe_paths = super::matching::with_emulator_files(conn, crate::repo::load_exe_paths(conn).unwrap()).unwrap();
        let mut found: Vec<String> = moth_core::process_match::resolve_running_matches(&exe_paths, &crate::repo::load_game_dirs(conn).unwrap(), &moth_core::process_match::ProcessList::new(&map)).into_keys().collect();
        found.sort();
        found
    }

    pub fn launched_state(appid: &str) -> moth_core::live::LiveState {
        let mut state = moth_core::live::LiveState::default();
        state.start_launched(appid, chrono::Utc::now(), "s".into());
        state
    }
}
