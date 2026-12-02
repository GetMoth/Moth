use super::*;

fn ctx() -> ScrubContext {
    ScrubContext {
        home: Some("/home/nenad".into()),
        user: Some("nenad".into()),
        names: vec!["Hollow Knight".into(), "Hades II".into(), "Go".into()],
        ids: vec!["367520".into(), "gog:1207664663".into(), "10".into()],
        ..Default::default()
    }
}

#[test]
fn the_same_problem_is_one_record_with_a_count_and_numbers_do_not_split_it() {
    let mut list = vec![];
    assert!(add(&mut list, ProblemKind::Panic, "index out of bounds: the len is 3 but the index is 7", Some("src/views.rs:120"), "0.1.0", "2026-10-15T10:00:00Z"));
    assert!(!add(&mut list, ProblemKind::Panic, "index out of bounds: the len is 4 but the index is 9", Some("src/views.rs:121"), "0.1.1", "2026-10-15T11:00:00Z"));
    assert!(add(&mut list, ProblemKind::Sync, "index out of bounds: the len is 3 but the index is 7", None, "0.1.1", "2026-10-15T12:00:00Z"));
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].count, list[0].first_at.as_str(), list[0].last_at.as_str(), list[0].version.as_str()), (2, "2026-10-15T10:00:00Z", "2026-10-15T11:00:00Z", "0.1.1"));
    assert_eq!(list[0].detail.as_deref(), Some("src/views.rs:121"));
}

#[test]
fn records_are_capped_and_long_text_is_cut() {
    let mut list = vec![];
    for i in 0..(MAX_RECORDS + 5) {
        add(&mut list, ProblemKind::Frontend, &format!("error kind {}", "x".repeat(i + 1)), None, "0.1.0", &format!("2026-10-15T10:{:02}:00Z", i % 60));
    }
    assert_eq!(list.len(), MAX_RECORDS);
    add(&mut list, ProblemKind::Panic, &"y".repeat(2000), Some(&"z".repeat(9000)), "0.1.0", "2026-10-16T00:00:00Z");
    let long = list.iter().find(|r| r.kind == ProblemKind::Panic).unwrap();
    assert!(long.message.chars().count() <= MAX_MESSAGE + 1 && long.detail.as_ref().unwrap().chars().count() <= MAX_DETAIL + 1);
}

#[test]
fn scrubbing_takes_out_the_home_folder_user_games_ids_and_secrets() {
    let text = "failed to open /home/nenad/.local/share/moth/moth.sqlite3 for nenad\n\
                playing Hollow Knight (367520) and hollow knight again, gog:1207664663 too\n\
                key=ABCDEF0123456789abcdef0123456789XYZ token sent to https://api.example.com/v1/x?key=SECRET&u=1\n\
                mail nenad.c@example.com · steam 76561198000000001 · line 367520x and 3675200 stay\n\
                game at /mnt/games/Hades II/Hades.exe and ~/Games/Thing/run.sh";
    let out = scrub(text, &ctx());
    for gone in ["/home/nenad", "nenad", "Hollow Knight", "hollow knight", "gog:1207664663", "ABCDEF0123456789", "SECRET", "c@example.com", "76561198000000001", "/mnt/games", "Hades", "Games/Thing"] {
        assert!(!out.contains(gone), "{gone} survived in:\n{out}");
    }
    for kept in ["~/.local/share/moth/moth.sqlite3", "<user>", "<game> (<game id>)", "https://api.example.com/v1/x?…", "<email>", "<steam id>", "367520x", "3675200", "<path>", "~/<path>"] {
        assert!(out.contains(kept), "{kept} missing in:\n{out}");
    }
    assert!(out.contains(" Go") || !text.contains(" Go "), "two-letter names are too short to scrub safely");
}

#[test]
fn scrubbing_keeps_code_locations_and_short_numbers() {
    let text = "called `Option::unwrap()` on a `None` value at src/views.rs:10:5 in moth_lib::views::compute_games";
    let out = scrub(text, &ctx());
    assert_eq!(out, text, "no path, name or token in a plain panic line");
}

#[test]
fn a_marker_left_in_the_same_boot_is_a_crash_and_one_from_before_a_restart_is_not() {
    let marker = RunMarker { started_at: "2026-10-15T18:00:00Z".into(), version: "0.1.0".into(), boot_time: 1_000_000, last_alive: Some("2026-10-15T19:30:00Z".into()) };
    let mut problems = vec![];
    add(&mut problems, ProblemKind::Panic, "old panic", None, "0.1.0", "2026-10-14T18:00:00Z");
    assert_eq!(left_behind(&marker, 1_000_060, &problems), Some(CrashNote { started_at: "2026-10-15T18:00:00Z".into(), panic: None, last_alive: Some("2026-10-15T19:30:00Z".into()) }), "an older panic is not this run's");
    add(&mut problems, ProblemKind::Panic, "attempt to subtract with overflow", None, "0.1.0", "2026-10-15T19:30:00Z");
    assert_eq!(left_behind(&marker, 1_000_000, &problems).unwrap().panic.as_deref(), Some("attempt to subtract with overflow"));
    assert_eq!(left_behind(&marker, 1_090_000, &problems), None, "the computer restarted: Moth stopped with it");
}

fn snap(day: &str, idle: &str, games: u32) -> HealthSnapshot {
    HealthSnapshot { day: day.into(), version: "0.1.0".into(), build: "abc1234".into(), os: "NixOS 25.11".into(), session: "wayland".into(), idle: idle.into(), games, ..Default::default() }
}

#[test]
fn the_bug_link_prefills_the_form_and_cuts_long_diagnostics_to_fit() {
    let h = snap("2026-10-15", "x", 1);
    let (url, cut_short) = bug_url("Rewind froze", "It froze on chapter 3 & stayed", Some("short"), &h);
    assert!(url.starts_with("https://github.com/GetMoth/Moth/issues/new?template=bug_report.yml&title=Rewind+froze"));
    assert!(url.contains("&what-happened=It+froze+on+chapter+3+%26+stayed") && url.contains("&diagnostics=short") && url.contains("&version=0.1.0+%28abc1234%29"));
    assert!(!cut_short);
    let long = (0..2000).map(|i| format!("line {i} with some words")).collect::<Vec<_>>().join("\n");
    let (url, cut_short) = bug_url("x", "", Some(&long), &h);
    assert!(cut_short && url.len() <= MAX_URL && url.contains("cut+to+fit+the+link"));
    assert!(!url.contains("what-happened="), "an empty field is left for the form");
    assert!(feature_url(&h).contains("template=feature_request.yml"));
}

#[test]
fn an_address_holding_the_account_name_is_one_email_and_paths_with_spaces_lose_their_game() {
    let out = scrub("mail nenad.c@example.com\ngame at /mnt/games/Hades II/Hades.exe and ~/Games/Thing/run.sh", &ctx());
    assert_eq!(out, "mail <email>\ngame at <path> and ~/<path>");
}

#[test]
fn pairing_codes_and_sync_keys_never_reach_a_report() {
    let key = "0123abcd-4567ef01-89abcdef-01234567-89abcdef-01234567-89abcdef-01234567";
    let out = scrub(&format!("pairing with code K7QM-2XDF failed, qr moth-pair:1?c=K7QM2XDF&a=10.0.0.2:9 key {key}"), &ctx());
    assert!(!out.contains("K7QM") && !out.contains("2XDF") && !out.contains("0123abcd") && !out.contains("10.0.0.2"), "{out}");
}

#[test]
fn case_insensitive_replacing_survives_letters_whose_lowercase_changes_length() {
    assert_eq!(replace_ci("İHadesẞ", "Hades", "<game>"), "İ<game>ẞ");
    assert_eq!(replace_ci("Started İ Hades ẞ done", "hades", "<game>"), "Started İ <game> ẞ done");
    assert_eq!(replace_ci("HADES and hades", "Hades", "x"), "x and x");
    let c = ScrubContext { names: vec!["Hades".into()], ..Default::default() };
    assert_eq!(scrub("İHadesẞ", &c), "İ<game>ẞ");
}
