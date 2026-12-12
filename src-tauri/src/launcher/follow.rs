use std::collections::HashMap;
use std::path::Path;

use crate::watch::{Proc, Procs};

use super::*;

/// One process as the "is the game still running" question sees it.
pub(super) struct Fact {
    pub(super) pid: u32,
    pub(super) parent: Option<u32>,
    /// Carries the start's marker or the game's Wine prefix.
    pub(super) marked: bool,
    /// A browser, URL opener or launcher shim: it inherits the marker from a game that opened a link
    /// but is not the game, and must not keep a session alive.
    pub(super) helper: bool,
}

/// Programs a game starts for something outside itself. Matched on the executable's file stem (no `.exe`),
/// lowercase. The Firefox child names are what Linux reports for them: a process name is cut to 15 characters.
pub(super) const HELPERS: &[&str] = &[
    "xdg-open", "xdg-email", "gio", "gnome-open", "gvfs-open", "kde-open", "kde-open5", "kde-open6", "sensible-browser", "x-www-browser", "steamwebhelper", "zenity", "notify-send", "dbus-launch", "webcontent", "web content", "exo-open",
    "isolated web co", "webextensions", "rdd process", "socket process", "utility process", "privileged cont",
];
pub(super) const BROWSERS: &[&str] = &[
    "firefox", "firefox-bin", "firefox-esr", "google-chrome", "google-chrome-stable", "google-chrome-beta", "chrome", "chromium", "chromium-browser", "chrome-sandbox", "chrome_crashpad_handler", "brave", "brave-browser", "vivaldi", "vivaldi-bin", "opera", "librewolf", "epiphany", "microsoft-edge", "microsoft-edge-stable", "msedge", "falkon", "zen", "zen-bin",
    "chrome_crashpad", "google-chrome-s", "chromium-browse", "microsoft-edge-",
];

pub(super) fn is_helper(exe_name: &str) -> bool {
    let n = exe_name.to_lowercase();
    let stem = n.strip_suffix(".exe").unwrap_or(&n);
    HELPERS.contains(&stem) || BROWSERS.contains(&stem)
}

/// Whether anything of the game is left: a process descended from the program Moth started, or one
/// carrying its marker, other than the program itself and other than helpers.
pub(super) fn alive_among(facts: &[Fact], root_pid: u32) -> bool {
    let parents: HashMap<u32, Option<u32>> = facts.iter().map(|f| (f.pid, f.parent)).collect();
    let descends = |mut pid: u32| {
        for _ in 0..64 {
            match parents.get(&pid).copied().flatten() {
                Some(parent) if parent == root_pid => return true,
                Some(parent) => pid = parent,
                None => return false,
            }
        }
        false
    };
    facts.iter().any(|f| f.pid != root_pid && !f.helper && (f.marked || descends(f.pid)))
}

pub(super) fn process_helper(p: &Proc) -> bool {
    p.exe_name.as_deref().is_some_and(is_helper) || is_helper(&p.name)
}

/// Which processes belong to one started game: the job's members on Windows, else those carrying the
/// start's marker or Wine prefix. The environment entries to look for are built once per marker.
pub(super) struct Marker {
    #[cfg(any(target_os = "linux", test))]
    pub(super) needle: Vec<u8>,
    #[cfg(any(target_os = "linux", test))]
    pub(super) wine: Vec<Vec<u8>>,
    pub(super) members: Option<std::collections::HashSet<u32>>,
}

impl Marker {
    #[cfg_attr(not(any(target_os = "linux", test)), allow(unused_variables))]
    pub(super) fn new(token: &str, prefix: Option<&str>, job: Option<&crate::launcher_job::Job>) -> Self {
        Marker {
            #[cfg(any(target_os = "linux", test))]
            needle: format!("{MARKER_ENV}={token}").into_bytes(),
            #[cfg(any(target_os = "linux", test))]
            wine: prefix_names(prefix).iter().map(|p| format!("WINEPREFIX={}", p.trim_end_matches('/')).into_bytes()).collect(),
            members: job.and_then(|j| j.member_pids()),
        }
    }

    #[cfg(test)]
    pub(super) fn marks(&self, pid: u32) -> bool {
        self.members.as_ref().is_some_and(|m| m.contains(&pid)) || pid_marked(pid, self)
    }

    /// One environment entry (`KEY=value`) that names this start.
    #[cfg(any(target_os = "linux", test))]
    pub(super) fn names(&self, entry: &[u8]) -> bool {
        entry == self.needle.as_slice() || self.wine.iter().any(|w| entry == w.as_slice() || entry.strip_suffix(b"/") == Some(w.as_slice()))
    }

    /// `marks` for a process in a snapshot: another account's process cannot carry this start's
    /// environment (and its environment cannot be read), so it is never opened. A host snapshot
    /// (Flatpak) brought the entries with it.
    pub(super) fn marks_process(&self, pid: u32, p: &Proc, own: &Option<sysinfo::Uid>) -> bool {
        self.members.as_ref().is_some_and(|m| m.contains(&pid)) || (!crate::watch::is_other_account(own, p) && self.marks_env(pid, p))
    }

    #[cfg(any(target_os = "linux", test))]
    fn marks_env(&self, pid: u32, p: &Proc) -> bool {
        match &p.env {
            Some(entries) => entries.iter().any(|e| self.names(e)),
            None => pid_marked(pid, self),
        }
    }

    #[cfg(not(any(target_os = "linux", test)))]
    fn marks_env(&self, pid: u32, _p: &Proc) -> bool {
        pid_marked(pid, self)
    }
}

/// The prefix as configured and, when it differs, as the filesystem resolves it (umu-run exports the resolved path).
#[cfg(any(target_os = "linux", test))]
pub(super) fn prefix_names(prefix: Option<&str>) -> Vec<String> {
    let Some(prefix) = prefix else { return Vec::new() };
    let mut names = vec![prefix.to_string()];
    if let Ok(real) = std::fs::canonicalize(prefix) {
        let real = real.to_string_lossy().into_owned();
        if real.trim_end_matches('/') != prefix.trim_end_matches('/') {
            names.push(real);
        }
    }
    names
}

/// A helper's marker never counts (`alive_among`), so its environment is not read.
pub(super) fn tree_alive(sys: &Procs, root_pid: u32, marker: &Marker) -> bool {
    let own = sys.own_user();
    let facts: Vec<Fact> = sys
        .processes()
        .map(|(pid, p)| {
            let helper = process_helper(p);
            Fact { pid, parent: p.parent, marked: !helper && marker.marks_process(pid, p, own), helper }
        })
        .collect();
    alive_among(&facts, root_pid)
}

/// Linux: a process carrying the start's marker, or (Proton) the game's `WINEPREFIX`. Proton's
/// processes run inside the Steam runtime container, so their parent chain may not lead back to the
/// program Moth started; the prefix still names the game.
#[cfg(target_os = "linux")]
pub(super) fn pid_marked(pid: u32, marker: &Marker) -> bool {
    std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|env| env.split(|b| *b == 0).any(|v| marker.names(v)))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn pid_marked(_pid: u32, _marker: &Marker) -> bool {
    false
}

/// The processes that belong to games Moth started, process id to appid: the program it started and
/// anything carrying the start's marker or the game's Wine prefix. The watcher uses it so focus and
/// the busiest-game tie-break credit these games like detected ones; their children count through
/// the nearest-ancestor walk.
pub fn pid_owners(sys: &Procs) -> HashMap<i32, String> {
    let list = started().clone();
    let own = sys.own_user();
    let pids: Vec<i32> = sys.processes().filter(|(_, p)| !process_helper(p)).map(|(pid, _)| pid as i32).collect();
    let markers: HashMap<&str, Marker> = list.iter().map(|s| (s.token.as_str(), Marker::new(&s.token, s.prefix.as_deref(), s.job.as_deref()))).collect();
    owners_of(&list, &pids, &|pid, s| {
        let Some(p) = sys.process(pid as u32) else { return false };
        markers.get(s.token.as_str()).is_some_and(|m| m.marks_process(pid as u32, p, own))
    })
}

pub(super) fn owners_of(list: &[Started], pids: &[i32], marked: &dyn Fn(i32, &Started) -> bool) -> HashMap<i32, String> {
    let mut out = HashMap::new();
    for s in list {
        if !s.root_exited {
            out.insert(s.root_pid as i32, s.appid.clone());
        }
        for pid in pids {
            if !out.contains_key(pid) && marked(*pid, s) {
                out.insert(*pid, s.appid.clone());
            }
        }
    }
    out
}

/// Whether a started game stays on the list: its program has not exited, or exited after the snapshot
/// was taken (the snapshot cannot speak for it), or something of its tree is still alive.
pub(super) fn keeps(s: &Started, snapshot_at: std::time::Instant, tree_alive: &dyn Fn(&Started) -> bool) -> bool {
    !s.root_exited || s.root_exited_at.is_some_and(|at| at > snapshot_at) || tree_alive(s)
}

/// Forgets the started games whose program exited before `snapshot_at` (taken just before `sys` was
/// refreshed) and whose tree is gone in that snapshot.
pub fn forget_finished(sys: &Procs, snapshot_at: std::time::Instant) {
    started().retain(|s| keeps(s, snapshot_at, &|s| tree_alive(sys, s.root_pid, &Marker::new(&s.token, s.prefix.as_deref(), s.job.as_deref()))));
}

/// The games Moth started that are still recorded as running; read-only, so it is safe under the live lock.
pub fn running_now() -> Vec<String> {
    let mut ids: Vec<String> = started().iter().filter(|s| !s.awaiting_game).map(|s| s.appid.clone()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Refreshes `sys` and runs `forget_finished` against that snapshot, stamped before the refresh as the
/// watcher does, then `running_now`; for tests.
#[cfg(test)]
#[cfg_attr(windows, allow(dead_code))]
pub(super) fn running(sys: &mut Procs) -> Vec<String> {
    let at = std::time::Instant::now();
    super::test_support::refreshed(sys);
    forget_finished(sys, at);
    running_now()
}

/// The games Moth started whose real program has not appeared yet (a Proton or umu start still
/// booting): not in `running`, but not gone either.
pub fn awaiting() -> Vec<String> {
    let mut ids: Vec<String> = started().iter().filter(|s| s.awaiting_game).map(|s| s.appid.clone()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Whether a game Moth started (running, or its program still to appear) uses this Wine prefix.
pub fn prefix_in_use(prefix: &Path) -> bool {
    started().iter().any(|s| s.prefix.as_deref().is_some_and(|p| Path::new(p) == prefix))
}

/// What the watcher needs to know of a process to tell whether it is a Windows game's own.
pub struct ProcView {
    pub pid: i32,
    pub parent: Option<i32>,
    /// Lowercase command line (or name).
    pub cmdline: String,
    /// Carries the start's marker or the game's Wine prefix.
    pub marked: bool,
}

/// Wine's own `C:\windows\...` (or `drive_c/windows/...`) tree: a path component `windows` right under
/// a drive, not any folder that happens to be called Windows deeper in a game's install path.
pub(super) fn in_wine_windows_dir(slashes: &str) -> bool {
    let parts: Vec<&str> = slashes.split('/').collect();
    parts.windows(2).any(|w| {
        let drive = w[0].rsplit(' ').next().unwrap_or("");
        w[1].split(' ').next() == Some("windows") && (drive == "drive_c" || (drive.len() == 2 && drive.ends_with(':')))
    })
}

/// A Windows program that is the game, not umu, GameMode or Wine's own services.
pub(super) fn is_game_process(cmdline: &str) -> bool {
    const NOT_THE_GAME: [&str; 3] = ["umu-run", "umu_run", "gamemoderun"];
    let slashes = cmdline.to_lowercase().replace('\\', "/");
    slashes.contains(".exe") && !NOT_THE_GAME.iter().any(|n| slashes.contains(n)) && !in_wine_windows_dir(&slashes)
}

/// Whether the game's own program runs under the started process `root`: a descendant of it or a
/// marked process, other than the root itself.
pub fn game_process_appeared(root: i32, procs: &[ProcView]) -> bool {
    let parents: HashMap<i32, Option<i32>> = procs.iter().map(|p| (p.pid, p.parent)).collect();
    let descends = |mut pid: i32| {
        for _ in 0..64 {
            match parents.get(&pid).copied().flatten() {
                Some(parent) if parent == root => return true,
                Some(parent) => pid = parent,
                None => return false,
            }
        }
        false
    };
    procs.iter().any(|p| p.pid != root && is_game_process(&p.cmdline) && (p.marked || descends(p.pid)))
}

/// Games Moth started through umu whose own program has appeared since the last call: their session
/// begins now. Answers their appids.
pub fn newly_running(sys: &Procs) -> Vec<String> {
    let mut list = started();
    let waiting: Vec<usize> = (0..list.len()).filter(|i| list[*i].awaiting_game).collect();
    if waiting.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in waiting {
        let (root, token, prefix, job) = (list[i].root_pid as i32, list[i].token.clone(), list[i].prefix.clone(), list[i].job.clone());
        let marker = Marker::new(&token, prefix.as_deref(), job.as_deref());
        let own = sys.own_user();
        let views: Vec<ProcView> = sys
            .processes()
            .map(|(pid, p)| {
                let cmdline = p.cmdline.to_lowercase();
                ProcView { pid: pid as i32, parent: p.parent.map(|q| q as i32), marked: cmdline.contains(".exe") && marker.marks_process(pid, p, own), cmdline }
            })
            .collect();
        if game_process_appeared(root, &views) {
            list[i].awaiting_game = false;
            out.push(list[i].appid.clone());
        }
    }
    out
}

pub(super) fn discard_live(app: Option<&tauri::AppHandle>, db_path: &Path, appid: &str) {
    let Ok(conn) = crate::db::open(db_path) else { return };
    let ended = crate::live::with_state(&conn, |s| match &s.live {
        Some(l) if l.appid == appid && l.source == moth_core::live::LiveSource::Launched => {
            s.live = None;
            true
        }
        _ => false,
    });
    if let Ok((true, state)) = ended {
        crate::live::notify_changed(app, &state);
    }
}

/// Every started game's appid, for tests and the debug console.
pub fn started_appids() -> HashMap<String, u32> {
    started().iter().map(|s| (s.appid.clone(), s.root_pid)).collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_prefix_behind_a_symlink_is_also_named_by_its_resolved_path() {
        let base = std::env::temp_dir().join(format!("moth-prefix-{}", std::process::id()));
        let real = base.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let names = prefix_names(link.to_str());
        assert_eq!(names.len(), 2);
        assert_eq!(names[0], link.to_string_lossy());
        assert_eq!(names[1], std::fs::canonicalize(&real).unwrap().to_string_lossy());
        assert_eq!(prefix_names(real.to_str()).len(), 1);
        assert!(prefix_names(None).is_empty());
        let _ = std::fs::remove_dir_all(base);
    }
    #[allow(unused_imports)]
    use moth_core::launch_plan::Program;
    #[allow(unused_imports)]
    use std::process::Command;
    use crate::launcher::test_support::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_browser_the_game_opened_does_not_keep_its_session_alive() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("browser");
        std::fs::copy(Command::new("sh").arg("-c").arg("command -v sleep").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap(), dir.join("firefox")).unwrap();
        std::fs::set_permissions(dir.join("firefox"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = dir.join("link-game");
        std::fs::write(&script, format!("#!/bin/sh\n{d}/firefox 20 &\nexit 0\n", d = dir.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let program = Program::bare(script.to_string_lossy());
        start(None, db, &dir, StartRequest::new("local:linkgame", "Link game", &program, Some(&folder))).unwrap();
        wait_for("the starter to exit", || root_exited("local:linkgame") || ended("local:linkgame"));
        let mut sys = Procs::default();
        assert!(!running(&mut sys).contains(&"local:linkgame".to_string()), "the game is gone; its browser, marker and all, is not the game");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_read_only_query_does_not_forget_and_the_retain_rule_judges_against_the_snapshot() {
        let before = std::time::Instant::now();
        let mut s = Started { appid: "local:late-start".into(), root_pid: u32::MAX, token: "t".into(), root_exited: true, root_exited_at: None, prefix: None, awaiting_game: false, job: None };
        let mut list = vec![s.clone()];
        let gone = |_: &Started| false;
        list.retain(|s| keeps(s, before, &gone));
        assert!(list.is_empty(), "exited before the snapshot with nothing alive");
        s.root_exited_at = Some(before + std::time::Duration::from_millis(5));
        assert!(keeps(&s, before, &gone), "exited after the snapshot: the snapshot cannot say");
        s.root_exited_at = Some(before);
        assert!(!keeps(&s, before, &gone));
        assert!(keeps(&s, before, &|_| true), "its tree is alive");
        s.root_exited = false;
        assert!(keeps(&s, before, &gone), "its program still runs");
    }

    #[test]
    fn a_marker_names_its_own_start_and_prefix_and_nothing_else() {
        let marker = Marker::new("abc", Some("/games/prefix/"), None);
        assert!(marker.names(format!("{MARKER_ENV}=abc").as_bytes()));
        assert!(!marker.names(format!("{MARKER_ENV}=abcd").as_bytes()));
        assert!(!marker.names(format!("{MARKER_ENV}=ab").as_bytes()));
        assert!(marker.names(b"WINEPREFIX=/games/prefix"));
        assert!(marker.names(b"WINEPREFIX=/games/prefix/"));
        assert!(!marker.names(b"WINEPREFIX=/games/prefix2"));
        assert!(!marker.names(b"HOME=/games/prefix"));
        assert!(Marker::new("abc", None, None).wine.is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_accounts_own_process_is_found_by_its_environment() {
        let mut child = Command::new("sleep").arg("30").env(MARKER_ENV, "own-env-token").spawn().unwrap();
        let mut sys = Procs::default();
        crate::watch::refresh_processes(&mut sys);
        let pid = child.id();
        let p = sys.process(pid).expect("the child is in the snapshot");
        let own = sys.own_user();
        assert!(Marker::new("own-env-token", None, None).marks_process(pid, p, own));
        assert!(!Marker::new("another-token", None, None).marks_process(pid, p, own));
        let host = Proc { parent: p.parent, user: p.user.clone(), cpu: 0.0, name: p.name.clone(), exe_name: None, cmdline: p.cmdline.clone(), env: Some(vec![format!("{MARKER_ENV}=host-token").into_bytes()]) };
        assert!(Marker::new("host-token", None, None).marks_process(pid, &host, own), "a host snapshot's own entries decide");
        assert!(!Marker::new("own-env-token", None, None).marks_process(pid, &host, own), "a host pid's number is never looked up in the sandbox's /proc");
        child.kill().ok();
        child.wait().ok();
    }

    #[test]
    fn games_named_like_a_browser_prefix_are_not_helpers() {
        for name in ["chrono", "chromatic", "chroma-quest", "chrono-trigger", "chrome-dino-game"] {
            assert!(!is_helper(name), "{name}");
        }
        for name in ["chrome", "chromium", "chromium-browser", "chrome-sandbox", "google-chrome-stable"] {
            assert!(is_helper(name), "{name}");
        }
    }

    #[test]
    fn only_the_games_own_processes_keep_it_alive_not_helpers_that_inherited_the_marker() {
        let root = 100;
        let browser_only = [fact(100, 1, true, false), fact(300, 1, true, true), fact(301, 300, true, true)];
        assert!(!alive_among(&browser_only, root), "the root alone, plus a marked browser and its children");
        let handed_over = [fact(300, 1, true, true), fact(200, 1, true, false)];
        assert!(alive_among(&handed_over, root), "a marked non-helper process is the game");
        let descendant = [fact(150, 100, false, false), fact(151, 150, false, false)];
        assert!(alive_among(&descendant, root));
        let helper_child = [fact(150, 100, false, true)];
        assert!(!alive_among(&helper_child, root));
        assert!(!alive_among(&[], root));
    }

    #[test]
    fn helper_programs_are_told_by_their_executable_name() {
        for name in ["xdg-open", "firefox", "Firefox", "chromium", "google-chrome-stable", "brave-browser", "steamwebhelper", "WebContent", "zen", "chrome.exe", "Chrome.EXE", "msedge.exe", "firefox.exe", "chrome_crashpad", "chrome_crashpad_handler.exe", "Isolated Web Co", "WebExtensions", "RDD Process", "Socket Process", "Utility Process", "Privileged Cont"] {
            assert!(is_helper(name), "{name}");
        }
        for name in ["Hades.exe", "wine64-preloader", "umu-run", "python3", "sleep", "zenless", "operation-game", "steam_app_1", "game", "steam", "chrono.exe", "Hades.exe"] {
            assert!(!is_helper(name), "{name}");
        }
    }

    #[test]
    fn only_wines_own_windows_folder_is_not_the_game() {
        assert!(!is_game_process("c:\\windows\\system32\\services.exe"));
        assert!(!is_game_process("/home/me/prefix/drive_c/windows/system32/explorer.exe"));
        assert!(!is_game_process("Z:\\home\\me\\prefix\\drive_c\\Windows\\SysWOW64\\rpcss.exe"));
        assert!(is_game_process("/games/Windows Games/Hades/Hades.exe"), "a folder that happens to be called Windows");
        assert!(is_game_process("z:\\games\\windows-tools\\game.exe"));
        assert!(!is_game_process("/usr/bin/umu-run /games/Hades.exe"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_game_whose_starter_hands_over_to_another_process_is_still_followed() {
        let dir = temp("handover");
        let script = dir.join("hand-over");
        std::fs::write(&script, format!("#!/bin/sh\n( while [ ! -f {r} ]; do sleep 0.1; done ) &\nexit 0\n", r = dir.join("release").display()).as_bytes()).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let program = Program::bare(script.to_string_lossy());
        start(None, db, &dir, StartRequest::new("local:handover", "Hand over", &program, Some(&folder))).unwrap();
        wait_for("the starter to exit", || root_exited("local:handover"));
        let mut sys = Procs::default();
        assert!(running(&mut sys).contains(&"local:handover".to_string()), "the starter exited but the game it started runs on");
        std::fs::write(dir.join("release"), b"").unwrap();
        wait_for("the handed-over process to end", || {
            !running(&mut sys).contains(&"local:handover".to_string())
        });
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_job_member_belongs_to_the_game_without_a_marker_and_a_stranger_does_not() {
        let marker = Marker { needle: b"MOTH_LAUNCH=t".to_vec(), wine: Vec::new(), members: Some(std::collections::HashSet::from([41, 42])) };
        assert!(marker.marks(41) && marker.marks(42));
        assert!(!marker.marks(4_000_000_000));
        let facts = [Fact { pid: 40, parent: None, marked: marker.marks(40), helper: false }, Fact { pid: 42, parent: Some(999), marked: marker.marks(42), helper: false }];
        assert!(alive_among(&facts, 40), "a job member whose parent is gone keeps the game alive");
        assert!(!alive_among(&facts[..1], 40));
    }

    #[cfg(unix)]
    #[test]
    fn umu_downloading_its_runtime_is_not_the_game_and_the_game_appearing_is() {
        let downloading = [
            view(10, 1, "/home/me/.local/bin/umu-run /games/Hades/Hades.exe", true),
            view(11, 10, "python3 /home/me/.local/bin/umu-run /games/Hades/Hades.exe", true),
            view(12, 11, "tar -xf /home/me/.local/share/umu/runtime.tar.xz", true),
        ];
        assert!(!game_process_appeared(10, &downloading));
        let prefix_setup = [downloading[0].clone_view(), view(20, 1, "C:\\windows\\system32\\services.exe", true), view(21, 1, "wineserver", true)];
        assert!(!game_process_appeared(10, &prefix_setup), "wine's own services are not the game");
        let running = [downloading[0].clone_view(), view(20, 1, "C:\\windows\\system32\\services.exe", true), view(30, 1, "Z:\\games\\Hades\\Hades.exe", true)];
        assert!(game_process_appeared(10, &running), "a marked game process outside the parent chain counts");
        let child = [downloading[0].clone_view(), view(31, 10, "/games/Hades/Hades.exe", false)];
        assert!(game_process_appeared(10, &child), "so does a descendant");
        let wrapped = [view(9, 1, "gamemoderun /home/me/.local/bin/umu-run /games/Hades.exe", false), view(10, 9, "umu-run /games/Hades.exe", false)];
        assert!(!game_process_appeared(9, &wrapped), "the wrappers carrying the exe name in their arguments don't count");
    }
}
