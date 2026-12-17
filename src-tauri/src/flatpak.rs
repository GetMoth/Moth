//! Moth inside a Flatpak sandbox: the host's processes and the games Moth starts live outside it, so
//! both go through `flatpak-spawn --host`. Outside a sandbox nothing here runs. See src-tauri/README.md
//! "Flatpak: host processes and starts".

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

use crate::watch::Proc;

const SPAWN: &str = "flatpak-spawn";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(3);
const SCAN_TIMEOUT: Duration = Duration::from_secs(5);
/// One host process list: 8 MiB, `bounded::PAGE`.
const SCAN_CAP: u64 = crate::bounded::PAGE;
const SECTION: &[u8] = b"\n--\n";

pub fn sandboxed() -> bool {
    static INSIDE: OnceLock<bool> = OnceLock::new();
    *INSIDE.get_or_init(|| inside(Path::new("/.flatpak-info").exists(), std::env::var_os("FLATPAK_ID")))
}

fn inside(info_file: bool, flatpak_id: Option<OsString>) -> bool {
    info_file || flatpak_id.is_some_and(|id| !id.is_empty())
}

/// `cmd` run on the host: its folder and the variables set on it travel as `flatpak-spawn` options,
/// the program and its arguments as they are, with no shell.
pub fn host_command(cmd: &Command) -> Command {
    let mut host = Command::new(SPAWN);
    host.args(host_args(cmd));
    host
}

fn host_args(cmd: &Command) -> Vec<OsString> {
    let mut args = vec![OsString::from("--host")];
    if let Some(dir) = cmd.get_current_dir() {
        args.push(joined(&["--directory=".as_ref(), dir.as_os_str()]));
    }
    args.extend(cmd.get_envs().filter_map(|(key, value)| value.map(|v| joined(&["--env=".as_ref(), key, "=".as_ref(), v]))));
    args.push(cmd.get_program().to_os_string());
    args.extend(cmd.get_args().map(OsStr::to_os_string));
    args
}

fn joined(parts: &[&OsStr]) -> OsString {
    parts.iter().fold(OsString::new(), |mut s, p| {
        s.push(p);
        s
    })
}

const FIND_SCRIPT: &str = r#"p=$(PATH="$PATH:$HOME/.local/bin" command -v "$1") && case $p in /*) [ -f "$p" ] && [ -x "$p" ] && printf %s "$p";; esac"#;
const RESOLVE_SCRIPT: &str = r#"p=$(realpath -e -- "$2") && [ "$1" "$p" ] && printf %s "$p""#;

fn host_script_args(script: &str, args: &[&OsStr]) -> Vec<OsString> {
    let mut argv: Vec<OsString> = ["--host", "sh", "-c", script, "sh"].map(OsString::from).into();
    argv.extend(args.iter().map(|a| a.to_os_string()));
    argv
}

fn answer(argv: &[OsString]) -> Option<PathBuf> {
    let text = host_text(SPAWN.as_ref(), argv, ANSWER_TIMEOUT)?;
    (!text.is_empty()).then(|| PathBuf::from(text))
}

fn host_text(program: &OsStr, argv: &[OsString], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program).args(argv).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::Builder::new().name("moth-host-answer".into()).spawn(move || {
        let mut buf = Vec::new();
        let read = out.take(SCAN_CAP + 1).read_to_end(&mut buf);
        let _ = tx.send(read.map(|_| buf));
    });
    let got = reader.ok().and_then(|_| rx.recv_timeout(timeout).ok());
    if got.is_none() {
        let _ = child.kill();
    }
    let status = child.wait().ok()?;
    let buf = got?.ok()?;
    (status.success() && buf.len() as u64 <= SCAN_CAP).then(|| String::from_utf8(buf).ok()).flatten()
}

/// The names in a host folder, or none when it is missing or the host did not answer in time.
pub fn host_list(dir: &Path) -> Vec<String> {
    let argv = host_script_args(r#"ls -1 -- "$1""#, &[dir.as_os_str()]);
    host_text(SPAWN.as_ref(), &argv, ANSWER_TIMEOUT).map(|t| t.lines().map(str::to_owned).collect()).unwrap_or_default()
}

/// A program on the host's `PATH` or in its `~/.local/bin`, as an absolute path.
pub fn host_program(name: &str) -> Option<PathBuf> {
    answer(&host_script_args(FIND_SCRIPT, &[name.as_ref()]))
}

/// `path` resolved on the host when it is there as a regular file (`"-f"`) or a folder (`"-d"`).
pub fn host_resolve(test: &'static str, path: &Path) -> Option<PathBuf> {
    answer(&host_script_args(RESOLVE_SCRIPT, &[test.as_ref(), path.as_os_str()]))
}

pub fn is_dir(path: &Path) -> bool {
    if sandboxed() {
        host_resolve("-d", path).is_some()
    } else {
        path.is_dir()
    }
}

/// Every host process, the Moth start marker and Wine prefix among their variables, in one fixed
/// script run once on the host.
fn scan_script() -> String {
    format!("ps -e -o pid=,ppid=,uid=,pcpu=,comm=; echo --; ps -e -o pid=,args=; echo --; grep -saozHE '^({}|WINEPREFIX)=.*' /proc/[0-9]*/environ", crate::launcher::MARKER_ENV)
}

/// The host's processes, or `None` when they could not be read within the time and size allowed.
pub fn host_processes() -> Option<HashMap<u32, Proc>> {
    let mut child = Command::new(SPAWN).args(["--host", "sh", "-c", &scan_script()]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::Builder::new().name("moth-host-ps".into()).spawn(move || {
        let mut buf = Vec::new();
        let read = out.take(SCAN_CAP + 1).read_to_end(&mut buf);
        let _ = tx.send(read.map(|_| buf));
    });
    let got = reader.ok().and_then(|_| rx.recv_timeout(SCAN_TIMEOUT).ok());
    if got.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let buf = got?.ok()?;
    if buf.len() as u64 > SCAN_CAP {
        return None;
    }
    parse(&buf)
}

pub fn own_user() -> Option<sysinfo::Uid> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").ok().and_then(|m| m.uid().to_string().parse().ok())
    }
    #[cfg(not(unix))]
    None
}

fn split_section(buf: &[u8]) -> Option<(&[u8], &[u8])> {
    let at = buf.windows(SECTION.len()).position(|w| w == SECTION)?;
    Some((&buf[..at], &buf[at + SECTION.len()..]))
}

fn fields(line: &str, n: usize) -> Option<(Vec<&str>, &str)> {
    let mut rest = line.trim_start();
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (field, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        out.push(field);
        rest = tail.trim_start();
    }
    (!out.iter().any(|f| f.is_empty())).then_some((out, rest.trim_end()))
}

fn parse(buf: &[u8]) -> Option<HashMap<u32, Proc>> {
    let (stats, rest) = split_section(buf)?;
    let (args, environ) = split_section(rest)?;
    let mut procs = HashMap::new();
    for line in String::from_utf8_lossy(stats).lines() {
        let Some((f, name)) = fields(line, 4) else { continue };
        let (Ok(pid), Ok(ppid)) = (f[0].parse::<u32>(), f[1].parse::<u32>()) else { continue };
        procs.insert(pid, Proc { parent: (ppid != 0).then_some(ppid), user: f[2].parse().ok(), cpu: f[3].parse().unwrap_or(0.0), name: name.to_string(), exe_name: None, cmdline: name.to_string(), env: Some(Vec::new()) });
    }
    for line in String::from_utf8_lossy(args).lines() {
        let Some((f, cmdline)) = fields(line, 1) else { continue };
        if let (Ok(pid), false) = (f[0].parse::<u32>(), cmdline.is_empty() || cmdline.starts_with('[')) {
            if let Some(p) = procs.get_mut(&pid) {
                p.cmdline = cmdline.to_string();
            }
        }
    }
    for record in environ.split(|b| *b == 0) {
        let Some(rest) = record.strip_prefix(b"/proc/") else { continue };
        let Some(slash) = rest.iter().position(|b| *b == b'/') else { continue };
        let Some(entry) = rest[slash..].strip_prefix(b"/environ:") else { continue };
        let pid = std::str::from_utf8(&rest[..slash]).ok().and_then(|s| s.parse::<u32>().ok());
        if let Some(env) = pid.and_then(|pid| procs.get_mut(&pid)).and_then(|p| p.env.as_mut()) {
            env.push(entry.to_vec());
        }
    }
    Some(procs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sandbox_is_known_by_its_info_file_or_its_app_id() {
        assert!(inside(true, None));
        assert!(inside(false, Some("app.getmoth.moth".into())));
        assert!(!inside(false, None));
        assert!(!inside(false, Some("".into())), "an empty FLATPAK_ID is no sandbox");
    }

    #[test]
    fn a_host_start_keeps_folder_variables_program_and_arguments_as_separate_words() {
        let mut cmd = Command::new("/games/My Game/run.sh");
        cmd.args(["--level", "$(rm -rf ~); `x`", "a b"]).current_dir("/games/My Game").env("MOTH_LAUNCH", "tok=1").env("WINEPREFIX", "/p fx");
        let host = host_command(&cmd);
        assert_eq!(host.get_program(), "flatpak-spawn");
        let args: Vec<&OsStr> = host.get_args().collect();
        assert_eq!(args[..2], ["--host", "--directory=/games/My Game"]);
        let mut envs = args[2..4].to_vec();
        envs.sort();
        assert_eq!(envs, ["--env=MOTH_LAUNCH=tok=1", "--env=WINEPREFIX=/p fx"]);
        assert_eq!(args[4..], ["/games/My Game/run.sh", "--level", "$(rm -rf ~); `x`", "a b"], "the game's own words follow the program untouched");
    }

    #[cfg(unix)]
    fn on_this_machine(argv: Vec<OsString>) -> Option<PathBuf> {
        let out = Command::new("sh").args(&argv[2..]).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
    }

    #[cfg(unix)]
    #[test]
    fn a_host_lookup_resolves_a_folder_and_a_file_with_quotes_and_spaces_as_plain_arguments() {
        let dir = std::env::temp_dir().join(format!("moth-host-{}", std::process::id())).join("a b'\"$(touch pwned); `x`");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("run it.sh");
        std::fs::write(&file, "").unwrap();
        let ask = |test: &'static str, p: &Path| on_this_machine(host_script_args(RESOLVE_SCRIPT, &[test.as_ref(), p.as_os_str()]));
        let real = std::fs::canonicalize(&dir).unwrap();
        assert_eq!(ask("-d", &dir), Some(real.clone()));
        assert_eq!(ask("-f", &file), Some(real.join("run it.sh")));
        assert_eq!(ask("-f", &dir), None, "a folder is not a file");
        assert_eq!(ask("-d", &dir.join("gone")), None);
        assert!(!real.join("pwned").exists() && !Path::new("pwned").exists(), "nothing in the path ran");
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_host_program_lookup_answers_an_absolute_runnable_path_or_nothing() {
        let find = |name: &str| on_this_machine(host_script_args(FIND_SCRIPT, &[name.as_ref()]));
        let sh = find("sh").unwrap();
        assert!(sh.is_absolute() && sh.is_file());
        assert_eq!(find("moth-no-such-program"), None);
        assert_eq!(find("cd"), None, "a shell builtin is no program");
    }

    #[test]
    fn a_host_answer_that_never_comes_ends_at_the_timeout_and_the_child_is_killed() {
        let started = std::time::Instant::now();
        let argv: Vec<OsString> = ["-c", "sleep 30"].map(OsString::from).into();
        assert_eq!(host_text("sh".as_ref(), &argv, Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_host_scan_is_one_fixed_script_naming_the_start_marker() {
        let script = scan_script();
        assert!(script.contains("'^(MOTH_LAUNCH|WINEPREFIX)=.*'"));
        assert_eq!(script, scan_script());
    }

    #[test]
    fn host_processes_are_read_with_parents_owners_names_command_lines_and_markers() {
        let out = b"    1     0     0  0.0 systemd\n  812     1  1000  0.5 steam\n  900   812  1000 42.1 Hades.exe\n  901   900  1000  0.0 Web Content\n   37     2     0  0.0 kworker/0:1\n--\n    1 /sbin/init splash\n  812 /home/me/.steam/steam -silent\n  900 Z:\\games\\Hades\\Hades.exe -dx11\n  901 /usr/lib/firefox/firefox -contentproc\n   37 [kworker/0:1]\n--\n/proc/900/environ:MOTH_LAUNCH=tok\0/proc/900/environ:WINEPREFIX=/home/me/pfx\0/proc/12/environ:MOTH_LAUNCH=gone\0";
        let procs = parse(out).unwrap();
        assert_eq!(procs.len(), 5);
        assert_eq!(procs[&1].parent, None, "pid 1 has no parent");
        let game = &procs[&900];
        assert_eq!((game.parent, game.cpu, game.name.as_str()), (Some(812), 42.1, "Hades.exe"));
        assert_eq!(game.user, "1000".parse().ok());
        assert_eq!(game.cmdline, "Z:\\games\\Hades\\Hades.exe -dx11");
        assert_eq!(game.env.as_deref(), Some(&[b"MOTH_LAUNCH=tok".to_vec(), b"WINEPREFIX=/home/me/pfx".to_vec()][..]));
        assert_eq!(procs[&901].name, "Web Content", "a name with a space stays whole");
        assert_eq!(procs[&37].cmdline, "kworker/0:1", "a kernel thread is known by its name, as sysinfo gives it");
        assert_eq!(procs[&812].env.as_deref(), Some(&[][..]), "no marker read means none, never the sandbox's own /proc");
    }

    #[test]
    fn a_cut_off_host_answer_is_no_snapshot() {
        assert!(parse(b"  1  0  0  0.0 systemd\n").is_none());
        assert!(parse(b"").is_none());
        assert!(parse(b"  1  0  0  0.0 systemd\n--\n  1 /sbin/init\n").is_none(), "markers not read: no snapshot");
        assert_eq!(parse(b"  1  0  0  0.0 systemd\n--\n  1 /sbin/init\n--\n").map(|p| p.len()), Some(1));
    }
}
