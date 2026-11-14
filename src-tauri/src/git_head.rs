//! Reads a checkout's current commit straight from `.git` files. Nothing is executed. Only
//! `HEAD`, the ref file it names and `packed-refs` are read, each size-capped, and a path that
//! resolves outside `.git` (a symlink) is refused.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use moth_core::build_stamp::is_sha;

const SMALL_CAP: u64 = 4096;
const PACKED_CAP: u64 = 1 << 20;

fn read_capped(git_dir: &Path, rel: &str, cap: u64) -> Option<String> {
    if rel.split('/').any(|c| c.is_empty() || c == "." || c == "..") || rel.contains(['\\', '\0']) {
        return None;
    }
    let real: PathBuf = fs::canonicalize(git_dir.join(rel)).ok()?;
    if !real.starts_with(git_dir) {
        return None;
    }
    let meta = fs::metadata(&real).ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut text = String::new();
    fs::File::open(&real).ok()?.take(cap).read_to_string(&mut text).ok()?;
    Some(text)
}

fn valid_ref(name: &str) -> bool {
    name.starts_with("refs/") && !name.contains(['\\', '\0', ' ', ':', '?', '*', '[', '~', '^']) && !name.contains("..") && name.split('/').all(|c| !c.is_empty() && c != "." && !c.starts_with('.'))
}

fn packed(git_dir: &Path, name: &str) -> Option<String> {
    let text = read_capped(git_dir, "packed-refs", PACKED_CAP)?;
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('^'))
        .filter_map(|l| l.split_once(' '))
        .find(|(sha, r)| *r == name && is_sha(sha))
        .map(|(sha, _)| sha.to_ascii_lowercase())
}

/// The full sha HEAD points at, or `None` when there is no readable checkout here.
pub fn read_head(repo: &Path) -> Option<String> {
    let dot_git = repo.join(".git");
    if !fs::symlink_metadata(&dot_git).ok()?.is_dir() {
        return None;
    }
    let git_dir = fs::canonicalize(&dot_git).ok()?;
    let head = read_capped(&git_dir, "HEAD", SMALL_CAP)?;
    let head = head.trim();
    if let Some(name) = head.strip_prefix("ref: ") {
        let name = name.trim();
        if !valid_ref(name) {
            return None;
        }
        if let Some(text) = read_capped(&git_dir, name, SMALL_CAP) {
            let sha = text.trim();
            return is_sha(sha).then(|| sha.to_ascii_lowercase());
        }
        return packed(&git_dir, name);
    }
    is_sha(head).then(|| head.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef01234567";
    const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

    fn repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-git-head-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
        dir
    }

    fn write(dir: &Path, rel: &str, text: &str) {
        fs::write(dir.join(".git").join(rel), text).unwrap();
    }

    #[test]
    fn a_clean_repo_reads_the_branch_ref() {
        let d = repo("clean");
        write(&d, "HEAD", "ref: refs/heads/main\n");
        write(&d, "refs/heads/main", &format!("{A}\n"));
        assert_eq!(read_head(&d).as_deref(), Some(A));
    }

    #[test]
    fn packed_refs_alone_is_enough() {
        let d = repo("packed");
        write(&d, "HEAD", "ref: refs/heads/main\n");
        write(&d, "packed-refs", &format!("# pack-refs with: peeled\n{B} refs/heads/other\n{A} refs/heads/main\n^{B}\n"));
        assert_eq!(read_head(&d).as_deref(), Some(A));
    }

    #[test]
    fn a_detached_head_is_the_sha() {
        let d = repo("detached");
        write(&d, "HEAD", &format!("{B}\n"));
        assert_eq!(read_head(&d).as_deref(), Some(B));
    }

    #[test]
    fn no_git_folder_or_a_git_file_is_unavailable() {
        let d = repo("missing");
        fs::remove_dir_all(d.join(".git")).unwrap();
        assert_eq!(read_head(&d), None);
        fs::write(d.join(".git"), "gitdir: ../elsewhere\n").unwrap();
        assert_eq!(read_head(&d), None);
        assert_eq!(read_head(&d.join("nope")), None);
    }

    #[test]
    fn garbage_is_unavailable() {
        let d = repo("garbage");
        for head in ["", "hello", "ref: refs/heads/../../etc/passwd", "ref: /etc/passwd", "ref: HEAD", "ref: refs/heads/main\0x"] {
            write(&d, "HEAD", head);
            assert_eq!(read_head(&d), None, "{head:?}");
        }
        write(&d, "HEAD", "ref: refs/heads/main\n");
        write(&d, "refs/heads/main", "not a sha\n");
        assert_eq!(read_head(&d), None);
        let _ = fs::remove_file(d.join(".git/refs/heads/main"));
        assert_eq!(read_head(&d), None);
    }

    #[test]
    fn an_oversized_file_is_refused() {
        let d = repo("huge");
        write(&d, "HEAD", &format!("{A}\n{}", " ".repeat(5000)));
        assert_eq!(read_head(&d), None);
        write(&d, "HEAD", "ref: refs/heads/main\n");
        write(&d, "packed-refs", &format!("{}\n{A} refs/heads/main\n", "#".repeat((PACKED_CAP as usize) + 10)));
        assert_eq!(read_head(&d), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_git_is_not_followed() {
        let d = repo("symlink");
        let outside = d.join("outside");
        fs::write(&outside, format!("{A}\n")).unwrap();
        write(&d, "HEAD", "ref: refs/heads/main\n");
        std::os::unix::fs::symlink(&outside, d.join(".git/refs/heads/main")).unwrap();
        assert_eq!(read_head(&d), None);
    }
}
