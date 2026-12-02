//! Writing a file that holds a secret: owner-only on unix, written to a temp file and renamed
//! over the target so a crash never leaves half a key. Shared by `secrets` and the Steam setup.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Writes `bytes` to `tmp` (mode 600) and renames it to `path`.
pub fn save_atomically(path: &Path, tmp: &Path, bytes: &[u8]) -> Result<()> {
    let _ = std::fs::remove_file(tmp);
    write_private(tmp, bytes)?;
    std::fs::rename(tmp, path).with_context(|| format!("saving {}", path.display()))
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(path).unwrap().permissions()) & 0o777
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-secret-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_stale_world_readable_temp_file_does_not_leak_into_the_saved_file() {
        let d = dir("stale");
        let (path, tmp) = (d.join("a.json"), d.join("a.json.tmp"));
        std::fs::write(&tmp, "old").unwrap();
        std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        save_atomically(&path, &tmp, b"{}").unwrap();
        assert_eq!(mode(&path), 0o600);
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_leaves_only_an_owner_only_temp_file() {
        let d = dir("fail");
        let (path, tmp) = (d.join("a.json"), d.join("a.json.tmp"));
        std::fs::create_dir_all(path.join("occupied")).unwrap();
        assert!(save_atomically(&path, &tmp, b"secret").is_err());
        assert_eq!(mode(&tmp), 0o600);
        let _ = std::fs::remove_dir_all(d);
    }
}
