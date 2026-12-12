//! Writes the Settings, support, permission and public
//! page scenes the dev fixture serves (app/src/api/fixtures/settings). Same
//! sample world as `fixture_year`: Mira, a full year of play, Steam connected.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::connect_copy::{api_key_dialog, steam_dialog_with, SteamState};
use crate::data_copy::{delete_done, export_toast, import_report, import_toast, SavesKept};
use crate::data_export::ExportKind;
use crate::data_io::{GameChange, ImportKind, ImportSummary, ImportedGame, SkippedRow};
use crate::fixture_year::full_year;
use crate::i18n::Lang;
use crate::permission::{self, AskReason, PermissionState};
use crate::public_page::{self, PublicPageInput};
use crate::rewind_view::{RewindEntry, ShareFlags, PLAY_LABEL};
use crate::settings_view::{self, AboutIn, DevicesIn, PeerIn, ProfileIn, SettingsInput, StoreIn};
use crate::year_view::YearQuery;

const TOGGLES: [(&str, bool); 39] = [
    ("detect_games", true),
    ("track_other_accounts", false),
    ("start_at_login", false),
    ("auto_sync", true),
    ("allow_manual_sessions", true),
    ("sync_achievements", true),
    ("check_store_hours", true),
    ("card_housekeeping", true),
    ("check_for_updates", true),
    ("experimental_connectors", false),
    ("connector_off_gog", false),
    ("connector_off_epic", false),
    ("connector_off_playstation", false),
    ("connector_off_nintendo", false),
    ("connector_off_xboxlive", false),
    ("connector_off_ea", false),
    ("high_contrast", false),
    ("goals_and_streaks", false),
    ("notify_release_alerts", true),
    ("notify_free_nights", true),
    ("notify_store_mismatches", true),
    ("notify_times_up", false),
    ("notify_recording", true),
    ("notify_other_devices", true),
    ("offer_crash_reports", true),
    ("auto_reports", false),
    ("public_rewind_link", true),
    ("lit_by_play", true),
    ("show_covers", true),
    ("art_lookup", true),
    ("reduce_motion", false),
    ("share_hours", true),
    ("share_top", true),
    ("share_type", true),
    ("share_genres", true),
    ("share_achievements", true),
    ("share_dropped", false),
    ("device_android", true),
    ("device_ios", false),
];

fn mira() -> ProfileIn {
    ProfileIn { name: Some("Mira".into()), avatar_url: None, handle: Some("mira.plays".into()) }
}

fn settings(profile: ProfileIn, permission: PermissionState) -> SettingsInput {
    SettingsInput {
        lang: crate::i18n::Lang::English,
        toggles: TOGGLES.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        values: HashMap::from([("idle_minutes".to_string(), "45".to_string()), ("screen".into(), "auto".into()), ("text_scale".into(), "1".into())]),
        hours_per_week: 14.0,
        week_start: "monday".into(),
        stores: vec![
            StoreIn { id: "steam".into(), connected: true, key_saved: true, games: 902, synced: Some("today".into()), review: 0, ..Default::default() },
            StoreIn { id: "gog".into(), connected: true, games: 94, synced: Some("today".into()), review: 0, ..Default::default() },
            StoreIn { id: "hoyoverse".into(), connected: true, games: 3, synced: None, review: 0, ..Default::default() },
        ],
        differing_games: 0,
        profile,
        permission,
        session_count: 307,
        game_count: 30,
        about: AboutIn { version: "0.1.0".into(), build: crate::build_stamp::parse(Some("0123456789abcdef0123456789abcdef01234567"), Some("0"), Some("20261014093000")), repo_head: Some("0123456789abcdef0123456789abcdef01234567".into()) },
        watcher: Default::default(),
        problems_recent: 2,
        keychain_missing: false,
        devices: DevicesIn {
            this_name: "Mira's PC".into(),
            last_sync_secs: Some(120),
            peers: vec![PeerIn { name: "Mira's phone".into(), icon: "device-mobile".into(), last_sync_secs: Some(120), clock_ahead_secs: Some(480), platform: "android".into(), compat: crate::sync_compat::Compat::InStep }, PeerIn { name: "Steam Deck".into(), icon: "game-controller".into(), last_sync_secs: Some(7_200), clock_ahead_secs: None, platform: "deck".into(), compat: crate::sync_compat::Compat::InStep }],
            decisions: 2,
        },
        themes: Default::default(),
    }
}

fn page_input(name: Option<&str>, handle: Option<&str>, public: bool) -> PublicPageInput {
    PublicPageInput {
        name: name.map(Into::into),
        avatar_url: None,
        handle: handle.map(Into::into),
        public,
        share: ShareFlags::default(),
        rewind: RewindEntry { playable: true, label: PLAY_LABEL.into(), scope: None },
    }
}

fn write(name: &str, value: &impl serde::Serialize) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/settings");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_string(value).unwrap() + "\n").unwrap();
}

#[test]
fn write_settings_scenes() {
    write("settings", &settings_view::build(&settings(mira(), PermissionState::Unasked)));
    write("settings-denied", &settings_view::build(&settings(mira(), PermissionState::Denied)));
    write("settings-phone", &settings_view::for_phone(crate::i18n::Lang::English, settings_view::build(&settings(mira(), PermissionState::Unasked))));
    let mut differ = settings(mira(), PermissionState::Unasked);
    differ.differing_games = 2;
    differ.stores[0].review = 2;
    write("settings-differ", &settings_view::build(&differ));

    write_send_reports();

    let summary = ImportSummary {
        kind: Some(ImportKind::Csv),
        file_name: "backloggd.csv".into(),
        rows_read: 14,
        added_games: 4,
        matched_existing: 7,
        duplicates: 1,
        hours_imported: 86.5,
        hours_kept_from_store: 3,
        hours_replaced: 1,
        skipped: vec![
            SkippedRow { line: 9, name: String::new(), reason: "No game name in this row.".into() },
            SkippedRow { line: 11, name: "Hollow Knight".into(), reason: "Not a number of hours: \"about 40\".".into() },
        ],
        games: [
            ("local:tunic", "Tunic", GameChange::Added { hours: 14.5 }),
            ("local:outerwilds", "Outer Wilds", GameChange::Added { hours: 22.0 }),
            ("local:witcher3gotyedition", "Witcher 3 GOTY Edition", GameChange::Added { hours: 0.0 }),
            ("local:returnal", "Returnal", GameChange::Added { hours: 0.0 }),
            ("1145360", "Hades", GameChange::Hours { hours: 31.0, before: Some(24.0) }),
            ("504230", "Celeste", GameChange::Hours { hours: 19.0, before: None }),
            ("292030", "The Witcher 3: Wild Hunt", GameChange::StoreKept),
            ("620", "Portal 2", GameChange::StoreKept),
            ("367520", "Hollow Knight: Silksong Demo With A Long Name", GameChange::StoreKept),
            ("413150", "Stardew Valley", GameChange::Matched),
            ("252950", "Rocket League", GameChange::Matched),
        ]
        .into_iter()
        .map(|(appid, name, change)| ImportedGame { appid: appid.into(), name: name.into(), change })
        .collect(),
        maybe_same: vec![crate::same_guess::SameGuess { new_appid: "local:witcher3gotyedition".into(), new_name: "Witcher 3 GOTY Edition".into(), existing_appid: "292030".into(), existing_name: "The Witcher 3: Wild Hunt".into() }],
        ..ImportSummary::default()
    };
    let mut report = import_report(crate::i18n::Lang::English, &summary);
    let one_by_one: Vec<&str> = summary.games.iter().filter(|g| matches!(g.change, GameChange::Added { .. } | GameChange::Hours { .. })).map(|g| g.appid.as_str()).collect();
    for item in report.groups.iter_mut().flat_map(|g| g.items.iter_mut()) {
        item.undo = item.appid.as_deref().filter(|a| one_by_one.contains(a)).map(|a| format!("fixture-import:{a}"));
    }
    write("import-outcome", &serde_json::json!({ "imported": true, "report": report, "toast": import_toast(crate::i18n::Lang::English, &summary), "undo": null }));
    for (name, kind, path, rows) in [("backup", ExportKind::Backup, "/home/mira/moth-backup.json", 307), ("sessions", ExportKind::Sessions, "/home/mira/moth-sessions.csv", 307), ("library", ExportKind::Library, "/home/mira/moth-library.csv", 30)] {
        write(&format!("export-{name}"), &serde_json::json!({ "saved": true, "path": path, "rows": rows, "bytes": 20480, "toast": export_toast(crate::i18n::Lang::English, kind, rows, path) }));
    }
    let backup_dir = "/home/mira/moth/files/moth-backup-20261014-101500";
    write(
        "delete-result",
        &serde_json::json!({ "backup_dir": backup_dir, "backup_json": format!("{backup_dir}/moth-backup.json"), "backup_db": format!("{backup_dir}/moth.sqlite3"), "removed": 9, "left_alone": [], "keychain_left": [], "prefixes_kept": null, "restart_needed": true, "done": delete_done(crate::i18n::Lang::English, backup_dir, &SavesKept::Nothing) }),
    );
    let setup_on = |masked: Option<&str>, state: SteamState, profile: bool| {
        let id = (masked.is_some() || state == SteamState::NeedsKey).then_some("76561198000000000");
        serde_json::json!({ "connected": masked.is_some(), "masked_key": masked, "steam_id": id, "dialog": steam_dialog_with(crate::i18n::Lang::English, masked, id, state, profile) })
    };
    let setup_in = |masked: Option<&str>, state: SteamState| setup_on(masked, state, crate::steam_openid::STEAM_PROFILE_SHIPPED);
    let setup = |masked: Option<&str>| setup_in(masked, SteamState::Fine);
    let counts = crate::sync::SyncCounts { games: 902, games_added: 2, rarity_filled: 72, achievements_private: 12, ..Default::default() };
    write("sync-summary", &crate::sync::summary(Lang::English, crate::sync::SyncOutcome::Done, "steam", counts, vec![]));
    write("steam-setup", &setup(Some("•••• 1234")));
    write("steam-setup-idle", &setup(None));
    write("steam-setup-private", &setup_on(None, SteamState::Private, true));
    write("steam-setup-profile", &setup_on(None, SteamState::Fine, true));
    write("steam-setup-needs-key", &setup_in(None, SteamState::NeedsKey));
    write("steam-setup-reconnect", &setup_in(Some("•••• 1234"), SteamState::KeyRefused));
    for (store, account) in [(crate::stores::Store::Itch, "mothfan"), (crate::stores::Store::Xbox, "MothTag")] {
        let key_setup = |masked: Option<&str>| serde_json::json!({ "connected": masked.is_some(), "masked_key": masked, "account": masked.map(|_| account), "dialog": api_key_dialog(crate::i18n::Lang::English, store, masked, masked.map(|_| account)) });
        write(&format!("key-setup-{}", store.id()), &key_setup(Some("•••• 6789")));
        write(&format!("key-setup-{}-idle", store.id()), &key_setup(None));
    }
    let toast = |id: &str| settings_view::disconnect_toast(crate::i18n::Lang::English, id);
    write("disconnect-toasts", &serde_json::json!({ "steam": toast("steam"), "gog": toast("gog"), "epic": toast("epic"), "itch": toast("itch"), "xbox": toast("xbox") }));

    write("permission-settings", &permission::view(Lang::English, PermissionState::Denied, &AskReason::Settings));
    write("permission-release", &permission::view(Lang::English, PermissionState::Unasked, &AskReason::Release { game: "Hollow Knight: Silksong".into() }));

    let year = full_year(YearQuery::default());
    write("public-page", &public_page::build(&year, &page_input(Some("Mira"), Some("mira.plays"), true)));
    write("public-page-private", &public_page::build(&year, &page_input(Some("Mira"), Some("mira.plays"), false)));
    write("public-page-no-handle", &public_page::build(&year, &page_input(None, None, true)));
    let mut few = page_input(Some("Mira"), Some("mira.plays"), true);
    few.share = ShareFlags { hours: false, top: false, kind: false, ..ShareFlags::default() };
    write("public-page-minimal", &public_page::build(&year, &few));
}

/// The Send a report dialog, the problems list, the repair banner and the automatic-reports history.
fn write_send_reports() {
    use crate::error_catalog::{self, CatalogKind};
    use crate::problem_list;
    use crate::problem_report::{self as pr, ProblemKind, ScrubContext};
    use crate::report_bundle::{self as rb, BundleInput, StateInput, Trigger};
    use crate::report_preview as rp;
    let state = StateInput {
        db_schema_version: Some(1),
        row_counts: [("owned_games".to_string(), 996), ("sessions".to_string(), 307), ("event_log".to_string(), 1240)].into(),
        sync_transports: vec!["folder".into(), "lan".into()],
        key_fingerprint: Some("00112233aabbccdd".into()),
        event_log_heads: vec![("this".into(), 900), ("that".into(), 340)],
        own_device: Some("this".into()),
        needs_repair: false,
        failing_migration_step: None,
    };
    let log = vec![
        "2026-10-21T20:13:58Z INFO [moth::sync] folder pass started".to_string(),
        "2026-10-21T20:13:59Z WARN [moth::sync] the sync folder could not be read".to_string(),
        "2026-10-21T20:14:00Z WARN [moth::sync] sync folder not found".to_string(),
        "2026-10-21T20:14:00Z INFO [moth::sync] waiting for the next pass".to_string(),
    ];
    let input = |trigger| BundleInput {
        trigger,
        app_version: "0.1.0".into(),
        os: "linux".into(),
        log_lines: log.clone(),
        state: state.clone(),
        sync_trace: vec!["2026-10-21T20:14:00Z WARN [moth::sync] folder pass: not found".into()],
        note: None,
    };
    let ctx = ScrubContext::default();
    let bundle = rb::build(&input(Trigger::Catalog { kind: CatalogKind::SyncFolderMissing, step: None }), &ctx);
    write("send-report", &rp::preview(Lang::English, &bundle));
    write("send-report-crash", &rp::preview(Lang::English, &rb::build(&input(Trigger::Crash { panic: Some("attempt to subtract with overflow".into()) }), &ctx)));
    write("send-report-manual", &rp::preview(Lang::English, &rb::build(&input(Trigger::Manual), &ctx)));
    write("crash-offer", &rp::crash_offer(Lang::English));
    for (name, status) in [("sent", Some(201)), ("sent-with-id", Some(201)), ("offline", None), ("too-large", Some(413)), ("rate-limited", Some(429)), ("failed", Some(500))] {
        let id = (name == "sent-with-id").then(|| "9c04ae".to_string());
        write(&format!("send-result-{name}"), &error_catalog::send_outcome(Lang::English, status, id, None));
    }
    write("repair-banner", &problem_list::repair_banner(Lang::English));
    let mut problems = vec![];
    let at = "2026-10-21T22:00:00Z";
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::UnreadableChunk, Some("events 1 to 4"), "0.1.0", "2026-10-21T21:55:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::SyncPausedForRepair, None, "0.1.0", "2026-10-21T21:40:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::SecretStoreLocked, None, "0.1.0", "2026-10-21T20:00:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::SyncFolderMissing, None, "0.1.0", "2026-10-21T19:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::SyncFolderReadOnly, None, "0.1.0", "2026-10-21T18:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::DriveSignInExpired, None, "0.1.0", "2026-10-21T17:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::LanDeviceUnreachable, None, "0.1.0", "2026-10-21T16:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::StoreLoginExpired, Some("epic sync failed: sign in again"), "0.1.0", "2026-10-21T15:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::DiskFull, None, "0.1.0", "2026-10-21T14:30:00Z");
    pr::add_catalog(&mut problems, ProblemKind::Sync, CatalogKind::DatabaseLocked, None, "0.1.0", "2026-10-20T22:30:00Z");
    pr::add(&mut problems, ProblemKind::Frontend, "TypeError: Cannot read properties of undefined (reading 'hours')", None, "0.1.0", "2026-10-19T21:03:00Z");
    write("problems-view", &problem_list::problems_view(Lang::English, &problems, "2026-10-01T00:00:00Z", at));
    pr::mark_fixed(&mut problems, CatalogKind::DiskFull, None, "2026-10-21T21:59:58Z");
    write("problems-view-fixed", &problem_list::problems_view(Lang::English, &problems, "2026-10-01T00:00:00Z", at));
    write("problems-view-empty", &problem_list::problems_view(Lang::English, &[], "2026-10-01T00:00:00Z", at));
    let mut history = vec![];
    rb::remember(&mut history, rb::sent_entry(&rb::build(&input(Trigger::Manual), &ctx), "2026-10-18T09:00:00Z", false, None, None));
    rb::remember(&mut history, rb::sent_entry(&bundle, "2026-10-21T20:14:00Z", true, Some("9c04ae".into()), None));
    write("auto-reports", &rp::auto_reports_view(Lang::English, true, true, &history, 120));
    write("auto-reports-off", &rp::auto_reports_view(Lang::English, false, false, &[], 120));
    write("sent-preview", &rp::sent_preview(Lang::English, &history[1], &bundle, 120));
    write("testing", &crate::diag_log::testing_view(Lang::English, false, None));
    write("check-view", &check_view(Lang::English));
}

/// Settings › Help › Test this device after a run without the stores: a pass, a warning and the skipped stores line.
fn check_view(lang: Lang) -> crate::self_check::CheckView {
    use crate::self_check as sc;
    let findings = vec![
        (sc::Group::Core, sc::database_line(lang, Ok(()))),
        (sc::Group::Core, sc::schema_line(lang, Some(7), 7)),
        (sc::Group::Core, sc::quick_check_line(lang, &[])),
        (sc::Group::Secrets, sc::round_trip_line(lang, "os_keychain", Ok(()))),
        (sc::Group::Secrets, sc::secret_line(lang, "steam_api_key", &sc::SecretState::Absent)),
        (sc::Group::Connectors, sc::connectors_skipped_line(lang)),
    ];
    sc::view(lang, Some(sc::assemble(lang, "2026-10-22 09:30", false, findings)))
}

#[test]
fn write_settings_language_scenes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n");
    for code in crate::fixture_library::scene_langs() {
        let lang = crate::i18n::Lang::from_code(code).unwrap();
        let mut input = settings(mira(), PermissionState::Unasked);
        input.lang = lang;
        let dir = root.join(code);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), serde_json::to_string_pretty(&settings_view::build(&input)).unwrap() + "\n").unwrap();
        fs::write(dir.join("settings-phone.json"), serde_json::to_string_pretty(&settings_view::for_phone(lang, settings_view::build(&input))).unwrap() + "\n").unwrap();
        fs::write(dir.join("check-view.json"), serde_json::to_string(&check_view(lang)).unwrap() + "\n").unwrap();
    }
}
