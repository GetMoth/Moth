//! Problem reports (Phase 12e-2): what Moth records about problems on this computer, the scrubbing
//! that runs before anything is shown or saved, and the GitHub issue a report opens. Plain data in,
//! plain data out; the caller owns the files under `logs/`, the clock and the browser.
//!
//! Nothing here sends anything. A report is a pre-filled GitHub issue form the person reads and
//! submits, or a file they save; 

use serde::{Deserialize, Serialize};

use crate::error_catalog::CatalogKind;

/// Where "Report a bug" and "Request a feature" open issues. Private until the repo is open-sourced,
/// so outsiders can save the report as a file instead.
pub const ISSUES_REPO: &str = "GetMoth/Moth";
pub const BUG_TEMPLATE: &str = "bug_report.yml";
pub const FEATURE_TEMPLATE: &str = "feature_request.yml";
/// GitHub refuses very long addresses; the diagnostics are cut to keep the link under this.
pub const MAX_URL: usize = 7500;
/// Problems kept, by signature; the oldest go first.
pub const MAX_RECORDS: usize = 50;
const MAX_MESSAGE: usize = 500;
const MAX_DETAIL: usize = 4000;
/// Days of screen usage and health snapshots kept.
pub const KEEP_DAYS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// A Rust panic on any thread.
    Panic,
    /// The previous run ended without closing, in the same computer session.
    UncleanExit,
    /// A window error, an unhandled promise rejection or a screen that failed to draw.
    Frontend,
    /// The session watcher stopped and was restarted.
    Watcher,
    /// A store sync failed.
    Sync,
}

impl ProblemKind {
    pub fn label(self) -> &'static str {
        match self {
            ProblemKind::Panic => "crash",
            ProblemKind::UncleanExit => "didn't close",
            ProblemKind::Frontend => "screen error",
            ProblemKind::Watcher => "recording stopped",
            ProblemKind::Sync => "sync failed",
        }
    }
}

/// One problem, grouped by signature: the same error a hundred times is one record with a count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemRecord {
    pub kind: ProblemKind,
    pub message: String,
    /// Where it happened: a code location, a stack, the store.
    pub detail: Option<String>,
    pub first_at: String,
    pub last_at: String,
    pub count: u32,
    /// The Moth version that last saw it.
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<CatalogKind>,
    /// When the cause went away; the Help list shows "Fixed" for a moment, then drops the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_at: Option<String>,
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

/// What makes two problems the same: the kind and the first line with numbers blanked, so
/// "line 120" and "line 121", or "3 of 72" and "4 of 72", group together.
pub fn signature(kind: ProblemKind, message: &str) -> String {
    let first = message.lines().next().unwrap_or("").trim();
    let blanked: String = first.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
    format!("{kind:?}:{}", cut(&blanked, 160))
}

/// Adds one occurrence. Returns true when it is a new kind of problem.
pub fn add(list: &mut Vec<ProblemRecord>, kind: ProblemKind, message: &str, detail: Option<&str>, version: &str, now: &str) -> bool {
    add_with(list, kind, None, message, detail, version, now)
}

/// `add` for a problem the error catalog knows; the catalog kind rides along with the record.
pub fn add_catalog(list: &mut Vec<ProblemRecord>, kind: ProblemKind, catalog: CatalogKind, detail: Option<&str>, version: &str, now: &str) -> bool {
    add_with(list, kind, Some(catalog), &catalog.entry().title, detail, version, now)
}

fn add_with(list: &mut Vec<ProblemRecord>, kind: ProblemKind, catalog: Option<CatalogKind>, message: &str, detail: Option<&str>, version: &str, now: &str) -> bool {
    let message = cut(message.trim(), MAX_MESSAGE);
    let detail = detail.map(|d| cut(d.trim(), MAX_DETAIL)).filter(|d| !d.is_empty());
    let sig = signature(kind, &message);
    if let Some(found) = list.iter_mut().find(|r| signature(r.kind, &r.message) == sig) {
        found.count = found.count.saturating_add(1);
        found.last_at = now.to_string();
        found.version = version.to_string();
        found.catalog = found.catalog.or(catalog);
        found.fixed_at = None;
        if detail.is_some() {
            found.detail = detail;
        }
        return false;
    }
    list.push(ProblemRecord { kind, message, detail, first_at: now.to_string(), last_at: now.to_string(), count: 1, version: version.to_string(), catalog, fixed_at: None });
    if list.len() > MAX_RECORDS {
        list.sort_by(|a, b| b.last_at.cmp(&a.last_at));
        list.truncate(MAX_RECORDS);
    }
    true
}

/// Marks the open problems of one catalog kind as fixed at `now`; true when any changed. `detail_starts`
/// narrows it to the problems whose detail begins that way (a store's id), so one store working again
/// does not clear another's.
pub fn mark_fixed(list: &mut [ProblemRecord], catalog: CatalogKind, detail_starts: Option<&str>, now: &str) -> bool {
    let mut changed = false;
    let matches = |r: &ProblemRecord| detail_starts.is_none_or(|p| r.detail.as_deref().is_some_and(|d| d.to_lowercase().starts_with(p)));
    for record in list.iter_mut().filter(|r| r.catalog == Some(catalog) && r.fixed_at.is_none() && matches(r)) {
        record.fixed_at = Some(now.to_string());
        changed = true;
    }
    changed
}

/// Problems seen on or after `since` (RFC 3339 strings compare in time order when both are UTC).
pub fn since<'a>(list: &'a [ProblemRecord], since: &str) -> Vec<&'a ProblemRecord> {
    let mut out: Vec<&ProblemRecord> = list.iter().filter(|r| r.last_at.as_str() >= since).collect();
    out.sort_by(|a, b| b.last_at.cmp(&a.last_at));
    out
}

// ---------------------------------------------------------------------------------------------
// Scrubbing
// ---------------------------------------------------------------------------------------------

/// What to take out of any text before it is shown, saved or sent.
#[derive(Debug, Clone, Default)]
pub struct ScrubContext {
    /// The home folder (`/home/alex`, `C:\Users\alex`).
    pub home: Option<String>,
    /// The account name.
    pub user: Option<String>,
    /// Game names in the library.
    pub names: Vec<String>,
    /// App ids in the library (bare Steam numbers and `gog:`/`epic:`/`local:` ids).
    pub ids: Vec<String>,
    /// Profile and store account names.
    pub accounts: Vec<String>,
}

const STORE_PREFIXES: [&str; 6] = ["gog:", "epic:", "local:", "itch:", "xbox:", "steam:"];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=' | '.')
}

/// Replaces every case-insensitive occurrence of `needle` with `with`.
fn replace_ci(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let needle_low: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut copied = 0;
    while i < text.len() {
        match crate::process_match::ci_prefix_len(&text[i..], &needle_low).filter(|len| *len > 0) {
            Some(len) => {
                out.push_str(&text[copied..i]);
                out.push_str(with);
                i += len;
                copied = i;
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// A whole-word replacement for ids, so `4000` does not eat part of `40001`.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(word) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + word.len()..].chars().next();
        let bounded = before.is_none_or(|c| !c.is_ascii_alphanumeric()) && after.is_none_or(|c| !c.is_ascii_alphanumeric());
        out.push_str(&rest[..pos]);
        out.push_str(if bounded { with } else { word });
        rest = &rest[pos + word.len()..];
    }
    out.push_str(rest);
    out
}

/// A pairing code as shown (`K7QM-2XDF`): two groups of four capitals or digits with at least one digit.
fn is_pairing_code(text: &str) -> bool {
    let Some((a, b)) = text.split_once('-') else { return false };
    let group = |g: &str| g.len() == 4 && g.chars().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    group(a) && group(b) && text.chars().any(|c| c.is_ascii_digit())
}

fn scrub_word(word: &str) -> Option<String> {
    let trimmed = word.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '"' | '\'' | '`' | '<' | '>'));
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let cut_at = trimmed.find(['?', '#']).unwrap_or(trimmed.len());
        if cut_at < trimmed.len() {
            return Some(word.replace(trimmed, &format!("{}?…", &trimmed[..cut_at])));
        }
        return None;
    }
    if let Some(at) = trimmed.find('@') {
        if at > 0 && trimmed[at + 1..].contains('.') && !trimmed.contains('/') {
            return Some(word.replace(trimmed, "<email>"));
        }
    }
    if lower.starts_with("moth-pair:") || is_pairing_code(trimmed) {
        return Some(word.replace(trimmed, "<pairing code>"));
    }
    if STORE_PREFIXES.iter().any(|p| lower.starts_with(p)) && trimmed.len() > 5 {
        return Some(word.replace(trimmed, "<game id>"));
    }
    if trimmed.len() == 17 && trimmed.starts_with("7656119") && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(word.replace(trimmed, "<steam id>"));
    }
    let tokenish = trimmed.chars().all(is_token_char) && trimmed.chars().filter(|c| c.is_ascii_alphanumeric()).count() >= 32;
    if tokenish && trimmed.chars().any(|c| c.is_ascii_digit()) && trimmed.chars().any(|c| c.is_ascii_alphabetic()) && !trimmed.contains("::") {
        return Some(word.replace(trimmed, "<token>"));
    }
    None
}

/// Paths outside Moth's own folders can name games (`/mnt/games/Hades/Hades.exe`), so only the
/// app's own places under the home folder keep their shape.
fn scrub_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let words: Vec<String> = line
            .split(' ')
            .map(|w| {
                let core = w.trim_matches(|c: char| matches!(c, '(' | ')' | '"' | '\'' | '`' | ',' | ':' | ';'));
                let unix = core.starts_with('/') && core.matches('/').count() >= 2;
                let windows = core.len() > 3 && core.as_bytes()[1] == b':' && (core.as_bytes()[2] == b'\\' || core.as_bytes()[2] == b'/') && core.as_bytes()[0].is_ascii_alphabetic();
                if core.starts_with("~/") || core.starts_with("~\\") {
                    let rest = &core[2..];
                    if !rest.starts_with('.') && !rest.starts_with("AppData") {
                        return w.replace(core, "~/<path>");
                    }
                    return w.to_string();
                }
                if (unix || windows) && !core.starts_with("/nix/store") && !core.starts_with("/proc/") && !core.starts_with("/usr/") {
                    return w.replace(core, "<path>");
                }
                w.to_string()
            })
            .collect();
        out.push_str(&words.join(" "));
    }
    out
}

/// Takes the home folder, account name, game names, app ids, store account ids, e-mail addresses,
/// tokens and URL query strings out of `text`.
pub fn scrub(text: &str, ctx: &ScrubContext) -> String {
    let mut s = text.to_string();
    if let Some(home) = ctx.home.as_deref().filter(|h| h.len() > 1) {
        s = s.replace(home, "~");
        s = s.replace(&home.replace('\\', "/"), "~");
    }
    // Whole words first (addresses, tokens, account ids), so a name inside them cannot split them.
    s = s.split('\n').map(|line| line.split(' ').map(|w| scrub_word(w).unwrap_or_else(|| w.to_string())).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
    let mut names: Vec<&String> = ctx.names.iter().filter(|n| n.trim().chars().count() >= 3).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for name in names {
        s = replace_ci(&s, name.trim(), "<game>");
    }
    for id in &ctx.ids {
        let bare = id.chars().all(|c| c.is_ascii_digit());
        if bare && id.len() >= 4 {
            s = replace_word(&s, id, "<game id>");
        } else if !bare && id.len() > 4 {
            s = s.replace(id.as_str(), "<game id>");
        }
    }
    for account in ctx.accounts.iter().filter(|a| a.trim().chars().count() >= 3) {
        s = replace_ci(&s, account.trim(), "<account>");
    }
    if let Some(user) = ctx.user.as_deref().filter(|u| u.chars().count() >= 3) {
        s = replace_ci(&s, user, "<user>");
    }
    scrub_paths(&s)
}

// ---------------------------------------------------------------------------------------------
// Crashes: the run marker
// ---------------------------------------------------------------------------------------------

/// Written at start, removed on a clean exit. Left behind, it means the run did not close.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunMarker {
    pub started_at: String,
    pub version: String,
    /// When the computer booted, in Unix seconds, as the run saw it.
    pub boot_time: u64,
    /// The last minute the run was still going, so a run that vanished says when it stopped.
    #[serde(default)]
    pub last_alive: Option<String>,
}

/// What the next launch says about a run that did not close.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrashNote {
    pub started_at: String,
    /// The last crash (panic) message in that run, when there was one.
    pub panic: Option<String>,
    /// The last heartbeat the run left; none for a run older than the heartbeat.
    #[serde(default)]
    pub last_alive: Option<String>,
}

/// Boot times read a second or two apart for the same boot.
const SAME_BOOT_SLACK_SECS: u64 = 120;

/// A marker left behind by a run in this same computer session is a crash; one left by a run
/// before a restart or power cut means Moth stopped with the computer, which is not a problem.
pub fn left_behind(marker: &RunMarker, boot_time_now: u64, problems: &[ProblemRecord]) -> Option<CrashNote> {
    if marker.boot_time.abs_diff(boot_time_now) > SAME_BOOT_SLACK_SECS {
        return None;
    }
    let panic = problems.iter().filter(|p| p.kind == ProblemKind::Panic && p.last_at >= marker.started_at).max_by(|a, b| a.last_at.cmp(&b.last_at)).map(|p| p.message.clone());
    Some(CrashNote { started_at: marker.started_at.clone(), panic, last_alive: marker.last_alive.clone() })
}

// ---------------------------------------------------------------------------------------------
// Health and screen usage
// ---------------------------------------------------------------------------------------------

/// The state of this install, written at start and once a day; the last `KEEP_DAYS` are kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HealthSnapshot {
    /// `YYYY-MM-DD`
    pub day: String,
    pub version: String,
    pub build: String,
    pub os: String,
    /// `wayland`, `x11`, `windows`, `macos`.
    pub session: String,
    pub desktop: String,
    pub webview: String,
    pub detect_games: bool,
    /// "on (xprop)" or "off (why)".
    pub focus: String,
    /// The idle backend, or why there is none.
    pub idle: String,
    /// `running`, `failed`, `starting`, `stopped`, with restarts.
    pub watcher: String,
    /// Store ids connected.
    pub stores: Vec<String>,
    pub games: u32,
    pub sessions: u32,
    pub screen: String,
    pub text_scale: String,
    pub effects: String,
    pub reduce_motion: bool,
    #[serde(default)]
    pub button_prompts: String,
}

fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn issue_base(template: &str, title: &str) -> String {
    format!("https://github.com/{ISSUES_REPO}/issues/new?template={}&title={}", encode(template), encode(title))
}

/// A pre-filled bug form. The second value is true when the diagnostics were cut to fit.
pub fn bug_url(title: &str, what_happened: &str, diagnostics: Option<&str>, health: &HealthSnapshot) -> (String, bool) {
    let mut url = issue_base(BUG_TEMPLATE, title);
    for (field, value) in [("what-happened", what_happened.trim()), ("version", &format!("{} ({})", health.version, health.build)), ("os", &format!("{} · {}", health.os, health.session))] {
        if !value.is_empty() {
            url.push_str(&format!("&{field}={}", encode(value)));
        }
    }
    let Some(diag) = diagnostics else { return (url, false) };
    let room = MAX_URL.saturating_sub(url.len() + "&diagnostics=".len());
    let full = encode(diag);
    if full.len() <= room {
        url.push_str(&format!("&diagnostics={full}"));
        return (url, false);
    }
    let note = "\n… cut to fit the link; the saved report file has all of it.";
    let mut lines: Vec<&str> = diag.lines().collect();
    while !lines.is_empty() && encode(&format!("{}{note}", lines.join("\n"))).len() > room {
        lines.pop();
    }
    url.push_str(&format!("&diagnostics={}", encode(&format!("{}{note}", lines.join("\n")))));
    (url, true)
}

pub fn feature_url(health: &HealthSnapshot) -> String {
    format!("{}&version={}", issue_base(FEATURE_TEMPLATE, ""), encode(&format!("{} ({})", health.version, health.build)))
}

// ---------------------------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------------------------

/// The toast after the issue opened in the browser.
pub fn opened_toast(truncated: bool) -> String {
    if truncated {
        "Opened on GitHub. The diagnostics were too long for the link, so save the report as a file and attach it.".to_string()
    } else {
        "Opened on GitHub. Submit it there when it reads right.".to_string()
    }
}

pub fn saved_toast(path: &str) -> String {
    format!("Report saved to {path}.")
}

#[cfg(test)]
#[path = "problem_report_tests.rs"]
mod tests;
