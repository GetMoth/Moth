use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use serde_json::Value;

pub fn default_data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("files")
        .join("data")
}

type Stamp = (std::time::SystemTime, u64);
type Parsed = (Stamp, Value);

static PARSED: std::sync::OnceLock<Mutex<std::collections::HashMap<PathBuf, Parsed>>> = std::sync::OnceLock::new();

/// A file untouched for this long cannot be rewritten within the same mtime tick, so its parse may be reused.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(2);

fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    let at = meta.modified().ok()?;
    (at.elapsed().ok()? > SETTLED).then_some((at, meta.len()))
}

type Derived = Arc<dyn std::any::Any + Send + Sync>;

type DerivedMap = std::collections::HashMap<(PathBuf, &'static str), (Stamp, Derived)>;

static DERIVED: std::sync::OnceLock<Mutex<DerivedMap>> = std::sync::OnceLock::new();

fn read_uncached(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(Value::Null);
    }
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// What `parse` makes of the file, reused while the file is unchanged, so a view does not rebuild a big map on every call.
/// `tag` names the parse: one file may be read into several shapes.
pub fn read_derived<T: Clone + Send + Sync + 'static>(path: &Path, tag: &'static str, parse: impl FnOnce(&Value) -> T) -> Result<T> {
    let stamp = stamp_of(path);
    let cache = DERIVED.get_or_init(Default::default);
    let key = (path.to_path_buf(), tag);
    if let Some(stamp) = stamp {
        if let Some((seen, hit)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if *seen == stamp {
                if let Some(v) = hit.downcast_ref::<T>() {
                    return Ok(v.clone());
                }
            }
        }
    }
    let made = parse(&read_uncached(path)?);
    if let Some(stamp) = stamp {
        cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (stamp, Arc::new(made.clone())));
    }
    Ok(made)
}

pub fn read_json(path: &Path) -> Result<Value> {
    let stamp = stamp_of(path);
    let cache = PARSED.get_or_init(Default::default);
    if let Some(stamp) = stamp {
        if let Some((seen, value)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            if *seen == stamp {
                return Ok(value.clone());
            }
        }
    }
    let value = read_uncached(path)?;
    if let Some(stamp) = stamp {
        cache.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), (stamp, value.clone()));
    }
    Ok(value)
}

/// One bad line (a torn last line after a crash) is skipped and counted in the log; the rest still read.
pub fn read_jsonl(path: &Path) -> Result<Vec<Value>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut bad = 0usize;
    let mut out = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match serde_json::from_str(line) {
            Ok(v) => out.push(v),
            Err(_) => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("{}: skipped {bad} unreadable line(s)", path.display());
    }
    Ok(out)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const LOCK_STRIPES: usize = 64;
static PATH_LOCKS: [Mutex<()>; LOCK_STRIPES] = [const { Mutex::new(()) }; LOCK_STRIPES];

fn stripe_of(path: &Path) -> usize {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    (h.finish() % LOCK_STRIPES as u64) as usize
}

/// A fixed set of locks, one picked by the path: two writers to one file never interleave, and two
/// files that share a lock only wait for each other. The set never grows.
fn path_lock(path: &Path) -> &'static Mutex<()> {
    &PATH_LOCKS[stripe_of(path)]
}

fn temp_beside(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

#[cfg(unix)]
fn sync_dir(path: &Path) {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
}

#[cfg(not(unix))]
fn sync_dir(_: &Path) {}

/// Written whole or not at all: a process ending mid-write (the app quitting under its watcher)
/// must not leave a half-file that every later read fails on. The temp file is unique, flushed to disk
/// before the rename, and the directory is flushed after it; the file keeps its permissions.
pub fn write_json(path: &Path, value: &Value) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(value)?;
    let lock = path_lock(path);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    let tmp = temp_beside(path);
    let written = (|| -> Result<()> {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
        if let Ok(meta) = fs::metadata(path) {
            let _ = fs::set_permissions(&tmp, meta.permissions());
        }
        f.write_all(text.as_bytes()).with_context(|| format!("writing {}", tmp.display()))?;
        f.sync_all().with_context(|| format!("flushing {}", tmp.display()))?;
        drop(f);
        fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    } else {
        sync_dir(path);
    }
    written
}

/// One `write` of the whole line on an append-mode handle; a file that ends without a newline (a torn
/// earlier line) gets one first, so the new record never joins the broken one.
pub fn append_jsonl_line(path: &Path, value: &Value) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let lock = path_lock(path);
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    let mut f = fs::OpenOptions::new().create(true).read(true).append(true).open(path)?;
    let len = f.metadata()?.len();
    let mut line = String::new();
    if len > 0 {
        let mut last = [0u8; 1];
        f.seek(SeekFrom::Start(len - 1))?;
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            line.push('\n');
        }
    }
    line.push_str(&serde_json::to_string(value)?);
    line.push('\n');
    f.write_all(line.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth_json_io_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_lock_for_a_path_is_one_of_a_fixed_set() {
        let a = Path::new("/data/a.json");
        assert!(std::ptr::eq(path_lock(a), path_lock(Path::new("/data/a.json"))));
        assert!((0..10_000).all(|i| stripe_of(Path::new(&format!("/data/{i}.json"))) < LOCK_STRIPES));
    }

    #[test]
    fn concurrent_writers_never_fail_or_leave_a_partial_file() {
        let d = dir();
        let path = d.join("a.json");
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..40 {
                        write_json(&path, &json!({"t": t, "i": i, "pad": "x".repeat(2000)})).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(read_json(&path).unwrap()["pad"].as_str().unwrap().len() == 2000);
        let left: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["a.json".to_string()], "no temp file is left behind");
    }

    #[test]
    fn a_rewrite_keeps_the_file_permissions() {
        let d = dir();
        let path = d.join("config.json");
        write_json(&path, &json!({})).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            write_json(&path, &json!({"k": 1})).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_torn_last_line_is_skipped_and_the_next_append_starts_a_fresh_line() {
        let d = dir();
        let path = d.join("events.jsonl");
        append_jsonl_line(&path, &json!({"n": 1})).unwrap();
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all_for_test(b"{\"n\": 2, \"tor");
        assert_eq!(read_jsonl(&path).unwrap().len(), 1, "the torn line does not fail the read");
        append_jsonl_line(&path, &json!({"n": 3})).unwrap();
        let rows = read_jsonl(&path).unwrap();
        assert_eq!(rows, vec![json!({"n": 1}), json!({"n": 3})]);
    }

    #[test]
    fn concurrent_appends_keep_every_line_whole() {
        let d = dir();
        let path = d.join("events.jsonl");
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..50 {
                        append_jsonl_line(&path, &json!({"t": t, "i": i, "pad": "y".repeat(500)})).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 400);
        assert_eq!(read_jsonl(&path).unwrap().len(), 400);
    }

    trait WriteAllForTest {
        fn write_all_for_test(self, bytes: &[u8]);
    }

    impl WriteAllForTest for fs::File {
        fn write_all_for_test(mut self, bytes: &[u8]) {
            use std::io::Write;
            self.write_all(bytes).unwrap();
        }
    }
}
