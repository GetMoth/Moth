//! What a build was made from: the commit, whether the tree had local edits, and when.
//! Nix passes these in as compile-time env vars; the shell reads them and hands the raw
//! strings here, so the parsing and wording are plain and testable.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildStamp {
    /// Full commit sha; `None` for a dev/cargo build.
    pub commit: Option<String>,
    pub dirty: bool,
    /// `YYYYMMDDHHMMSS` as Nix writes `lastModifiedDate`.
    pub time: Option<String>,
}

pub fn is_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// Two commits are the same when equal ignoring case, or when one is a prefix (7+ chars) of the other.
pub fn same_commit(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    let n = a.len().min(b.len());
    n >= 7 && a[..n] == b[..n]
}

/// Parses the raw env values. Anything that is not a sha counts as "no commit" (`unknown`, empty, junk).
pub fn parse(commit: Option<&str>, dirty: Option<&str>, time: Option<&str>) -> BuildStamp {
    let commit = commit.map(|c| c.trim().trim_end_matches("-dirty")).filter(|c| is_sha(c)).map(str::to_ascii_lowercase);
    let time = time.map(str::trim).filter(|t| t.len() >= 8 && t.bytes().all(|b| b.is_ascii_digit())).map(str::to_string);
    BuildStamp { dirty: commit.is_some() && matches!(dirty.map(str::trim), Some("1" | "true")), commit, time }
}

pub fn label(build: &BuildStamp) -> String {
    match &build.commit {
        None => "dev build".into(),
        Some(c) if build.dirty => format!("{} (+ local changes)", short_sha(c)),
        Some(c) => short_sha(c).into(),
    }
}

pub fn date_label(build: &BuildStamp) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let Some(t) = build.time.as_deref() else { return "not recorded".into() };
    let (Ok(y), Ok(m), Ok(d)) = (t[..4].parse::<u32>(), t[4..6].parse::<usize>(), t[6..8].parse::<u32>()) else { return "not recorded".into() };
    match MONTHS.get(m.wrapping_sub(1)) {
        Some(name) if (1..=31).contains(&d) => format!("{d} {name} {y}"),
        _ => "not recorded".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef01234567";
    const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn short_and_label() {
        assert_eq!(short_sha(A), "0123456");
        let clean = parse(Some(A), Some("0"), Some("20261014093000"));
        assert_eq!(label(&clean), "0123456");
        assert_eq!(label(&parse(Some(A), Some("1"), None)), "0123456 (+ local changes)");
        assert_eq!(label(&parse(None, None, None)), "dev build");
    }

    #[test]
    fn parse_tolerates_nix_and_junk_values() {
        assert_eq!(parse(Some("unknown"), Some("1"), None), BuildStamp::default());
        assert_eq!(parse(Some(""), None, None).commit, None);
        let dirty = parse(Some(&format!("{A}-dirty")), Some("1"), Some("junk"));
        assert_eq!(dirty.commit.as_deref(), Some(A));
        assert!(dirty.dirty);
        assert_eq!(dirty.time, None);
        assert_eq!(parse(Some(&A.to_uppercase()), None, None).commit.as_deref(), Some(A));
    }

    #[test]
    fn dates() {
        assert_eq!(date_label(&parse(Some(A), None, Some("20261014093000"))), "14 Oct 2026");
        assert_eq!(date_label(&parse(Some(A), None, Some("20261314093000"))), "not recorded");
        assert_eq!(date_label(&parse(Some(A), None, None)), "not recorded");
    }

    #[test]
    fn commit_comparison() {
        assert!(same_commit(A, &A.to_uppercase()));
        assert!(same_commit(A, &A[..9]));
        assert!(!same_commit(A, B));
        assert!(!same_commit(A, &A[..4]));
    }
}
