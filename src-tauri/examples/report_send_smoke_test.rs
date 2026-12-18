use std::collections::BTreeMap;

use moth_core::problem_report::ScrubContext;
use moth_core::report_bundle::{build, to_json, BundleInput, StateInput, Trigger};

fn main() {
    let send = std::env::args().any(|a| a == "--send");
    let input = BundleInput {
        trigger: Trigger::Manual,
        app_version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        log_lines: vec!["sync pass finished in 412 ms".into(), "chunk skipped: could not be opened".into()],
        state: StateInput {
            db_schema_version: Some(1),
            row_counts: BTreeMap::from([("event_log".to_string(), 1240), ("owned_games".to_string(), 996), ("sessions".to_string(), 307)]),
            sync_transports: vec!["folder".into(), "lan".into()],
            key_fingerprint: Some("00112233aabbccdd".into()),
            event_log_heads: vec![("a".into(), 900), ("b".into(), 340)],
            own_device: Some("a".into()),
            needs_repair: false,
            failing_migration_step: None,
        },
        sync_trace: vec!["folder: 3 chunks read, 1 skipped".into()],
        note: Some("Integration check from the Moth build. Safe to close.".into()),
    };
    let json = to_json(&build(&input, &ScrubContext::default()));
    println!("{json}");
    if send {
        println!("{:?}", moth_lib::reports::seam::post(moth_core::i18n::Lang::English, &json));
    }
}
