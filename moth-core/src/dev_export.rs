//! The developer export (A78 R6): a second profile of the problem-report builder, saved on this device
//! and never posted. It adds titles (unless switched off), every log file, the last "Check this device"
//! result, recent sessions, the library's identifiers, platform state and the differences the history
//! checks found. Pure: `src-tauri/src/dev_export_gather.rs` reads the install and hands this plain data.
//! See src-tauri/README.md "Check this device and the developer export".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::problem_report::{scrub, ScrubContext};
use crate::report_bundle::{build, BundleInput, ReportBundle};
use crate::self_check::CheckResult;

pub const MAX_ARCHIVE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_DIFFS: usize = 50;
pub const SESSION_DAYS: i64 = 30;
pub const PROFILE: &str = "developer";

#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    pub title: String,
    pub appid: String,
    pub start: String,
    pub end: String,
    pub minutes: f64,
    pub source: String,
    pub precision: String,
    pub device: String,
    pub event_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryRow {
    pub appid: String,
    pub store: String,
    pub canonical_id: String,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct DevInput {
    pub report: BundleInput,
    pub include_titles: bool,
    pub device: String,
    pub platform: String,
    /// `yyyymmdd-hhmm`
    pub stamp: String,
    /// Log files, oldest first: `(file name, text)`.
    pub logs: Vec<(String, String)>,
    pub last_check: Option<CheckResult>,
    pub sessions: Vec<SessionRow>,
    pub library: Vec<LibraryRow>,
    pub platform_state: BTreeMap<String, String>,
    pub verify: Vec<String>,
    pub set_drift: Vec<String>,
    pub device_heads: Vec<(String, u64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appid: Option<String>,
    pub start: String,
    pub end: String,
    pub minutes: f64,
    pub source: String,
    pub precision: String,
    pub device: String,
    pub event_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appid: Option<String>,
    pub store: String,
    pub canonical_id: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevBundle {
    #[serde(flatten)]
    pub report: ReportBundle,
    pub profile: String,
    pub titles_included: bool,
    pub device: String,
    pub platform: String,
    pub device_heads: BTreeMap<String, u64>,
    pub platform_state: BTreeMap<String, String>,
    pub last_check: Option<CheckResult>,
    pub verify: Vec<String>,
    pub set_drift: Vec<String>,
    pub sessions_recent: Vec<SessionOut>,
    pub library: Vec<LibraryOut>,
    pub log_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DevArchive {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub dropped_logs: Vec<String>,
}

fn clean(text: &str) -> String {
    let t: String = text.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let t = t.trim_matches('-');
    if t.is_empty() { "device".into() } else { t.chars().take(24).collect() }
}

pub fn file_name(device: &str, platform: &str, stamp: &str) -> String {
    format!("moth-dev-{}-{}-{}.zip", clean(device), clean(platform), clean(stamp))
}

/// With titles kept, game names and ids stay readable; the rest of the scrub (tokens, addresses, paths,
/// account names, the user name) still applies. Switched off, the full context applies.
pub fn scrub_context(full: &ScrubContext, include_titles: bool) -> ScrubContext {
    if include_titles {
        ScrubContext { names: vec![], ids: vec![], ..full.clone() }
    } else {
        full.clone()
    }
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

pub fn bundle(input: &DevInput, full: &ScrubContext) -> DevBundle {
    let ctx = scrub_context(full, input.include_titles);
    let report = build(&input.report, &ctx);
    let titles = input.include_titles;
    let sessions_recent = input
        .sessions
        .iter()
        .map(|s| SessionOut {
            title: titles.then(|| s.title.clone()),
            appid: titles.then(|| s.appid.clone()),
            start: s.start.clone(),
            end: s.end.clone(),
            minutes: (s.minutes * 100.0).round() / 100.0,
            source: s.source.clone(),
            precision: s.precision.clone(),
            device: s.device.clone(),
            event_id: s.event_id.clone(),
        })
        .collect();
    let library = input.library.iter().map(|l| LibraryOut { appid: titles.then(|| l.appid.clone()), store: l.store.clone(), canonical_id: scrub(&l.canonical_id, &ctx), kind: l.kind.clone() }).collect();
    let cap = |v: &[String]| v.iter().take(MAX_DIFFS).map(|d| scrub(d, &ctx)).collect::<Vec<_>>();
    DevBundle {
        report,
        profile: PROFILE.into(),
        titles_included: titles,
        device: clean(&input.device),
        platform: clean(&input.platform),
        device_heads: input.device_heads.iter().map(|(d, h)| (short(d), *h)).collect(),
        platform_state: input.platform_state.iter().map(|(k, v)| (k.clone(), scrub(v, &ctx))).collect(),
        last_check: input.last_check.clone().map(|mut c| {
            for l in c.groups.iter_mut().flat_map(|g| g.lines.iter_mut()) {
                l.reason = scrub(&l.reason, &ctx);
            }
            c
        }),
        verify: cap(&input.verify),
        set_drift: cap(&input.set_drift),
        sessions_recent,
        library,
        log_files: input.logs.iter().map(|(n, _)| n.clone()).collect(),
    }
}

pub fn to_json(b: &DevBundle) -> String {
    serde_json::to_string_pretty(b).unwrap_or_default()
}

/// The zip: `report.json` and `logs/<file>` for each log file, scrubbed line by line. When the archive is
/// over the cap the oldest log file goes first; `report.json` is never dropped.
pub fn archive(input: &DevInput, full: &ScrubContext) -> DevArchive {
    let ctx = scrub_context(full, input.include_titles);
    let mut b = bundle(input, full);
    let mut logs: Vec<(String, Vec<u8>)> = input.logs.iter().map(|(n, t)| (format!("logs/{}", clean_file(n)), t.lines().map(|l| scrub(l, &ctx)).collect::<Vec<_>>().join("\n").into_bytes())).collect();
    let mut dropped = vec![];
    let report_len = to_json(&b).len();
    while !logs.is_empty() && report_len + logs.iter().map(|(_, d)| d.len()).sum::<usize>() > MAX_ARCHIVE_BYTES {
        let (name, _) = logs.remove(0);
        dropped.push(name);
    }
    b.log_files = logs.iter().map(|(n, _)| n.trim_start_matches("logs/").to_string()).collect();
    let mut files = vec![("report.json".to_string(), to_json(&b).into_bytes())];
    files.extend(logs);
    DevArchive { file_name: file_name(&input.device, &input.platform, &input.stamp), bytes: crate::zip_store::zip(&files), dropped_logs: dropped }
}

fn clean_file(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    n.trim_start_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report_bundle::{StateInput, Trigger};
    use crate::zip_store::unzip;

    fn input() -> DevInput {
        DevInput {
            report: BundleInput { trigger: Trigger::Manual, app_version: "1.0.0".into(), os: "linux".into(), log_lines: vec!["t INFO [x] playing Hollow Knight".into()], state: StateInput::default(), sync_trace: vec![], note: None },
            include_titles: true,
            device: "Desk Top".into(),
            platform: "linux".into(),
            stamp: "20261022-1005".into(),
            logs: vec![("moth.log.1".into(), "old Hollow Knight 1234567\n".into()), ("moth.log".into(), "new Hollow Knight mail me@x.org\n".into())],
            last_check: None,
            sessions: vec![SessionRow { title: "Hollow Knight".into(), appid: "367520".into(), start: "s".into(), end: "e".into(), minutes: 12.3456, source: "watch".into(), precision: "exact".into(), device: "d".into(), event_id: "ev1".into() }],
            library: vec![LibraryRow { appid: "367520".into(), store: "steam".into(), canonical_id: "steam:367520".into(), kind: "game".into() }],
            platform_state: BTreeMap::new(),
            verify: (0..80).map(|n| format!("diff {n}")).collect(),
            set_drift: vec![],
            device_heads: vec![("0123456789abcdef".into(), 4)],
        }
    }

    fn full() -> ScrubContext {
        ScrubContext { names: vec!["Hollow Knight".into()], ids: vec!["367520".into()], ..Default::default() }
    }

    #[test]
    fn the_file_name_names_the_device_platform_and_minute() {
        assert_eq!(file_name("Desk Top", "Android", "20261022-1005"), "moth-dev-desk-top-android-20261022-1005.zip");
    }

    #[test]
    fn titles_and_appids_are_kept_by_default_and_other_secrets_still_go() {
        let a = archive(&input(), &full());
        let files = unzip(&a.bytes).unwrap();
        let all: String = files.iter().map(|(_, d)| String::from_utf8_lossy(d).to_string()).collect();
        assert!(all.contains("Hollow Knight") && all.contains("367520"));
        assert!(!all.contains("me@x.org"));
        assert_eq!(files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["report.json", "logs/moth.log.1", "logs/moth.log"]);
    }

    #[test]
    fn switching_titles_off_removes_names_and_ids_everywhere() {
        let mut i = input();
        i.include_titles = false;
        let a = archive(&i, &full());
        let all: String = unzip(&a.bytes).unwrap().iter().map(|(_, d)| String::from_utf8_lossy(d).to_string()).collect();
        assert!(!all.contains("Hollow Knight") && !all.contains("367520"));
        assert!(all.contains("ev1"));
    }

    #[test]
    fn differences_stop_at_fifty_and_heads_use_short_ids() {
        let b = bundle(&input(), &full());
        assert_eq!(b.verify.len(), MAX_DIFFS);
        assert_eq!(b.device_heads.get("01234567"), Some(&4));
        assert_eq!(b.sessions_recent[0].minutes, 12.35);
    }

    #[test]
    fn over_the_cap_the_oldest_log_goes_first_and_the_report_stays() {
        let mut i = input();
        let big = "x".repeat(MAX_ARCHIVE_BYTES - 10_000);
        i.logs = vec![("a.log".into(), big.clone()), ("b.log".into(), big)];
        let a = archive(&i, &full());
        assert_eq!(a.dropped_logs, ["logs/a.log"]);
        let names: Vec<String> = unzip(&a.bytes).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["report.json", "logs/b.log"]);
    }
}
