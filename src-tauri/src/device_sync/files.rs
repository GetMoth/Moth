use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use moth_core::events::chunk::{parse_chunk_name, MAX_CHUNK_BYTES};
use moth_core::events::DeviceId;
use uuid::Uuid;

pub(super) fn devices_dir(root: &Path) -> PathBuf {
    root.join("Moth").join("devices")
}

/// The chunk files of one stream's folder, only when the shared folders down to it are real folders.
pub(super) fn stream_chunks(root: &Path, id: &DeviceId) -> Vec<(u64, u64, PathBuf)> {
    shared_devices_dir(root).map(|d| d.join(id.as_str())).filter(|d| real_dir(d)).map(|d| chunk_files(&d)).unwrap_or_default()
}

/// The stream's folder, made when it is not there; an error when any step is not a real folder.
pub(super) fn ensure_stream_dir(root: &Path, id: &DeviceId) -> Result<PathBuf> {
    anyhow::ensure!(real_dir(root), "{} is not there", root.display());
    let dir = devices_dir(root).join(id.as_str());
    for step in [root.join("Moth"), devices_dir(root), dir.clone()] {
        ensure_real_dir(&step)?;
    }
    Ok(dir)
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    read_capped(path).map_err(|e| e.to_string())
}

/// Writes a chunk to a temporary name, fsyncs it and renames it over `name`, so a reader sees the old file or the new one.
pub(crate) fn write_chunk_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let tmp = dir.join(format!(".tmp-{name}-{}", Uuid::new_v4().simple()));
    let written = (|| -> Result<()> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&tmp, dir.join(name))?;
        Ok(())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

pub(super) fn sweep_temp_files(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(|n| n.starts_with(".tmp-")) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

fn ensure_real_dir(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => anyhow::ensure!(meta.is_dir(), "{} is not a folder", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(path).with_context(|| format!("creating {}", path.display()))?,
        Err(e) => return Err(e).with_context(|| format!("looking at {}", path.display())),
    }
    anyhow::ensure!(real_dir(path), "{} is not a folder", path.display());
    Ok(())
}

/// The folder holding every device's chunks, only when it and the `Moth` folder above it are real folders.
pub(crate) fn shared_devices_dir(root: &Path) -> Option<PathBuf> {
    (real_dir(&root.join("Moth")) && real_dir(&devices_dir(root))).then(|| devices_dir(root))
}

fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        a.len() == b.len() && a.modified().ok() == b.modified().ok()
    }
}

pub(crate) fn chunk_files(dir: &Path) -> Vec<(u64, u64, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let (first, last) = parse_chunk_name(e.file_name().to_str()?)?;
            let meta = std::fs::symlink_metadata(e.path()).ok()?;
            (meta.is_file() && meta.len() as usize <= MAX_CHUNK_BYTES).then(|| (first, last, e.path()))
        })
        .collect();
    found.sort();
    found
}

pub(super) fn read_capped(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let opened = file.metadata()?;
    let named = std::fs::symlink_metadata(path)?;
    anyhow::ensure!(named.is_file() && opened.is_file() && same_file(&opened, &named), "{} is not a plain file", path.display());
    anyhow::ensure!(opened.len() as usize <= MAX_CHUNK_BYTES, "{} is too large", path.display());
    let mut bytes = Vec::new();
    file.take(MAX_CHUNK_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}
