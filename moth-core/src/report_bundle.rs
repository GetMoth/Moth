use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error_catalog::CatalogKind;
use crate::problem_report::{scrub, ProblemKind, ScrubContext};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_LOG_LINES: usize = 200;
pub const MAX_TRACE_LINES: usize = 60;
pub const MAX_LINE_CHARS: usize = 300;
pub const MAX_NOTE_CHARS: usize = 2000;
pub const MAX_SUMMARY_CHARS: usize = 500;
pub const MAX_BYTES: usize = 200_000;
const MAX_TABLES: usize = 60;
const MAX_DEVICES: usize = 20;
const TRANSPORTS: [&str; 3] = ["folder", "drive", "lan"];

#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    Catalog { kind: CatalogKind, step: Option<String> },
    Crash { panic: Option<String> },
    Problem { kind: ProblemKind, message: String },
    Manual,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StateInput {
    pub db_schema_version: Option<u32>,
    pub row_counts: BTreeMap<String, u64>,
    pub sync_transports: Vec<String>,
    pub key_fingerprint: Option<String>,
    pub event_log_heads: Vec<(String, u64)>,
    pub own_device: Option<String>,
    pub needs_repair: bool,
    pub failing_migration_step: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BundleInput {
    pub trigger: Trigger,
    pub app_version: String,
    pub os: String,
    pub log_lines: Vec<String>,
    pub state: StateInput,
    pub sync_trace: Vec<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub db_schema_version: Option<u32>,
    pub row_counts: BTreeMap<String, u64>,
    pub sync_transports: Vec<String>,
    pub key_fingerprint: Option<String>,
    pub event_log_heads: BTreeMap<String, u64>,
    pub needs_repair: bool,
    pub failing_migration_step: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportBundle {
    pub schema_version: u32,
    pub kind: String,
    pub app_version: String,
    pub os: String,
    pub step: String,
    pub summary: String,
    pub log_tail: Vec<String>,
    pub state: StateSnapshot,
    pub sync_trace: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

pub fn token(text: &str, fallback: &str) -> String {
    let mapped: String = text.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '+' | '-') { c } else { '_' }).take(64).collect();
    let trimmed = mapped.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn problem_token(kind: ProblemKind) -> &'static str {
    match kind {
        ProblemKind::Panic => "panic",
        ProblemKind::UncleanExit => "unclean_exit",
        ProblemKind::Frontend => "frontend",
        ProblemKind::Watcher => "watcher",
        ProblemKind::Sync => "sync",
    }
}

fn cut(text: &str, max: usize) -> String {
    let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut out: String = one_line.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn identity(trigger: &Trigger, ctx: &ScrubContext) -> (String, String, String) {
    match trigger {
        Trigger::Catalog { kind, step } => {
            let e = kind.entry();
            let step = step.as_deref().map(|s| token(&scrub(s, ctx), kind.default_step())).unwrap_or_else(|| kind.default_step().to_string());
            (kind.token().to_string(), step, format!("{}. {}", e.title, e.cause))
        }
        Trigger::Crash { panic } => {
            let summary = match panic.as_deref().map(|p| scrub(p, ctx)).filter(|p| !p.trim().is_empty()) {
                Some(p) => format!("Moth closed unexpectedly: {}", cut(&p, 300)),
                None => "Moth closed unexpectedly".to_string(),
            };
            ("crash".into(), "previous_run".into(), summary)
        }
        Trigger::Problem { kind, message } => (problem_token(*kind).into(), "record".into(), format!("{}: {}", kind.label(), cut(&scrub(message, ctx), 300))),
        Trigger::Manual => ("user_report".into(), "manual".into(), "A problem report sent by the user".into()),
    }
}

fn scrub_lines(lines: &[String], keep_last: usize, ctx: &ScrubContext) -> Vec<String> {
    let skip = lines.len().saturating_sub(keep_last);
    lines.iter().skip(skip).map(|l| cut(&scrub(l, ctx), MAX_LINE_CHARS)).filter(|l| !l.is_empty()).collect()
}

fn is_fingerprint(text: &str) -> bool {
    text.len() == 16 && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

fn snapshot(input: &StateInput) -> StateSnapshot {
    let row_counts = input
        .row_counts
        .iter()
        .filter(|(name, _)| !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .take(MAX_TABLES)
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    let mut transports: Vec<String> = TRANSPORTS.iter().filter(|t| input.sync_transports.iter().any(|x| x == *t)).map(|t| t.to_string()).collect();
    transports.dedup();
    let mut heads = BTreeMap::new();
    let mut others = 0;
    let mut devices: Vec<&(String, u64)> = input.event_log_heads.iter().collect();
    devices.sort();
    for (id, head) in devices.into_iter().take(MAX_DEVICES) {
        if input.own_device.as_deref() == Some(id.as_str()) {
            heads.insert("this_device".to_string(), *head);
        } else {
            others += 1;
            heads.insert(format!("other_device_{others}"), *head);
        }
    }
    StateSnapshot {
        db_schema_version: input.db_schema_version,
        row_counts,
        sync_transports: transports,
        key_fingerprint: input.key_fingerprint.clone().filter(|f| is_fingerprint(f)),
        event_log_heads: heads,
        needs_repair: input.needs_repair,
        failing_migration_step: input.failing_migration_step.as_deref().map(|s| token(s, "unknown")),
    }
}

pub fn build(input: &BundleInput, ctx: &ScrubContext) -> ReportBundle {
    let (kind, step, summary) = identity(&input.trigger, ctx);
    let note = input.note.as_deref().map(|n| scrub(n.trim(), ctx)).map(|n| n.chars().take(MAX_NOTE_CHARS).collect::<String>()).filter(|n| !n.trim().is_empty());
    let mut bundle = ReportBundle {
        schema_version: SCHEMA_VERSION,
        kind: token(&kind, "unknown"),
        app_version: token(&input.app_version, "unknown"),
        os: token(&input.os, "unknown"),
        step: token(&step, "unknown"),
        summary: cut(&summary, MAX_SUMMARY_CHARS),
        log_tail: scrub_lines(&input.log_lines, MAX_LOG_LINES, ctx),
        state: snapshot(&input.state),
        sync_trace: scrub_lines(&input.sync_trace, MAX_TRACE_LINES, ctx),
        note,
    };
    while to_json(&bundle).len() > MAX_BYTES && !bundle.log_tail.is_empty() {
        let drop = bundle.log_tail.len().div_ceil(4);
        bundle.log_tail.drain(..drop);
    }
    bundle
}

pub fn to_json(bundle: &ReportBundle) -> String {
    serde_json::to_string_pretty(bundle).unwrap_or_default()
}

pub fn fingerprint(bundle: &ReportBundle) -> String {
    format!("{}|{}|{}", bundle.kind, bundle.step, bundle.app_version)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SentReport {
    pub sent_at: String,
    pub fingerprint: String,
    pub kind: String,
    pub summary: String,
    pub automatic: bool,
    pub report_id: Option<String>,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number | null"))]
    pub issue_number: Option<u64>,
    /// The scrubbed bundle exactly as it was sent, kept so the row can open a read-only preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(skip))]
    pub copy: Option<String>,
}

/// Sent reports kept on this device; the oldest go first.
pub const MAX_HISTORY: usize = 20;

pub fn day_of(rfc3339: &str) -> &str {
    rfc3339.get(..10).unwrap_or(rfc3339)
}

pub fn may_send_automatically(history: &[SentReport], fingerprint: &str, now: &str) -> bool {
    !history.iter().any(|h| h.fingerprint == fingerprint && day_of(&h.sent_at) == day_of(now))
}

pub fn remember(history: &mut Vec<SentReport>, entry: SentReport) {
    history.push(entry);
    let excess = history.len().saturating_sub(MAX_HISTORY);
    history.drain(..excess);
}

pub fn sent_entry(bundle: &ReportBundle, now: &str, automatic: bool, report_id: Option<String>, issue_number: Option<u64>) -> SentReport {
    SentReport {
        sent_at: now.to_string(),
        fingerprint: fingerprint(bundle),
        kind: bundle.kind.clone(),
        summary: bundle.summary.clone(),
        automatic,
        report_id,
        issue_number,
        copy: Some(to_json(bundle)),
    }
}

#[cfg(test)]
#[path = "report_bundle_tests.rs"]
mod tests;
