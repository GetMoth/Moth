//! On Linux, the process's own error output (what GTK, WebKit and Wayland print before they end an
//! app) goes to `logs/native.log`; the previous run's file is kept as `native.log.1`. Nothing else
//! catches it when Moth is started from a launcher, and it is the only trace of a crash that
//! leaves no panic.

use std::path::Path;

pub const LOG_NAME: &str = "native.log";

/// Rotates the file and points stderr at it. Returns whether stderr now goes there.
pub fn capture(logs_dir: &Path) -> bool {
    imp::capture(logs_dir)
}

#[cfg(any(test, all(unix, not(target_os = "android"), not(debug_assertions))))]
fn rotate(logs_dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(logs_dir)?;
    let path = logs_dir.join(LOG_NAME);
    if path.exists() {
        let _ = std::fs::rename(&path, logs_dir.join(format!("{LOG_NAME}.1")));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(all(unix, not(target_os = "android"), not(debug_assertions)))]
mod imp {
    use std::os::fd::AsRawFd;
    use std::path::Path;

    extern "C" {
        fn dup2(old: i32, new: i32) -> i32;
    }

    pub fn capture(logs_dir: &Path) -> bool {
        let Ok(file) = super::rotate(logs_dir) else { return false };
        // SAFETY: both descriptors are valid; stderr is replaced atomically and the file's own
        // descriptor closes when `file` drops, leaving descriptor 2 as the only handle.
        unsafe { dup2(file.as_raw_fd(), 2) == 2 }
    }
}

#[cfg(not(all(unix, not(target_os = "android"), not(debug_assertions))))]
mod imp {
    use std::path::Path;

    pub fn capture(_logs_dir: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_previous_runs_file_is_kept_beside_the_new_one() {
        let dir = std::env::temp_dir().join(format!("moth-native-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(LOG_NAME), "old run").unwrap();
        rotate(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("native.log.1")).unwrap(), "old run");
        assert_eq!(std::fs::read_to_string(dir.join(LOG_NAME)).unwrap(), "");
        std::fs::remove_dir_all(&dir).ok();
    }
}
