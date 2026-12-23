use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use tauri_plugin_notification::NotificationExt;

use crate::{bridge, dateutil, planner, repo};

use super::debug::WatchDebug;

pub(super) struct WatchCtx<'a> {
    data_dir: &'a Path,
    app_handle: Option<&'a tauri::AppHandle>,
}

/// Runs the once-per-calendar-day wishlist release-alert check (MOTH_V2_SPEC.md Phase 8), returning the date to remember; only advances past `last_alert_check_date` on success, so a transient failure retries the same day.
pub(super) fn check_daily_wishlist_alerts(conn: &Connection, data_dir: &Path, app_handle: Option<&tauri::AppHandle>, today_str: &str, last_alert_check_date: Option<String>) -> Option<String> {
    if last_alert_check_date.as_deref() == Some(today_str) {
        return last_alert_check_date;
    }
    let ctx = WatchCtx { data_dir, app_handle };
    match check_wishlist_release_alerts(conn, &ctx, today_str) {
        Ok(()) => Some(today_str.to_string()),
        Err(e) => {
            eprintln!("wishlist release-alert check failed (non-fatal): {e}");
            last_alert_check_date
        }
    }
}

pub(super) fn check_wishlist_release_alerts(conn: &Connection, ctx: &WatchCtx, today: &str) -> anyhow::Result<()> {
    let Some(app_handle) = ctx.app_handle else { return Ok(()) };
    let uuid = repo::current_user(conn)?;
    if !repo::load_settings_toggles(conn, &uuid)?.get("notify_release_alerts").copied().unwrap_or(false) {
        return Ok(());
    }
    let prefs = repo::load_prefs(conn, &uuid)?;
    if prefs.wishlist_alerts.is_empty() {
        return Ok(());
    }
    let release_dates = bridge::read_release_dates(ctx.data_dir)?;
    let names = repo::load_local_games(conn)?;
    let today_date = dateutil::parse_date(today);
    for appid in &prefs.wishlist_alerts {
        let Some(entry) = release_dates.get(appid) else { continue };
        let Some(release_date) = planner::parse_steam_release_date(&entry.date) else { continue };
        if release_date > today_date {
            continue;
        }
        let kind = format!("wishlist_release:{appid}");
        if repo::notification_exists(conn, &uuid, &kind)? {
            continue;
        }
        let name = names.get(appid).cloned().unwrap_or_else(|| appid.clone());
        let lang = repo::language(conn);
        let title = moth_core::i18n::tr(lang, "Out now");
        let body = moth_core::i18n::tr_with(lang, "{} just released.", &[&name]);
        repo::push_notification(conn, &uuid, &kind, &title, &body, &chrono::Utc::now().to_rfc3339())?;
        if let Err(e) = app_handle.notification().builder().title(&title).body(&body).show() {
            eprintln!("native notification failed (non-fatal): {e}");
        }
    }
    Ok(())
}

/// Heroic's and Lutris's games and playtime, from every place either keeps its records (Bottles and Faugus match existing library games in the installed scan).
pub(super) fn sync_launchers(conn: &mut Connection, repo_root: &Path) -> anyhow::Result<()> {
    let exclude: Vec<String> = bridge::read_epic_wine_prefix(repo_root)?.into_iter().collect();
    let prefs = crate::launcher_places::load(conn)?;
    let paths = crate::installed_scan::Env::from_process(None, vec![]).paths;
    let discovered = crate::launcher_places::enabled_games(&paths, &prefs, &exclude);
    let before_lib = conn.total_changes();
    repo::sync_discovered_games(conn, &discovered)?;
    let lib_changed = conn.total_changes() != before_lib;
    let today = chrono::Local::now().date_naive().to_string();
    let mut sessions_added = 0usize;
    if prefs.lutris.enabled {
        let mut played: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for place in crate::launcher_places::places(&paths, &prefs.lutris, moth_core::installed::launchers::Launcher::Lutris) {
            for (appid, minutes) in crate::launchers::read_lutris_playtime(&place) {
                let have = played.entry(appid).or_default();
                *have = have.max(minutes);
            }
        }
        sessions_added += crate::imported_hours::record_local(conn, &played, crate::imported_hours::LUTRIS_SOURCE, &today)?;
    }
    if prefs.heroic.enabled {
        let mut played: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for place in crate::launcher_places::places(&paths, &prefs.heroic, moth_core::installed::launchers::Launcher::Heroic) {
            for (appid, minutes) in crate::launchers::read_heroic_playtime(&place, &discovered) {
                let have = played.entry(appid).or_default();
                *have = have.max(minutes);
            }
        }
        sessions_added += crate::imported_hours::record_local(conn, &played, crate::imported_hours::HEROIC_SOURCE, &today)?;
    }
    let mut areas = Vec::new();
    if lib_changed {
        areas.push(moth_core::data_changed::DataArea::Library);
    }
    if sessions_added > 0 {
        areas.push(moth_core::data_changed::DataArea::Sessions);
    }
    crate::data_changed::announce(areas);
    Ok(())
}

/// The day's "Moth ran" mark: one insert the first poll of each local day.
pub(super) fn mark_ran_once_a_day(conn: &Connection, today: &str, last: &mut Option<String>) {
    if last.as_deref() == Some(today) {
        return;
    }
    match crate::placement::mark_ran(conn, today) {
        Ok(()) => *last = Some(today.to_string()),
        Err(e) => log::warn!("could not record that Moth ran today: {e:#}"),
    }
}

/// Dates wishlist entries that have no day yet with today: the one-time backfill for rows that predate
/// `prefs_wishlist_added`, and a catch for entries another device synced without a day. Once per local day.
pub(super) fn stamp_wishlist_days_once_a_day(conn: &Connection, today: &str, last: &mut Option<String>) {
    if last.as_deref() == Some(today) {
        return;
    }
    let stamped = repo::current_user(conn).and_then(|uuid| {
        let mut prefs = repo::load_prefs(conn, &uuid)?;
        if moth_core::wishlist_import::stamp_added(&mut prefs, &Default::default(), today) {
            repo::save_prefs(conn, &uuid, &prefs)?;
            return Ok(true);
        }
        Ok(false)
    });
    match stamped {
        Ok(changed) => {
            *last = Some(today.to_string());
            if changed {
                crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library]);
            }
        }
        Err(e) => log::warn!("could not date the wishlist: {e:#}"),
    }
}

/// True the first poll after the local date changed (never on the first poll,
/// when the app's own start already loads everything fresh).
pub(super) fn day_rolled_over(last: &mut Option<String>, today: &str) -> bool {
    let rolled = last.as_deref().is_some_and(|d| d != today);
    *last = Some(today.to_string());
    rolled
}

pub(super) fn announce_day_change(app: Option<&tauri::AppHandle>, last: &mut Option<String>, today: &str) {
    use tauri::Emitter;
    if day_rolled_over(last, today) {
        if let Some(app) = app {
            let _ = app.emit(crate::events::DAY_CHANGED, today);
        }
    }
}

/// Lets something run at most once per `every`.
pub(super) struct Throttle {
    every: Duration,
    last: Option<std::time::Instant>,
}

impl Throttle {
    pub(super) fn new(every: Duration) -> Self {
        Throttle { every, last: None }
    }

    pub(super) fn due(&mut self, now: std::time::Instant) -> bool {
        let due = self.last.is_none_or(|last| now.duration_since(last) >= self.every);
        if due {
            self.last = Some(now);
        }
        due
    }
}

/// How often the watcher rescans Lutris and Heroic; their game lists change when the person installs
/// something, which a minute's delay costs nothing.
pub(super) const LAUNCHER_SCAN_EVERY: Duration = Duration::from_secs(60);

/// Launcher discovery (Lutris, Heroic) reads files other programs write at any moment; a failed read
/// is noted once and tried again next poll, never a reason to stop recording.
pub(super) fn launchers_or_note(conn: &mut Connection, repo_root: &Path, debug: &WatchDebug, last_error: &mut Option<String>) {
    match sync_launchers(conn, repo_root) {
        Ok(()) => *last_error = None,
        Err(e) => {
            let text = format!("{e:#}");
            if last_error.as_deref() != Some(text.as_str()) {
                debug.log_line(format!("could not read the launchers' game lists (will retry): {text}"));
            }
            *last_error = Some(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::test_support::{debug_lines, scratch_dir};

    #[test]
    fn the_ran_mark_is_written_once_per_day() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let mut last = None;
        mark_ran_once_a_day(&conn, "2026-08-14", &mut last);
        conn.execute("DELETE FROM moth_ran_days", []).unwrap();
        mark_ran_once_a_day(&conn, "2026-08-14", &mut last);
        assert!(crate::placement::load_ran_days(&conn).unwrap().is_empty(), "same day: no second insert");
        mark_ran_once_a_day(&conn, "2026-08-15", &mut last);
        assert_eq!(crate::placement::load_ran_days(&conn).unwrap().len(), 1);
    }

    #[test]
    fn the_day_change_is_announced_once_and_not_on_the_first_poll() {
        let mut last = None;
        assert!(!day_rolled_over(&mut last, "2026-09-30"));
        assert!(!day_rolled_over(&mut last, "2026-09-30"));
        assert!(day_rolled_over(&mut last, "2026-10-01"));
        assert!(!day_rolled_over(&mut last, "2026-10-01"));
    }

    #[test]
    fn a_failing_launcher_read_is_noted_once_and_never_fatal() {
        let (root, debug) = (scratch_dir(), WatchDebug::default());
        std::fs::create_dir_all(root.join("files")).unwrap();
        std::fs::write(crate::paths::config_path(&root), "{ not json").unwrap();
        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let mut last = None;
        launchers_or_note(&mut conn, &root, &debug, &mut last);
        launchers_or_note(&mut conn, &root, &debug, &mut last);
        assert_eq!(debug_lines(&debug).len(), 1, "the same error is not repeated every poll");
        assert!(last.is_some());
        std::fs::write(crate::paths::config_path(&root), "{}").unwrap();
        launchers_or_note(&mut conn, &root, &debug, &mut last);
        assert!(last.is_none(), "a readable config clears the remembered error");
    }

    #[test]
    fn the_launcher_scan_runs_at_most_once_a_minute() {
        let mut t = Throttle::new(Duration::from_secs(60));
        let base = std::time::Instant::now();
        assert!(t.due(base));
        assert!(!t.due(base + Duration::from_secs(10)));
        assert!(!t.due(base + Duration::from_secs(59)));
        assert!(t.due(base + Duration::from_secs(61)));
        assert!(!t.due(base + Duration::from_secs(70)));
    }
}
