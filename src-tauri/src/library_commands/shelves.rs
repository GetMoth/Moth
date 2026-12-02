use super::*;

#[tauri::command]
pub async fn library_create_shelf(app: tauri::AppHandle, name: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_create_shelf", move |app| library_create_shelf_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name)).await
}

pub fn library_create_shelf_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| library_ops::create_shelf(prefs, &name).map(|made| toasts::shelf_made(w.lang(), &made)))
}

#[tauri::command]
pub async fn library_delete_shelf(app: tauri::AppHandle, name: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_delete_shelf", move |app| library_delete_shelf_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name)).await
}

pub fn library_delete_shelf_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::delete_shelf(prefs, &name);
        Ok(toasts::shelf_deleted(w.lang(), &name))
    })
}

fn all_members(w: &World, appids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = appids.iter().flat_map(|a| w.members(a)).collect();
    out.sort();
    out.dedup();
    out
}

#[tauri::command]
pub async fn library_shelf_add(app: tauri::AppHandle, name: String, appids: Vec<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_shelf_add", move |app| library_shelf_add_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appids)).await
}

pub fn library_shelf_add_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appids: Vec<String>) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::shelf_add(prefs, &name, &all_members(w, &appids))?;
        Ok(toasts::shelf_added(w.lang(), &name, appids.len()))
    })
}

#[tauri::command]
pub async fn library_shelf_remove(app: tauri::AppHandle, name: String, appids: Vec<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_shelf_remove", move |app| library_shelf_remove_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appids)).await
}

pub fn library_shelf_remove_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appids: Vec<String>) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| {
        library_ops::shelf_remove(prefs, &name, &all_members(w, &appids));
        Ok(toasts::shelf_removed(w.lang(), &name, appids.len()))
    })
}

/// What the bulk bar does to every selected game, as one undo step.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BulkAction {
    UpNext,
    Finished,
    /// Finished long ago, before Moth was watching.
    FinishedBeforeMoth,
    Aside,
    /// Back to Playing / Never played: clears the status, the game's own hours decide which of the two it reads as.
    Playing,
    Never,
    Endless,
    Dropped,
    Shelf { name: String },
    /// Keep these out of the games (soundtracks, tools...).
    NotGame,
    /// Count these as games after all.
    IsGame,
}

pub(crate) fn apply_bulk(w: &World, prefs: &mut Prefs, appids: &[String], action: &BulkAction) -> Result<String, String> {
    let today = w.today().to_string();
    for appid in appids {
        known(w, appid)?;
        let members = w.members(appid);
        match action {
            BulkAction::UpNext => library_ops::up_next_add(prefs, &members),
            BulkAction::Finished => library_ops::set_status(prefs, &members, Status::Finished, &today),
            BulkAction::FinishedBeforeMoth => {
                library_ops::set_status(prefs, &members, Status::Finished, &today);
                library_ops::set_finished_before_moth(prefs, &members, true);
            }
            BulkAction::Aside => library_ops::set_status(prefs, &members, Status::Aside, &today),
            BulkAction::Playing => library_ops::set_status(prefs, &members, Status::Playing, &today),
            BulkAction::Never => library_ops::set_status(prefs, &members, Status::Never, &today),
            BulkAction::Endless => library_ops::set_status(prefs, &members, Status::Endless, &today),
            BulkAction::Dropped => library_ops::set_status(prefs, &members, Status::Dropped, &today),
            BulkAction::Shelf { name } => library_ops::shelf_add(prefs, name, &members)?,
            BulkAction::NotGame => library_ops::set_kind_choice(prefs, &members, Some(Choice::NotGame)),
            BulkAction::IsGame => library_ops::set_kind_choice(prefs, &members, Some(Choice::Game)),
        }
    }
    let count = appids.len();
    let lang = w.lang();
    Ok(match action {
        BulkAction::UpNext => toasts::bulk_up_next(lang, count),
        BulkAction::Finished => toasts::bulk_status(lang, count, Status::Finished.label()),
        BulkAction::FinishedBeforeMoth => toasts::bulk_finished_before_moth(lang, count),
        BulkAction::Aside => toasts::bulk_status(lang, count, Status::Aside.label()),
        BulkAction::Playing => toasts::bulk_status(lang, count, Status::Playing.label()),
        BulkAction::Never => toasts::bulk_status(lang, count, Status::Never.label()),
        BulkAction::Endless => toasts::bulk_status(lang, count, Status::Endless.label()),
        BulkAction::Dropped => toasts::bulk_status(lang, count, Status::Dropped.label()),
        BulkAction::Shelf { name } => toasts::shelf_added(lang, name, count),
        BulkAction::NotGame => toasts::bulk_kind(lang, count, false),
        BulkAction::IsGame => toasts::bulk_kind(lang, count, true),
    })
}

#[tauri::command]
pub async fn library_bulk(app: tauri::AppHandle, appids: Vec<String>, action: BulkAction) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_bulk", move |app| library_bulk_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appids, action)).await
}

pub fn library_bulk_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appids: Vec<String>, action: BulkAction) -> Change {
    wiping.check()?;
    change(&state, &undo, None, |w, prefs| apply_bulk(w, prefs, &appids, &action))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_finished_before_moth_finishes_every_copy_with_the_flag() {
        let dir = std::env::temp_dir().join(format!("moth-bulk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        let toast = apply_bulk(&w, &mut prefs, &["1".into()], &BulkAction::FinishedBeforeMoth).unwrap();
        assert_eq!(toast, "1 game marked finished, from before Moth.");
        apply_bulk(&w, &mut prefs, &["2".into()], &BulkAction::Finished).unwrap();
        assert!(prefs.completed.contains_key("1") && prefs.completed.contains_key("2"));
        assert_eq!(prefs.finished_before_moth, ["1"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bulk_status_sets_and_clears_every_selected_game() {
        let dir = std::env::temp_dir().join(format!("moth-bulk-status-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "1", "Hades").unwrap();
        repo::insert_local_game(&conn, "2", "Celeste").unwrap();
        let w = World::load(&conn, &dir).unwrap();
        let mut prefs = w.prefs.clone();
        let both: Vec<String> = vec!["1".into(), "2".into()];
        let toast = apply_bulk(&w, &mut prefs, &both, &BulkAction::Dropped).unwrap();
        assert_eq!(toast, "2 games marked Dropped.");
        assert!(prefs.dropped.contains_key("1") && prefs.dropped.contains_key("2"));
        apply_bulk(&w, &mut prefs, &both, &BulkAction::Endless).unwrap();
        assert!(prefs.dropped.is_empty() && prefs.endless == ["1", "2"]);
        apply_bulk(&w, &mut prefs, &both, &BulkAction::Playing).unwrap();
        assert!(prefs.endless.is_empty() && prefs.dropped.is_empty() && prefs.set_aside.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
