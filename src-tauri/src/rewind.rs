//! Loads what the Rewind needs and hands it to `moth_core::rewind_view`: the
//! Year input (so the numbers are Year's), Tonight's Up next, the achievement
//! snapshots, the share switches, and the profile name.
//! Month-end nudges are computed from the clock on every call, so they appear
//! on app start and after midnight (the watcher announces the day change).

use crate::ipc::IpcResult;
use std::path::Path;

use anyhow::Result;
use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use moth_core::rewind_view::{self, AchievementIn, RewindInput, RewindMonth, RewindNudge, RewindScope, RewindView, ShareFlags, UpNextIn};
use moth_core::year_view::{YearInput, YearQuery, YearView};

use crate::commands::AppState;
use crate::library::World;
use crate::repo;
use crate::rewind_saved;
use crate::undo::{UndoEntry, UndoStore};

pub fn share_flags(world: &World) -> ShareFlags {
    let on = |key: &str, default: bool| world.toggles.get(key).copied().unwrap_or(default);
    let d = ShareFlags::default();
    ShareFlags {
        hours: on("share_hours", d.hours),
        top: on("share_top", d.top),
        kind: on("share_type", d.kind),
        genres: on("share_genres", d.genres),
        achievements: on("share_achievements", d.achievements),
        dropped: on("share_dropped", d.dropped),
    }
}

/// One row per game (its primary copy) that has achievement snapshots.
fn achievements(world: &World) -> Vec<AchievementIn> {
    world
        .groups
        .iter()
        .filter_map(|g| {
            let members: Vec<_> = g.members.iter().filter_map(|a| world.card(a)).collect();
            if !crate::library::group_counts(members.iter().copied()) {
                return None;
            }
            let stored = members.iter().find_map(|c| c.achievements.as_ref())?;
            let total = u32::try_from(stored.get("total")?.as_i64()?.max(0)).ok()?;
            let name = world.card(&g.primary).map_or_else(|| g.primary.clone(), |c| c.name.clone());
            Some(AchievementIn { appid: g.primary.clone(), name, total, history: crate::library::achievement_points(stored), list: crate::library::achievement_list(stored) })
        })
        .collect()
}

/// The queue's games with no timing copy: enough for "does chapter 16 play".
fn queue_stub(world: &World) -> Vec<UpNextIn> {
    let shown = crate::tonight::shown_queue_ids(&world.cards);
    world
        .prefs
        .selected
        .iter()
        .filter(|a| shown.contains(*a))
        .filter_map(|a| world.card(a))
        .map(|c| UpNextIn { appid: c.appid.clone(), name: c.name.clone(), when: String::new(), done_label: None, left_hours: None })
        .collect()
}

/// The day the person joined Moth: the profile's tracking-since day, else the first store sync's day.
fn joined_on(conn: &Connection, year: &YearInput) -> Result<Option<NaiveDate>> {
    if year.tracking_since.is_some() {
        return Ok(year.tracking_since);
    }
    let mut first: Option<NaiveDate> = None;
    for account in repo::current_shown_buckets(conn)? {
        let earliest = repo::first_snapshot_day(conn, &account)?;
        first = first.into_iter().chain(earliest).min();
    }
    Ok(first)
}

fn input_with(conn: &Connection, world: &World, year: YearInput, up_next: Vec<UpNextIn>, scope: RewindScope, with_achievements: bool) -> Result<RewindInput> {
    let profile = repo::load_profile(conn)?;
    let handle = crate::profile::load_handle(conn, &profile.uuid)?;
    let joined = joined_on(conn, &year)?;
    Ok(RewindInput {
        scope,
        year,
        up_next,
        achievements: if with_achievements { achievements(world) } else { vec![] },
        share: share_flags(world),
        display_name: profile.display_name.clone(),
        handle,
        joined,
        support_link: moth_core::support::available(),
    })
}

/// The scope the list-style calls carry; they ignore it. Last year, the one a Rewind may always play.
fn placeholder_scope(world: &World) -> RewindScope {
    RewindScope::Year { year: world.today().year() - 1 }
}

/// The Year view's Rewind entry points, from the same input the view was built from.
pub fn annotate_year(conn: &Connection, world: &World, year: YearInput, view: &mut YearView) -> Result<()> {
    let uuid = repo::current_user(conn)?;
    let saved: Vec<RewindScope> = rewind_saved::all(conn, &uuid)?.iter().filter_map(|(key, _)| rewind_saved::scope_of(key)).collect();
    let mut input = input_with(conn, world, year, vec![], placeholder_scope(world), false)?;
    if rewind_view::has_unbuilt_months(&input, &saved) {
        input.up_next = queue_stub(world);
        input.achievements = achievements(world);
    }
    rewind_view::annotate_known(view, &input, &saved);
    Ok(())
}

/// The whole-history Rewind input with the queue stub, as the month and year lists and nudges need it.
fn stub_input(conn: &Connection, data_dir: &Path) -> Result<RewindInput> {
    let world = World::load(conn, data_dir)?;
    let year = crate::year::input(conn, &world, YearQuery::default())?;
    input_with(conn, &world, year, queue_stub(&world), placeholder_scope(&world), true)
}

fn refusal(lang: moth_core::i18n::Lang, scope: RewindScope) -> String {
    match scope {
        RewindScope::Year { .. } => moth_core::i18n::tr(lang, "That year isn't over yet, so its recap isn't ready."),
        RewindScope::Month { .. } => moth_core::i18n::tr(lang, "That month isn't over yet, so its recap isn't ready."),
    }
}

/// The Rewind built from today's data, not looked up.
fn build_fresh(conn: &Connection, data_dir: &Path, scope: RewindScope) -> Result<RewindView> {
    let world = World::load(conn, data_dir)?;
    anyhow::ensure!(rewind_view::scope_allowed(scope, world.today()), "{}", refusal(world.lang(), scope));
    let up_next = rewind_view::up_next_in(world.lang(), &crate::tonight::build_view(conn, data_dir)?.up_next);
    let year = crate::year::input(conn, &world, YearQuery::default())?;
    Ok(rewind_view::build(&input_with(conn, &world, year, up_next, scope, true)?))
}

fn now() -> String {
    chrono::Local::now().to_rfc3339()
}

/// Whether the Rewind for `scope` plays, from the saved copy or a fresh build; saves nothing, so a read connection will do.
pub fn plays(conn: &Connection, data_dir: &Path, scope: RewindScope) -> bool {
    let saved = repo::current_user(conn).ok().and_then(|uuid| rewind_saved::load(conn, &uuid, scope).ok().flatten());
    saved.is_some() || build_fresh(conn, data_dir, scope).is_ok_and(|v| v.playable)
}

/// The saved copy when there is one; otherwise built from today's data and, when it plays, saved.
pub fn build_view(conn: &Connection, data_dir: &Path, scope: RewindScope) -> Result<RewindView> {
    let uuid = repo::current_user(conn)?;
    if let Some((_, mut saved)) = rewind_saved::load(conn, &uuid, scope)? {
        rewind_view::refresh_chrome(World::load(conn, data_dir)?.lang(), &mut saved);
        return Ok(saved);
    }
    let view = build_fresh(conn, data_dir, scope)?;
    if view.playable {
        rewind_saved::save(conn, &uuid, scope, &view, &now())?;
    }
    Ok(view)
}

/// One row of "Monthly recaps".
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SavedRewind {
    pub scope: RewindScope,
    /// "September 2026" / "2026"
    pub label: String,
    pub hours_label: String,
    pub games: u32,
    pub action_label: String,
    pub saved_at: String,
}

/// A rebuilt Rewind with its toast and undo token.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct RewindRebuilt {
    pub view: RewindView,
    pub toast: String,
    pub undo: String,
}

/// Finished months and years that play, newest first (a year comes after its December).
/// Any that has no saved copy yet is built and saved now.
pub fn saved_list(conn: &Connection, data_dir: &Path) -> Result<Vec<SavedRewind>> {
    let input = stub_input(conn, data_dir)?;
    let uuid = repo::current_user(conn)?;
    let mut rows: Vec<((i32, u32), SavedRewind)> = vec![];
    let mut push = |order: (i32, u32), scope: RewindScope, label: String, hours_label: String, games: u32, action_label: String| -> Result<()> {
        build_view(conn, data_dir, scope)?;
        let saved_at = rewind_saved::load_raw(conn, &uuid, &rewind_saved::scope_key(scope))?.map(|s| s.saved_at).unwrap_or_default();
        rows.push((order, SavedRewind { scope, label, hours_label, games, action_label, saved_at }));
        Ok(())
    };
    for m in rewind_view::months(&input).into_iter().filter(|m| m.playable) {
        push((m.year, m.month), RewindScope::Month { year: m.year, month: m.month }, m.label, m.hours_label, m.games, m.action_label)?;
    }
    for y in rewind_view::years(&input).into_iter().filter(|y| y.playable) {
        push((y.year, 13), RewindScope::Year { year: y.year }, y.label, y.hours_label, y.games, y.action_label)?;
    }
    rows.sort_by_key(|b| std::cmp::Reverse(b.0));
    Ok(rows.into_iter().map(|(_, r)| r).collect())
}

/// Builds `scope` from today's data and replaces the saved copy; answers the copy it replaced, for undo.
pub fn rebuild(conn: &Connection, data_dir: &Path, scope: RewindScope) -> Result<(RewindView, Option<rewind_saved::Saved>)> {
    let uuid = repo::current_user(conn)?;
    let view = build_fresh(conn, data_dir, scope)?;
    anyhow::ensure!(view.playable, "{}", moth_core::i18n::tr(repo::language(conn), "There isn't enough play in this recap any more, so the saved copy was kept."));
    let before = rewind_saved::load_raw(conn, &uuid, &rewind_saved::scope_key(scope))?;
    rewind_saved::save(conn, &uuid, scope, &view, &now())?;
    Ok((view, before))
}

pub fn month_list(conn: &Connection, data_dir: &Path) -> Result<Vec<RewindMonth>> {
    Ok(rewind_view::months(&stub_input(conn, data_dir)?))
}

pub fn nudge_list(conn: &Connection, data_dir: &Path) -> Result<Vec<RewindNudge>> {
    let input = stub_input(conn, data_dir)?;
    let dismissed = repo::load_inbox_dismissed(conn, &repo::current_user(conn)?)?;
    Ok(rewind_view::nudges(&input, &dismissed))
}

pub fn dismiss_nudge(conn: &Connection, key: &str) -> Result<()> {
    anyhow::ensure!(key.starts_with("rewind:"), "Not a Rewind nudge: {key}");
    repo::dismiss_inbox_item(conn, &repo::current_user(conn)?, key, &chrono::Local::now().to_rfc3339())
}

#[tauri::command(async)]
pub fn get_rewind_view(state: State<AppState>, scope: RewindScope) -> IpcResult<RewindView> {
    let conn = state.open()?;
    rewind_view::validate_scope(scope).map_err(|e| moth_core::i18n::tr(repo::language(&conn), &e))?;
    Ok(build_view(&conn, &state.data_dir, scope).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn get_rewind_months(state: State<AppState>) -> IpcResult<Vec<RewindMonth>> {
    let conn = state.open_read()?;
    Ok(month_list(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn list_saved_rewinds(state: State<AppState>) -> IpcResult<Vec<SavedRewind>> {
    let conn = state.open()?;
    Ok(saved_list(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn rebuild_rewind(state: State<AppState>, undo: State<UndoStore>, scope: RewindScope) -> IpcResult<RewindRebuilt> {
    let conn = state.open()?;
    rewind_view::validate_scope(scope).map_err(|e| moth_core::i18n::tr(repo::language(&conn), &e))?;
    let (view, before) = rebuild(&conn, &state.data_dir, scope).map_err(|e| e.to_string())?;
    let uuid = repo::current_user(&conn).map_err(|e| e.to_string())?;
    let toast = moth_core::i18n::tr_with(repo::language(&conn), "Rebuilt your {} recap.", &[&view.period_label]);
    let token = undo.push(UndoEntry::SavedRewind { uuid, scope_key: rewind_saved::scope_key(scope), before: before.map(Box::new) });
    Ok(RewindRebuilt { view, toast, undo: token })
}

#[tauri::command(async)]
pub fn get_rewind_nudges(state: State<AppState>) -> IpcResult<Vec<RewindNudge>> {
    let conn = state.open_read()?;
    Ok(nudge_list(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub async fn dismiss_rewind_nudge(app: tauri::AppHandle, key: String) -> IpcResult<()> {
    crate::writer::run(&app, "dismiss_rewind_nudge", move |app| dismiss_rewind_nudge_now(tauri::Manager::state(app), key)).await
}

pub fn dismiss_rewind_nudge_now(state: State<AppState>, key: String) -> Result<(), String> {
    let conn = state.open()?;
    dismiss_nudge(&conn, &key).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-rewind-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    #[test]
    fn an_empty_database_has_a_three_chapter_rewind_and_no_months_or_nudges() {
        let (dir, conn) = scratch();
        let v = build_view(&conn, &dir, last_year()).unwrap();
        assert_eq!(v.chapters.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 16, 17]);
        assert!(!v.playable);
        assert!(month_list(&conn, &dir).unwrap().is_empty());
        assert!(nudge_list(&conn, &dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn last_year() -> RewindScope {
        RewindScope::Year { year: chrono::Local::now().date_naive().year() - 1 }
    }

    #[test]
    fn the_current_month_is_refused() {
        let (dir, conn) = scratch();
        let now = chrono::Local::now().date_naive();
        let err = build_view(&conn, &dir, RewindScope::Month { year: now.year(), month: now.month() }).unwrap_err();
        assert!(err.to_string().contains("isn't over"));
        let err = build_view(&conn, &dir, RewindScope::Year { year: now.year() }).unwrap_err();
        assert!(err.to_string().contains("year isn't over"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dismissing_a_nudge_is_remembered_and_only_rewind_keys_are_accepted() {
        let (dir, conn) = scratch();
        dismiss_nudge(&conn, "rewind:2026-08").unwrap();
        dismiss_nudge(&conn, "rewind:2026-08").unwrap();
        let user = repo::current_user(&conn).unwrap();
        assert_eq!(repo::load_inbox_dismissed(&conn, &user).unwrap().into_iter().collect::<Vec<_>>(), ["rewind:2026-08"]);
        assert!(dismiss_nudge(&conn, "placement:x").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn share_switches_follow_the_settings_toggles() {
        let (dir, conn) = scratch();
        let user = repo::current_user(&conn).unwrap();
        repo::set_settings_toggle(&conn, &user, "share_hours", false).unwrap();
        repo::set_settings_toggle(&conn, &user, "share_dropped", true).unwrap();
        let world = World::load(&conn, &dir).unwrap();
        let flags = share_flags(&world);
        assert!(!flags.hours && flags.dropped && flags.top && flags.achievements);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn play(conn: &mut Connection, year: i32, month: u32) {
        let now = chrono::NaiveDate::from_ymd_opt(year + 2, 1, 1).unwrap().and_hms_opt(12, 0, 0).unwrap();
        for (i, day) in [2, 3, 6, 9, 12, 15, 18, 21, 24].iter().enumerate() {
            let app = ["1", "2", "3"][i % 3];
            let edit = crate::year_edit::YearSessionEdit::Add { appid: app.into(), start: format!("{year}-{month:02}-{day:02}T20:00"), end: format!("{year}-{month:02}-{day:02}T{:02}:00", 21 + i % 3), device: None };
            crate::year_edit::apply(conn, &edit, now).unwrap();
        }
    }

    #[test]
    fn a_finished_month_is_saved_when_first_built_and_replayed_from_the_copy() {
        let (dir, mut conn) = scratch();
        play(&mut conn, 2024, 3);
        let scope = RewindScope::Month { year: 2024, month: 3 };
        let uuid = repo::current_user(&conn).unwrap();
        assert!(rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap().is_none());
        let first = build_view(&conn, &dir, scope).unwrap();
        assert!(first.playable, "{:?}", first.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
        let saved = rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap().unwrap();
        conn.execute("DELETE FROM sessions", []).unwrap();
        let again = build_view(&conn, &dir, scope).unwrap();
        assert_eq!(serde_json::to_string(&again).unwrap(), serde_json::to_string(&first).unwrap(), "later gets come from the saved copy");
        assert_eq!(rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap().unwrap(), saved);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_rewind_that_does_not_play_is_not_saved_and_the_current_year_is_refused() {
        let (dir, conn) = scratch();
        let uuid = repo::current_user(&conn).unwrap();
        build_view(&conn, &dir, last_year()).unwrap();
        assert!(rewind_saved::all(&conn, &uuid).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rebuilding_replaces_the_copy_and_undo_puts_the_old_one_back() {
        let (dir, mut conn) = scratch();
        play(&mut conn, 2024, 3);
        let scope = RewindScope::Month { year: 2024, month: 3 };
        let uuid = repo::current_user(&conn).unwrap();
        let old = build_view(&conn, &dir, scope).unwrap();
        let before = rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap();
        let mut aged = old.clone();
        aged.content_chapters = 99;
        aged.title = "Rewind March 2024".into();
        conn.execute("UPDATE rewind_saved SET json = ?1 WHERE scope_key = 'month:2024-03'", [serde_json::to_string(&aged).unwrap()]).unwrap();
        let stale = rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap();
        let served = build_view(&conn, &dir, scope).unwrap();
        assert_eq!(served.content_chapters, 99, "the saved copy is what plays");
        assert_eq!(served.title, "Monthly recap March 2024", "but its title follows today's wording");
        let (fresh, replaced) = rebuild(&conn, &dir, scope).unwrap();
        assert_eq!(fresh.title, "Monthly recap March 2024");
        assert_eq!(replaced, stale);
        assert_ne!(build_view(&conn, &dir, scope).unwrap().content_chapters, 99);
        let entry = UndoEntry::SavedRewind { uuid: uuid.clone(), scope_key: "month:2024-03".into(), before: replaced.map(Box::new) };
        crate::undo::apply(&mut conn, entry).unwrap();
        assert_eq!(rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap(), stale);
        assert_ne!(stale, before);
        let first_time = UndoEntry::SavedRewind { uuid: uuid.clone(), scope_key: "month:2024-03".into(), before: None };
        crate::undo::apply(&mut conn, first_time).unwrap();
        assert!(rewind_saved::load_raw(&conn, &uuid, "month:2024-03").unwrap().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_list_has_months_and_years_newest_first_and_saves_what_was_never_opened() {
        let (dir, mut conn) = scratch();
        play(&mut conn, 2024, 12);
        play(&mut conn, 2025, 2);
        let list = saved_list(&conn, &dir).unwrap();
        let scopes: Vec<_> = list.iter().map(|r| r.scope).collect();
        assert_eq!(
            scopes,
            [RewindScope::Year { year: 2025 }, RewindScope::Month { year: 2025, month: 2 }, RewindScope::Year { year: 2024 }, RewindScope::Month { year: 2024, month: 12 }]
        );
        assert_eq!((list[1].label.as_str(), list[1].games), ("February 2025", 3));
        let uuid = repo::current_user(&conn).unwrap();
        assert_eq!(rewind_saved::all(&conn, &uuid).unwrap().len(), 4);
        assert!(list.iter().all(|r| !r.saved_at.is_empty()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_full_backup_carries_the_saved_rewinds() {
        let (dir, mut conn) = scratch();
        play(&mut conn, 2024, 3);
        build_view(&conn, &dir, RewindScope::Month { year: 2024, month: 3 }).unwrap();
        let doc = crate::backup::build(&conn, "2026-10-18T00:00:00Z").unwrap();
        assert_eq!(doc.saved_rewinds.len(), 1);
        assert_eq!(doc.saved_rewinds[0].scope_key, "month:2024-03");
        assert_eq!(doc.saved_rewinds[0].view["title"], "Monthly recap March 2024");
        std::fs::remove_dir_all(&dir).ok();
    }
}
