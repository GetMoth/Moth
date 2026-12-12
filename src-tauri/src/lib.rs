pub mod profile;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod perf_views;
pub mod events;
pub mod ipc;
pub mod app_log;
pub mod diag;
pub mod needs_repair;
pub mod outer_env;
pub mod arrivals;
pub mod fill_hours;
pub mod choice_rules;
pub mod choice_questions;
pub mod choice_apply;
pub mod choice_commands;
pub mod choice_cap;
pub mod choice_csv;
pub mod choice_exit;
pub mod choice_folder;
pub mod choice_launcher;
pub mod choice_overlap;
pub mod choice_gap;
pub mod choice_placed;
pub mod choice_stream;
pub mod choice_synced;
pub mod choice_proton;
pub mod choice_psn;
pub mod choice_restore;
pub mod choice_several;
pub mod art_fetch;
pub mod art_net;
pub mod bounded;
pub mod art_thumbs;
pub mod bridge;
pub mod coming_back;
pub mod commands;
#[cfg(test)]
mod command_names;
#[cfg(test)]
mod import_garbage_tests;
pub mod change_cover;
pub mod cover_files;
pub mod covers;
pub mod data_changed;
pub mod data_notice;
pub mod backup;
pub mod build_info;
pub mod git_head;
pub mod data_io;
pub mod playnite_covers;
pub mod db;
pub mod delete_all;
pub mod disconnect;
pub mod ea;
pub mod epic_sync;
pub mod fetch;
pub mod dlc_releases;
pub mod game_pass;
pub mod finish_release;
pub mod release_check;
pub mod game_kinds;
pub mod launch_setup;
pub mod cloud_play;
pub mod emulators;
pub mod handoffs;
pub mod save_backups;
pub mod launcher_places;
pub mod proton_run;
pub mod remote_play;
pub mod launcher;
pub mod launcher_job;
pub mod flatpak;
pub mod focus;
pub mod game_tags;
pub mod hltb;
pub mod hltb_status;
pub mod igdb;
pub mod igdb_key;
pub mod itad_commands;
pub mod itad;
pub mod cheapshark;
pub mod itad_key;
pub mod imported_hours;
pub mod installed_run;
pub mod installed_scan;
pub mod galaxy_library;
pub mod heroic_library;
pub mod steam_local_read;
pub mod installed_store;
pub mod idle;
pub mod live;
pub mod lost_play;
#[cfg(target_os = "android")]
pub mod android_bridge;
#[cfg(target_os = "android")]
pub mod android_background;
pub mod phone_art;
pub mod phone_glance;
pub mod phone_games;
pub mod phone_timer;
pub mod phone_usage;
pub mod desktop;
pub mod routines;
pub mod long_session_check;
pub mod times_up;
pub mod problems;
pub mod auto_report;
pub mod report_gather;
pub mod android_log;
pub mod check_device;
pub mod dev_export_gather;
pub mod report_seam;
pub mod report_state;
pub mod merge;
pub mod itch;
pub mod json_io;
pub mod key_connector;
pub mod key_http;
pub mod launcher_imports;
pub mod launchers;
pub mod library;
pub mod library_update;
pub mod manual_game;
pub mod library_commands;
pub mod licences;
pub mod licence_commands;
pub mod licence_net;
pub mod licence_upkeep;
pub mod theme_packs;
pub mod library_identity;
pub use moth_core::library_ops;
pub mod notify_permission;
pub mod first_run_state;
pub mod first_run_steam;
pub mod first_run_stores;
pub mod onboarding;
pub mod paths;
pub mod pending_matches;
pub mod placement;
pub mod platform_hints;
pub use moth_core::prefs;
pub mod prefs_rows;
pub mod public_page;
pub mod repo;
pub mod rewind;
pub mod rewind_saved;
pub mod session_twins;
pub mod sync_peers;
pub mod sync_screen;
pub mod sync_problems;
pub mod schema;
pub mod schema_v20;
mod schema_step12;
pub mod connector_art;
pub mod connectors;
pub mod console_achievements;
pub mod console_events;
pub mod compaction;
pub mod repack;
pub mod device_sync;
pub mod drive_sync;
pub mod loopback;
pub mod lan_sync;
pub mod peer_live;
pub mod playing_elsewhere;
pub mod lan_covers;
pub mod lan_dates;
pub mod lan_find;
pub mod lan_keys;
mod lan_lengths;
pub mod cover_sync;
pub mod pair_discovery;
pub mod pairing;
pub mod pairing_app;
pub mod session_events;
pub mod set_events;
pub mod settings;
pub mod single_instance;
pub mod share;
pub mod support;
pub mod secret_file;
pub mod secrets;
pub mod sgdb_key;
pub mod steam_login_window;
pub mod steam_public_fetch;
pub mod steam_qr;
pub mod steam_setup;
pub mod steam_stats;
pub mod login_log;
pub mod native_log;
pub mod store_login_popup;
pub mod store_login_window;
pub mod store_playtime;
#[cfg(test)]
pub(crate) mod stub_http;
pub mod sync;
pub mod sync_control;
pub mod store_unreadable;
pub mod sync_state;
pub mod tonight;
#[cfg(desktop)]
pub mod tray;
pub mod platform;
pub mod unofficial_connectors;
pub mod updates;
pub mod undo;
pub mod views;
pub mod watch;
pub mod watch_health;
pub mod watch_log;
pub mod watch_supervisor;
pub mod wishlist_import;
pub mod wiping;
pub mod tasks;
pub mod writer;
pub mod art_cors;
pub mod avatar;
pub mod xbox;
pub mod xbox_live;
pub mod year;
pub mod year_edit;

pub use moth_core::{dateutil, domain, numeric, planner, stats};

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use tauri::http::{Request, Response, StatusCode};
use tauri::Manager;

/// Maps a validated art file's extension to its Content-Type; see commands::ART_EXTENSIONS.
fn art_content_type(name: &str) -> Option<&'static str> {
  match Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
    "jpg" | "jpeg" => Some("image/jpeg"),
    "png" => Some("image/png"),
    "webp" => Some("image/webp"),
    _ => None,
  }
}

/// Windows opens `CON.png`, `nul.x`, `COM1.jpg` ... as devices, not files.
fn is_reserved_device_name(name: &str) -> bool {
  let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
  matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
    || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// See src-tauri/README.md "Command layer" for why this exists, and "Cover cache and sharing"
/// for the CORS header.
fn serve_art(art_dir: &Path, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
  let requested = request.uri().path().trim_start_matches('/');
  let not_found = || Response::builder().status(StatusCode::NOT_FOUND).body(Cow::Borrowed(&[][..])).unwrap();

  let Some(name) = Path::new(requested).file_name().and_then(|f| f.to_str()) else { return not_found() };
  if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') {
    return not_found();
  }
  let Some(content_type) = art_content_type(name) else { return not_found() };
  if is_reserved_device_name(name) {
    return not_found();
  }

  let origin = request.headers().get("origin").and_then(|v| v.to_str().ok());
  // `?w=240|480`: a smaller copy for a tile or a row (art_thumbs.rs); anything else gets the original.
  if let Some(w) = art_thumbs::requested_width(request.uri().query()).and_then(art_thumbs::step) {
    if let Some((bytes, thumb_type)) = art_thumbs::serve(art_dir, name, w) {
      return art_response(bytes, thumb_type, origin);
    }
  }
  match std::fs::read(art_dir.join(name)) {
    Ok(bytes) => art_response(bytes, content_type, origin),
    Err(_) => not_found(),
  }
}

/// One picture answered with the headers every `art://` image carries; the CORS header only for
/// the app's own origins.
pub(crate) fn art_response(bytes: Vec<u8>, content_type: &str, origin: Option<&str>) -> Response<Cow<'static, [u8]>> {
  let mut response = Response::builder().status(StatusCode::OK).header("Content-Type", content_type).header("X-Content-Type-Options", "nosniff").header("Vary", "Origin");
  if let Some(origin) = art_cors::allowed_origin(origin, cfg!(debug_assertions)) {
    response = response.header("Access-Control-Allow-Origin", origin);
  }
  response.body(Cow::Owned(bytes)).unwrap()
}

/// `art://localhost/avatar` is the profile picture; every other path is the art folder.
fn serve(data_dir: &Path, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
  if request.uri().path() == avatar::ROUTE {
    avatar::serve(data_dir, &request)
  } else {
    serve_art(&data_dir.join("art"), request)
  }
}

/// See src-tauri/README.md "Install paths" for the dev-vs-installed split, the dev data root and
/// why a Nix-built binary needs `MOTH_LEGACY_REPO_ROOT` instead of `CARGO_MANIFEST_DIR`.
fn resolve_app_dirs(app: &tauri::AppHandle) -> Result<(PathBuf, PathBuf), String> {
  let compile_time_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
  if cfg!(debug_assertions) && cfg!(desktop) {
    let copy_from = std::env::var_os("MOTH_DEV_COPY_FROM").map(PathBuf::from);
    return Ok(paths::resolve_dev_dirs(&compile_time_root, copy_from.as_deref()));
  }
  let env_legacy = paths::legacy_root_from_env(std::env::var_os("MOTH_LEGACY_REPO_ROOT"));
  let app_data = match app.path().app_data_dir() {
    Ok(dir) => Some(dir),
    Err(e) if cfg!(debug_assertions) => {
      eprintln!("no app data folder, using the checkout: {e}");
      None
    }
    Err(e) => return Err(format!("Moth could not find its data folder, so it cannot start. ({e})")),
  };
  let (app_data, legacy) = paths::installed_roots(!cfg!(debug_assertions), app_data, env_legacy, &compile_time_root)?;
  Ok(paths::resolve_installed_dirs(&app_data, legacy.as_deref()))
}

fn with_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
  #[cfg(target_os = "android")]
  let builder = builder.plugin(android_bridge::init());
  builder
    // Covers are read on a blocking worker, not the main thread, so a Library full of covers
    // never stalls the window (Phase 12f).
    .register_asynchronous_uri_scheme_protocol("art", |ctx, request, responder| {
      let Some(state) = ctx.app_handle().try_state::<commands::AppState>() else {
        responder.respond(Response::builder().status(StatusCode::NOT_FOUND).body(Cow::Borrowed(&[][..])).unwrap());
        return;
      };
      let data_dir = state.data_dir.clone();
      tauri::async_runtime::spawn_blocking(move || responder.respond(serve(&data_dir, request)));
    })
    .plugin(tauri_plugin_dialog::init())
    .plugin(tauri_plugin_fs::init())
    .plugin(tauri_plugin_notification::init())
    .plugin(tauri_plugin_clipboard_manager::init())
}

fn move_steam_credentials(repo_root: &Path, data_dir: &Path, db_path: &Path) {
  if !paths::config_path(repo_root).exists() {
    return;
  }
  match db::open(db_path) {
    Ok(conn) => {
      if let Err(e) = steam_setup::migrate_legacy(repo_root, data_dir, &conn) {
        log::warn!("steam credentials stay in config.json: {e:#}");
      }
    }
    Err(e) => log::warn!("steam credentials not moved, database not opened: {e:#}"),
  }
}

fn manage_state(app: &tauri::App) -> bool {
  let (repo_root, data_dir) = match resolve_app_dirs(app.handle()) {
    Ok(dirs) => dirs,
    Err(e) => {
      eprintln!("{e}");
      single_instance::show_fatal(app.handle(), e);
      return false;
    }
  };
  if !single_instance::claim(app.handle(), &data_dir) {
    return false;
  }
  diag::init(&repo_root.join("logs"));
  if let Err(e) = app_log::install(app.handle(), &repo_root.join("logs")) {
    eprintln!("could not start the log file: {e}");
  }
  native_log::capture(&repo_root.join("logs"));
  problems::start(repo_root.join("logs"));
  diag::startup(tauri::webview_version().ok(), &repo_root, &data_dir);
  auto_report::init(data_dir.clone(), repo_root.clone());
  updates::prime(&data_dir);
  let db_path = data_dir.join("moth.sqlite3");
  move_steam_credentials(&repo_root, &data_dir, &db_path);
  let wiping = wiping::Wiping::default();
  app.manage(wiping.clone());
  let tasks = tasks::Tasks::new(wiping);
  app.manage(tasks.clone());
  app.manage(writer::Writer::start(&tasks));
  let (watch_handle, watch_debug) = watch::spawn(db_path, data_dir.clone(), repo_root.clone(), Some(app.handle().clone()));
  app.manage(watch_handle);
  app.manage(watch_debug);
  add_watcher_service(&tasks, app.handle());
  app.manage(sync_control::SyncControl::default());
  app.manage(unofficial_connectors::NintendoLogin::default());
  app.manage(commands::AppState { data_dir, repo_root });
  app.manage(licence_commands::DroppedFiles::default());
  covers::spawn_fill(app.handle().clone());
  app.manage(undo::UndoStore::default());
  app.manage(cover_files::CoverSearches::default());
  app.manage(onboarding::FirstRunDraft::default());
  app.manage(first_run_steam::FirstRunSteam::default());
  app.manage(installed_run::InstalledScanner::default());
  if platform::DESKTOP_LOOPS {
    installed_run::start_schedule(app.handle());
  }
  secrets::start(app.handle());
  routines::start(app.handle());
  data_changed::install(app.handle());
  device_sync::start(app.handle());
  phone_games::start(app.handle());
  share::sweep_on_start(app.handle());
  phone_timer::start(app.handle());
  phone_glance::start(app.handle());
  lan_sync::start(app.handle());
  drive_sync::start(app.handle());
  true
}

fn add_watcher_service(tasks: &tasks::Tasks, app: &tauri::AppHandle) {
  let (for_pause, for_resume, for_exit) = (app.clone(), app.clone(), app.clone());
  tasks.add_service(tasks::Service {
    name: "watcher",
    pause: Box::new(move |limit| for_pause.try_state::<watch::WatchHandle>().is_none_or(|w| w.stop_and_join_within(limit))),
    resume: Box::new(move || {
      if let Some(w) = for_resume.try_state::<watch::WatchHandle>() {
        w.resume();
        if w.stopping() {
          let app = for_resume.clone();
          tauri::async_runtime::spawn_blocking(move || {
            app.state::<watch::WatchHandle>().heal_after_refused_restart(std::time::Duration::from_secs(600), std::time::Duration::from_secs(2));
          });
        }
      }
    }),
    shutdown: Box::new(move |limit| for_exit.try_state::<watch::WatchHandle>().is_none_or(|w| w.stop_and_join_within(limit))),
  });
}

/// Logout, shutdown and `kill` send SIGTERM/SIGHUP (Ctrl+C sends SIGINT). Exiting through Tauri
/// ends the live session properly and removes the run marker, so the next start does not report a
/// crash. GLib runs the handler on the main loop, where exiting is safe.
#[cfg(target_os = "linux")]
fn exit_cleanly_on_signals(app: &tauri::AppHandle) {
  const SIGHUP: i32 = 1;
  const SIGINT: i32 = 2;
  const SIGTERM: i32 = 15;
  for signum in [SIGHUP, SIGINT, SIGTERM] {
    let app = app.clone();
    glib_unix::unix_signal_add(signum, move || {
      app.exit(0);
      glib::ControlFlow::Continue
    });
  }
}

#[cfg(not(target_os = "linux"))]
fn exit_cleanly_on_signals(_app: &tauri::AppHandle) {}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
  exit_cleanly_on_signals(app.handle());
  if manage_state(app) {
    let has_tray = platform::install_tray(app);
    // The window is created hidden (tauri.conf.json); this shows it at its last size and place,
    // unless the login entry started Moth with --hidden into the tray (Phase 12g).
    desktop::show_main(app.handle(), has_tray);
    reconcile_login_entry(app.handle());
    sharpen_profile_picture(app.handle());
  }
  Ok(())
}

fn sharpen_profile_picture(app: &tauri::AppHandle) {
  let handle = app.clone();
  drop(app.state::<writer::Writer>().submit("profile_picture", move || {
    let conn = handle.state::<commands::AppState>().open()?;
    if let Err(e) = db::write(&conn, avatar::sharpen_synced_copy) {
      log::warn!("profile picture: could not send the sharper copy: {e:#}");
    }
    Ok(())
  }));
}

/// On the writer, after anything already queued and before a later change of the switch.
fn reconcile_login_entry(app: &tauri::AppHandle) {
  let handle = app.clone();
  drop(app.state::<writer::Writer>().submit("login_entry", move || {
    let conn = handle.state::<commands::AppState>().open()?;
    desktop::reconcile(&conn);
    Ok(())
  }));
}

fn invoke_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
    commands::get_watch_status,
    watch_health::get_watcher_notice,
    watch_health::restart_watcher,
    commands::get_store_login_url,
    commands::open_store_login,
    commands::connect_store,
    store_login_window::store_login_start,
    store_login_window::store_login_cancel,
    steam_login_window::steam_login_start,
    steam_login_window::steam_login_cancel,
    steam_login_window::steam_connect_profile,
    steam_qr::steam_qr_start,
    steam_qr::steam_qr_poll,
    steam_qr::steam_qr_cancel,
    disconnect::disconnect_store,
    sync::sync_library,
    sync::sync_store,
    sync::cancel_sync,
    installed_run::scan_installed,
    installed_run::get_game_folders,
    installed_run::add_game_folder,
    installed_run::remove_game_folder,
    manual_game::pick_game_location,
    manual_game::clear_game_location,
    manual_game::library_add_manual_game,
    commands::get_coming_back,
    commands::get_tonight_view,
    commands::get_coming_up,
    commands::get_upcoming_releases,
    commands::preview_plan,
    commands::tonight_queue_move,
    commands::tonight_queue_add,
    commands::tonight_queue_remove,
    commands::tonight_set_games_at_once,
    commands::tonight_set_pin,
    commands::tonight_set_due,
    commands::tonight_set_due_release,
    commands::tonight_set_goal_before,
    commands::get_release_moved,
    commands::release_moved_seen,
    commands::tonight_set_goal,
    commands::tonight_set_reminder,
    commands::tonight_set_alert,
    commands::get_saved_views,
    commands::save_view,
    commands::update_view,
    commands::rename_view,
    commands::delete_view,
    commands::order_views,
    commands::undo_change,
    commands::keep_undo_tokens,
    library_commands::get_library_view,
    library_commands::get_library_shelves,
    library_commands::get_game_card,
    library_commands::get_swap_view,
    library_commands::get_log_session_view,
    licence_commands::import_licence,
    licence_commands::load_licence_file,
    licence_commands::import_dropped_licence,
    licence_commands::list_licences,
    licence_commands::import_theme_pack,
    licence_commands::theme_pack,
    licence_commands::download_theme_packs,
    library_commands::get_add_game_view,
    library_commands::library_set_status,
    library_commands::library_set_up_next,
    library_commands::library_move_to_front,
    library_commands::library_set_release_alert,
    library_commands::library_set_pin,
    library_commands::library_set_due,
    library_commands::library_set_goal,
    library_commands::library_fix_hours,
    library_commands::library_set_main_time,
    library_commands::library_set_length_choice,
    library_commands::library_set_copy_ownership,
    library_commands::library_hide,
    library_commands::library_show_again,
    library_commands::library_set_finished_before_moth,
    library_commands::library_create_shelf,
    library_commands::library_delete_shelf,
    library_commands::library_shelf_add,
    library_commands::library_shelf_remove,
    library_commands::library_bulk,
    library_commands::library_store_check,
    library_commands::library_log_session,
    library_commands::library_add_game,
    library_identity::library_add_copy,
    library_identity::library_split_copy,
    library_identity::get_add_copy_candidates,
    commands::play,
    commands::play_timer,
    commands::play_with_proton,
    launch_setup::get_launch_setup,
    launch_setup::set_launch_program,
    launch_setup::reset_launch_program,
    launch_setup::pick_launch_program,
    launcher_places::get_launchers,
    launcher_places::set_launcher_use,
    launcher_places::choose_launcher_folder,
    launcher_places::forget_launcher_folder,
    launch_setup::set_launch_advanced,
    launch_setup::check_launch_env,
    proton_run::get_proton_status,
    proton_run::get_windows_support,
    proton_run::get_umu_help,
    proton_run::start_fresh,
    proton_run::open_protondb,
    proton_run::open_umu_page,
    handoffs::get_housekeeping,
    handoffs::open_install_folder,
    handoffs::uninstall_game,
    handoffs::remove_from_installed,
    handoffs::show_in_store,
    handoffs::install_game,
    save_backups::get_save_backup,
    save_backups::back_up_saves_now,
    save_backups::open_save_backup_folder,
    save_backups::open_ludusavi,
    save_backups::get_save_backup_settings,
    save_backups::set_save_backups,
    save_backups::choose_ludusavi,
    save_backups::forget_ludusavi,
    save_backups::open_ludusavi_page,
    emulators::get_emulation,
    emulators::add_emu_folder,
    emulators::remove_emu_folder,
    emulators::set_emu_default,
    emulators::set_emu_game_emulator,
    emulators::scan_emulated,
    cloud_play::get_cloud_links,
    cloud_play::add_cloud_link,
    cloud_play::remove_cloud_link,
    cloud_play::play_cloud,
    remote_play::get_remote_play_questions,
    remote_play::answer_remote_play,
    remote_play::discard_remote_play,
    remote_play::get_remote_play_buttons,
    remote_play::play_remote,
    unofficial_connectors::get_experimental,
    unofficial_connectors::get_connect_copy,
    unofficial_connectors::set_experimental,
    unofficial_connectors::set_connector_off,
    updates::get_update_view,
    updates::check_for_update,
    updates::install_update,
    updates::get_whats_new,
    updates::dismiss_whats_new,
    updates::defer_update,
    updates::take_update_notice,
    unofficial_connectors::start_nintendo_login,
    unofficial_connectors::open_connector_page,
    unofficial_connectors::connect_experimental,
    unofficial_connectors::sync_experimental,
    unofficial_connectors::disconnect_experimental,
    commands::live_pause,
    commands::live_resume,
    commands::live_stop,
    commands::live_discard,
    commands::live_swap,
    year::get_year_view,
    year::get_nights_view,
    year::get_day_sessions,
    rewind::get_rewind_view,
    rewind::get_rewind_months,
    rewind::list_saved_rewinds,
    rewind::rebuild_rewind,
    rewind::get_rewind_nudges,
    rewind::dismiss_rewind_nudge,
    session_twins::get_session_twins,
    session_twins::resolve_session_twins,
    session_twins::merge_identical_twins,
    sync_screen::get_sync_status,
    sync_screen::ask_sync_resend,
    sync_screen::rename_sync_device,
    sync_screen::forget_sync_device,
    sync_screen::sync_use_detected_folder,
    sync_screen::sync_network_toggle,
    year_edit::year_session_edit,
    placement::get_pending_placements,
    placement::check_placement,
    placement::place_store_hours,
    placement::mark_not_play,
    placement::place_all_suggested,
    arrivals::get_arrivals,
    arrivals::answer_arrivals,
    fill_hours::get_fill_hours,
    fill_hours::answer_fill_hours_batch,
    fill_hours::dismiss_fill_hours,
    pending_matches::get_unmatched,
    pending_matches::get_unmatched_candidates,
    pending_matches::resolve_unmatched,
    pending_matches::ignore_unmatched,
    choice_commands::get_choice_questions,
    choice_commands::answer_choice,
    choice_commands::get_remembered_choices,
    choice_commands::forget_choice,
    choice_commands::undo_decided,
    covers::get_cover_urls,
    covers::get_art_report,
    change_cover::change_cover,
    change_cover::remove_custom_cover,
    change_cover::get_cover_controls,
    change_cover::search_cover_options,
    change_cover::search_sgdb_cover_options,
    change_cover::choose_cover,
    avatar::choose_avatar,
    avatar::clear_avatar,
    share::save_share_image,
    share::share_with_system,
    share::copy_share_image,
    data_io::import_file,
    data_io::export_file,
    delete_all::delete_all_data,
    delete_all::restart_app,
    steam_setup::set_steam_credentials,
    steam_setup::get_steam_setup,
    sgdb_key::get_sgdb_key_saved,
    sgdb_key::set_sgdb_key,
    sgdb_key::clear_sgdb_key,
    igdb_key::get_igdb_key_saved,
    igdb_key::set_igdb_key,
    igdb_key::clear_igdb_key,
    itad_commands::get_deals,
    itad_commands::refresh_deals,
    itad_commands::get_prices_setup,
    itad_commands::set_itad_key,
    itad_commands::clear_itad_key,
    itad_commands::set_prices_country,
    itad_commands::set_prices_shops,
    key_connector::set_store_key,
    key_connector::get_store_setup,
    settings::get_settings_view,
    settings::set_setting,
    settings::ui_copy,
    settings::set_device_locale,
    settings::set_display_name,
    settings::set_handle,
    settings::open_link,
    settings::get_shell_prefs,
    platform_hints::get_platform_hints,
    data_notice::get_data_copy_notice,
    hltb_status::get_hltb_notice,
    data_notice::dismiss_data_copy_notice,
    phone_games::get_phone_games,
    phone_games::get_phone_found,
    phone_games::add_phone_games,
    phone_games::dismiss_phone_apps,
    phone_games::restore_phone_apps,
    phone_games::set_phone_game,
    phone_games::remove_phone_game,
    phone_games::open_usage_settings,
    phone_games::sync_phone_usage,
    device_sync::get_sync_view,
    device_sync::sync_pick_folder,
    device_sync::sync_clear_folder,
    device_sync::sync_now,
    device_sync::sync_show_code,
    device_sync::sync_enter_code,
    lan_sync::sync_lan_set,
    pairing_app::pairing_status,
    pairing_app::pairing_open,
    pairing_app::pairing_join,
    pairing_app::pairing_act,
    pairing_app::pairing_scan,
    pairing_app::pairing_open_camera_settings,
    pairing_app::pairing_on_wifi,
    pairing_app::pairing_open_wifi_settings,
    drive_sync::drive_connect,
    drive_sync::drive_disconnect,
    support::open_support_link,
    public_page::get_public_page_view,
    onboarding::replay_setup,
    onboarding::get_first_run_copy,
    onboarding::open_steam_client,
    onboarding::get_first_run_view,
    onboarding::get_first_run_step,
    onboarding::set_first_run_step,
    onboarding::get_first_run_evenings,
    onboarding::finish_first_run,
    onboarding::skip_first_run,
    first_run_steam::first_run_steam_library,
    first_run_steam::first_run_steam_rescan,
    first_run_stores::first_run_store_read,
    first_run_steam::first_run_steam_pick,
    first_run_steam::first_run_steam_choose_folder,
    first_run_steam::first_run_steam_accept,
    first_run_steam::first_run_steam_skip,
    notify_permission::get_permission_view,
    notify_permission::answer_notification_permission,
    times_up::set_tonight_budget,
    long_session_check::get_long_sessions,
    long_session_check::keep_long_session,
    problems::record_problem,
    problems::get_crash_offer,
    problems::answer_crash_offer,
    problems::open_feature_request,
    report_gather::get_repair_banner,
    report_gather::get_problems_view,
    report_gather::build_report_preview,
    report_gather::save_report_to_file,
    check_device::get_self_check_view,
    check_device::run_self_check,
    dev_export_gather::export_developer_bundle,
    report_gather::send_report,
    report_gather::get_sent_report_preview,
    report_gather::save_sent_report_to_file,
    report_gather::open_report_issue,
    auto_report::get_auto_reports_view,
    auto_report::confirm_auto_reports,
    auto_report::clear_report_history,
    diag::get_testing_view,
    diag::set_developer_tools,
    diag::set_test_label,
    diag::mark_test,
  ]
}

/// Only the main window is the app's window; sign-in windows and popups are not remembered, saved or hidden.
fn window_acts(label: &str) -> bool {
  label == "main"
}

/// With a tray, closing the window keeps Moth recording; Quit is in the tray.
fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
  if !window_acts(window.label()) {
    return;
  }
  if let tauri::WindowEvent::ThemeChanged(theme) = event {
    platform::tray_set_theme(window.app_handle(), *theme);
  }
  if let tauri::WindowEvent::DragDrop(drop) = event {
    licence_commands::on_drag_drop(window, drop);
  }
  if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) {
    desktop::remember(window);
  }
  if let tauri::WindowEvent::CloseRequested { api, .. } = event {
    desktop::remember(window);
    desktop::save(window.app_handle());
    if platform::has_tray(window.app_handle()) {
      api.prevent_close();
      let _ = window.hide();
    }
  }
}

#[cfg(mobile)]
fn is_window_resumed(event: &tauri::RunEvent) -> bool {
  matches!(event, tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::Resumed, .. })
}

#[cfg(not(mobile))]
fn is_window_resumed(_: &tauri::RunEvent) -> bool {
  false
}

/// The phone's window went to the background (Moth left for the home screen or a game).
#[cfg(mobile)]
fn is_window_suspended(event: &tauri::RunEvent) -> bool {
  matches!(event, tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::Suspended, .. })
}

#[cfg(not(mobile))]
fn is_window_suspended(_: &tauri::RunEvent) -> bool {
  false
}

fn on_run_event(app_handle: &tauri::AppHandle, event: tauri::RunEvent) {
  if matches!(event, tauri::RunEvent::Resumed) || is_window_resumed(&event) {
    secrets::clear_backoff();
    phone_games::on_resume(app_handle);
    lan_sync::nudge(app_handle);
  }
  if matches!(event, tauri::RunEvent::WindowEvent { event: tauri::WindowEvent::Focused(true), .. }) {
    lan_sync::nudge_on_focus(app_handle);
  }
  if is_window_suspended(&event) {
    // The home screen is next: the widget shows what Moth showed a moment ago.
    phone_glance::nudge(app_handle);
  }
  if let tauri::RunEvent::ExitRequested { code, api, .. } = &event {
    if wiping::hold_exit_now(*code) {
      api.prevent_exit();
    }
  }
  if let tauri::RunEvent::Exit = event {
    if let Some(tasks) = tasks::Tasks::of(app_handle) {
      let report = tasks.shutdown(std::time::Duration::from_secs(3));
      if !report.stuck.is_empty() {
        log::warn!("exit left background work running names={}", moth_core::diag_log::value(&report.stuck.join(",")));
      }
    }
    desktop::save(app_handle);
    problems::end();
    single_instance::release(app_handle);
  }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  secrets::enable_os_store();
  with_plugins(tauri::Builder::default())
    .setup(setup)
    .invoke_handler(invoke_handler())
    .on_window_event(on_window_event)
    .build(tauri::generate_context!())
    .expect("error while building tauri application")
    .run(on_run_event);
}

#[cfg(test)]
mod tests {
  use super::*;

  fn get(art_dir: &Path, path: &str) -> Response<Cow<'static, [u8]>> {
    let request = Request::builder().uri(path).body(Vec::new()).unwrap();
    serve_art(art_dir, request)
  }

  fn scratch_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("moth-lib-test-{name}-{}", std::process::id()))
  }

  #[test]
  fn art_content_type_maps_allowed_extensions() {
    assert_eq!(art_content_type("x_portrait.jpg"), Some("image/jpeg"));
    assert_eq!(art_content_type("x_portrait.JPEG"), Some("image/jpeg"));
    assert_eq!(art_content_type("x_portrait.png"), Some("image/png"));
    assert_eq!(art_content_type("x_portrait.webp"), Some("image/webp"));
    assert_eq!(art_content_type("x_portrait.gif"), None);
    assert_eq!(art_content_type("x_portrait"), None);
  }

  #[test]
  fn only_the_main_window_is_remembered_and_hidden() {
    assert!(window_acts("main"));
    let gog = store_login_window::label(moth_core::login_window::LoginProvider::Gog);
    let epic = store_login_window::label(moth_core::login_window::LoginProvider::Epic);
    for label in [gog.as_str(), epic.as_str(), steam_login_window::LABEL, &format!("{gog}-popup-1"), ""] {
      assert!(!window_acts(label), "{label}");
    }
  }

  #[test]
  fn serve_art_reads_allowed_extensions() {
    let dir = scratch_dir("read");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("local_stove_portrait.png"), b"pngbytes").unwrap();
    let resp = get(&dir, "/local_stove_portrait.png");
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers().get("Content-Type").unwrap(), "image/png");
    assert_eq!(resp.headers().get("X-Content-Type-Options").unwrap(), "nosniff");
    assert!(resp.headers().get("Access-Control-Allow-Origin").is_none(), "no Origin header, no CORS header");
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn serve_art_allows_cross_origin_reads_only_for_the_apps_own_origin() {
    let dir = scratch_dir("cors");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1_cover.png"), b"x").unwrap();
    let with_origin = |origin: &str| serve_art(&dir, Request::builder().uri("/1_cover.png").header("Origin", origin).body(Vec::new()).unwrap());
    let app = with_origin("tauri://localhost");
    assert_eq!(app.headers().get("Access-Control-Allow-Origin").unwrap(), "tauri://localhost");
    assert_eq!(app.headers().get("Vary").unwrap(), "Origin");
    for remote in ["https://www.epicgames.com", "null", "https://accounts.google.com"] {
      let resp = with_origin(remote);
      assert_eq!(resp.status(), StatusCode::OK);
      assert!(resp.headers().get("Access-Control-Allow-Origin").is_none(), "{remote}");
      assert_eq!(resp.headers().get("X-Content-Type-Options").unwrap(), "nosniff");
    }
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn serve_art_rejects_windows_reserved_device_names() {
    let dir = scratch_dir("reserved");
    let _ = std::fs::create_dir_all(&dir);
    for name in ["CON.png", "nul.jpg", "Aux.webp", "COM1.png", "lpt9.png", "con.tar.png", "PRN.png"] {
      assert!(is_reserved_device_name(name), "{name}");
      #[cfg(not(windows))]
      {
        std::fs::write(dir.join(name), b"x").unwrap();
        let r = serve_art(&dir, Request::builder().uri(format!("/{name}")).body(Vec::new()).unwrap());
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "{name}");
      }
    }
    assert!(!is_reserved_device_name("COM0.png") && !is_reserved_device_name("console.png") && !is_reserved_device_name("1_cover.png"));
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn serve_art_rejects_disallowed_extension() {
    let dir = scratch_dir("badext");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x_portrait.exe"), b"nope").unwrap();
    assert_eq!(get(&dir, "/x_portrait.exe").status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn serve_art_strips_directory_traversal_to_a_bare_filename() {
    let dir = scratch_dir("traversal");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("etc_passwd.jpg"), b"jpgbytes").unwrap();
    // file_name() strips any leading path components, so this can only ever resolve inside art_dir.
    let resp = get(&dir, "/../../etc_passwd.jpg");
    assert_eq!(resp.status(), StatusCode::OK);
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn serve_art_rejects_disallowed_characters() {
    let dir = scratch_dir("chars");
    assert_eq!(get(&dir, "/x%2F..%2Fy.jpg").status(), StatusCode::NOT_FOUND);
  }

  #[test]
  fn serve_art_serves_cached_covers_ignoring_the_cache_busting_query_and_hides_markers() {
    let dir = scratch_dir("covers");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("10_cover.jpg"), b"jpgbytes").unwrap();
    std::fs::write(dir.join("10_cover.miss"), b"").unwrap();
    std::fs::write(dir.join("10_cover.jpg.part"), b"half").unwrap();
    assert_eq!(get(&dir, "/10_cover.jpg?v=123").status(), StatusCode::OK);
    assert_eq!(get(&dir, "/10_cover.miss").status(), StatusCode::NOT_FOUND);
    assert_eq!(get(&dir, "/10_cover.jpg.part").status(), StatusCode::NOT_FOUND);
    assert_eq!(get(&dir, "/..%2F10_cover.jpg").status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
  }

  #[test]
  fn serve_art_answers_a_width_with_a_smaller_copy_and_anything_else_with_the_original() {
    let dir = scratch_dir("widths");
    std::fs::create_dir_all(&dir).unwrap();
    let mut cover = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut cover).encode_image(&image::RgbImage::new(600, 900)).unwrap();
    std::fs::write(dir.join("10_cover.jpg"), &cover).unwrap();
    std::fs::write(dir.join("11_cover.jpg"), b"not a picture").unwrap();
    let width = |uri: &str| {
      let resp = get(&dir, uri);
      assert_eq!((resp.status(), resp.headers().get("Content-Type").unwrap().to_str().unwrap()), (StatusCode::OK, "image/jpeg"), "{uri}");
      image::load_from_memory(resp.body()).map(|p| p.width()).unwrap_or(0)
    };
    assert_eq!(width("/10_cover.jpg?v=1&w=480"), 480);
    assert_eq!(width("/10_cover.jpg?v=1&w=200"), 240, "a width snaps to the next step");
    assert_eq!(width("/10_cover.jpg?v=1&w=900"), 600, "above the ladder: the original");
    assert_eq!(width("/10_cover.jpg?v=1"), 600);
    assert_eq!(get(&dir, "/11_cover.jpg?w=240").body().as_ref(), b"not a picture", "a file that cannot be read as a picture is served as it is");
    assert_eq!(get(&dir, "/12_cover.jpg?w=240").status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
  }
}
