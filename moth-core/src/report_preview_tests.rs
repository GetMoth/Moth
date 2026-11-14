use super::*;
use crate::error_catalog::CatalogKind;
use crate::problem_report::ScrubContext;
use crate::report_bundle::{build, remember, sent_entry, to_json, BundleInput, StateInput, Trigger};

fn input(trigger: Trigger) -> BundleInput {
    BundleInput {
        trigger,
        app_version: "0.9.2".into(),
        os: "linux".into(),
        log_lines: vec!["2026-10-20T10:00:00Z INFO [moth::watch] started".into(), "2026-10-20T10:00:01Z WARN [moth::sync] chunk failed".into()],
        state: StateInput {
            db_schema_version: Some(3),
            row_counts: [("games".to_string(), 120), ("sessions".to_string(), 900)].into(),
            sync_transports: vec!["folder".into(), "lan".into()],
            key_fingerprint: Some("00112233aabbccdd".into()),
            event_log_heads: vec![("device-aaa".into(), 40), ("device-bbb".into(), 12)],
            own_device: Some("device-aaa".into()),
            needs_repair: true,
            failing_migration_step: Some("history_move".into()),
        },
        sync_trace: vec!["2026-10-20T10:00:02Z WARN [moth::sync] trace line".into()],
        note: Some("first line\nsecond line".into()),
    }
}

fn bundle() -> ReportBundle {
    build(&input(Trigger::Catalog { kind: CatalogKind::SyncFolderMissing, step: None }), &ScrubContext::default())
}

fn leaves(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Number(n) => out.push(n.to_string()),
        serde_json::Value::Bool(b) => out.push(b.to_string()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| leaves(v, out)),
        serde_json::Value::Object(map) => {
            for (key, v) in map {
                if matches!(v, serde_json::Value::Number(_)) {
                    out.push(format!("{key}: {v}"));
                }
                leaves(v, out);
            }
        }
        serde_json::Value::Null => {}
    }
}

#[test]
fn the_preview_text_holds_every_value_of_the_payload() {
    let b = bundle();
    let text = text(&b);
    let mut all = vec![];
    leaves(&serde_json::from_str(&to_json(&b)).unwrap(), &mut all);
    assert!(all.len() > 20);
    for leaf in all {
        assert!(text.contains(&leaf), "{leaf:?} is sent but not shown:\n{text}");
    }
}

#[test]
fn the_four_sections_follow_frame_07_and_count_their_lines() {
    let secs = sections(Lang::English, &bundle());
    let heads: Vec<_> = secs.iter().map(|s| (s.title.as_str(), s.hint.as_str(), s.open)).collect();
    assert_eq!(
        heads,
        vec![
            ("Summary", "Version, platform and what this is about", true),
            ("Last log lines", "What Moth was doing just before", true),
            ("State counts", "How many of each thing, never which", false),
            ("Sync trace", "Where each device is in the shared history", false),
        ]
    );
    assert_eq!(secs[1].count, "2 lines");
    assert_eq!(count_of(Lang::English, &["a".to_string()]), "1 line");
    assert!(secs[3].lines.iter().any(|l| l == "this_device: 40") && secs[3].lines.iter().any(|l| l == "other_device_1: 12"));
    assert!(!text(&bundle()).contains("device-aaa"));
}

#[test]
fn the_preview_wording_and_buttons_follow_the_handoff() {
    let p = preview(Lang::English, &bundle());
    assert_eq!(p.about, "About: Sync folder not found");
    assert!(p.intro.starts_with("Below is exactly what gets sent."));
    assert_eq!((p.note_label.as_str(), p.note_placeholder.as_str()), ("Note (optional)", "What were you doing?"));
    assert_eq!((p.send_cta.as_str(), p.save_cta.as_str(), p.github_cta.as_str()), ("Send", "Save to file", "Open a GitHub issue"));
    assert_eq!(p.github_note, "Open a GitHub issue copies a summary without the log lines.");
    assert_eq!(file_name("2026-10-22"), "moth-report-2026-10-22.txt");
}

#[test]
fn the_about_line_names_a_crash_a_catalog_kind_and_a_manual_report() {
    let about = |t| preview(Lang::English, &build(&input(t), &ScrubContext::default())).about;
    assert_eq!(about(Trigger::Crash { panic: None }), "About: Moth closed unexpectedly");
    assert_eq!(about(Trigger::Manual), "About: Something you noticed");
    assert_eq!(about(Trigger::Catalog { kind: CatalogKind::DiskFull, step: None }), "About: Your disk is full");
}

#[test]
fn a_sent_row_has_a_local_date_a_title_and_a_chip_only_when_automatic() {
    let b = bundle();
    let auto = sent_entry(&b, "2026-10-21T20:14:00Z", true, Some("9c04ae".into()), None);
    let manual = sent_entry(&b, "2026-10-21T20:14:00Z", false, None, None);
    let row = sent_row(Lang::English, &auto, 120);
    assert_eq!((row.date.as_str(), row.title.as_str(), row.automatic_chip.as_deref(), row.report_id.as_deref()), ("21 Oct, 22:14", "Sync folder not found", Some("Sent automatically"), Some("9c04ae")));
    assert!(row.can_open);
    let plain = sent_row(Lang::English, &manual, -90);
    assert_eq!((plain.automatic_chip, plain.report_id, plain.date.as_str()), (None, None, "21 Oct, 18:44"));
    let mut old = manual.clone();
    old.copy = None;
    assert!(!sent_row(Lang::English, &old, 0).can_open);
    assert_eq!(date_text("not a date", 0), "not a date");
}

#[test]
fn the_history_view_is_newest_first_and_capped_at_twenty() {
    let b = bundle();
    let mut history = vec![];
    for n in 0..30 {
        remember(&mut history, sent_entry(&b, &format!("2026-10-{:02}T08:00:00Z", n + 1), false, None, None));
    }
    let v = auto_reports_view(Lang::English, true, true, &history, 0);
    assert_eq!(v.history.len(), 20);
    assert_eq!(v.history[0].date, "30 Oct, 08:00");
    assert_eq!(v.history[19].date, "11 Oct, 08:00");
    assert_eq!(auto_reports_view(Lang::English, false, false, &[], 0).history_empty, "Nothing sent yet.");
}

#[test]
fn the_confirmation_has_the_four_lines_of_frame_07() {
    let v = auto_reports_view(Lang::English, false, false, &[], 0);
    let labels: Vec<_> = v.confirm_lines.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(labels, vec!["What is sent", "What is never sent", "How to see it", "How to turn it off"]);
    assert_eq!((v.cancel_cta.as_str(), v.confirm_cta.as_str(), v.confirm_title.as_str()), ("Not now", "Turn on", "Send problem reports automatically?"));
    assert_eq!(v.switch_hint, "Crashes, repairs and sync problems, at most once a day per problem.");
}

#[test]
fn a_sent_preview_describes_the_row_and_shows_the_stored_payload() {
    let b = bundle();
    let entry = sent_entry(&b, "2026-10-21T20:14:00Z", true, Some("9c04ae".into()), None);
    let p = sent_preview(Lang::English, &entry, &b, 120);
    assert_eq!(p.title, "Sent report");
    assert_eq!(p.line, "21 Oct, 22:14 · Sync folder not found · Sent automatically · 9c04ae");
    assert_eq!(p.note, "This is exactly what was sent.");
    assert_eq!(p.preview.text, text(&b));
}

#[test]
fn the_crash_offer_keeps_not_now_and_never() {
    let o = crash_offer(Lang::English);
    assert_eq!((o.title.as_str(), o.not_now.as_str(), o.never_label.as_str()), ("Moth closed unexpectedly", "Not now", "Don't offer this again"));
}
