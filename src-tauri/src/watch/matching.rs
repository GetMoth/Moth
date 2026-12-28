use std::collections::HashMap;

use rusqlite::Connection;
use sysinfo::{System, Uid};

use moth_core::process_match::{resolve_running_matches, ProcessList};

use crate::repo;

/// One process as the watcher reads it, from `sysinfo` or, inside a Flatpak, from the host.
pub struct Proc {
    pub parent: Option<u32>,
    pub user: Option<Uid>,
    pub cpu: f32,
    pub name: String,
    pub exe_name: Option<String>,
    /// The command line, or the name when there is none.
    pub cmdline: String,
    /// The start marker and Wine prefix entries read with the snapshot; `None` reads them from `/proc` when asked.
    pub env: Option<Vec<Vec<u8>>>,
}

/// The processes of one refresh and the account Moth runs as.
#[derive(Default)]
pub struct Procs {
    sys: Option<System>,
    list: HashMap<u32, Proc>,
    own: Option<Uid>,
}

impl Procs {
    pub fn processes(&self) -> impl Iterator<Item = (u32, &Proc)> {
        self.list.iter().map(|(pid, p)| (*pid, p))
    }

    pub fn process(&self, pid: u32) -> Option<&Proc> {
        self.list.get(&pid)
    }

    pub fn own_user(&self) -> &Option<Uid> {
        &self.own
    }
}

fn cmdline_of(proc: &sysinfo::Process) -> String {
    let cmd = proc.cmd();
    if cmd.is_empty() {
        return proc.name().to_string_lossy().into_owned();
    }
    cmd.iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>().join(" ")
}

fn read(pid: &sysinfo::Pid, p: &sysinfo::Process) -> (u32, Proc) {
    let exe_name = p.exe().and_then(|e| e.file_name()).map(|n| n.to_string_lossy().into_owned());
    (pid.as_u32(), Proc { parent: p.parent().map(|q| q.as_u32()), user: p.user_id().cloned(), cpu: p.cpu_usage(), name: p.name().to_string_lossy().into_owned(), exe_name, cmdline: cmdline_of(p), env: None })
}

pub fn running_processes(sys: &Procs) -> ProcessList {
    ProcessList::from_pairs(sys.processes().map(|(pid, proc)| (pid as i32, proc.cmdline.clone())))
}

pub fn is_other_account(own: &Option<Uid>, proc: &Proc) -> bool {
    matches!((own, &proc.user), (Some(me), Some(owner)) if me != owner)
}

/// The processes the watcher may count as play: this account's own, and, when the person switched on
/// "Also record games run by other accounts" or added the game's folder from a question, other accounts' too.
pub fn trackable_processes(sys: &Procs, track_other_accounts: bool, trusted_dirs: &[String]) -> ProcessList {
    process_lists(sys, track_other_accounts, trusted_dirs).1
}

/// Every process, and the `trackable_processes` among them, from one pass over the command lines.
pub(super) fn process_lists(sys: &Procs, track_other_accounts: bool, trusted_dirs: &[String]) -> (ProcessList, ProcessList) {
    let own = sys.own_user();
    let all: Vec<(i32, String, bool)> = sys.processes().map(|(pid, proc)| (pid as i32, proc.cmdline.clone(), is_other_account(own, proc))).collect();
    let trackable = all.iter().filter(|(_, cmdline, theirs)| !theirs || track_other_accounts || moth_core::process_match::inside_any_dir(cmdline, trusted_dirs)).map(|(pid, cmdline, _)| (*pid, cmdline.clone())).collect::<Vec<_>>();
    (ProcessList::from_pairs(all.into_iter().map(|(pid, cmdline, _)| (pid, cmdline))), ProcessList::from_pairs(trackable))
}

pub(super) fn focused_appid(sys: &Procs, win_pid: i32, pid_appid: &HashMap<i32, String>) -> Option<String> {
    let mut pid = win_pid as u32;
    for _ in 0..25 {
        if let Some(appid) = pid_appid.get(&(pid as i32)) {
            return Some(appid.clone());
        }
        pid = sys.process(pid)?.parent?;
        if pid == 1 {
            break;
        }
    }
    None
}

pub(super) fn process_cpu_and_parents(sys: &Procs) -> (HashMap<i32, f32>, HashMap<i32, i32>) {
    let mut cpu = HashMap::new();
    let mut parents = HashMap::new();
    for (pid, proc) in sys.processes() {
        let id = pid as i32;
        cpu.insert(id, proc.cpu);
        if let Some(parent) = proc.parent {
            parents.insert(id, parent as i32);
        }
    }
    (cpu, parents)
}

/// What the watcher reads from each process: its command line and program (read again every pass: a program can exec into the game and keep its pid), its
/// parent and CPU. No threads: they were 60% of the entries, doubled every game's CPU in the
/// tie-break, and made each refresh about ten times slower (src-tauri/README.md "Watcher scan").
fn process_refresh() -> sysinfo::ProcessRefreshKind {
    sysinfo::ProcessRefreshKind::nothing().with_cmd(sysinfo::UpdateKind::Always).with_exe(sysinfo::UpdateKind::Always).with_user(sysinfo::UpdateKind::OnlyIfNotSet).with_cpu().without_tasks()
}

pub fn refresh_processes(sys: &mut Procs) -> bool {
    if crate::flatpak::sandboxed() {
        return apply_host_processes(sys, crate::flatpak::host_processes(), crate::flatpak::own_user());
    }
    let system = match sys.sys.take().map_or_else(System::new, Ok) {
        Ok(system) => sys.sys.insert(system),
        Err(e) => {
            log::warn!("watch: the processes could not be read: {e}");
            return false;
        }
    };
    system.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, process_refresh());
    sys.own = sysinfo::get_current_pid().ok().and_then(|pid| system.process(pid)).and_then(|p| p.user_id()).cloned();
    sys.list = system.processes().iter().map(|(pid, p)| read(pid, p)).collect();
    true
}

fn apply_host_processes(sys: &mut Procs, host: Option<HashMap<u32, Proc>>, own: Option<sysinfo::Uid>) -> bool {
    match host {
        Some(list) => {
            sys.list = list;
            sys.own = own;
            true
        }
        None => {
            log::warn!("watch: the host's processes could not be read");
            false
        }
    }
}

/// The programs the watcher matches by name: each game's registered executable and, for emulated
/// games, the game file an emulator's command line names (Phase 14e). The emulator files are rows of
/// `emu_games`, written when a folder is added or refreshed, so reading them costs one query per
/// poll and never walks a game folder.
pub(super) fn with_emulator_files(conn: &Connection, mut exe_paths: HashMap<String, String>) -> anyhow::Result<HashMap<String, String>> {
    exe_paths.extend(crate::emulators::files(conn)?);
    Ok(exe_paths)
}

/// Tracked games running now by name or folder, whether or not "Detect games" is on.
pub(super) fn matched_games(conn: &Connection, sys: &Procs) -> anyhow::Result<HashMap<String, String>> {
    let processes = running_processes(sys);
    let exe_paths = with_emulator_files(conn, repo::load_exe_paths(conn)?)?;
    Ok(resolve_running_matches(&exe_paths, &repo::load_game_dirs(conn)?, &processes))
}

#[cfg(test)]
mod tests {
    use moth_core::process_match::with_launched_pids;

    use super::*;
    use crate::watch::test_support::{emu_db, running_for};

    #[test]
    fn a_retroarch_started_outside_moth_is_recorded_as_the_game_whose_file_it_names() {
        let conn = emu_db();
        let found = running_for(&conn, &["retroarch -L /usr/lib/libretro/snes9x_libretro.so /roms/snes/Chrono Trigger (USA).sfc", "firefox"]);
        assert_eq!(found, ["local:chrono"]);
    }

    #[test]
    fn an_emulator_naming_a_file_outside_the_game_folders_matches_nothing() {
        let conn = emu_db();
        assert!(running_for(&conn, &["retroarch -L core.so /home/me/Downloads/Unknown Game.sfc", "retroarch"]).is_empty());
        assert!(running_for(&conn, &["retroarch -L core.so /roms/snes/Chrono Trigger (Japan).sfc"]).is_empty(), "another file of the same name stem is another game");
    }

    #[test]
    fn two_emulators_running_two_games_are_both_found() {
        let conn = emu_db();
        let found = running_for(&conn, &["retroarch -L snes9x.so /roms/snes/Chrono Trigger (USA).sfc", "mupen64plus --fullscreen /roms/n64/Super Mario 64 (USA).z64"]);
        assert_eq!(found, ["local:chrono", "local:mario"]);
    }

    #[test]
    fn emulator_files_do_not_hide_unrecognized_programs_from_the_pending_list() {
        let conn = emu_db();
        let registered = repo::load_exe_paths(&conn).unwrap();
        let merged = with_emulator_files(&conn, registered.clone()).unwrap();
        assert_eq!(merged.len(), 2);
        assert!(registered.is_empty(), "known folders come from registered executables only");
    }

    #[test]
    fn one_pass_gives_every_process_and_the_trackable_ones_alike() {
        let mut sys = Procs::default();
        super::refresh_processes(&mut sys);
        let (all, trackable) = process_lists(&sys, false, &[]);
        assert_eq!(all.iter().collect::<Vec<_>>(), running_processes(&sys).iter().collect::<Vec<_>>());
        let me = std::process::id() as i32;
        assert!(trackable.iter().any(|(pid, _)| pid == me), "this account's own processes are trackable");
        assert!(trackable.len() <= all.len());
        assert_eq!(process_lists(&sys, true, &[]).1.len(), all.len(), "with other accounts on, everything is");
    }

    #[test]
    fn focus_on_a_launched_games_window_process_is_attributed_to_it() {
        let pid_appid = with_launched_pids(HashMap::new(), [(std::process::id() as i32, "gog:1".to_string())].into());
        let mut sys = Procs::default();
        refresh_processes(&mut sys);
        assert_eq!(focused_appid(&sys, std::process::id() as i32, &pid_appid).as_deref(), Some("gog:1"));
    }

    #[test]
    fn a_failed_host_read_keeps_the_previous_process_list_and_returns_false() {
        let mut sys = Procs::default();
        let mut initial = HashMap::new();
        initial.insert(42, Proc { parent: Some(1), user: None, cpu: 1.0, name: "game".into(), exe_name: None, cmdline: "game".into(), env: Some(vec![]) });
        assert!(apply_host_processes(&mut sys, Some(initial), None));
        assert!(sys.list.contains_key(&42));
        assert!(!apply_host_processes(&mut sys, None, None));
        assert!(sys.list.contains_key(&42));
    }
}
