//! The pure parts of the developer log (A78): the line prefix, `k=v` fields, ids, the test label, the
//! sync-trace filter and the Testing view's wording. See src-tauri/README.md "Developer log".

use chrono::DateTime;
use serde::Serialize;

use crate::problem_report::{scrub, ScrubContext};

pub const LABEL_MAX_CHARS: usize = 40;
pub const NOTE_MAX_CHARS: usize = 200;

/// Modules whose log lines belong to the sync trace, matched on a whole path segment of the line's target.
const SYNC_MODULES: [&str; 8] = ["device_sync", "lan_sync", "drive_sync", "set_events", "session_events", "console_events", "needs_repair", "prefs_rows"];

/// What every line carries besides its own message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineContext {
    pub dev: Option<String>,
    pub run: String,
    pub op: Option<String>,
    pub test: Option<String>,
}

/// The first eight characters of an id: enough to tell devices apart, short enough to read.
pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

/// A value in a `k=v` field: bare when it is a plain word, quoted when it holds a space, `=` or a quote.
pub fn value(v: &str) -> String {
    let plain = !v.is_empty() && v.chars().all(|c| !c.is_whitespace() && c != '"' && c != '=');
    if plain {
        v.to_string()
    } else {
        format!("\"{}\"", v.replace('"', "'").replace(['\n', '\r'], " "))
    }
}

/// `a=1 b="two words"`.
pub fn fields(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={}", value(v))).collect::<Vec<_>>().join(" ")
}

/// One line the Android side wrote: either returned with a plugin call (`LEVEL|area|message`) or kept in
/// `android-pending.log` while Rust was not running (`epoch_ms|LEVEL|area|message`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidLine {
    pub at_ms: Option<i64>,
    pub level: String,
    pub area: String,
    pub message: String,
}

const LEVELS: [&str; 4] = ["ERROR", "WARN", "INFO", "DEBUG"];

pub fn parse_android_line(raw: &str) -> Option<AndroidLine> {
    let raw = raw.trim_end();
    let (at_ms, rest) = match raw.split_once('|') {
        Some((head, rest)) if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit()) => (head.parse().ok(), rest),
        _ => (None, raw),
    };
    let mut parts = rest.splitn(3, '|');
    let level = parts.next()?.to_ascii_uppercase();
    let area = parts.next()?;
    let message = parts.next()?;
    let area_ok = !area.is_empty() && area.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (LEVELS.contains(&level.as_str()) && area_ok).then(|| AndroidLine { at_ms, level, area: area.to_string(), message: message.replace(['\n', '\r'], " ") })
}

/// The pending file written by a job that ran without Rust, ready to log. Lines that do not parse are skipped.
pub fn fold_pending(text: &str) -> Vec<AndroidLine> {
    text.lines().filter_map(parse_android_line).collect()
}

/// The message Rust logs for an Android line; a pending line keeps the time the job wrote it.
pub fn android_message(line: &AndroidLine) -> String {
    match line.at_ms {
        Some(ms) => format!("{} android_at={}", line.message, timestamp(ms)),
        None => line.message.clone(),
    }
}

/// A line the Android side appends to the pending file.
pub fn pending_line(at_ms: i64, level: &str, area: &str, message: &str) -> String {
    format!("{at_ms}|{level}|{area}|{}", message.replace(['\n', '\r'], " "))
}

/// A range of event numbers, `12..40`.
pub fn range(first: u64, last: u64) -> String {
    format!("{first}..{last}")
}

/// UTC with milliseconds, `2026-10-21T09:15:03.482Z`.
pub fn timestamp(epoch_ms: i64) -> String {
    DateTime::from_timestamp_millis(epoch_ms).map_or_else(|| "1970-01-01T00:00:00.000Z".to_string(), |t| t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// An id for one launch: six base-36 characters from the start time and process number.
pub fn run_id(start_ms: u64, pid: u32) -> String {
    let mut n = start_ms.wrapping_mul(6364136223846793005).wrapping_add(u64::from(pid)).rotate_left(17) % 36u64.pow(6);
    let mut out = [b'0'; 6];
    for slot in out.iter_mut().rev() {
        *slot = b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize];
        n /= 36;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The id of one operation: its kind and a counter, `sync7`.
pub fn op_id(kind: &str, n: u64) -> String {
    format!("{kind}{n}")
}

fn prefix(ctx: &LineContext) -> String {
    let mut pairs: Vec<(&str, &str)> = vec![];
    if let Some(dev) = &ctx.dev {
        pairs.push(("dev", dev));
    }
    pairs.push(("run", &ctx.run));
    if let Some(op) = &ctx.op {
        pairs.push(("op", op));
    }
    if let Some(test) = &ctx.test {
        pairs.push(("test", test));
    }
    fields(&pairs)
}

/// One log line: `time LEVEL [target] dev=.. run=.. op=.. test=.. message`. Only the message is
/// scrubbed (home folder, tokens, e-mail addresses, URL query strings); the prefix is ours.
pub fn format_line(now: &str, level: &str, target: &str, ctx: &LineContext, message: &str, home: Option<&str>) -> String {
    let scrub_ctx = ScrubContext { home: home.map(str::to_string), ..Default::default() };
    format!("{now} {level} [{target}] {} {}", prefix(ctx), scrub(message, &scrub_ctx))
}

/// A test label as typed: trimmed, one line, no quotes, at most `LABEL_MAX_CHARS`. Empty clears it.
pub fn clean_label(raw: &str) -> Option<String> {
    let one_line: String = raw.chars().map(|c| if c.is_control() || c == '"' { ' ' } else { c }).collect();
    let label: String = one_line.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LABEL_MAX_CHARS).collect();
    (!label.is_empty()).then_some(label)
}

/// The message of a Mark line: `mark note="..."`.
pub fn mark_message(note: &str) -> String {
    let one_line: String = note.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let note: String = one_line.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NOTE_MAX_CHARS).collect();
    format!("mark note={}", value(&note))
}

/// The `[target]` of a line made by `format_line`.
pub fn target_of(line: &str) -> Option<&str> {
    let open = line.find(" [")? + 2;
    let close = line[open..].find(']')? + open;
    Some(&line[open..close])
}

/// True for a target whose module path has a sync module in it (`moth_lib::device_sync`).
pub fn is_sync_target(target: &str) -> bool {
    target.split("::").any(|segment| SYNC_MODULES.contains(&segment))
}

/// The lines that came from the sync modules, chosen by their target and not by what they say.
pub fn sync_trace(lines: &[String]) -> Vec<String> {
    lines.iter().filter(|l| target_of(l).is_some_and(is_sync_target)).cloned().collect()
}

/// Settings -> Help -> Testing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TestingView {
    pub developer: bool,
    pub label: Option<String>,
    pub title: String,
    pub switch_label: String,
    pub switch_sub: String,
    pub intro: String,
    pub label_title: String,
    pub label_hint: String,
    pub label_max: u32,
    pub set_cta: String,
    pub clear_cta: String,
    pub note_title: String,
    pub note_hint: String,
    pub mark_cta: String,
    pub export_label: String,
    pub export_sub: String,
    pub titles_label: String,
    pub titles_sub: String,
    pub export_cta: String,
}

pub fn testing_view(lang: crate::i18n::Lang, developer: bool, label: Option<&str>) -> TestingView {
    use crate::i18n::tr;
    TestingView {
        developer,
        label: label.map(str::to_string),
        title: tr(lang, "Testing"),
        switch_label: tr(lang, "Testing tools"),
        switch_sub: tr(lang, "Adds detail to this device's log and shows a test label and a Mark button."),
        intro: tr(lang, "Type the step you are on. Every line Moth writes to its log is stamped with it until you clear it."),
        label_title: tr(lang, "Current test"),
        label_hint: tr(lang, "For example W5"),
        label_max: LABEL_MAX_CHARS as u32,
        set_cta: tr(lang, "Set"),
        clear_cta: tr(lang, "Clear"),
        note_title: tr(lang, "Mark"),
        note_hint: tr(lang, "One line about what looks wrong"),
        mark_cta: tr(lang, "Mark"),
        export_label: tr(lang, "Developer export"),
        export_sub: tr(lang, "Saves one zip with the logs, the recent sessions, your Library and the last device test, for sending to the developer. It stays on this device until you send it yourself."),
        titles_label: tr(lang, "Include game titles"),
        titles_sub: tr(lang, "On by default so the developer can tell which game a line is about. Turn it off to replace titles and ids with placeholders."),
        export_cta: tr(lang, "Save export"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> LineContext {
        LineContext { dev: Some("1a2b3c4d".into()), run: "k3j9x0".into(), op: Some("sync7".into()), test: Some("W5".into()) }
    }

    #[test]
    fn a_line_carries_time_target_ids_and_label_before_the_message() {
        let line = format_line("2026-10-21T09:15:03.482Z", "INFO", "moth_lib::device_sync", &ctx(), "pass done peer=ab12cd34", None);
        assert_eq!(line, "2026-10-21T09:15:03.482Z INFO [moth_lib::device_sync] dev=1a2b3c4d run=k3j9x0 op=sync7 test=W5 pass done peer=ab12cd34");
    }

    #[test]
    fn missing_parts_are_left_out_and_a_label_with_spaces_is_quoted() {
        let plain = LineContext { run: "r".into(), ..Default::default() };
        assert_eq!(format_line("t", "WARN", "x", &plain, "m", None), "t WARN [x] run=r m");
        let spaced = LineContext { run: "r".into(), test: Some("step 4 b".into()), ..Default::default() };
        assert!(format_line("t", "WARN", "x", &spaced, "m", None).contains("test=\"step 4 b\""));
    }

    #[test]
    fn the_message_is_scrubbed_and_the_prefix_is_not() {
        let token = "abcDEF0123456789abcDEF0123456789abcDEF";
        let line = format_line("t", "WARN", "x", &ctx(), &format!("GET https://a.example/x?key=SECRET token {token} /home/ann/x"), Some("/home/ann"));
        assert!(!line.contains("SECRET") && !line.contains(token) && !line.contains("/home/ann"), "{line}");
        assert!(line.contains("dev=1a2b3c4d run=k3j9x0"));
    }

    #[test]
    fn fields_quote_only_what_needs_it() {
        assert_eq!(fields(&[("a", "1"), ("b", "two words"), ("c", ""), ("d", "x=y"), ("e", "say \"hi\"")]), "a=1 b=\"two words\" c=\"\" d=\"x=y\" e=\"say 'hi'\"");
        assert_eq!(range(12, 40), "12..40");
        assert_eq!(short_id("0123456789abcdef"), "01234567");
    }

    #[test]
    fn the_time_has_milliseconds_in_utc() {
        assert_eq!(timestamp(1_790_000_000_482), "2026-09-21T14:13:20.482Z");
        assert_eq!(timestamp(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn run_ids_are_six_characters_and_differ_between_launches() {
        let a = run_id(1_790_000_000_000, 100);
        assert_eq!(a.len(), 6);
        assert!(a.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()));
        assert_ne!(a, run_id(1_790_000_000_001, 100));
        assert_ne!(a, run_id(1_790_000_000_000, 101));
        assert_eq!(op_id("sync", 7), "sync7");
    }

    #[test]
    fn a_label_is_one_short_line_without_quotes_and_empty_clears_it() {
        assert_eq!(clean_label("  W5 \n  "), Some("W5".into()));
        assert_eq!(clean_label("a \"b\"\tc"), Some("a b c".into()));
        assert_eq!(clean_label("   "), None);
        assert_eq!(clean_label(&"x".repeat(100)).unwrap().chars().count(), LABEL_MAX_CHARS);
    }

    #[test]
    fn a_mark_is_one_quoted_line_with_a_cap() {
        assert_eq!(mark_message("looks \"wrong\"\nhere"), "mark note=\"looks 'wrong' here\"");
        assert!(mark_message(&"y".repeat(500)).chars().count() <= "mark note=\"\"".len() + NOTE_MAX_CHARS);
        assert_eq!(mark_message(""), "mark note=\"\"");
    }

    #[test]
    fn the_sync_trace_follows_the_target_and_not_the_words() {
        let ctx = ctx();
        let lines: Vec<String> = [
            ("moth_lib::device_sync", "pass done"),
            ("moth_lib::lan_sync", "listening"),
            ("moth_lib::watch", "this mentions sync in the text"),
            ("moth_lib::sync", "store sync finished"),
            ("moth_lib::set_events", "applied"),
        ]
        .iter()
        .map(|(t, m)| format_line("t", "INFO", t, &ctx, m, None))
        .collect();
        let kept = sync_trace(&lines);
        assert_eq!(kept.len(), 3);
        assert!(kept.iter().all(|l| !l.contains("[moth_lib::watch]") && !l.contains("[moth_lib::sync]")));
        assert_eq!(target_of(&lines[0]), Some("moth_lib::device_sync"));
        assert_eq!(target_of("no brackets here"), None);
        assert!(sync_trace(&["device sync: boom".to_string()]).is_empty());
    }

    #[test]
    fn the_testing_view_reflects_the_switch_and_label() {
        let v = testing_view(crate::i18n::Lang::English, true, Some("W5"));
        assert!(v.developer && v.label.as_deref() == Some("W5") && v.label_max == 40);
        assert!(!testing_view(crate::i18n::Lang::English, false, None).developer);
    }

    #[test]
    fn android_lines_parse_with_or_without_a_time_and_bad_ones_are_dropped() {
        let a = parse_android_line("info|usage|read=4 kept=2").unwrap();
        assert_eq!((a.at_ms, a.level.as_str(), a.area.as_str(), a.message.as_str()), (None, "INFO", "usage", "read=4 kept=2"));
        let b = parse_android_line("1700000000000|WARN|worker|skipped reason=no_access").unwrap();
        assert_eq!(b.at_ms, Some(1_700_000_000_000));
        assert!(android_message(&b).ends_with("android_at=2023-11-14T22:13:20.000Z"));
        assert!(parse_android_line("LOUD|usage|x").is_none() && parse_android_line("INFO|bad area|x").is_none() && parse_android_line("garbage").is_none());
        let folded = fold_pending(&format!("{}\nnot a line\n{}\n", pending_line(5, "INFO", "worker", "a|b"), pending_line(6, "DEBUG", "worker", "c")));
        assert_eq!(folded.iter().map(|l| l.message.as_str()).collect::<Vec<_>>(), ["a|b", "c"]);
    }
}
