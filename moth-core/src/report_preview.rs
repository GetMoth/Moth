use chrono::FixedOffset;
use serde::Serialize;

use crate::dateutil::try_parse_dt;
use crate::error_catalog::CatalogKind;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::report_bundle::{ReportBundle, SentReport, MAX_HISTORY};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PreviewSection {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub count: String,
    pub open: bool,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReportPreview {
    pub title: String,
    pub intro: String,
    pub about: String,
    pub note_label: String,
    pub note_placeholder: String,
    pub send_cta: String,
    pub save_cta: String,
    pub github_cta: String,
    pub github_short: String,
    pub github_note: String,
    pub close_cta: String,
    pub kind: String,
    pub summary: String,
    pub sections: Vec<PreviewSection>,
    pub text: String,
}

/// What the Send a report dialog says about the report's subject, from the kind token the bundle carries.
pub fn about_title(lang: Lang, kind: &str) -> String {
    if let Some(catalog) = CatalogKind::from_token(kind) {
        return catalog.entry_in(lang).title;
    }
    tr(
        lang,
        match kind {
            "crash" | "panic" => "Moth closed unexpectedly",
            "unclean_exit" => "Moth didn't close properly",
            "frontend" => "A screen failed to draw",
            "watcher" => "Recording stopped",
            "sync" => "A sync failed",
            _ => "Something you noticed",
        },
    )
}

fn count_of(lang: Lang, lines: &[String]) -> String {
    tr_plural(lang, lines.len() as i64, "{} line", "{} lines")
}

fn with_label(label: &str, value: &str) -> Vec<String> {
    let mut parts = value.split('\n');
    let first = format!("{label}: {}", parts.next().unwrap_or(""));
    std::iter::once(first).chain(parts.map(str::to_string)).collect()
}

fn yes_no(flag: bool) -> &'static str {
    if flag {
        "true"
    } else {
        "false"
    }
}

fn section(lang: Lang, id: &str, title: &str, hint: &str, open: bool, lines: Vec<String>) -> PreviewSection {
    PreviewSection { id: id.into(), title: tr(lang, title), hint: tr(lang, hint), count: count_of(lang, &lines), open, lines }
}

/// The four readable sections of the report. Every field of the bundle appears in exactly one of them,
/// so what the person reads is what is sent.
pub fn sections(lang: Lang, bundle: &ReportBundle) -> Vec<PreviewSection> {
    let mut summary = vec![
        format!("schema_version: {}", bundle.schema_version),
        format!("app_version: {}", bundle.app_version),
        format!("os: {}", bundle.os),
        format!("kind: {}", bundle.kind),
        format!("step: {}", bundle.step),
    ];
    summary.extend(with_label("summary", &bundle.summary));
    if let Some(note) = &bundle.note {
        summary.extend(with_label("note", note));
    }
    let s = &bundle.state;
    let mut counts = vec![match s.db_schema_version {
        Some(v) => format!("db_schema_version: {v}"),
        None => "db_schema_version: unknown".to_string(),
    }];
    counts.extend(s.row_counts.iter().map(|(name, n)| format!("{name}: {n}")));
    counts.push(format!("sync_transports: {}", if s.sync_transports.is_empty() { "none".to_string() } else { s.sync_transports.join(", ") }));
    counts.push(format!("key_fingerprint: {}", s.key_fingerprint.as_deref().unwrap_or("none")));
    counts.push(format!("needs_repair: {}", yes_no(s.needs_repair)));
    counts.push(format!("failing_migration_step: {}", s.failing_migration_step.as_deref().unwrap_or("none")));
    let mut trace: Vec<String> = s.event_log_heads.iter().map(|(device, head)| format!("{device}: {head}")).collect();
    trace.extend(bundle.sync_trace.iter().cloned());
    vec![
        section(lang, "summary", "Summary", "Version, platform and what this is about", true, summary),
        section(lang, "log", "Last log lines", "What Moth was doing just before", true, bundle.log_tail.clone()),
        section(lang, "counts", "State counts", "How many of each thing, never which", false, counts),
        section(lang, "trace", "Sync trace", "Where each device is in the shared history", false, trace),
    ]
}

/// The report as plain text: what the preview shows and what Save to file writes.
pub fn text(bundle: &ReportBundle) -> String {
    let mut out = format!("Moth report\nAbout: {}\n", about_title(Lang::English, &bundle.kind));
    for sec in sections(Lang::English, bundle) {
        out.push_str(&format!("\n== {} ==\n", sec.title));
        for line in sec.lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

pub fn preview(lang: Lang, bundle: &ReportBundle) -> ReportPreview {
    ReportPreview {
        title: tr(lang, "Send a report"),
        intro: tr(lang, "Below is exactly what gets sent. It has no game titles, ids, file paths, email addresses, tokens or keys. Open any section to read it."),
        about: tr_with(lang, "About: {}", &[&about_title(lang, &bundle.kind)]),
        note_label: tr(lang, "Note (optional)"),
        note_placeholder: tr(lang, "What were you doing?"),
        send_cta: tr(lang, "Send"),
        save_cta: tr(lang, "Save to file"),
        github_cta: tr(lang, "Open a GitHub issue"),
        github_short: tr(lang, "GitHub issue"),
        github_note: tr(lang, "Open a GitHub issue copies a summary without the log lines."),
        close_cta: tr(lang, "Close"),
        kind: bundle.kind.clone(),
        summary: bundle.summary.clone(),
        sections: sections(lang, bundle),
        text: text(bundle),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CrashOffer {
    pub title: String,
    pub not_now: String,
    pub never_label: String,
}

pub fn crash_offer(lang: Lang) -> CrashOffer {
    CrashOffer { title: tr(lang, "Moth closed unexpectedly"), not_now: tr(lang, "Not now"), never_label: tr(lang, "Don't offer this again") }
}

pub fn file_name(day: &str) -> String {
    format!("moth-report-{day}.txt")
}

pub fn row_id(entry: &SentReport) -> String {
    format!("{}|{}", entry.sent_at, entry.fingerprint)
}

pub fn date_text(rfc3339: &str, offset_minutes: i32) -> String {
    let (Some(at), Some(zone)) = (try_parse_dt(rfc3339), FixedOffset::east_opt(offset_minutes.clamp(-14 * 60, 14 * 60) * 60)) else { return rfc3339.to_string() };
    at.with_timezone(&zone).format("%-d %b, %H:%M").to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SentRow {
    pub id: String,
    pub date: String,
    pub title: String,
    pub summary: String,
    pub automatic_chip: Option<String>,
    pub report_id: Option<String>,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number | null"))]
    pub issue_number: Option<u64>,
    pub can_open: bool,
}

pub fn sent_row(lang: Lang, entry: &SentReport, offset_minutes: i32) -> SentRow {
    SentRow {
        id: row_id(entry),
        date: date_text(&entry.sent_at, offset_minutes),
        title: about_title(lang, &entry.kind),
        summary: entry.summary.clone(),
        automatic_chip: entry.automatic.then(|| tr(lang, "Sent automatically")),
        report_id: entry.report_id.clone().filter(|id| !id.trim().is_empty()),
        issue_number: entry.issue_number,
        can_open: entry.copy.is_some(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ConfirmLine {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AutoReportsView {
    pub enabled: bool,
    pub confirmed: bool,
    pub heading: String,
    pub blurb: String,
    pub switch_label: String,
    pub switch_hint: String,
    pub confirm_title: String,
    pub confirm_lines: Vec<ConfirmLine>,
    pub confirm_cta: String,
    pub cancel_cta: String,
    pub history_label: String,
    pub history_empty: String,
    pub clear_cta: String,
    pub history: Vec<SentRow>,
}

pub fn auto_reports_view(lang: Lang, enabled: bool, confirmed: bool, history: &[SentReport], offset_minutes: i32) -> AutoReportsView {
    let line = |label: &str, text: &str| ConfirmLine { label: tr(lang, label), text: tr(lang, text) };
    AutoReportsView {
        enabled,
        confirmed,
        heading: tr(lang, "Problem reports"),
        blurb: tr(lang, "Reports help find what went wrong. You can read every one before or after it goes."),
        switch_label: tr(lang, "Send problem reports automatically"),
        switch_hint: tr(lang, "Crashes, repairs and sync problems, at most once a day per problem."),
        confirm_title: tr(lang, "Send problem reports automatically?"),
        confirm_lines: vec![
            line("What is sent", "Crashes, repair events and sync problems. At most once per problem per day."),
            line("What is never sent", "Game titles, ids, file paths, names, email addresses, tokens or keys."),
            line("How to see it", "Every report appears under Sent reports. Open one to see exactly what went."),
            line("How to turn it off", "Switch it off here any time. It only applies to this device."),
        ],
        confirm_cta: tr(lang, "Turn on"),
        cancel_cta: tr(lang, "Not now"),
        history_label: tr(lang, "Sent reports"),
        history_empty: tr(lang, "Nothing sent yet."),
        clear_cta: tr(lang, "Clear history"),
        history: history.iter().rev().take(MAX_HISTORY).map(|e| sent_row(lang, e, offset_minutes)).collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SentPreview {
    pub title: String,
    pub line: String,
    pub note: String,
    pub preview: ReportPreview,
}

pub fn sent_preview(lang: Lang, entry: &SentReport, bundle: &ReportBundle, offset_minutes: i32) -> SentPreview {
    let row = sent_row(lang, entry, offset_minutes);
    let mut parts = vec![row.date, row.title];
    parts.extend(row.automatic_chip);
    parts.extend(row.report_id);
    SentPreview { title: tr(lang, "Sent report"), line: parts.join(" · "), note: tr(lang, "This is exactly what was sent."), preview: preview(lang, bundle) }
}

#[cfg(test)]
#[path = "report_preview_tests.rs"]
mod tests;
