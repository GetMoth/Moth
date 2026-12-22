import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
const listen = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a), isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => listen(...a) }));

import type { MothApi } from "./MothApi";
import { tauriApi } from "./tauri";

type Fn = (...args: never[]) => unknown;
const call = (name: keyof MothApi, args: unknown[]) => (tauriApi[name] as unknown as (...a: unknown[]) => unknown)(...args);

/** [method, arguments, command name, payload]. Add a row when MothApi gains a method. */
const ROWS: [keyof MothApi, unknown[], string, unknown?][] = [
  ["getLiveStatus", [], "get_watch_status"],
  ["play", ["10"], "play", { appid: "10", confirmed: null, launch: null }],
  ["play", ["10", true], "play", { appid: "10", confirmed: true, launch: null }],
  ["play", ["10", undefined, { launch: false }], "play", { appid: "10", confirmed: null, launch: false }],
  ["playTimer", ["10"], "play_timer", { appid: "10" }],
  ["getLaunchSetup", ["10"], "get_launch_setup", { appid: "10" }],
  ["setLaunchProgram", ["10", "/g/x", "-w"], "set_launch_program", { appid: "10", program: "/g/x", args: "-w" }],
  ["resetLaunchProgram", ["10"], "reset_launch_program", { appid: "10" }],
  ["pickLaunchProgram", ["10"], "pick_launch_program", { appid: "10" }],
  ["getLaunchers", [], "get_launchers"],
  ["setLauncherUse", ["heroic", false], "set_launcher_use", { id: "heroic", on: false }],
  ["chooseLauncherFolder", ["lutris"], "choose_launcher_folder", { id: "lutris" }],
  ["forgetLauncherFolder", ["lutris"], "forget_launcher_folder", { id: "lutris" }],
  ["playWithProton", ["10", "/p/GE"], "play_with_proton", { appid: "10", proton: "/p/GE" }],
  ["getProtonStatus", [], "get_proton_status"],
  ["getWindowsSupport", [], "get_windows_support"],
  ["getUmuHelp", [], "get_umu_help"],
  ["startFresh", ["10"], "start_fresh", { appid: "10" }],
  ["setLaunchAdvanced", ["10", "A=1", null], "set_launch_advanced", { appid: "10", env: "A=1", proton: null }],
  ["checkLaunchEnv", ["A=1"], "check_launch_env", { env: "A=1" }],
  ["openProtonDb", ["1145360"], "open_protondb", { steamId: "1145360" }],
  ["openUmuPage", [], "open_umu_page"],
  ["getHousekeeping", ["10"], "get_housekeeping", { appid: "10" }],
  ["openInstallFolder", ["10"], "open_install_folder", { appid: "10" }],
  ["uninstallGame", ["10"], "uninstall_game", { appid: "10" }],
  ["removeFromInstalled", ["10"], "remove_from_installed", { appid: "10" }],
  ["showInStore", ["10"], "show_in_store", { appid: "10" }],
  ["installGame", ["10"], "install_game", { appid: "10" }],
  ["getSaveBackup", ["10"], "get_save_backup", { appid: "10" }],
  ["backUpSavesNow", ["10"], "back_up_saves_now", { appid: "10" }],
  ["openSaveBackupFolder", ["10"], "open_save_backup_folder", { appid: "10" }],
  ["openLudusavi", [], "open_ludusavi"],
  ["getSaveBackupSettings", [], "get_save_backup_settings"],
  ["setSaveBackups", [true], "set_save_backups", { on: true }],
  ["chooseLudusavi", [], "choose_ludusavi"],
  ["forgetLudusavi", [], "forget_ludusavi"],
  ["openLudusaviPage", [], "open_ludusavi_page"],
  ["getEmulation", [], "get_emulation"],
  ["addEmuFolder", ["snes"], "add_emu_folder", { system: "snes" }],
  ["removeEmuFolder", ["/g/snes"], "remove_emu_folder", { path: "/g/snes" }],
  ["setEmuDefault", ["ps1", "retroarch"], "set_emu_default", { system: "ps1", emulator: "retroarch" }],
  ["setEmuGameEmulator", ["emu:ps1:x", null], "set_emu_game_emulator", { appid: "emu:ps1:x", emulator: null }],
  ["scanEmulated", [], "scan_emulated"],
  ["getCloudLinks", ["10"], "get_cloud_links", { appid: "10" }],
  ["addCloudLink", ["10", "https://x"], "add_cloud_link", { appid: "10", link: "https://x" }],
  ["removeCloudLink", ["10", "xbox_cloud"], "remove_cloud_link", { appid: "10", service: "xbox_cloud" }],
  ["playCloud", ["10", "xbox_cloud"], "play_cloud", { appid: "10", service: "xbox_cloud" }],
  ["getRemotePlayQuestions", [], "get_remote_play_questions"],
  ["answerRemotePlay", [3, "10"], "answer_remote_play", { id: 3, appid: "10" }],
  ["discardRemotePlay", [3], "discard_remote_play", { id: 3 }],
  ["getRemotePlayButtons", ["10"], "get_remote_play_buttons", { appid: "10" }],
  ["playRemote", ["10", "ps_remote_play"], "play_remote", { appid: "10", streamer: "ps_remote_play" }],
  ["getExperimental", [], "get_experimental"],
  ["setExperimental", [true], "set_experimental", { on: true }],
  ["setConnectorOff", ["gog", true], "set_connector_off", { store: "gog", off: true }],
  ["getConnectCopy", ["playstation"], "get_connect_copy", { id: "playstation" }],
  ["openConnectorPage", ["ea"], "open_connector_page", { id: "ea" }],
  ["startNintendoLogin", [], "start_nintendo_login"],
  ["connectExperimental", ["playstation", "x"], "connect_experimental", { id: "playstation", pasted: "x" }],
  ["syncExperimental", ["nintendo"], "sync_experimental", { id: "nintendo" }],
  ["disconnectExperimental", ["nintendo"], "disconnect_experimental", { id: "nintendo" }],
  ["livePause", [], "live_pause"],
  ["liveResume", [], "live_resume"],
  ["liveStop", [], "live_stop"],
  ["liveDiscard", [], "live_discard"],
  ["liveSwap", ["10"], "live_swap", { appid: "10" }],
  ["undo", ["tok"], "undo_change", { token: "tok" }],
  ["keepUndoTokens", [["a", "b"]], "keep_undo_tokens", { tokens: ["a", "b"] }],
  ["getTonightView", [], "get_tonight_view"],
  ["getComingUp", [], "get_coming_up"],
  ["getUpcomingReleases", [], "get_upcoming_releases"],
  ["queueMove", ["10", 2], "tonight_queue_move", { appid: "10", toIndex: 2 }],
  ["queueAdd", ["10"], "tonight_queue_add", { appid: "10" }],
  ["queueRemove", ["10"], "tonight_queue_remove", { appid: "10" }],
  ["setGamesAtOnce", [3], "tonight_set_games_at_once", { count: 3 }],
  ["setPlanPin", ["10", 1], "tonight_set_pin", { appid: "10", lane: 1 }],
  ["setPlanDue", ["10", "2026-10-20"], "tonight_set_due", { appid: "10", due: "2026-10-20" }],
  ["setPlanDueRelease", ["10", "900"], "tonight_set_due_release", { appid: "10", releaseAppid: "900" }],
  ["setGoalBefore", [["10", "11"], "900"], "tonight_set_goal_before", { appids: ["10", "11"], releaseAppid: "900" }],
  ["getReleaseMoved", [], "get_release_moved"],
  ["getSavedViews", [], "get_saved_views"],
  ["saveView", ["Short ones", "hours", "grid", { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" }], "save_view", { name: "Short ones", sort: "hours", mode: "grid", filters: { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" } }],
  ["updateView", ["a", "hours", "list", { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" }], "update_view", { id: "a", sort: "hours", mode: "list", filters: { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" } }],
  ["renameView", ["a", "New"], "rename_view", { id: "a", name: "New" }],
  ["deleteView", ["a"], "delete_view", { id: "a" }],
  ["orderViews", [["b", "a"]], "order_views", { ids: ["b", "a"] }],
  ["releaseMovedSeen", ["10"], "release_moved_seen", { appid: "10" }],
  ["setGoalHours", [14], "tonight_set_goal", { hours: 14 }],
  ["previewPlan", [30, 2], "preview_plan", { hours: 30, lanes: 2 }],
  ["setNightReminder", ["2026-10-14", "10"], "tonight_set_reminder", { day: "2026-10-14", appid: "10" }],
  ["setReleaseAlert", ["10", true], "tonight_set_alert", { appid: "10", on: true }],
  ["getLibraryView", [], "get_library_view"],
  ["getLibraryShelves", [], "get_library_shelves"],
  ["getGameCard", ["10"], "get_game_card", { appid: "10" }],
  ["getCardSessions", ["10", 60], "get_card_sessions", { appid: "10", limit: 60 }],
  ["getSwapView", [], "get_swap_view"],
  ["getLogSessionView", [], "get_log_session_view"],
  ["listLicences", [], "list_licences"],
  ["importLicence", ["MOTH-LICENCE-1.a.b"], "import_licence", { token: "MOTH-LICENCE-1.a.b" }],
  ["loadLicenceFile", [], "load_licence_file"],
  ["importDroppedLicence", [], "import_dropped_licence"],
  ["importThemePack", ["void", "QQ=="], "import_theme_pack", { theme: "void", pack: "QQ==" }],
  ["themePack", ["void"], "theme_pack", { theme: "void" }],
  ["downloadThemePacks", [], "download_theme_packs"],
  ["getAddGameView", ["hades"], "get_add_game_view", { query: "hades" }],
  ["setGameStatus", ["10", "playing"], "library_set_status", { appid: "10", status: "playing" }],
  ["setGameStatus", ["10", "finished", true], "library_set_status", { appid: "10", status: "finished", beforeMoth: true }],
  ["setFinishedBeforeMoth", ["10", true], "library_set_finished_before_moth", { appid: "10", on: true }],
  ["setUpNext", ["10", true], "library_set_up_next", { appid: "10", on: true }],
  ["moveToFront", ["10"], "library_move_to_front", { appid: "10" }],
  ["setGameAlert", ["10", false], "library_set_release_alert", { appid: "10", on: false }],
  ["setGamePin", ["10", null], "library_set_pin", { appid: "10", lane: null }],
  ["setGameDue", ["10", null], "library_set_due", { appid: "10", due: null }],
  ["setGameGoal", ["10", "new_run", "main"], "library_set_goal", { appid: "10", mode: "new_run", length: "main" }],
  ["fixHours", ["10", { kind: "x" }], "library_fix_hours", { appid: "10", fix: { kind: "x" } }],
  ["setMainTime", ["10", 12.5], "library_set_main_time", { appid: "10", hours: 12.5 }],
  ["setLengthChoice", ["10", "extras"], "library_set_length_choice", { appid: "10", length: "extras" }],
  ["resolveStoreHours", ["10", "11", "Steam", 90, "fix"], "library_store_check", { appid: "10", copyAppid: "11", store: "Steam", storeMinutes: 90, action: "fix" }],
  ["setCopyOwnership", ["10", "gog:1", "physical"], "library_set_copy_ownership", { appid: "10", copyAppid: "gog:1", kind: "physical" }],
  ["hideGame", ["10", "dont_want"], "library_hide", { appid: "10", reason: "dont_want" }],
  ["showGameAgain", ["10"], "library_show_again", { appid: "10" }],
  ["getAddCopyCandidates", ["10", "ha"], "get_add_copy_candidates", { appid: "10", query: "ha" }],
  ["addCopy", ["10", "11"], "library_add_copy", { appid: "10", other: "11" }],
  ["splitCopy", ["10", "gog:1"], "library_split_copy", { appid: "10", copyAppid: "gog:1" }],
  ["createShelf", ["Co-op"], "library_create_shelf", { name: "Co-op" }],
  ["deleteShelf", ["Co-op"], "library_delete_shelf", { name: "Co-op" }],
  ["addToShelf", ["Co-op", ["10"]], "library_shelf_add", { name: "Co-op", appids: ["10"] }],
  ["removeFromShelf", ["Co-op", ["10"]], "library_shelf_remove", { name: "Co-op", appids: ["10"] }],
  ["bulkUpdate", [["10"], { kind: "hide" }], "library_bulk", { appids: ["10"], action: { kind: "hide" } }],
  ["logSession", [{ appid: "10" }], "library_log_session", { entry: { appid: "10" } }],
  ["addGame", ["Hades", "10", "library"], "library_add_game", { name: "Hades", appid: "10", to: "library" }],
  ["getPendingPlacements", [], "get_pending_placements"],
  ["checkPlacement", ["id", []], "check_placement", { id: "id", days: [] }],
  ["placeStoreHours", ["id", []], "place_store_hours", { id: "id", days: [] }],
  ["markNotPlay", ["id"], "mark_not_play", { id: "id" }],
  ["placeAllSuggested", ["g"], "place_all_suggested", { group: "g" }],
  ["getArrivals", [], "get_arrivals"],
  ["answerArrivals", ["Epic|2026-09-01", "before"], "answer_arrivals", { id: "Epic|2026-09-01", verdict: "before" }],
  ["getFillHours", [], "get_fill_hours", { appid: null }],
  ["getFillHours", ["10"], "get_fill_hours", { appid: "10" }],
  ["answerFillHoursBatch", [[{ appid: "10", hours: 12.5 }, { appid: "11", hours: 3 }]], "answer_fill_hours_batch", { entries: [{ appid: "10", hours: 12.5 }, { appid: "11", hours: 3 }] }],
  ["dismissFillHours", ["10"], "dismiss_fill_hours", { appid: "10" }],
  ["getUnmatched", [], "get_unmatched"],
  ["getUnmatchedCandidates", ["/g/Hades", "had"], "get_unmatched_candidates", { id: "/g/Hades", query: "had" }],
  ["resolveUnmatched", ["/g/Hades", { kind: "new_game", name: "Hades" }], "resolve_unmatched", { id: "/g/Hades", game: { kind: "new_game", name: "Hades" } }],
  ["ignoreUnmatched", ["/g/Hades"], "ignore_unmatched", { id: "/g/Hades" }],
  ["getChoiceQuestions", [], "get_choice_questions"],
  ["answerChoice", ["q1", "a", "*"], "answer_choice", { id: "q1", option: "a", remember: "*" }],
  ["getRememberedChoices", [], "get_remembered_choices"],
  ["forgetChoice", ["psn_account", "game:7"], "forget_choice", { kind: "psn_account", scope: "game:7" }],
  ["undoDecided", ["3"], "undo_decided", { id: "3" }],
  ["getNightsView", [], "get_nights_view", { week: null }],
  ["getNightsView", [2], "get_nights_view", { week: 2 }],
  ["getDaySessions", ["2026-09-03"], "get_day_sessions", { date: "2026-09-03" }],
  ["getYearView", [], "get_year_view", { query: null }],
  ["getYearView", [{ window: "month" }], "get_year_view", { query: { window: "month" } }],
  ["editYearSession", [{ kind: "x" }], "year_session_edit", { edit: { kind: "x" }, query: null }],
  ["editYearSession", [{ kind: "x" }, { window: "year" }], "year_session_edit", { edit: { kind: "x" }, query: { window: "year" } }],
  ["getRewindView", [{ kind: "year", year: 2026 }], "get_rewind_view", { scope: { kind: "year", year: 2026 } }],
  ["getRewindView", [{ kind: "month", year: 2026, month: 8 }], "get_rewind_view", { scope: { kind: "month", year: 2026, month: 8 } }],
  ["getRewindMonths", [], "get_rewind_months"],
  ["listSavedRewinds", [], "list_saved_rewinds"],
  ["rebuildRewind", [{ kind: "month", year: 2026, month: 8 }], "rebuild_rewind", { scope: { kind: "month", year: 2026, month: 8 } }],
  ["getRewindNudges", [], "get_rewind_nudges"],
  ["dismissRewindNudge", ["rewind:2026-08"], "dismiss_rewind_nudge", { key: "rewind:2026-08" }],
  ["getCoverUrls", [], "get_cover_urls"],
  ["getArtReport", [], "get_art_report"],
  ["getCoverControls", ["10"], "get_cover_controls", { appid: "10" }],
  ["changeCover", ["10"], "change_cover", { appid: "10" }],
  ["removeCustomCover", ["10"], "remove_custom_cover", { appid: "10" }],
  ["searchCoverOptions", ["10"], "search_cover_options", { appid: "10" }],
  ["searchSgdbCoverOptions", ["10"], "search_sgdb_cover_options", { appid: "10" }],
  ["chooseCover", ["10", "sgdb", 2], "choose_cover", { appid: "10", source: "sgdb", index: 2 }],
  ["saveShareImage", [new Blob([new Uint8Array([137, 80, 78, 71])]), "moth-rewind-2026.png"], "save_share_image", { png: "iVBORw==", suggestedName: "moth-rewind-2026.png" }],
  ["copyShareImage", [new Blob([new Uint8Array([137, 80, 78, 71])])], "copy_share_image", { png: "iVBORw==" }],
  ["getSettingsView", [], "get_settings_view"],
  ["setSetting", ["week_start", "sunday"], "set_setting", { key: "week_start", value: "sunday" }],
  ["setDisplayName", ["Mira"], "set_display_name", { name: "Mira", firstRun: null }],
  ["setDisplayName", ["Mira", { firstRun: true }], "set_display_name", { name: "Mira", firstRun: true }],
  ["setHandle", ["mira.plays"], "set_handle", { handle: "mira.plays" }],
  ["openLink", ["https://example.com"], "open_link", { url: "https://example.com" }],
  ["deferUpdate", [], "defer_update"],
  ["getCountRequest", [], "get_count_request"],
  ["answerCount", [false], "answer_count", { on: false }],
  ["chooseAvatar", [], "choose_avatar", { firstRun: null }],
  ["chooseAvatar", [{ firstRun: true }], "choose_avatar", { firstRun: true }],
  ["clearAvatar", [], "clear_avatar", { firstRun: null }],
  ["getShellPrefs", [], "get_shell_prefs"],
  ["uiCopy", [], "ui_copy"],
  ["setDeviceLocale", ["de-DE"], "set_device_locale", { locale: "de-DE" }],
  ["getPlatformHints", [], "get_platform_hints"],
  ["getComingBack", ["570"], "get_coming_back", { appid: "570" }],
  ["getDataCopyNotice", [], "get_data_copy_notice"],
  ["getHltbNotice", [], "get_hltb_notice"],
  ["dismissDataCopyNotice", [], "dismiss_data_copy_notice"],
  ["getStarNudge", [], "get_star_nudge"],
  ["starStart", [true], "star_start", { openBrowser: true }],
  ["starStatus", [], "star_status"],
  ["starCancel", [], "star_cancel"],
  ["dismissStarNudge", [], "dismiss_star_nudge"],
  ["getWatcherNotice", [], "get_watcher_notice"],
  ["restartWatcher", [], "restart_watcher"],
  ["openSupportLink", [], "open_support_link"],
  ["recordProblem", ["boom", "stack"], "record_problem", { message: "boom", detail: "stack" }],
  ["getCrashOffer", [], "get_crash_offer"],
  ["getRepairBanner", [], "get_repair_banner"],
  ["getUpdateView", [], "get_update_view"],
  ["checkForUpdate", [], "check_for_update"],
  ["installUpdate", [], "install_update"],
  ["getWhatsNew", [], "get_whats_new"],
  ["dismissWhatsNew", [], "dismiss_whats_new"],
  ["takeUpdateNotice", [], "take_update_notice"],
  ["getProblemsView", [], "get_problems_view"],
  ["buildReportPreview", ["note", "id"], "build_report_preview", { note: "note", problem: "id" }],
  ["buildReportPreview", [], "build_report_preview", { note: null, problem: null }],
  ["saveReportToFile", ["note"], "save_report_to_file", { note: "note", problem: null }],
  ["sendReport", [undefined, "id"], "send_report", { note: null, problem: "id" }],
  ["openReportIssue", ["id"], "open_report_issue", { problem: "id" }],
  ["getAutoReportsView", [], "get_auto_reports_view"],
  ["confirmAutoReports", [], "confirm_auto_reports"],
  ["clearReportHistory", [], "clear_report_history"],
  ["getSentReportPreview", ["a|b"], "get_sent_report_preview", { id: "a|b" }],
  ["saveSentReportToFile", ["a|b"], "save_sent_report_to_file", { id: "a|b" }],
  ["getSelfCheckView", [], "get_self_check_view"],
  ["runSelfCheck", [true], "run_self_check", { online: true }],
  ["exportDeveloperBundle", [false], "export_developer_bundle", { includeTitles: false }],
  ["getTestingView", [], "get_testing_view"],
  ["setDeveloperTools", [true], "set_developer_tools", { on: true }],
  ["setTestLabel", ["W5"], "set_test_label", { label: "W5" }],
  ["markTest", ["odd"], "mark_test", { note: "odd" }],
  ["answerCrashOffer", [true], "answer_crash_offer", { never: true }],
  ["openFeatureRequest", [], "open_feature_request"],
  ["getLongSessions", [], "get_long_sessions"],
  ["keepLongSession", [42], "keep_long_session", { id: 42 }],
  ["setTonightBudget", [1, "1 hour"], "set_tonight_budget", { hours: 1, label: "1 hour" }],
  ["getPublicPageView", [], "get_public_page_view"],
  ["replaySetup", [], "replay_setup"],
  ["getFirstRunCopy", [], "get_first_run_copy"],
  ["getFirstRunView", [], "get_first_run_view"],
  ["getFirstRunStep", [], "get_first_run_step"],
  ["setFirstRunStep", [3], "set_first_run_step", { step: 3, hoursPerWeek: null, weekStart: null }],
  ["setFirstRunStep", [4, { hoursPerWeek: 12, weekStart: "sunday" }], "set_first_run_step", { step: 4, hoursPerWeek: 12, weekStart: "sunday" }],
  ["steamLoginStart", [], "steam_login_start"],
  ["steamLoginCancel", [], "steam_login_cancel"],
  ["steamConnectProfile", ["mira"], "steam_connect_profile", { input: "mira" }],
  ["steamQrStart", [], "steam_qr_start"],
  ["steamQrPoll", [], "steam_qr_poll"],
  ["steamQrCancel", [], "steam_qr_cancel"],
  ["getFirstRunEvenings", [12, "sunday"], "get_first_run_evenings", { hoursPerWeek: 12, weekStart: "sunday" }],
  ["finishFirstRun", [["1", "2"], true, 8, "monday"], "finish_first_run", { picks: ["1", "2"], startFirst: true, hoursPerWeek: 8, weekStart: "monday" }],
  ["skipFirstRun", [], "skip_first_run"],
  ["getSteamLibrary", [], "first_run_steam_library"],
  ["rescanSteamLibrary", [], "first_run_steam_rescan"],
  ["pickSteamAccount", ["76561198000000001"], "first_run_steam_pick", { accountId: "76561198000000001" }],
  ["chooseSteamFolder", [], "first_run_steam_choose_folder"],
  ["acceptSteamLibrary", [], "first_run_steam_accept"],
  ["skipSteamLibrary", [], "first_run_steam_skip"],
  ["openSteamClient", [], "open_steam_client"],
  ["getStoreLocalRead", ["gog"], "first_run_store_read", { store: "gog" }],
  ["getPermissionView", [{ kind: "release", appid: "10" }], "get_permission_view", { kind: "release", appid: "10", day: null }],
  ["answerNotificationPermission", [], "answer_notification_permission"],
  ["importFile", ["csv"], "import_file", { kind: "csv" }],
  ["importFile", ["bottles", true], "import_file", { kind: "bottles", pick: true }],
  ["resolveCsvImportMatch", ["tok", "hades", "local:b", "process:csv:hades"], "resolve_csv_import_match", { token: "tok", key: "hades", choice: "local:b", remember: "process:csv:hades" }],
  ["exportFile", ["backup"], "export_file", { kind: "backup" }],
  ["deleteAllData", ["DELETE"], "delete_all_data", { confirm: "DELETE" }],
  ["restartApp", [], "restart_app"],
  ["setSteamCredentials", ["KEY", "ID"], "set_steam_credentials", { apiKey: "KEY", steamId: "ID" }],
  ["getSteamSetup", [], "get_steam_setup"],
  ["getSgdbKeySaved", [], "get_sgdb_key_saved"],
  ["setSgdbKey", ["K"], "set_sgdb_key", { apiKey: "K" }],
  ["clearSgdbKey", [], "clear_sgdb_key"],
  ["getIgdbKeySaved", [], "get_igdb_key_saved"],
  ["setIgdbKey", ["ID", "SECRET"], "set_igdb_key", { clientId: "ID", clientSecret: "SECRET" }],
  ["clearIgdbKey", [], "clear_igdb_key"],
  ["getDeals", [], "get_deals"],
  ["refreshDeals", [], "refresh_deals"],
  ["getPricesSetup", [], "get_prices_setup"],
  ["setItadKey", ["KEY"], "set_itad_key", { key: "KEY" }],
  ["clearItadKey", [], "clear_itad_key"],
  ["setPricesCountry", ["DE"], "set_prices_country", { country: "DE" }],
  ["setPricesShops", [["GOG"]], "set_prices_shops", { shops: ["GOG"] }],
  ["setStoreKey", ["itch", "KEY"], "set_store_key", { store: "itch", key: "KEY" }],
  ["getStoreSetup", ["xbox"], "get_store_setup", { store: "xbox" }],
  ["getStoreLoginUrl", ["gog"], "get_store_login_url", { store: "gog" }],
  ["openStoreLogin", ["gog"], "open_store_login", { store: "gog" }],
  ["storeLoginStart", ["epic"], "store_login_start", { store: "epic" }],
  ["storeLoginCancel", [], "store_login_cancel"],
  ["connectStore", ["gog", "CODE"], "connect_store", { store: "gog", code: "CODE" }],
  ["disconnectStore", ["gog"], "disconnect_store", { store: "gog" }],
  ["syncLibrary", [], "sync_library"],
  ["getPhoneGames", [], "get_phone_games"],
  ["getPhoneFound", [], "get_phone_found"],
  ["addPhoneGames", [[{ package: "a.b", label: "A", choice: { kind: "new_game" } }]], "add_phone_games", { items: [{ package: "a.b", label: "A", choice: { kind: "new_game" } }] }],
  ["dismissPhoneApps", [["a.b"]], "dismiss_phone_apps", { packages: ["a.b"] }],
  ["restorePhoneApps", [["a.b"]], "restore_phone_apps", { packages: ["a.b"] }],
  ["setPhoneGame", ["game.a", "local:a"], "set_phone_game", { package: "game.a", appid: "local:a" }],
  ["removePhoneGame", ["game.a"], "remove_phone_game", { package: "game.a" }],
  ["openUsageSettings", [], "open_usage_settings"],
  ["syncPhoneUsage", [], "sync_phone_usage"],
  ["getSyncView", [], "get_sync_view"],
  ["getSessionTwins", [], "get_session_twins"],
  ["resolveSessionTwins", [["da:1", "db:1"], "merge"], "resolve_session_twins", { members: ["da:1", "db:1"], choice: "merge", remove: null }],
  ["resolveSessionTwins", [["da:1", "db:1"], "remove", "db:1"], "resolve_session_twins", { members: ["da:1", "db:1"], choice: "remove", remove: "db:1" }],
  ["getSyncStatus", [], "get_sync_status"],
  ["askSyncResend", ["db"], "ask_sync_resend", { device: "db" }],
  ["renameSyncDevice", ["this", "Den PC"], "rename_sync_device", { id: "this", name: "Den PC" }],
  ["forgetSyncDevice", ["db"], "forget_sync_device", { id: "db" }],
  ["forgetSyncDevice", ["db", true], "forget_sync_device", { id: "db", rotate: true }],
  ["syncUseDetectedFolder", [], "sync_use_detected_folder"],
  ["syncNetworkToggle", [true], "sync_network_toggle", { on: true }],
  ["mergeIdenticalTwins", [], "merge_identical_twins"],
  ["pickSyncFolder", [], "sync_pick_folder"],
  ["clearSyncFolder", [], "sync_clear_folder"],
  ["setSyncNetwork", [true, ["10.0.0.5"]], "sync_lan_set", { listen: true, peers: ["10.0.0.5"] }],
  ["connectDrive", [], "drive_connect"],
  ["disconnectDrive", [], "drive_disconnect"],
  ["syncDevicesNow", [], "sync_now"],
  ["showSyncCode", [], "sync_show_code"],
  ["enterSyncCode", ["abc"], "sync_enter_code", { code: "abc" }],
  ["rotateSyncCode", [], "sync_rotate_code"],
  ["pairingOpen", ["show"], "pairing_open", { mode: "show" }],
  ["pairingStatus", [], "pairing_status"],
  ["pairingJoin", ["K7QM-2XDF"], "pairing_join", { text: "K7QM-2XDF" }],
  ["pairingAct", ["combine"], "pairing_act", { action: "combine" }],
  ["scanPairingCode", [], "pairing_scan"],
  ["openCameraSettings", [], "pairing_open_camera_settings"],
  ["pairingOnWifi", [], "pairing_on_wifi"],
  ["openWifiSettings", [], "pairing_open_wifi_settings"],
  ["folderPairingOpen", [], "folder_pairing_open"],
  ["folderPairingShow", [], "folder_pairing_show"],
  ["folderPairingJoin", ["K7QM-2XDF"], "folder_pairing_join", { code: "K7QM-2XDF" }],
  ["folderPairingStatus", [], "folder_pairing_status"],
  ["folderPairingCancel", [], "folder_pairing_cancel"],
  ["syncStore", ["gog"], "sync_store", { store: "gog" }],
  ["cancelSync", [], "cancel_sync"],
  ["scanInstalled", [], "scan_installed"],
  ["getGameFolders", [], "get_game_folders"],
  ["addGameFolder", [], "add_game_folder"],
  ["removeGameFolder", ["/home/m/Games"], "remove_game_folder", { path: "/home/m/Games" }],
  ["pickGameLocation", ["program"], "pick_game_location", { kind: "program" }],
  ["clearGameLocation", [], "clear_game_location"],
  ["addManualGame", ["Dwarf Fortress", true], "library_add_manual_game", { name: "Dwarf Fortress", useLocation: true }],
];

beforeEach(() => {
  invoke.mockReset();
  listen.mockReset();
  invoke.mockResolvedValue("result");
});

describe("tauriApi commands", () => {
  it.each(ROWS)("%s calls %s with the right arguments", async (method, args, command, payload) => {
    await expect(call(method, args)).resolves.toBe("result");
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith(command, ...(payload === undefined ? [] : [payload]));
  });

  it("has a row for every method", () => {
    const covered = new Set(ROWS.map((r) => r[0]));
    const skipped = new Set(["platform", "onTrayAction", "onLiveChanged", "onDayChanged", "onCoversChanged", "onCoversProgress", "onSyncProgress", "onDataChanged", "onStoreConnected", "onInstalledChanged", "onLaunchFailed", "onCloudSessionEnded", "onRemotePlayEnded", "onFileDrag", "onUpdateFailed", "shareShareImage"]);
    const missing = Object.entries(tauriApi)
      .filter(([k, v]) => typeof (v as Fn) === "function" && !skipped.has(k) && !covered.has(k as keyof MothApi))
      .map(([k]) => k);
    expect(missing).toEqual([]);
  });
});

describe("tauriApi events", () => {
  it("passes tray payloads through and stops listening when unsubscribed", async () => {
    const unlisten = vi.fn();
    let handler: (e: { payload: unknown }) => void = () => undefined;
    listen.mockImplementation((_event: string, h: typeof handler) => {
      handler = h;
      return Promise.resolve(unlisten);
    });
    const seen: unknown[] = [];
    const off = tauriApi.onTrayAction((a) => seen.push(a));
    expect(listen).toHaveBeenCalledWith("tray-action", expect.any(Function));
    handler({ payload: "swap" });
    expect(seen).toEqual(["swap"]);
    await Promise.resolve();
    off();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("survives a listen that rejects, with no unhandled rejection", async () => {
    listen.mockImplementation(() => Promise.reject(new Error("no event bridge")));
    const off = tauriApi.onTrayAction(() => undefined);
    await new Promise((r) => setTimeout(r, 10));
    expect(() => off()).not.toThrow();
  });

  it("calls a live-changed callback without the payload", () => {
    listen.mockImplementation((_event: string, h: (e: { payload: unknown }) => void) => {
      h({ payload: { ignored: true } });
      return Promise.resolve(() => undefined);
    });
    const cb = vi.fn();
    tauriApi.onLiveChanged(cb);
    expect(listen).toHaveBeenCalledWith("live-changed", expect.any(Function));
    expect(cb).toHaveBeenCalledWith();
  });

  it("passes sync-progress payloads through", () => {
    const payload = { store: "steam", phase: "rarity", done: 31, total: 72, text: "Rarity 31 of 72", chip: "Refreshing…" };
    listen.mockImplementation((_event: string, h: (e: { payload: unknown }) => void) => {
      h({ payload });
      return Promise.resolve(() => undefined);
    });
    const cb = vi.fn();
    tauriApi.onSyncProgress(cb);
    expect(listen).toHaveBeenCalledWith("sync-progress", expect.any(Function));
    expect(cb).toHaveBeenCalledWith(payload);
  });

  it("passes file-drag payloads through, positions and no paths", () => {
    const payload = { kind: "drop", x: 120.5, y: 64 };
    listen.mockImplementation((_event: string, h: (e: { payload: unknown }) => void) => {
      h({ payload });
      return Promise.resolve(() => undefined);
    });
    const cb = vi.fn();
    tauriApi.onFileDrag(cb);
    expect(listen).toHaveBeenCalledWith("file-drag", expect.any(Function));
    expect(cb).toHaveBeenCalledWith(payload);
  });

  it("passes the update-failed sentence through", () => {
    const payload = "The update didn't install (error 2). Press Update to try again.";
    listen.mockImplementation((_event: string, h: (e: { payload: unknown }) => void) => {
      h({ payload });
      return Promise.resolve(() => undefined);
    });
    const cb = vi.fn();
    tauriApi.onUpdateFailed(cb);
    expect(listen).toHaveBeenCalledWith("update-failed", expect.any(Function));
    expect(cb).toHaveBeenCalledWith(payload);
  });

  it("passes store-connected payloads through", () => {
    const payload = { store: "gog", ok: true, message: "GOG connected." };
    listen.mockImplementation((_event: string, h: (e: { payload: unknown }) => void) => {
      h({ payload });
      return Promise.resolve(() => undefined);
    });
    const cb = vi.fn();
    tauriApi.onStoreConnected(cb);
    expect(listen).toHaveBeenCalledWith("store-connected", expect.any(Function));
    expect(cb).toHaveBeenCalledWith(payload);
  });

  it("passes launch failures through", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onLaunchFailed(() => undefined);
    expect(listen).toHaveBeenCalledWith("launch-failed", expect.any(Function));
  });

  it("passes the end of a Remote Play stream through", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onRemotePlayEnded(() => undefined);
    expect(listen).toHaveBeenCalledWith("remote-play-ended", expect.any(Function));
  });

  it("passes the end of a cloud session through", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onCloudSessionEnded(() => undefined);
    expect(listen).toHaveBeenCalledWith("cloud-session-ended", expect.any(Function));
  });

  it("refreshes on the installed-changed event", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onInstalledChanged(() => undefined);
    expect(listen).toHaveBeenCalledWith("installed-changed", expect.any(Function));
  });

  it("refetches on the data-changed event", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onDataChanged(() => undefined);
    expect(listen).toHaveBeenCalledWith("data-changed", expect.any(Function));
  });

  it("refreshes covers on the covers-changed event", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onCoversChanged(() => undefined);
    expect(listen).toHaveBeenCalledWith("covers-changed", expect.any(Function));
  });

  it("follows a running fill on the covers-progress event", () => {
    listen.mockResolvedValue(() => undefined);
    tauriApi.onCoversProgress(() => undefined);
    expect(listen).toHaveBeenCalledWith("covers-progress", expect.any(Function));
  });

  it("unlistens at once when unsubscribed before the listener is ready", async () => {
    const unlisten = vi.fn();
    listen.mockResolvedValue(unlisten);
    const off = tauriApi.onLiveChanged(() => undefined);
    off();
    await Promise.resolve();
    await Promise.resolve();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });
});

describe("tauriApi shareShareImage", () => {
  const png = new Blob([new Uint8Array([137, 80, 78, 71])], { type: "image/png" });

  it("a real share_with_system error reaches the caller instead of reading as unsupported", async () => {
    invoke.mockRejectedValue("could not prepare the image: disk full");
    await expect(tauriApi.shareShareImage(png, "week")).rejects.toBe("could not prepare the image: disk full");
  });

  it("shared stops there, and unsupported falls through to the browser share", async () => {
    invoke.mockResolvedValue("shared");
    await expect(tauriApi.shareShareImage(png, "week")).resolves.toBe("shared");
    invoke.mockResolvedValue("unsupported");
    await expect(tauriApi.shareShareImage(png, "week")).resolves.toBe("unsupported");
  });
});
