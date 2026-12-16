pub mod i18n;
pub mod profile;
pub mod art_hosts;
pub mod art_image;
pub mod art_sources;
pub mod api_key;
pub mod achievements;
pub mod background;
pub mod build_stamp;
pub mod cloud;
pub mod coming_back;
pub mod connect_copy;
pub mod console_achievements;
pub mod connector_art;
pub mod connector_state;
pub mod copies;
pub mod cover_view;
pub mod covers;
pub mod csv_text;
pub mod data_copy;
pub mod data_export;
pub mod data_io;
pub mod dateutil;
pub mod decision_view;
pub mod device_settings;
pub mod devices;
pub mod diag_log;
pub mod domain;
pub mod ea;
pub mod emulation;
pub mod error_catalog;
pub mod ipc_error;
pub mod events;
pub mod estimate;
pub mod time_basis;
#[cfg(test)]
mod fixture_first_run;
#[cfg(test)]
mod import_garbage_tests;
#[cfg(test)]
mod fixture_pairing;
#[cfg(test)]
mod fixture_library;
#[cfg(test)]
mod fixture_rewind;
#[cfg(test)]
mod fixture_settings;
#[cfg(test)]
mod fixture_scenes;
#[cfg(test)]
mod fixture_year;
pub mod first_run;
pub mod format;
pub mod game_card;
pub mod game_kind;
pub mod game_pass;
pub mod game_tags;
pub mod glow;
pub mod google_domains;
pub mod handoff;
pub mod hltb_problem;
pub mod igdb;
pub mod cheapshark;
pub mod prices;
pub mod prices_view;
pub mod deals_note;
pub mod deals_view;
pub mod installed;
pub mod itch;
pub mod json_read;
pub mod playnite;
pub mod library_import;
pub mod same_guess;
pub mod save_backup;
pub mod launch;
pub mod play_text;
pub mod launch_plan;
pub mod launch_setup;
pub mod library_dialogs;
pub mod licence;
pub mod theme_pack;
pub mod library_shelves;
pub mod saved_views;
pub mod library_view;
pub mod login_window;
pub mod token_error;
pub mod lutris_match;
pub mod live;
pub mod lost_play;
pub mod live_busy;
pub mod process_match;
pub mod long_sessions;
pub mod merge;
pub mod nintendo;
pub mod numeric;
pub mod phone_match;
pub mod phone_timer;
pub mod phone_usage;
pub mod phone_glance;
pub mod playing_elsewhere;
pub mod phone_consoles;
pub mod onboarding;
pub mod pairing;
pub mod permission;
pub mod placement;
pub mod plan;
pub mod proton;
pub mod problem_list;
pub mod problem_report;
pub mod report_bundle;
pub mod report_preview;
pub mod self_check;
pub mod zip_store;
pub mod dev_export;
pub mod psn;
pub mod psn_trophies;
pub mod game_rows;
pub mod prefs;
pub mod week_picks;
pub mod world;
pub mod prefs_merge;
pub mod choices;
pub mod choice_words;
pub mod library_ops;
pub mod finish_release;
pub mod release_check;
pub mod goal;
pub mod planner;
pub mod public_page;
pub mod recon;
pub mod remote_play;
pub mod rewind_view;
pub mod same_game;
pub mod secrets;
pub mod search;
pub mod settings_view;

/// The public repository as `owner/name`, a string literal so `concat!` can build URLs from it.
/// Every link and header that names the repo comes from here.
#[macro_export]
macro_rules! public_repo {
    () => {
        "GetMoth/Moth"
    };
}

/// The public repository as `owner/name`.
pub const PUBLIC_REPO: &str = public_repo!();
pub mod support;
pub mod status;
pub mod shared_folder;
pub mod steam_openid;
pub mod steam_public;
pub mod steam_qr;
pub mod steam_setup;
pub mod data_changed;
pub mod sync;
pub mod sync_compat;
pub mod sync_failure;
pub mod sync_status;
pub mod star_nudge;
pub mod stats;
pub mod store_answer;
pub mod store_playtime;
pub mod start_failure;
pub mod stores;
pub mod store_details;
pub mod titles;
pub mod toasts;
pub mod times_up;
pub mod tonight;
pub mod tonight_view;
pub mod unofficial;
pub mod update;
pub mod arrivals;
pub mod fill_hours;
pub mod unmatched;
pub mod watcher_health;
pub mod wishlist_import;
pub mod xbox;
pub mod xbox_live;
pub mod year_edit;
pub mod year_view;

#[cfg(test)]
mod public_repo_tests {
    #[test]
    fn every_link_and_header_that_names_the_repo_names_the_public_one() {
        assert_eq!(crate::PUBLIC_REPO, "GetMoth/Moth");
        let named = [crate::update::MANIFEST_FALLBACK_URL, crate::problem_report::ISSUES_REPO];
        for s in named {
            assert!(s.contains(crate::PUBLIC_REPO), "{s}");
            assert!(!s.to_ascii_lowercase().contains("shone93") && !s.contains("BacklogApp"), "{s}");
        }
        assert_eq!(crate::update::MANIFEST_FALLBACK_URL, "https://github.com/GetMoth/Moth/releases/latest/download/update-manifest.json");
    }
}
