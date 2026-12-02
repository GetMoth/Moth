//! The login window's log: `logs/login.log` under the app folder, so a sign-in that did not
//! complete leaves a trace in release builds. 128 KiB cap, one rotated copy. Lines hold event
//! kinds and hosts (or host and path) only: never a query string, code, token or cookie.
//! See src-tauri/README.md "Store login window".

use std::path::Path;

pub const LOG_NAME: &str = "login.log";
const MAX_BYTES: u64 = 128 * 1024;

/// Appends one line, `<timestamp> <store> <text>`; never fails the caller.
pub fn append(logs_dir: &Path, store: &str, text: &str) {
    crate::watch_log::append_capped(logs_dir, LOG_NAME, MAX_BYTES, &format!("{store} {text}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_carry_the_store_and_the_text_and_the_log_stays_capped() {
        let dir = std::env::temp_dir().join(format!("moth-loginlog-{}", uuid::Uuid::new_v4()));
        append(&dir, "gog", "window opened");
        let text = std::fs::read_to_string(dir.join(LOG_NAME)).unwrap();
        assert!(text.trim_end().ends_with(" gog window opened"));
        std::fs::write(dir.join(LOG_NAME), vec![b'x'; MAX_BYTES as usize]).unwrap();
        append(&dir, "gog", "fresh");
        assert_eq!(std::fs::read_to_string(dir.join(LOG_NAME)).unwrap().lines().count(), 1);
        assert_eq!(std::fs::metadata(dir.join("login.log.1")).unwrap().len(), MAX_BYTES);
    }
}
