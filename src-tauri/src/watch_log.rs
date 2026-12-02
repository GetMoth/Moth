//! The watcher's own log file: `logs/watcher.log` under the app folder, so a stopped watcher leaves
//! a trace in release builds, where stderr goes nowhere. Size-capped; one rotated copy.
//! Holds only what the watcher already says in its debug console (no command lines).
//! See src-tauri/README.md "Watcher supervisor".

use std::io::Write;
use std::path::Path;

pub const LOG_NAME: &str = "watcher.log";
const MAX_BYTES: u64 = 256 * 1024;

/// Appends one line; never fails the caller (a log that cannot be written is not a reason to stop recording).
pub fn append(logs_dir: &Path, line: &str) {
    append_capped(logs_dir, LOG_NAME, MAX_BYTES, line);
}

/// `append` for any log file name and size cap (the login log is `login.log`, 128 KiB).
pub fn append_capped(logs_dir: &Path, name: &str, cap: u64, line: &str) {
    let _ = try_append(logs_dir, name, cap, line);
}

fn try_append(logs_dir: &Path, name: &str, cap: u64, line: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(logs_dir)?;
    let path = logs_dir.join(name);
    rotate_if_full(&path, cap)?;
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z");
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{stamp} {}", line.replace(['\n', '\r'], " "))
}

fn rotate_if_full(path: &Path, cap: u64) -> std::io::Result<()> {
    let full = std::fs::metadata(path).is_ok_and(|m| m.len() >= cap);
    if full {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-watchlog-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lines_are_appended_one_per_line_with_a_timestamp() {
        let d = dir("append");
        append(&d.join("logs"), "started: 100");
        append(&d.join("logs"), "two\nlines");
        let text = std::fs::read_to_string(d.join("logs").join(LOG_NAME)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" started: 100") && lines[0].starts_with("20"));
        assert!(lines[1].ends_with(" two lines"));
    }

    #[test]
    fn a_full_log_rotates_to_one_old_copy_and_stays_capped() {
        let d = dir("rotate");
        let logs = d.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join(LOG_NAME), vec![b'x'; MAX_BYTES as usize]).unwrap();
        append(&logs, "fresh");
        let now = std::fs::read_to_string(logs.join(LOG_NAME)).unwrap();
        assert!(now.lines().count() == 1 && now.contains("fresh"));
        assert_eq!(std::fs::metadata(logs.join("watcher.log.1")).unwrap().len(), MAX_BYTES);
    }

    #[test]
    fn an_unwritable_place_is_ignored() {
        let d = dir("blocked");
        std::fs::write(d.join("logs"), "a file where the folder should be").unwrap();
        append(&d.join("logs"), "dropped");
    }
}
