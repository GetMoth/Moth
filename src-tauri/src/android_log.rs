//! The Android side's own log lines (A78 R3). A plugin call returns its lines with its answer and Rust
//! writes them through the app log; a background job that ran while Rust was not up appends to
//! `android-pending.log`, which is folded into the log at the next start. The line format and parsing
//! are `moth_core::diag_log`. See src-tauri/README.md "Developer log".

use std::path::Path;

use moth_core::diag_log::{android_message, fold_pending as parse_pending, parse_android_line, AndroidLine};

pub const PENDING: &str = "android-pending.log";
const TARGET: &str = "moth_lib::android";

fn write(line: &AndroidLine) {
    let level = match line.level.as_str() {
        "ERROR" => log::Level::Error,
        "WARN" => log::Level::Warn,
        "DEBUG" => log::Level::Debug,
        _ => log::Level::Info,
    };
    log::log!(target: TARGET, level, "android {} {}", line.area, android_message(line));
}

/// Writes the lines a plugin call returned.
pub fn relay(lines: &[String]) -> usize {
    let parsed: Vec<AndroidLine> = lines.iter().filter_map(|l| parse_android_line(l)).collect();
    parsed.iter().for_each(write);
    parsed.len()
}

/// Moves what the background job wrote while Rust was not running into the log, then removes the file.
pub fn fold_pending(logs_dir: &Path) -> usize {
    let pending = logs_dir.join(PENDING);
    let taking = logs_dir.join(format!("{PENDING}.folding"));
    if std::fs::rename(&pending, &taking).is_err() {
        return 0;
    }
    let text = std::fs::read_to_string(&taking).unwrap_or_default();
    let lines = parse_pending(&text);
    lines.iter().for_each(write);
    let _ = std::fs::remove_file(&taking);
    if !lines.is_empty() {
        log::info!("android pending folded lines={}", lines.len());
    }
    lines.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_lines_are_folded_once_and_the_file_goes() {
        let dir = std::env::temp_dir().join(format!("moth-android-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(PENDING), "1700000000000|INFO|worker|pass finished read=3\nnoise\n1700000001000|WARN|worker|skipped reason=no_access\n").unwrap();
        assert_eq!(fold_pending(&dir), 2);
        assert!(!dir.join(PENDING).exists() && !dir.join(format!("{PENDING}.folding")).exists());
        assert_eq!(fold_pending(&dir), 0);
        assert_eq!(relay(&["INFO|usage|read=4".to_string(), "junk".to_string()]), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
