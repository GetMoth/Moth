//! Runtime path resolution and legacy-checkout data migration. See src-tauri/README.md "Install paths".

use std::path::{Path, PathBuf};

/// Pure decision for whether a legacy-data copy-forward should run.
pub fn should_migrate(new_data_dir_populated: bool, legacy_data_dir_exists: bool) -> bool {
    !new_data_dir_populated && legacy_data_dir_exists
}

/// `files/config.json` (the Steam key and game folders) under the install root.
pub fn config_path(repo_root: &Path) -> PathBuf {
    repo_root.join("files").join("config.json")
}

pub fn logs_dir_for_data(data_dir: &Path) -> Option<PathBuf> {
    if data_dir.file_name()?.to_str()? != "data" {
        return None;
    }
    let files = data_dir.parent()?;
    if files.file_name()?.to_str()? != "files" {
        return None;
    }
    Some(files.parent()?.join("logs"))
}

/// The install root and data folder with every `..` resolved (the dev root is `src-tauri/..`),
/// creating the data folder first so it can be resolved. Delete refuses any path that still
/// contains `..`, so this runs once at startup and everything else gets the clean paths.
pub fn normalise_app_dirs(repo_root: &Path) -> (PathBuf, PathBuf) {
    let data_dir = repo_root.join("files").join("data");
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        log::warn!("could not create data dir {}: {e}", data_dir.display());
    }
    keep_private(&data_dir);
    keep_private(&repo_root.join("files"));
    let logs_dir = repo_root.join("logs");
    if std::fs::create_dir_all(&logs_dir).is_ok() {
        keep_private(&logs_dir);
    }
    match std::fs::canonicalize(repo_root) {
        Ok(root) => {
            let data = root.join("files").join("data");
            (root, data)
        }
        Err(_) => (repo_root.to_path_buf(), data_dir),
    }
}

/// Owner-only access to the data, files and logs folders on unix: they hold the whole play history, the sign-ins and the config. A link is left alone.
fn keep_private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
            if let Err(e) = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)) {
                log::warn!("could not restrict {}: {e}", dir.display());
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Where Delete all data leaves its safety backup: next to the data folder, never inside it.
pub fn safety_backup_dir(data_dir: &Path, stamp: &str) -> Option<PathBuf> {
    Some(data_dir.parent()?.join(format!("moth-backup-{stamp}")))
}

/// Where Delete all puts the Proton prefixes (and the saves in them): next to the safety backup, never inside the data folder.
pub fn kept_prefixes_dir(data_dir: &Path, stamp: &str) -> Option<PathBuf> {
    let parent = data_dir.parent()?;
    let mut dir = parent.join(format!("moth-prefixes-{stamp}"));
    let mut n = 2;
    while dir.exists() {
        dir = parent.join(format!("moth-prefixes-{stamp}-{n}"));
        n += 1;
    }
    Some(dir)
}

fn dir_is_populated(dir: &Path) -> bool {
    dir.read_dir().map(|mut it| it.next().is_some()).unwrap_or(false)
}

/// Copies `src` into `dst`. With `resume`, a file already there at the same size is left alone: it
/// was copied by an earlier, interrupted run (or the person has used it since).
fn copy_dir_recursive(src: &Path, dst: &Path, resume: bool) -> anyhow::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let dest_path = dst.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&entry.path(), &dest_path)?;
        } else if kind.is_dir() {
            copy_dir_recursive(&entry.path(), &dest_path, resume)?;
        } else if !(resume && std::fs::metadata(&dest_path).is_ok_and(|d| d.is_file() && d.len() == entry.metadata().map_or(u64::MAX, |m| m.len()))) {
            std::fs::copy(entry.path(), &dest_path)?;
        }
    }
    Ok(())
}

/// A symbolic link is copied as a link, never followed: one to a folder would otherwise fail the
/// copy, and one that leaves the data folder would pull other files in.
fn copy_link(src: &Path, dst: &Path) -> anyhow::Result<()> {
    let target = std::fs::read_link(src)?;
    if std::fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(dst)?;
    }
    if std::fs::symlink_metadata(dst).is_ok() {
        return Ok(());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, dst)?;
    #[cfg(windows)]
    if std::fs::metadata(src).is_ok_and(|m| m.is_dir()) {
        std::os::windows::fs::symlink_dir(&target, dst)?;
    } else {
        std::os::windows::fs::symlink_file(&target, dst)?;
    }
    Ok(())
}

/// Present from the start of a legacy copy until all of it is done, so a copy cut short is finished
/// on the next start instead of being taken for the person's data.
fn copy_in_progress_path(repo_root: &Path) -> PathBuf {
    repo_root.join("files").join("data_copy_in_progress")
}

/// Name of the dev data root inside the checkout. Git-ignored; see src-tauri/README.md "Install paths".
pub const DEV_ROOT_NAME: &str = ".dev-app";

/// Remembers where the first launch copied data from, until the shell shows it once.
pub fn copy_notice_path(repo_root: &Path) -> PathBuf {
    repo_root.join("files").join("data_copied_from")
}

/// The path the data was copied from, if the shell has not shown that yet.
pub fn read_copy_notice(repo_root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(copy_notice_path(repo_root)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn clear_copy_notice(repo_root: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(copy_notice_path(repo_root)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A copied `keychain_id` would make the dev build share the original install's keychain entries, so Delete all or a sign-out in dev would reach the real ones.
fn drop_shared_keychain_id(from: &Path, dev_root: &Path) {
    let id = |root: &Path| std::fs::read(root.join("files").join("data").join("keychain_id")).ok();
    if id(from).is_some() && id(from) == id(dev_root) {
        let _ = std::fs::remove_file(dev_root.join("files").join("data").join("keychain_id"));
    }
}

/// Debug builds: a separate dev root under the checkout that starts empty (onboarding). `copy_from`
/// is the opt-in `MOTH_DEV_COPY_FROM` folder (same `files/data` layout), copied in only while the
/// dev data folder is empty.
pub fn resolve_dev_dirs(checkout_root: &Path, copy_from: Option<&Path>) -> (PathBuf, PathBuf) {
    let dev_root = checkout_root.join(DEV_ROOT_NAME);
    if let Some(from) = copy_from {
        if let Err(e) = migrate_legacy_data(from, &dev_root) {
            log::warn!("MOTH_DEV_COPY_FROM copy failed: {e:#}");
        }
        drop_shared_keychain_id(from, &dev_root);
    }
    normalise_app_dirs(&dev_root)
}

/// Release builds: the app-data folder is the root; a populated one is never touched, an empty one
/// gets a one-time copy of `legacy_root`'s data when that exists.
pub fn resolve_installed_dirs(app_data_root: &Path, legacy_root: Option<&Path>) -> (PathBuf, PathBuf) {
    if let Some(legacy_root) = legacy_root {
        if let Err(e) = migrate_legacy_data(legacy_root, app_data_root) {
            log::warn!("legacy data migration failed: {e:#}");
        }
    }
    normalise_app_dirs(app_data_root)
}

/// `MOTH_LEGACY_REPO_ROOT`, with an empty value read as unset.
pub fn legacy_root_from_env(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where the installed layout lives and which folder, if any, its first launch may copy from. A release
/// build trusts only the explicit `MOTH_LEGACY_REPO_ROOT` and never the compile-time checkout path, and
/// without an app-data folder it fails rather than using a legacy folder as the data root.
pub fn installed_roots(release: bool, app_data: Option<PathBuf>, env_legacy: Option<PathBuf>, compile_time_root: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    let legacy = if release { env_legacy } else { env_legacy.or_else(|| Some(compile_time_root.to_path_buf())) };
    match app_data {
        Some(root) => Ok((root, legacy)),
        None if release => Err("Moth could not find its data folder, so it cannot start.".to_string()),
        None => Ok((compile_time_root.join("files").join("data").join(".."), legacy)),
    }
}

/// Copy-forward only; see src-tauri/README.md "Install paths". Returns whether it ran.
pub fn migrate_legacy_data(legacy_repo_root: &Path, new_repo_root: &Path) -> anyhow::Result<bool> {
    let legacy_data_dir = legacy_repo_root.join("files").join("data");
    let new_data_dir = new_repo_root.join("files").join("data");
    let new_populated = new_data_dir.is_dir() && dir_is_populated(&new_data_dir);
    let resume = copy_in_progress_path(new_repo_root).is_file();
    if !(resume && legacy_data_dir.is_dir()) && !should_migrate(new_populated, legacy_data_dir.is_dir()) {
        return Ok(false);
    }

    std::fs::create_dir_all(new_repo_root.join("files"))?;
    std::fs::write(copy_in_progress_path(new_repo_root), legacy_repo_root.display().to_string())?;
    copy_dir_recursive(&legacy_data_dir, &new_data_dir, resume)?;

    let legacy_config = legacy_repo_root.join("files").join("config.json");
    if legacy_config.is_file() {
        let new_files_dir = new_repo_root.join("files");
        std::fs::create_dir_all(&new_files_dir)?;
        std::fs::copy(&legacy_config, new_files_dir.join("config.json"))?;
    }

    let files_dir = new_repo_root.join("files");
    std::fs::create_dir_all(&files_dir)?;
    std::fs::write(copy_notice_path(new_repo_root), legacy_repo_root.display().to_string())?;
    std::fs::remove_file(copy_in_progress_path(new_repo_root))?;

    log::info!(
        "Migrated legacy data from {} to {}",
        legacy_data_dir.display(),
        new_data_dir.display()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dev_copy_keeps_the_data_but_not_the_original_installs_keychain_id() {
        let base = std::env::temp_dir().join(format!("moth-devcopy-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let from = base.join("live");
        std::fs::create_dir_all(from.join("files").join("data")).unwrap();
        std::fs::write(from.join("files").join("data").join("keychain_id"), "abc").unwrap();
        std::fs::write(from.join("files").join("data").join("moth.sqlite3"), "db").unwrap();
        let (_, data) = resolve_dev_dirs(&base.join("checkout"), Some(&from));
        assert!(data.join("moth.sqlite3").is_file());
        assert!(!data.join("keychain_id").exists());
        std::fs::remove_dir_all(&base).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_data_folder_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("moth-private-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let (_, data) = normalise_app_dirs(&root);
        assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        normalise_app_dirs(&root);
        assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_files_and_logs_folders_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("moth-private-fl-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("files")).unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::set_permissions(root.join("files"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(root.join("logs"), std::fs::Permissions::from_mode(0o755)).unwrap();
        normalise_app_dirs(&root);
        for dir in ["files", "logs"] {
            assert_eq!(std::fs::metadata(root.join(dir)).unwrap().permissions().mode() & 0o777, 0o700, "{dir}");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_safety_backup_sits_beside_the_data_folder() {
        let dir = safety_backup_dir(Path::new("/x/files/data"), "20261014-101500").unwrap();
        assert_eq!(dir, Path::new("/x/files/moth-backup-20261014-101500"));
        assert_eq!(config_path(Path::new("/x")), Path::new("/x/files/config.json"));
        assert!(safety_backup_dir(Path::new("/"), "t").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_in_the_legacy_data_is_copied_as_a_link_and_never_followed() {
        let base = std::env::temp_dir().join(format!("moth-paths-link-{}", uuid::Uuid::new_v4()));
        let (src, dst, outside) = (base.join("src"), base.join("dst"), base.join("outside"));
        for d in [&src, &outside] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(outside.join("big.bin"), b"not part of the data").unwrap();
        std::fs::write(src.join("moth.sqlite3"), b"db").unwrap();
        std::os::unix::fs::symlink(&outside, src.join("shared")).unwrap();
        std::os::unix::fs::symlink(src.join("missing"), src.join("dangling")).unwrap();
        copy_dir_recursive(&src, &dst, false).unwrap();
        copy_dir_recursive(&src, &dst, true).unwrap();
        assert!(std::fs::symlink_metadata(dst.join("shared")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_link(dst.join("shared")).unwrap(), outside);
        assert!(std::fs::symlink_metadata(dst.join("dangling")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(dst.join("moth.sqlite3")).unwrap(), b"db");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn the_dev_style_root_is_resolved_so_it_has_no_parent_dir_components() {
        let base = std::env::temp_dir().join(format!("moth-paths-norm-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        std::fs::create_dir_all(base.join("repo").join("src-tauri")).unwrap();
        let dev_root = base.join("repo").join("src-tauri").join("..");
        let (root, data) = normalise_app_dirs(&dev_root);
        assert!(!root.components().any(|c| matches!(c, std::path::Component::ParentDir)));
        assert!(!data.components().any(|c| matches!(c, std::path::Component::ParentDir)));
        assert!(data.is_dir() && data.ends_with("files/data") && data.starts_with(&root));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn decision_migrates_when_new_empty_and_legacy_exists() {
        assert!(should_migrate(false, true));
    }

    #[test]
    fn decision_skips_when_new_already_populated() {
        assert!(!should_migrate(true, true));
    }

    #[test]
    fn decision_skips_when_neither_exists() {
        assert!(!should_migrate(false, false));
    }

    #[test]
    fn a_release_build_never_uses_the_compile_time_checkout() {
        let baked = Path::new("/build/source/..");
        let app = Some(PathBuf::from("/home/u/.local/share/moth"));
        assert_eq!(installed_roots(true, app.clone(), None, baked).unwrap(), (PathBuf::from("/home/u/.local/share/moth"), None));
        let env = Some(PathBuf::from("/old/checkout"));
        assert_eq!(installed_roots(true, app.clone(), env.clone(), baked).unwrap().1, env);
        assert_eq!(installed_roots(false, app, None, baked).unwrap().1, Some(baked.to_path_buf()));
    }

    #[test]
    fn a_release_build_without_an_app_data_folder_fails_and_a_debug_build_keeps_the_fallback() {
        let baked = Path::new("/checkout/src-tauri/..");
        assert!(installed_roots(true, None, Some(PathBuf::from("/old")), baked).is_err());
        let (root, legacy) = installed_roots(false, None, None, baked).unwrap();
        assert!(root.starts_with(baked) && legacy.is_some());
    }

    #[test]
    fn no_legacy_folder_means_no_migration() {
        let planted = scratch_dir("planted");
        let new_root = scratch_dir("planted-new");
        std::fs::remove_dir_all(&planted).ok();
        std::fs::remove_dir_all(&new_root).ok();
        std::fs::create_dir_all(planted.join("files").join("data")).unwrap();
        std::fs::write(planted.join("files").join("data").join("moth.sqlite3"), b"planted").unwrap();
        let (_, data) = resolve_installed_dirs(&new_root, None);
        assert!(!data.join("moth.sqlite3").exists());
        let (_, data) = resolve_installed_dirs(&new_root, Some(&planted));
        assert!(data.join("moth.sqlite3").exists(), "the same tree is copied once a legacy root is named");
        std::fs::remove_dir_all(&planted).ok();
        std::fs::remove_dir_all(&new_root).ok();
    }

    #[test]
    fn an_empty_legacy_variable_is_unset() {
        use std::ffi::OsString;
        assert_eq!(legacy_root_from_env(Some(OsString::new())), None);
        assert_eq!(legacy_root_from_env(None), None);
        assert_eq!(legacy_root_from_env(Some(OsString::from("/old"))), Some(PathBuf::from("/old")));
        let baked = Path::new("/checkout/..");
        let (_, legacy) = installed_roots(false, Some(PathBuf::from("/d")), legacy_root_from_env(Some(OsString::new())), baked).unwrap();
        assert_eq!(legacy, Some(baked.to_path_buf()));
    }

    fn scratch_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("moth-paths-test-{name}-{}", std::process::id()))
    }

    #[test]
    fn migrate_copies_data_dir_and_config_without_touching_legacy() {
        let legacy = scratch_dir("legacy-copy");
        let new_root = scratch_dir("new-copy");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&new_root).ok();

        let legacy_data = legacy.join("files").join("data");
        std::fs::create_dir_all(legacy_data.join("art")).unwrap();
        std::fs::write(legacy_data.join("moth.sqlite3"), b"fake-db").unwrap();
        std::fs::write(legacy_data.join("genres.json"), b"{}").unwrap();
        std::fs::write(legacy_data.join("art").join("1.jpg"), b"jpg").unwrap();
        std::fs::create_dir_all(legacy.join("files")).unwrap();
        std::fs::write(legacy.join("files").join("config.json"), b"{\"k\":1}").unwrap();

        let migrated = migrate_legacy_data(&legacy, &new_root).unwrap();
        assert!(migrated);

        assert_eq!(std::fs::read(new_root.join("files").join("data").join("moth.sqlite3")).unwrap(), b"fake-db");
        assert_eq!(std::fs::read(new_root.join("files").join("data").join("art").join("1.jpg")).unwrap(), b"jpg");
        assert_eq!(std::fs::read(new_root.join("files").join("config.json")).unwrap(), b"{\"k\":1}");

        assert_eq!(std::fs::read(legacy_data.join("moth.sqlite3")).unwrap(), b"fake-db");

        std::fs::write(new_root.join("files").join("data").join("moth.sqlite3"), b"newer-data").unwrap();
        let migrated_again = migrate_legacy_data(&legacy, &new_root).unwrap();
        assert!(!migrated_again);
        assert_eq!(std::fs::read(new_root.join("files").join("data").join("moth.sqlite3")).unwrap(), b"newer-data");

        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&new_root).ok();
    }

    #[test]
    fn a_copy_cut_short_is_finished_on_the_next_start_without_overwriting_what_is_there() {
        let legacy = scratch_dir("resume-legacy");
        let new_root = scratch_dir("resume-new");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&new_root).ok();
        let legacy_data = legacy.join("files").join("data");
        std::fs::create_dir_all(&legacy_data).unwrap();
        std::fs::write(legacy_data.join("a.txt"), b"old").unwrap();
        std::fs::write(legacy_data.join("b.txt"), b"bbb").unwrap();
        let new_data = new_root.join("files").join("data");
        std::fs::create_dir_all(&new_data).unwrap();
        std::fs::write(new_data.join("a.txt"), b"NEW").unwrap();
        std::fs::write(copy_in_progress_path(&new_root), b"x").unwrap();

        assert!(migrate_legacy_data(&legacy, &new_root).unwrap(), "the unfinished copy runs again");
        assert_eq!(std::fs::read(new_data.join("b.txt")).unwrap(), b"bbb");
        assert_eq!(std::fs::read(new_data.join("a.txt")).unwrap(), b"NEW", "what was already there is kept");
        assert!(!copy_in_progress_path(&new_root).exists());
        assert!(!migrate_legacy_data(&legacy, &new_root).unwrap(), "done is done");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&new_root).ok();
    }

    #[test]
    fn migrate_is_noop_when_legacy_missing() {
        let legacy = scratch_dir("no-legacy");
        let new_root = scratch_dir("no-legacy-new");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&new_root).ok();

        let migrated = migrate_legacy_data(&legacy, &new_root).unwrap();
        assert!(!migrated);
        assert!(!new_root.exists());
    }

    #[test]
    fn dev_builds_get_their_own_empty_root_and_never_the_checkouts_data() {
        let checkout = scratch_dir("dev-root");
        std::fs::remove_dir_all(&checkout).ok();
        std::fs::create_dir_all(checkout.join("files").join("data")).unwrap();
        std::fs::write(checkout.join("files").join("data").join("moth.sqlite3"), b"real").unwrap();

        let (root, data) = resolve_dev_dirs(&checkout, None);
        assert!(root.ends_with(DEV_ROOT_NAME));
        assert!(data.ends_with(".dev-app/files/data") && data.is_dir());
        assert!(!dir_is_populated(&data));
        assert!(read_copy_notice(&root).is_none());
        assert_eq!(std::fs::read(checkout.join("files").join("data").join("moth.sqlite3")).unwrap(), b"real");
        std::fs::remove_dir_all(&checkout).ok();
    }

    #[test]
    fn the_dev_copy_is_opt_in_copy_only_and_never_overwrites_a_populated_dev_dir() {
        let checkout = scratch_dir("dev-copy");
        let source = scratch_dir("dev-copy-src");
        std::fs::remove_dir_all(&checkout).ok();
        std::fs::remove_dir_all(&source).ok();
        std::fs::create_dir_all(source.join("files").join("data")).unwrap();
        std::fs::write(source.join("files").join("data").join("moth.sqlite3"), b"from-source").unwrap();

        let (root, data) = resolve_dev_dirs(&checkout, Some(&source));
        assert_eq!(std::fs::read(data.join("moth.sqlite3")).unwrap(), b"from-source");
        assert_eq!(read_copy_notice(&root).as_deref(), Some(source.display().to_string().as_str()));

        std::fs::write(data.join("moth.sqlite3"), b"dev-edit").unwrap();
        let (_, data_again) = resolve_dev_dirs(&checkout, Some(&source));
        assert_eq!(std::fs::read(data_again.join("moth.sqlite3")).unwrap(), b"dev-edit");
        assert_eq!(std::fs::read(source.join("files").join("data").join("moth.sqlite3")).unwrap(), b"from-source");
        std::fs::remove_dir_all(&checkout).ok();
        std::fs::remove_dir_all(&source).ok();
    }

    #[test]
    fn the_installed_first_launch_copies_once_writes_the_notice_and_never_overwrites() {
        let legacy = scratch_dir("inst-legacy");
        let app_data = scratch_dir("inst-appdata");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&app_data).ok();
        std::fs::create_dir_all(legacy.join("files").join("data")).unwrap();
        std::fs::write(legacy.join("files").join("data").join("moth.sqlite3"), b"legacy").unwrap();

        let (root, data) = resolve_installed_dirs(&app_data, Some(&legacy));
        assert_eq!(std::fs::read(data.join("moth.sqlite3")).unwrap(), b"legacy");
        assert_eq!(read_copy_notice(&root).as_deref(), Some(legacy.display().to_string().as_str()));

        clear_copy_notice(&root).unwrap();
        clear_copy_notice(&root).unwrap();
        assert!(read_copy_notice(&root).is_none());

        std::fs::write(data.join("moth.sqlite3"), b"installed-edit").unwrap();
        let (root, data) = resolve_installed_dirs(&app_data, Some(&legacy));
        assert_eq!(std::fs::read(data.join("moth.sqlite3")).unwrap(), b"installed-edit");
        assert!(read_copy_notice(&root).is_none());
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&app_data).ok();
    }

    #[test]
    fn a_fresh_machine_with_no_legacy_folder_starts_empty_with_no_notice() {
        let legacy = scratch_dir("fresh-legacy");
        let app_data = scratch_dir("fresh-appdata");
        std::fs::remove_dir_all(&legacy).ok();
        std::fs::remove_dir_all(&app_data).ok();
        let (root, data) = resolve_installed_dirs(&app_data, Some(&legacy));
        assert!(data.is_dir() && !dir_is_populated(&data));
        assert!(read_copy_notice(&root).is_none());
        std::fs::remove_dir_all(&app_data).ok();
    }
}
