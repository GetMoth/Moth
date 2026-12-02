#[cfg(not(target_os = "android"))]
use std::path::Path;

/// Writes to a fresh, randomly named file next to the target and renames it over the target, so a
/// failed write leaves the old file whole. A symlinked target is written through, the old file's
/// permissions carry over, and leftovers of an earlier crashed save are cleared first.
#[cfg(not(target_os = "android"))]
pub(super) fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    remove_stale_temps(&target, &name);
    let mut attempts = 0;
    let (temp, mut file) = loop {
        let suffix: String = crate::device_sync::random_bytes::<8>().iter().map(|b| format!("{b:02x}")).collect();
        let temp = target.with_file_name(format!(".{name}.{suffix}.moth-tmp"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempts < 8 => attempts += 1,
            Err(e) => return Err(e),
        }
    };
    let written = file
        .write_all(bytes)
        .and_then(|()| match std::fs::metadata(&target) {
            Ok(old) => copy_old_permissions(&file, &old),
            Err(_) => shared_mode(&file),
        })
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            std::fs::rename(&temp, &target)
        });
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

#[cfg(all(unix, not(target_os = "android")))]
fn copy_old_permissions(file: &std::fs::File, old: &std::fs::Metadata) -> std::io::Result<()> {
    file.set_permissions(old.permissions())
}

#[cfg(all(not(unix), not(target_os = "android")))]
fn copy_old_permissions(file: &std::fs::File, old: &std::fs::Metadata) -> std::io::Result<()> {
    let mut perm = file.metadata()?.permissions();
    perm.set_readonly(old.permissions().readonly());
    file.set_permissions(perm)
}

#[cfg(all(unix, not(target_os = "android")))]
fn shared_mode(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(std::fs::Permissions::from_mode(0o644))
}

#[cfg(all(not(unix), not(target_os = "android")))]
fn shared_mode(_: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(not(target_os = "android"))]
fn remove_stale_temps(target: &Path, name: &str) {
    let Some(dir) = target.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let (prefix, legacy) = (format!(".{name}."), format!(".{name}.moth-tmp"));
    for entry in entries.flatten() {
        let found = entry.file_name().to_string_lossy().into_owned();
        let ours = found == legacy || (found.starts_with(&prefix) && found.ends_with(".moth-tmp"));
        let old_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if ours && old_enough && entry.file_type().map(|t| t.is_file() || t.is_symlink()).unwrap_or(false) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn replacing_a_file_keeps_its_mode_writes_through_a_symlink_and_never_follows_a_planted_temp_name() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("moth-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();

        let plain = dir.join("export.json");
        std::fs::write(&plain, "old").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o640)).unwrap();
        super::replace_file(&plain, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "new");
        assert_eq!(std::fs::metadata(&plain).unwrap().permissions().mode() & 0o777, 0o640);

        let real = dir.join("real").join("data.json");
        std::fs::write(&real, "old").unwrap();
        let link = dir.join("link.json");
        symlink(&real, &link).unwrap();
        super::replace_file(&link, b"through").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "through");

        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "keep").unwrap();
        symlink(&victim, dir.join(".export.json.moth-tmp")).unwrap();
        std::fs::write(dir.join(".export.json.abc.moth-tmp"), "stale").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        let stale = std::fs::OpenOptions::new().write(true).open(dir.join(".export.json.abc.moth-tmp")).unwrap();
        stale.set_modified(old).unwrap();
        super::replace_file(&plain, b"third").unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "third");
        let leftovers = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".moth-tmp")).count();
        assert_eq!(leftovers, 1, "only the fresh planted symlink survives; the stale temp is swept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn a_new_export_is_shared_mode_an_owner_only_old_file_stays_owner_only_and_a_fresh_temp_survives() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("moth-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fresh = dir.join("new.json");
        super::replace_file(&fresh, b"x").unwrap();
        assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o644);
        let private = dir.join("private.json");
        std::fs::write(&private, "old").unwrap();
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
        let live = dir.join(".private.json.live.moth-tmp");
        std::fs::write(&live, "in progress").unwrap();
        super::replace_file(&private, b"new").unwrap();
        assert_eq!(std::fs::metadata(&private).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "in progress");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn a_failed_export_write_leaves_the_old_file_and_a_good_one_replaces_it() {
        let dir = std::env::temp_dir().join(format!("moth-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("out.csv");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("inside"), "old contents").unwrap();
        assert!(replace_file(&target, b"new").is_err());
        assert_eq!(std::fs::read_to_string(target.join("inside")).unwrap(), "old contents");
        let temps = |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".moth-tmp")).count();
        assert_eq!(temps(&dir), 0, "a failed save removes its temp file");
        std::fs::remove_dir_all(&target).unwrap();
        std::fs::write(&target, "old contents").unwrap();
        replace_file(&target, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(temps(&dir), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
