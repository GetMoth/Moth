use super::*;

const TOKEN: &str = "abcDEF0123456789abcDEF0123456789abcDEF";
const KEY_CODE: &str = "0a1b2c3d-4e5f6071-8293a4b5-c6d7e8f9-0a1b2c3d-4e5f6071-8293a4b5-c6d7e8f9";

fn ctx() -> ScrubContext {
    ScrubContext {
        home: Some("/home/ann".into()),
        user: Some("annpc".into()),
        names: vec!["Hades II".into(), "Hollow Knight".into()],
        ids: vec!["1145350".into(), "gog:1207664663".into()],
        accounts: vec!["AnnSteamName".into()],
    }
}

fn dirty_lines() -> Vec<String> {
    vec![
        "2026-10-20T10:00:00Z INFO [moth::watch] started Hades II from /mnt/games/Hades/Hades.exe".into(),
        format!("2026-10-20T10:00:01Z WARN [moth::sync] token {TOKEN} for ann@example.com failed"),
        format!("2026-10-20T10:00:02Z WARN [moth::sync] adopted code {KEY_CODE}"),
        "2026-10-20T10:00:03Z ERROR [moth::fetch] GET https://api.steampowered.com/x?key=STEAMSECRET&steamid=76561198000000000 for 1145350 gog:1207664663".into(),
        "2026-10-20T10:00:04Z INFO [moth::x] opened /home/ann/.local/share/moth/moth.sqlite3 as annpc, account AnnSteamName".into(),
        "C:\\Users\\ann\\Games\\Hollow Knight\\hk.exe exited".into(),
    ]
}

fn input(trigger: Trigger) -> BundleInput {
    BundleInput {
        trigger,
        app_version: "0.9.2".into(),
        os: "linux".into(),
        log_lines: dirty_lines(),
        state: StateInput {
            db_schema_version: Some(3),
            row_counts: BTreeMap::from([("games".to_string(), 120), ("sessions".to_string(), 900), ("Hades II".to_string(), 1), ("ann@example.com".to_string(), 1)]),
            sync_transports: vec!["folder".into(), "lan".into(), "/home/ann/Sync".into()],
            key_fingerprint: Some("00112233aabbccdd".into()),
            event_log_heads: vec![("device-aaa".into(), 40), ("device-bbb".into(), 12)],
            own_device: Some("device-aaa".into()),
            needs_repair: true,
            failing_migration_step: Some("the session history move".into()),
        },
        sync_trace: dirty_lines(),
        note: Some("I was playing Hades II, mail me at ann@example.com, my code is 0a1b2c3d-4e5f6071-8293a4b5-c6d7e8f9-0a1b2c3d-4e5f6071-8293a4b5-c6d7e8f9".into()),
    }
}

fn assert_clean(json: &str) {
    for bad in [
        "Hades", "Hollow", "1145350", "1207664663", "/mnt/games", "/home/ann", "C:\\Users", "ann@example.com", "example.com", TOKEN, KEY_CODE, "0a1b2c3d-4e5f", "STEAMSECRET", "76561198000000000", "annpc", "AnnSteamName", "device-aaa", "device-bbb", "Sync\"",
    ] {
        assert!(!json.contains(bad), "{bad:?} leaked into:\n{json}");
    }
}

#[test]
fn nothing_planted_survives_in_any_part_of_a_bundle() {
    let triggers = [
        Trigger::Catalog { kind: CatalogKind::UnreadableChunk, step: Some("Hades II at /home/ann".into()) },
        Trigger::Crash { panic: Some("index out of range in Hades II at /mnt/games/Hades/x for ann@example.com".into()) },
        Trigger::Problem { kind: ProblemKind::Sync, message: format!("Hollow Knight sync failed {TOKEN} /home/ann/x") },
        Trigger::Manual,
    ];
    for t in triggers {
        let bundle = build(&input(t), &ctx());
        assert_clean(&to_json(&bundle));
        let stored = sent_entry(&bundle, "2026-10-20T08:00:00Z", true, None, None);
        assert_clean(stored.copy.as_deref().unwrap());
        assert_clean(&crate::report_preview::text(&bundle));
        assert_clean(&serde_json::to_string(&stored).unwrap());
    }
}

#[test]
fn the_shape_matches_what_the_worker_checks() {
    let bundle = build(&input(Trigger::Catalog { kind: CatalogKind::SyncPausedForRepair, step: Some("the session history move".into()) }), &ctx());
    let v: serde_json::Value = serde_json::from_str(&to_json(&bundle)).unwrap();
    assert_eq!(v["schema_version"], 1);
    let is_token = |s: &str| (1..=64).contains(&s.len()) && s.chars().next().unwrap().is_ascii_alphanumeric() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '+' | '-'));
    for field in ["kind", "app_version", "os", "step"] {
        assert!(is_token(v[field].as_str().unwrap()), "{field}: {}", v[field]);
    }
    assert_eq!(v["kind"], "sync_paused_for_repair");
    assert_eq!(v["step"], "the_session_history_move");
    let summary = v["summary"].as_str().unwrap();
    assert!((1..=500).contains(&summary.chars().count()));
    assert!(summary.starts_with("Sync is paused. "));
    assert!(to_json(&bundle).len() <= MAX_BYTES);
}

#[test]
fn tokens_are_cleaned_and_never_empty() {
    assert_eq!(token("  ../weird step!", "x"), "weird_step_");
    assert_eq!(token("", "fallback"), "fallback");
    assert_eq!(token("___", "fallback"), "fallback");
    assert_eq!(token(&"a".repeat(100), "x").len(), 64);
}

#[test]
fn the_state_snapshot_keeps_counts_and_names_devices_without_their_ids() {
    let s = build(&input(Trigger::Manual), &ctx()).state;
    assert_eq!(s.db_schema_version, Some(3));
    assert_eq!(s.row_counts, BTreeMap::from([("games".to_string(), 120), ("sessions".to_string(), 900)]));
    assert_eq!(s.sync_transports, vec!["folder".to_string(), "lan".to_string()]);
    assert_eq!(s.key_fingerprint.as_deref(), Some("00112233aabbccdd"));
    assert_eq!(s.event_log_heads, BTreeMap::from([("this_device".to_string(), 40), ("other_device_1".to_string(), 12)]));
    assert!(s.needs_repair);
    assert_eq!(s.failing_migration_step.as_deref(), Some("the_session_history_move"));
}

#[test]
fn something_that_is_not_a_fingerprint_is_dropped() {
    let mut i = input(Trigger::Manual);
    i.state.key_fingerprint = Some(KEY_CODE.into());
    assert_eq!(build(&i, &ctx()).state.key_fingerprint, None);
}

#[test]
fn the_log_tail_is_the_last_lines_and_each_is_cut() {
    let mut i = input(Trigger::Manual);
    i.log_lines = (0..500).map(|n| format!("line {n} {}", "x".repeat(900))).collect();
    let b = build(&i, &ctx());
    assert_eq!(b.log_tail.len(), MAX_LOG_LINES);
    assert!(b.log_tail[0].starts_with("line 300 "));
    assert!(b.log_tail.iter().all(|l| l.chars().count() <= MAX_LINE_CHARS));
    assert!(to_json(&b).len() <= MAX_BYTES);
}

#[test]
fn a_huge_input_is_trimmed_to_fit_the_size_limit_and_keeps_the_newest_lines() {
    let mut i = input(Trigger::Manual);
    i.sync_trace = (0..100).map(|n| format!("t{n} {}", "y".repeat(280))).collect();
    i.log_lines = (0..200).map(|n| format!("l{n} {}", "z".repeat(5000))).collect();
    let b = build(&i, &ctx());
    assert!(to_json(&b).len() <= MAX_BYTES);
    assert_eq!(b.sync_trace.len(), MAX_TRACE_LINES);
    assert!(b.log_tail.last().is_some_and(|l| l.starts_with("l199 ")));
}

#[test]
fn the_note_is_optional_scrubbed_and_cut() {
    let mut i = input(Trigger::Manual);
    i.note = Some("   ".into());
    assert_eq!(build(&i, &ctx()).note, None);
    assert!(!to_json(&build(&i, &ctx())).contains("\"note\""));
    i.note = Some("a".repeat(5000));
    assert_eq!(build(&i, &ctx()).note.unwrap().chars().count(), MAX_NOTE_CHARS);
}

#[test]
fn a_crash_summary_names_the_panic_when_there_is_one() {
    let with = build(&input(Trigger::Crash { panic: Some("attempt to subtract with overflow".into()) }), &ctx());
    assert_eq!((with.kind.as_str(), with.step.as_str()), ("crash", "previous_run"));
    assert_eq!(with.summary, "Moth closed unexpectedly: attempt to subtract with overflow");
    assert_eq!(build(&input(Trigger::Crash { panic: None }), &ctx()).summary, "Moth closed unexpectedly");
}

#[test]
fn a_bundle_survives_a_json_round_trip() {
    let b = build(&input(Trigger::Catalog { kind: CatalogKind::DiskFull, step: None }), &ctx());
    let back: ReportBundle = serde_json::from_str(&to_json(&b)).unwrap();
    assert_eq!(back, b);
    assert_eq!(back.step, "write");
}

#[test]
fn an_automatic_report_goes_once_per_fingerprint_per_day() {
    let b = build(&input(Trigger::Catalog { kind: CatalogKind::UnreadableChunk, step: None }), &ctx());
    let other = build(&input(Trigger::Catalog { kind: CatalogKind::DiskFull, step: None }), &ctx());
    let mut history = vec![];
    assert!(may_send_automatically(&history, &fingerprint(&b), "2026-10-20T08:00:00Z"));
    remember(&mut history, sent_entry(&b, "2026-10-20T08:00:00Z", true, Some("r1".into()), None));
    assert!(!may_send_automatically(&history, &fingerprint(&b), "2026-10-20T23:59:00Z"));
    assert!(may_send_automatically(&history, &fingerprint(&other), "2026-10-20T23:59:00Z"));
    assert!(may_send_automatically(&history, &fingerprint(&b), "2026-10-21T00:01:00Z"));
}

#[test]
fn the_sent_history_is_capped() {
    let b = build(&input(Trigger::Manual), &ctx());
    let mut history = vec![];
    for n in 0..(MAX_HISTORY + 20) {
        remember(&mut history, sent_entry(&b, &format!("2026-10-20T00:00:{:02}Z", n % 60), false, None, None));
    }
    assert_eq!((history.len(), MAX_HISTORY), (20, 20));
    assert!(history.iter().all(|h| h.copy.is_some()));
}
