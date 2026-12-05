//! "Test this device" (A78 R4): the result model, how lines are grouped, and the rules that turn plain
//! readings into pass / warn / fail with a reason. Nothing here reads a file, the network or the clock;
//! `src-tauri/src/check_device.rs` takes the readings. See src-tauri/README.md "Test this device".

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_plural, tr_with, Lang};

pub const LOW_DISK_BYTES: u64 = 100 * 1024 * 1024;
pub const TIGHT_DISK_BYTES: u64 = 500 * 1024 * 1024;
pub const STALE_BACKGROUND_MS: i64 = 3 * 3600 * 1000;
const SHOWN_DIFFS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Core,
    Secrets,
    Sync,
    Desktop,
    Android,
    Connectors,
}

impl Group {
    pub const ORDER: [Group; 6] = [Group::Core, Group::Secrets, Group::Sync, Group::Desktop, Group::Android, Group::Connectors];

    pub fn id(self) -> &'static str {
        match self {
            Group::Core => "core",
            Group::Secrets => "secrets",
            Group::Sync => "sync",
            Group::Desktop => "desktop",
            Group::Android => "android",
            Group::Connectors => "connectors",
        }
    }

    pub fn title(self, lang: Lang) -> String {
        match self {
            Group::Core => tr(lang, "Core"),
            Group::Secrets => tr(lang, "Secrets"),
            Group::Sync => tr(lang, "Sync"),
            Group::Desktop => tr(lang, "Windows / Linux"),
            Group::Android => tr(lang, "Android"),
            Group::Connectors => tr(lang, "Stores (online)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CheckLine {
    pub id: String,
    pub label: String,
    pub status: CheckStatus,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CheckGroup {
    pub id: String,
    pub title: String,
    pub lines: Vec<CheckLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CheckResult {
    pub at: String,
    pub online: bool,
    pub pass: u32,
    pub warn: u32,
    pub fail: u32,
    pub groups: Vec<CheckGroup>,
}

pub fn line(id: &str, label: &str, status: CheckStatus, reason: impl Into<String>) -> CheckLine {
    CheckLine { id: id.into(), label: label.into(), status, reason: reason.into() }
}

fn pass(id: &str, label: &str, reason: impl Into<String>) -> CheckLine {
    line(id, label, CheckStatus::Pass, reason)
}

fn fail(id: &str, label: &str, reason: impl Into<String>) -> CheckLine {
    line(id, label, CheckStatus::Fail, reason)
}

fn warn(id: &str, label: &str, reason: impl Into<String>) -> CheckLine {
    line(id, label, CheckStatus::Warn, reason)
}

/// Puts the lines into the fixed group order; a group with no line is left out.
pub fn assemble(lang: Lang, at: &str, online: bool, findings: Vec<(Group, CheckLine)>) -> CheckResult {
    let mut groups = vec![];
    let (mut p, mut w, mut f) = (0, 0, 0);
    for group in Group::ORDER {
        let lines: Vec<CheckLine> = findings.iter().filter(|(g, _)| *g == group).map(|(_, l)| l.clone()).collect();
        if lines.is_empty() {
            continue;
        }
        for l in &lines {
            match l.status {
                CheckStatus::Pass => p += 1,
                CheckStatus::Warn => w += 1,
                CheckStatus::Fail => f += 1,
            }
        }
        groups.push(CheckGroup { id: group.id().into(), title: group.title(lang), lines });
    }
    CheckResult { at: at.into(), online, pass: p, warn: w, fail: f, groups }
}

pub fn worst(result: &CheckResult) -> CheckStatus {
    if result.fail > 0 {
        CheckStatus::Fail
    } else if result.warn > 0 {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    }
}

fn first_diffs(diffs: &[String]) -> String {
    diffs.iter().take(SHOWN_DIFFS).cloned().collect::<Vec<_>>().join("; ")
}

fn mb(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

/// How long ago, in the largest sensible unit: `5 min`, `3 h`, `2 days`.
pub fn ago(lang: Lang, ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    match secs {
        0..=89 => tr(lang, "just now"),
        90..=5399 => tr_with(lang, "{} min ago", &[&((secs + 30) / 60).to_string()]),
        5400..=129_599 => tr_with(lang, "{} h ago", &[&((secs + 1800) / 3600).to_string()]),
        _ => tr_plural(lang, (secs + 43_200) / 86_400, "{} day ago", "{} days ago"),
    }
}

fn span(lang: Lang, ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    match secs {
        0..=89 => tr(lang, "just now"),
        90..=5399 => tr_with(lang, "{} min", &[&((secs + 30) / 60).to_string()]),
        5400..=129_599 => tr_with(lang, "{} h", &[&((secs + 1800) / 3600).to_string()]),
        _ => tr_plural(lang, (secs + 43_200) / 86_400, "{} day", "{} days"),
    }
}

// ---- Core -------------------------------------------------------------------------------------

pub fn database_line(lang: Lang, opened: Result<(), String>) -> CheckLine {
    match opened {
        Ok(()) => pass("database", &tr(lang, "Database opens"), tr(lang, "opened and readable")),
        Err(e) => fail("database", &tr(lang, "Database opens"), e),
    }
}

pub fn schema_line(lang: Lang, stored: Option<i64>, current: i64) -> CheckLine {
    let label = tr(lang, "Schema version");
    match stored {
        Some(v) if v == current => pass("schema", &label, tr_with(lang, "version {}, current", &[&v.to_string()])),
        Some(v) if v < current => warn("schema", &label, tr_with(lang, "version {}, this build writes {}; it updates the next time Moth opens the data", &[&v.to_string(), &current.to_string()])),
        Some(v) => fail("schema", &label, tr_with(lang, "version {} is newer than this build ({}); a newer Moth made this data", &[&v.to_string(), &current.to_string()])),
        None => fail("schema", &label, tr(lang, "no version is recorded")),
    }
}

pub fn quick_check_line(lang: Lang, rows: &[String]) -> CheckLine {
    let label = tr(lang, "Database integrity");
    if rows.len() == 1 && rows[0] == "ok" {
        pass("quick_check", &label, tr(lang, "no damage found"))
    } else if rows.is_empty() {
        warn("quick_check", &label, tr(lang, "the database didn't answer"))
    } else {
        fail("quick_check", &label, first_diffs(rows))
    }
}

pub fn repair_line(lang: Lang, needs_repair: bool) -> CheckLine {
    let label = tr(lang, "Needs repair");
    if needs_repair {
        fail("needs_repair", &label, tr(lang, "set: a history step didn't reproduce its table, so sync is paused"))
    } else {
        pass("needs_repair", &label, tr(lang, "not set"))
    }
}

/// A comparison of a table with the log: `diffs` are the differences, `None` when it could not be done.
pub fn diff_line(lang: Lang, id: &str, label: &str, diffs: Option<&[String]>) -> CheckLine {
    match diffs {
        None => warn(id, label, tr(lang, "couldn't be compared")),
        Some([]) => pass(id, label, tr(lang, "the table matches the log")),
        Some(d) => {
            let count = tr_plural(lang, d.len() as i64, "{} difference", "{} differences");
            fail(id, label, tr_with(lang, "{}: {}", &[&count, &first_diffs(d)]))
        }
    }
}

pub fn disk_line(lang: Lang, free_bytes: Option<u64>) -> CheckLine {
    let label = tr(lang, "Free disk space");
    let free = |b: u64| tr_with(lang, "{} MB free", &[&mb(b).to_string()]);
    match free_bytes {
        None => warn("disk", &label, tr(lang, "couldn't be read")),
        Some(b) if b < LOW_DISK_BYTES => fail("disk", &label, tr_with(lang, "{} MB free; writes may fail", &[&mb(b).to_string()])),
        Some(b) if b < TIGHT_DISK_BYTES => warn("disk", &label, free(b)),
        Some(b) => pass("disk", &label, free(b)),
    }
}

// ---- Secrets ----------------------------------------------------------------------------------

pub use crate::secrets::SecretState;

pub fn round_trip_line(lang: Lang, backend: &str, result: Result<(), String>) -> CheckLine {
    let label = tr(lang, "Secret store round trip");
    match result {
        Ok(()) => pass("secret_round_trip", &label, tr_with(lang, "wrote, read and deleted a throwaway value through {}", &[backend])),
        Err(e) => fail("secret_round_trip", &label, format!("{backend}: {e}")),
    }
}

pub fn secret_line(lang: Lang, name: &str, state: &SecretState) -> CheckLine {
    let id = format!("secret_{}", name.replace('.', "_"));
    match state {
        SecretState::Present => pass(&id, name, tr(lang, "present")),
        SecretState::Absent => pass(&id, name, tr(lang, "not set")),
        SecretState::Locked(why) => fail(&id, name, tr_with(lang, "locked: {}", &[why])),
    }
}

// ---- Sync -------------------------------------------------------------------------------------

pub fn fingerprint_line(lang: Lang, fingerprint: Option<&str>) -> CheckLine {
    let label = tr(lang, "Sync key");
    match fingerprint {
        Some(f) => pass("key_fingerprint", &label, tr_with(lang, "fingerprint {}", &[f])),
        None => warn("key_fingerprint", &label, tr(lang, "no sync key on this device yet")),
    }
}

/// Heads per device, shortened to the eight characters the log uses.
pub fn heads_line(lang: Lang, heads: &[(String, u64)], own: Option<&str>) -> CheckLine {
    let label = tr(lang, "Event log heads");
    if heads.is_empty() {
        return warn("heads", &label, tr(lang, "the event log is empty"));
    }
    let text: Vec<String> = heads.iter().map(|(d, h)| format!("{}{}={h}", d.chars().take(8).collect::<String>(), if own == Some(d.as_str()) { "(this)" } else { "" })).collect();
    let count = tr_plural(lang, heads.len() as i64, "{} device", "{} devices");
    pass("heads", &label, tr_with(lang, "{}: {}", &[&count, &text.join(" ")]))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransportState {
    pub configured: bool,
    pub last_at: Option<String>,
    pub last_ok: Option<bool>,
    pub last_detail: Option<String>,
}

pub fn transport_line(lang: Lang, name: &str, t: &TransportState) -> CheckLine {
    let id = format!("transport_{name}");
    let label = tr_with(lang, "Sync: {}", &[name]);
    if !t.configured {
        return pass(&id, &label, tr(lang, "not set up"));
    }
    match (&t.last_at, t.last_ok) {
        (Some(at), Some(true)) => {
            let detail = t.last_detail.clone().unwrap_or_else(|| tr(lang, "ok"));
            pass(&id, &label, tr_with(lang, "last pass {}: {}", &[at, &detail]))
        }
        (Some(at), _) => {
            let detail = t.last_detail.clone().unwrap_or_else(|| tr(lang, "no reason recorded"));
            fail(&id, &label, tr_with(lang, "last pass {} failed: {}", &[at, &detail]))
        }
        (None, _) => warn(&id, &label, tr(lang, "set up, but no pass has run since Moth started")),
    }
}

pub fn folder_line(lang: Lang, folder: Option<(bool, bool)>) -> CheckLine {
    let label = tr(lang, "Sync folder");
    match folder {
        None => pass("folder_access", &label, tr(lang, "no folder chosen")),
        Some((true, true)) => pass("folder_access", &label, tr(lang, "reachable and writable")),
        Some((true, false)) => fail("folder_access", &label, tr(lang, "reachable but not writable")),
        Some((false, _)) => fail("folder_access", &label, tr(lang, "not reachable")),
    }
}

pub fn lan_line(lang: Lang, wanted: bool, address: Option<&str>) -> CheckLine {
    let label = tr(lang, "LAN listener");
    match (wanted, address) {
        (false, _) => pass("lan_listener", &label, tr(lang, "off")),
        (true, Some(a)) => pass("lan_listener", &label, tr_with(lang, "bound on {}", &[a])),
        (true, None) => fail("lan_listener", &label, tr(lang, "turned on but not bound; the port may be taken")),
    }
}

// ---- Windows / Linux --------------------------------------------------------------------------

pub fn focus_line(lang: Lang, available: bool, reason: &str) -> CheckLine {
    let label = tr(lang, "Focus backend");
    if available {
        pass("focus_backend", &label, reason)
    } else {
        warn("focus_backend", &label, tr_with(lang, "unavailable: {}", &[reason]))
    }
}

pub fn idle_line(lang: Lang, description: &str) -> CheckLine {
    let label = tr(lang, "Idle backend");
    if description.starts_with("unavailable") {
        warn("idle_backend", &label, description)
    } else {
        pass("idle_backend", &label, description)
    }
}

pub fn watcher_line(lang: Lang, state: &str, failed: bool, restarts: u32) -> CheckLine {
    let label = tr(lang, "Game detection");
    let n = i64::from(restarts);
    if failed {
        let times = tr_plural(lang, n, "{} time", "{} times");
        fail("watcher", &label, tr_with(lang, "{}; restarted {}", &[state, &times]))
    } else if restarts > 0 {
        let times = tr_plural(lang, n, "{} time", "{} times");
        warn("watcher", &label, tr_with(lang, "{}; restarted {} since start", &[state, &times]))
    } else {
        pass("watcher", &label, tr_with(lang, "{}; no restarts", &[state]))
    }
}

pub fn follow_line(lang: Lang, available: bool, detail: &str) -> CheckLine {
    let label = tr(lang, "Launcher follow mode");
    if available {
        pass("launcher_follow", &label, detail)
    } else {
        warn("launcher_follow", &label, tr_with(lang, "unavailable: {}", &[detail]))
    }
}

// ---- Android ----------------------------------------------------------------------------------

pub fn usage_access_line(lang: Lang, granted: Option<bool>) -> CheckLine {
    let label = tr(lang, "Usage access");
    match granted {
        Some(true) => pass("usage_access", &label, tr(lang, "granted")),
        Some(false) => fail("usage_access", &label, tr(lang, "not granted; Moth can't see which games ran")),
        None => warn("usage_access", &label, tr(lang, "the phone didn't answer")),
    }
}

pub fn oldest_usage_line(lang: Lang, oldest_ms: Option<i64>, now_ms: i64) -> CheckLine {
    let label = tr(lang, "Oldest usage event");
    match oldest_ms {
        Some(t) => pass("oldest_usage", &label, tr_with(lang, "{} ({} of history)", &[&crate::diag_log::timestamp(t), &span(lang, now_ms - t)])),
        None => warn("oldest_usage", &label, tr(lang, "Android returned no event")),
    }
}

pub fn mapped_line(lang: Lang, n: usize) -> CheckLine {
    let label = tr(lang, "Mapped games");
    if n == 0 {
        warn("mapped_packages", &label, tr(lang, "no Android app is mapped to a game"))
    } else {
        pass("mapped_packages", &label, tr_plural(lang, n as i64, "{} package mapped", "{} packages mapped"))
    }
}

pub fn last_import_line(lang: Lang, at_ms: Option<i64>, now_ms: i64) -> CheckLine {
    let label = tr(lang, "Last import");
    match at_ms {
        Some(t) => pass("last_import", &label, ago(lang, now_ms - t)),
        None => warn("last_import", &label, tr(lang, "no import has run on this install")),
    }
}

pub fn last_background_line(lang: Lang, at_ms: Option<i64>, now_ms: i64, mapped: usize) -> CheckLine {
    let label = tr(lang, "Last background run");
    match at_ms {
        Some(t) if now_ms - t <= STALE_BACKGROUND_MS => pass("last_background", &label, ago(lang, now_ms - t)),
        Some(t) => warn("last_background", &label, tr_with(lang, "{}; the job runs about every 15 minutes", &[&ago(lang, now_ms - t)])),
        None if mapped == 0 => pass("last_background", &label, tr(lang, "not scheduled: no game is mapped")),
        None => warn("last_background", &label, tr(lang, "the background job hasn't run yet")),
    }
}

pub fn battery_line(lang: Lang, exempt: Option<bool>) -> CheckLine {
    let label = tr(lang, "Battery optimisation");
    match exempt {
        Some(true) => pass("battery", &label, tr(lang, "Moth is exempt")),
        Some(false) => warn("battery", &label, tr(lang, "Battery optimisation is on; Android may stop Moth in the background")),
        None => warn("battery", &label, tr(lang, "the phone didn't answer")),
    }
}

pub fn notification_line(lang: Lang, granted: Option<bool>) -> CheckLine {
    let label = tr(lang, "Notification permission");
    match granted {
        Some(true) => pass("notifications", &label, tr(lang, "granted")),
        Some(false) => warn("notifications", &label, tr(lang, "not granted")),
        None => warn("notifications", &label, tr(lang, "the phone didn't answer")),
    }
}

pub fn keystore_line(lang: Lang, kind: Option<&str>) -> CheckLine {
    let label = tr(lang, "Keystore");
    match kind {
        Some("hardware") => pass("keystore", &label, tr(lang, "hardware-backed")),
        Some("software") => warn("keystore", &label, tr(lang, "software-backed: keys aren't in secure hardware")),
        Some(other) => warn("keystore", &label, tr_with(lang, "kind {}", &[other])),
        None => warn("keystore", &label, tr(lang, "the phone didn't answer")),
    }
}

/// What the Android plugin's `deviceState` call answers; every field may be missing.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AndroidReadings {
    pub usage_access: Option<bool>,
    pub oldest_usage_ms: Option<i64>,
    pub battery_exempt: Option<bool>,
    pub notifications: Option<bool>,
    pub keystore: Option<String>,
    pub last_background_ms: Option<i64>,
    pub log: Vec<String>,
}

/// The Android group: `readings` is `None` when the plugin did not answer at all.
pub fn android_lines(lang: Lang, readings: Option<&AndroidReadings>, mapped: usize, last_import_ms: Option<i64>, now_ms: i64) -> Vec<CheckLine> {
    let r = readings.cloned().unwrap_or_default();
    vec![
        usage_access_line(lang, r.usage_access),
        oldest_usage_line(lang, r.oldest_usage_ms, now_ms),
        mapped_line(lang, mapped),
        last_import_line(lang, last_import_ms, now_ms),
        last_background_line(lang, r.last_background_ms, now_ms, mapped),
        battery_line(lang, r.battery_exempt),
        notification_line(lang, r.notifications),
        keystore_line(lang, r.keystore.as_deref()),
    ]
}

// ---- Stores (online) --------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineReading {
    pub token_valid: Option<bool>,
    pub call_error: Option<String>,
    pub items: Option<u64>,
}

pub fn connector_label(lang: Lang, store: &str) -> String {
    let name = crate::stores::Store::ALL.iter().find(|s| s.id() == store).map_or(store, |s| s.name());
    tr_with(lang, "Store: {}", &[name])
}

pub fn connector_line(lang: Lang, store: &str, r: &OnlineReading) -> CheckLine {
    let id = format!("connector_{store}");
    let label = connector_label(lang, store);
    if r.token_valid == Some(false) {
        return fail(&id, &label, tr(lang, "sign-in no longer valid"));
    }
    if let Some(e) = &r.call_error {
        return fail(&id, &label, tr_with(lang, "the library call failed: {}", &[e]));
    }
    match r.items {
        Some(0) => warn(&id, &label, tr(lang, "signed in, but the store returned 0 items")),
        Some(n) => pass(&id, &label, tr_plural(lang, n as i64, "signed in; {} item returned", "signed in; {} items returned")),
        None => warn(&id, &label, tr(lang, "signed in; the item count isn't available")),
    }
}

pub fn connectors_skipped_line(lang: Lang) -> CheckLine {
    pass("connectors_skipped", &tr(lang, "Stores"), tr_with(lang, "stores are tested only when you press {}", &[&tr(lang, "Test stores too")]))
}

// ---- Wording for the page ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CheckView {
    pub title: String,
    pub intro: String,
    pub run_cta: String,
    pub online_cta: String,
    pub running: String,
    pub busy: String,
    pub none_yet: String,
    pub summary: String,
    pub last: Option<CheckResult>,
}

pub fn view(lang: Lang, last: Option<CheckResult>) -> CheckView {
    let summary = last
        .as_ref()
        .map(|r| {
            let key = if r.online { "{} · OK: {} · Warning: {} · Failed: {} · stores tested" } else { "{} · OK: {} · Warning: {} · Failed: {}" };
            tr_with(lang, key, &[&r.at, &r.pass.to_string(), &r.warn.to_string(), &r.fail.to_string()])
        })
        .unwrap_or_default();
    CheckView {
        title: tr(lang, "Test this device"),
        intro: tr(lang, "Tests your data, sign-ins, sync and recording."),
        run_cta: tr(lang, "Run test"),
        online_cta: tr(lang, "Test stores too"),
        running: tr(lang, "Testing…"),
        busy: tr(lang, "Moth is busy with something else. Try again in a moment."),
        none_yet: tr(lang, "Not run yet on this device."),
        summary,
        last,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connector_is_labelled_by_its_store_name_not_its_id() {
        assert_eq!(connector_label(Lang::English, "gog"), "Store: GOG");
        assert_eq!(connector_label(Lang::English, "unknown"), "Store: unknown");
    }

    #[test]
    fn schema_versions_are_current_older_or_from_a_newer_moth() {
        assert_eq!(schema_line(Lang::English, Some(5), 5).status, CheckStatus::Pass);
        assert_eq!(schema_line(Lang::English, Some(4), 5).status, CheckStatus::Warn);
        assert_eq!(schema_line(Lang::English, Some(6), 5).status, CheckStatus::Fail);
        assert_eq!(schema_line(Lang::English, None, 5).status, CheckStatus::Fail);
    }

    #[test]
    fn quick_check_passes_only_on_a_single_ok() {
        assert_eq!(quick_check_line(Lang::English, &["ok".into()]).status, CheckStatus::Pass);
        assert_eq!(quick_check_line(Lang::English, &["row 3 missing from index".into()]).status, CheckStatus::Fail);
        assert_eq!(quick_check_line(Lang::English, &[]).status, CheckStatus::Warn);
    }

    #[test]
    fn differences_are_counted_and_only_the_first_are_shown() {
        let diffs: Vec<String> = (0..9).map(|n| format!("d{n}")).collect();
        let l = diff_line(Lang::English, "verify", "Sessions", Some(&diffs));
        assert_eq!(l.status, CheckStatus::Fail);
        assert!(l.reason.starts_with("9 differences: d0; d1; d2") && !l.reason.contains("d3"));
        assert_eq!(diff_line(Lang::English, "verify", "Sessions", Some(&[])).status, CheckStatus::Pass);
        assert_eq!(diff_line(Lang::English, "verify", "Sessions", None).status, CheckStatus::Warn);
    }

    #[test]
    fn disk_has_two_thresholds() {
        assert_eq!(disk_line(Lang::English, Some(50 * 1024 * 1024)).status, CheckStatus::Fail);
        assert_eq!(disk_line(Lang::English, Some(300 * 1024 * 1024)).status, CheckStatus::Warn);
        assert_eq!(disk_line(Lang::English, Some(5 * 1024 * 1024 * 1024)).status, CheckStatus::Pass);
        assert_eq!(disk_line(Lang::English, None).status, CheckStatus::Warn);
    }

    #[test]
    fn a_locked_secret_fails_and_an_absent_one_is_normal() {
        assert_eq!(secret_line(Lang::English, "sync_key", &SecretState::Present).status, CheckStatus::Pass);
        assert_eq!(secret_line(Lang::English, "gog_auth.json", &SecretState::Absent).reason, "not set");
        let l = secret_line(Lang::English, "gog_auth.json", &SecretState::Locked("denied".into()));
        assert_eq!((l.status, l.id.as_str()), (CheckStatus::Fail, "secret_gog_auth_json"));
    }

    #[test]
    fn a_transport_that_is_set_up_must_have_passed() {
        let off = TransportState::default();
        assert_eq!(transport_line(Lang::English, "folder", &off).status, CheckStatus::Pass);
        let never = TransportState { configured: true, ..Default::default() };
        assert_eq!(transport_line(Lang::English, "folder", &never).status, CheckStatus::Warn);
        let bad = TransportState { configured: true, last_at: Some("t".into()), last_ok: Some(false), last_detail: Some("locked".into()) };
        assert!(transport_line(Lang::English, "folder", &bad).reason.contains("locked"));
        let good = TransportState { configured: true, last_at: Some("t".into()), last_ok: Some(true), last_detail: None };
        assert_eq!(transport_line(Lang::English, "lan", &good).status, CheckStatus::Pass);
    }

    #[test]
    fn folder_and_lan_lines_name_what_is_wrong() {
        assert_eq!(folder_line(Lang::English, Some((true, false))).status, CheckStatus::Fail);
        assert_eq!(folder_line(Lang::English, None).status, CheckStatus::Pass);
        assert_eq!(lan_line(Lang::English, true, None).status, CheckStatus::Fail);
        assert!(lan_line(Lang::English, true, Some("0.0.0.0:47800")).reason.contains("0.0.0.0:47800"));
    }

    #[test]
    fn heads_show_short_ids_and_mark_this_device() {
        let heads = vec![("0123456789abcdef".to_string(), 40), ("fedcba9876543210".to_string(), 12)];
        let l = heads_line(Lang::English, &heads, Some("0123456789abcdef"));
        assert!(l.reason.contains("01234567(this)=40") && l.reason.contains("fedcba98=12") && !l.reason.contains("89abcdef"));
    }

    #[test]
    fn android_lines_follow_the_readings() {
        assert_eq!(usage_access_line(Lang::English, Some(false)).status, CheckStatus::Fail);
        assert_eq!(mapped_line(Lang::English, 0).status, CheckStatus::Warn);
        assert_eq!(last_background_line(Lang::English, None, 0, 0).status, CheckStatus::Pass);
        assert_eq!(last_background_line(Lang::English, None, 0, 2).status, CheckStatus::Warn);
        assert_eq!(last_background_line(Lang::English, Some(0), 10 * 3600 * 1000, 2).status, CheckStatus::Warn);
        assert_eq!(last_background_line(Lang::English, Some(0), 600_000, 2).status, CheckStatus::Pass);
        assert_eq!(battery_line(Lang::English, Some(false)).status, CheckStatus::Warn);
        assert_eq!(keystore_line(Lang::English, Some("hardware")).status, CheckStatus::Pass);
        assert!(oldest_usage_line(Lang::English, Some(0), 7 * 86_400_000).reason.contains("1970-01-01"));
    }

    #[test]
    fn connectors_fail_on_a_bad_sign_in_or_call_and_warn_on_zero_items() {
        let ok = OnlineReading { token_valid: Some(true), call_error: None, items: Some(12) };
        assert_eq!(connector_line(Lang::English, "steam", &ok).status, CheckStatus::Pass);
        assert_eq!(connector_line(Lang::English, "steam", &OnlineReading { items: Some(0), ..ok.clone() }).status, CheckStatus::Warn);
        assert_eq!(connector_line(Lang::English, "steam", &OnlineReading { token_valid: Some(false), ..ok.clone() }).status, CheckStatus::Fail);
        assert_eq!(connector_line(Lang::English, "steam", &OnlineReading { call_error: Some("timeout".into()), ..ok }).status, CheckStatus::Fail);
    }

    #[test]
    fn lines_are_grouped_in_a_fixed_order_and_counted() {
        let r = assemble(Lang::English, "t", false, vec![(Group::Sync, pass("a", "A", "x")), (Group::Core, fail("b", "B", "y")), (Group::Core, warn("c", "C", "z"))]);
        assert_eq!(r.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["core", "sync"]);
        assert_eq!((r.pass, r.warn, r.fail), (1, 1, 1));
        assert_eq!(worst(&r), CheckStatus::Fail);
        assert_eq!(worst(&assemble(Lang::English, "t", false, vec![])), CheckStatus::Pass);
    }

    #[test]
    fn ago_picks_a_unit() {
        assert_eq!(ago(Lang::English, 10_000), "just now");
        assert_eq!(ago(Lang::English, 10 * 60_000), "10 min ago");
        assert_eq!(ago(Lang::English, 3 * 3_600_000), "3 h ago");
        assert_eq!(ago(Lang::English, 3 * 86_400_000), "3 days ago");
    }

    #[test]
    fn the_view_summarises_the_last_result() {
        assert_eq!(view(Lang::English, None).summary, "");
        let r = assemble(Lang::English, "2026-10-22 10:00", true, vec![(Group::Core, pass("a", "A", "x"))]);
        assert!(view(Lang::English, Some(r)).summary.contains("OK: 1") && view(Lang::English, None).last.is_none());
    }

    #[test]
    fn the_device_test_page_is_worded_as_a_test_in_every_language() {
        let r = || assemble(Lang::English, "2026-12-05 21:00", true, vec![(Group::Core, pass("a", "A", "x")), (Group::Core, warn("b", "B", "y"))]);
        let en = view(Lang::English, Some(r()));
        assert_eq!((en.title.as_str(), en.run_cta.as_str(), en.online_cta.as_str(), en.running.as_str()), ("Test this device", "Run test", "Test stores too", "Testing…"));
        assert_eq!(en.summary, "2026-12-05 21:00 · OK: 1 · Warning: 1 · Failed: 0 · stores tested");
        assert_eq!(connectors_skipped_line(Lang::English).reason, "stores are tested only when you press Test stores too");
        for lang in [Lang::German, Lang::Arabic, Lang::Japanese] {
            let v = view(lang, Some(r()));
            assert!(v.title != en.title && v.run_cta != en.run_cta && v.online_cta != en.online_cta && v.running != en.running, "{lang:?}: {v:?}");
            assert!(v.summary.contains("2026-12-05 21:00") && !v.summary.contains("Warning"), "{lang:?}: {}", v.summary);
            let skipped = connectors_skipped_line(lang);
            assert!(skipped.reason.contains(&tr(lang, "Test stores too")) && skipped.label == tr(lang, "Stores"), "{lang:?}: {skipped:?}");
        }
    }

    #[test]
    fn the_android_group_reads_the_plugin_answer_and_survives_a_missing_one() {
        let r: AndroidReadings = serde_json::from_str(r#"{"usageAccess":true,"batteryExempt":false,"keystore":"hardware","lastBackgroundMs":1000}"#).unwrap();
        let lines = android_lines(Lang::English, Some(&r), 2, Some(500), 2000);
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0].status, CheckStatus::Pass);
        assert_eq!(lines[5].status, CheckStatus::Warn);
        let none = android_lines(Lang::English, None, 0, None, 0);
        assert!(none.iter().filter(|l| l.status == CheckStatus::Warn).count() >= 5);
    }
}
