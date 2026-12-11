use std::io::Read;
use std::path::{Path, PathBuf};


use super::*;

/// The file name for an appid's last-run log: `gog:1207` becomes `gog_1207`.
pub fn log_name(appid: &str) -> String {
    let safe: String = appid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("{safe}-last.log")
}

/// The last-run log: opened for appending (the game and everything it starts share it), owner-only,
/// emptied at each start. The game writes to the file itself, so nothing of Moth's holds the other end
/// of a pipe and quitting Moth cannot make the game's next write fail.
pub(super) fn open_log(path: &Path) -> Option<std::fs::File> {
    #[cfg(windows)]
    std::fs::File::create(path).ok()?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600)).ok()?;
    }
    #[cfg(not(windows))]
    file.set_len(0).ok()?;
    Some(file)
}

/// The end of the log, for telling why a start failed.
pub(super) fn log_tail(path: &Path) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if f.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL_BYTES as u64))).is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    let _ = f.take(LOG_TAIL_BYTES as u64).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A log grown past the cap keeps only (about) its last `LOG_TAIL_KEEP` bytes: the end is what tells
/// why a start failed. The game appends through its own handle the whole time.
pub(super) fn trim_log(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.len() <= LOG_CAP_BYTES as u64 {
        return;
    }
    #[cfg(target_os = "linux")]
    if drop_front_in_place(path, meta.len()) {
        return;
    }
    copy_tail_back(path, meta.len());
}

/// Linux: the front of the file is cut out by the filesystem itself, so nothing the game writes
/// meanwhile is lost or reordered. Collapsing the range shortens the file (ext4, xfs); where that is
/// not offered (btrfs, tmpfs) the front's blocks are freed and the file keeps its length.
#[cfg(target_os = "linux")]
fn drop_front_in_place(path: &Path, len: u64) -> bool {
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::io::AsRawFd;
    let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) else { return false };
    let block = file.metadata().map(|m| m.blksize()).unwrap_or(4096).max(1);
    let front = (len - LOG_TAIL_KEEP as u64) / block * block;
    if front == 0 {
        return false;
    }
    let fd = file.as_raw_fd();
    // SAFETY: `fd` is an open file of ours; the range lies inside it and is block aligned.
    if unsafe { libc::fallocate(fd, libc::FALLOC_FL_COLLAPSE_RANGE, 0, front as libc::off_t) } == 0 {
        return true;
    }
    // SAFETY: as above; punching a hole keeps the length, so no offset the game holds moves.
    unsafe { libc::fallocate(fd, libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE, 0, front as libc::off_t) == 0 }
}

/// Elsewhere: the tail is read, the file emptied and the tail written back. What the game writes
/// between the read and the emptying is read again just before it, so only that last instant is open.
fn copy_tail_back(path: &Path, len: u64) {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return };
    let mut keep = Vec::new();
    if f.seek(SeekFrom::Start(len - LOG_TAIL_KEEP as u64)).is_err() || f.read_to_end(&mut keep).is_err() {
        return;
    }
    let Ok(w) = std::fs::OpenOptions::new().write(true).open(path) else { return };
    let Ok(mut a) = std::fs::OpenOptions::new().append(true).open(path) else { return };
    if f.read_to_end(&mut keep).is_ok() && w.set_len(0).is_ok() {
        let _ = std::io::Write::write_all(&mut a, &keep);
    }
}

/// Keeps the log within its cap for as long as Moth follows the game, however long the started
/// program itself lived.
pub(super) fn keep_log_trimmed(path: PathBuf, token: String) {
    let _ = std::thread::Builder::new().name("moth-log-trim".into()).spawn(move || loop {
        std::thread::sleep(LOG_TRIM_EVERY);
        if !started().iter().any(|s| s.token == token) {
            break;
        }
        trim_log(&path);
    });
}

/// Where a started game's output goes.
pub fn log_path(data_dir: &Path, appid: &str) -> PathBuf {
    data_dir.join("logs").join("games").join(log_name(appid))
}


#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use moth_core::launch_plan::Program;
    #[allow(unused_imports)]
    use sysinfo::System;
    use crate::launcher::test_support::*;

    /// The bytes a log takes: its length, or its allocated blocks where the front was freed in place.
    fn on_disk(path: &Path) -> u64 {
        let meta = std::fs::metadata(path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            meta.len().min(meta.blocks() * 512)
        }
        #[cfg(not(unix))]
        meta.len()
    }

    #[test]
    fn trimming_keeps_what_is_written_after_the_cut_in_order() {
        let dir = temp("trim-order");
        let path = dir.join("x.log");
        let mut game = open_log(&path).unwrap();
        let mut big = vec![b'a'; LOG_CAP_BYTES];
        big.extend_from_slice(b"BEFORE-");
        std::io::Write::write_all(&mut game, &big).unwrap();
        trim_log(&path);
        std::io::Write::write_all(&mut game, b"AFTER").unwrap();
        assert!(log_tail(&path).ends_with("BEFORE-AFTER"), "the game's later writes land after the kept tail");
        assert!(on_disk(&path) < LOG_CAP_BYTES as u64);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_tail_copy_keeps_the_end() {
        let dir = temp("trim-copy");
        let path = dir.join("x.log");
        let mut big = vec![b'a'; LOG_CAP_BYTES];
        big.extend_from_slice(b"THE-END");
        std::fs::write(&path, &big).unwrap();
        copy_tail_back(&path, big.len() as u64);
        assert_eq!(std::fs::metadata(&path).unwrap().len() as usize, LOG_TAIL_KEEP);
        assert!(log_tail(&path).ends_with("THE-END"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn log_names_are_safe_file_names() {
        assert_eq!(log_name("gog:1207658924"), "gog_1207658924-last.log");
        assert_eq!(log_name("local:../../etc"), "local_______etc-last.log");
    }

    #[test]
    fn the_last_run_log_starts_empty_keeps_a_tail_and_starts_over_past_its_cap() {
        let dir = temp("log");
        let path = dir.join("x.log");
        std::fs::write(&path, b"old run").unwrap();
        let file = open_log(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0, "a new start empties it");
        drop(file);
        std::fs::write(&path, [vec![b'a'; LOG_TAIL_BYTES], b"0123456789ABCDEF".to_vec()].concat()).unwrap();
        let tail = log_tail(&path);
        assert!(tail.ends_with("ABCDEF") && tail.len() == LOG_TAIL_BYTES);
        assert_eq!(log_tail(&dir.join("missing.log")), "");
        trim_log(&path);
        assert!(std::fs::metadata(&path).unwrap().len() > 0, "under the cap it stays");
        let mut big = vec![b'a'; LOG_CAP_BYTES];
        big.extend_from_slice(b"THE-END");
        std::fs::write(&path, big).unwrap();
        trim_log(&path);
        assert!(on_disk(&path) <= (LOG_TAIL_KEEP + 64 * 1024) as u64, "cut to about its end ({})", on_disk(&path));
        assert!(on_disk(&path) >= LOG_TAIL_KEEP as u64, "never emptied");
        assert!(log_tail(&path).ends_with("THE-END"), "the tail that tells why a start failed survives");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::remove_file(&path).unwrap();
            std::fs::write(&path, b"old").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            open_log(&path).unwrap();
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_game_writes_to_its_log_file_not_to_a_pipe_into_moth_so_it_survives_moth_quitting() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("nopipe");
        let script = dir.join("chatty-game");
        let kind = dir.join("kind");
        std::fs::write(&script, format!("#!/bin/sh\nif [ -f /proc/self/fd/1 ] && [ -f /proc/self/fd/2 ]; then echo regular-files > {k}; else echo pipe > {k}; fi\nsleep 1\necho late-output\necho late-error >&2\n", k = kind.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let program = Program::bare(script.to_string_lossy());
        start(None, db, &dir, StartRequest::new("local:chatty", "Chatty", &program, Some(&folder))).unwrap();
        wait_for("the chatty game to end", || ended("local:chatty"));
        assert_eq!(std::fs::read_to_string(&kind).unwrap().trim(), "regular-files", "no pipe whose reader closes when Moth quits");
        let log = std::fs::read_to_string(log_path(&dir, "local:chatty")).unwrap();
        assert!(log.contains("late-output") && log.contains("late-error"), "output written after start() returned still lands in the log: {log}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_log_stays_within_its_cap_while_the_game_runs_on_after_its_starter_exited() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("capped");
        let script = dir.join("starter");
        std::fs::write(&script, b"#!/bin/sh\n( i=0; while [ $i -lt 40 ]; do head -c 200000 /dev/zero | tr '\\0' 'x'; echo END-$i; i=$((i+1)); sleep 0.1; done ) &\nexit 0\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let program = Program::bare(script.to_string_lossy());
        start(None, db, &dir, StartRequest::new("local:capped", "Capped", &program, Some(&folder))).unwrap();
        let log = log_path(&dir, "local:capped");
        let mut peak = 0;
        wait_for("the game to write more than half the cap", || {
            peak = peak.max(if log.exists() { on_disk(&log) } else { 0 });
            peak > LOG_CAP_BYTES as u64 / 2
        });
        let mut sys = System::new();
        wait_for("the game and everything it started to end", || {
            peak = peak.max(if log.exists() { on_disk(&log) } else { 0 });
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            !running(&mut sys).contains(&"local:capped".to_string())
        });
        assert!(peak > LOG_CAP_BYTES as u64 / 2, "the game wrote a lot ({peak})");
        assert!(peak < LOG_CAP_BYTES as u64 * 6, "and the log was kept in bounds after the starter exited ({peak})");
        std::fs::remove_dir_all(dir).ok();
    }
}
