use moth_core::saved_views::{self as sv, SavedFilters, SavedViewsView, ViewMode};
use serde::Serialize;
use tauri::State;

use super::AppState;
use crate::ipc::IpcResult;
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

/// A Saved views change: the fresh list, the toast and the token that undoes it.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SavedViewsChange {
    pub view: SavedViewsView,
    pub toast: String,
    pub undo: String,
}

fn load(state: &AppState) -> Result<SavedViewsView, String> {
    let conn = state.open_read()?;
    let user = crate::repo::current_user(&conn).map_err(|e| e.to_string())?;
    Ok(sv::view(crate::repo::language(&conn), &crate::repo::load_prefs(&conn, &user).map_err(|e| e.to_string())?))
}

fn change(state: &AppState, undo: &UndoStore, wiping: &Wiping, edit: impl FnOnce(moth_core::i18n::Lang, &mut moth_core::prefs::Prefs) -> Result<String, String>) -> Result<SavedViewsChange, String> {
    wiping.check()?;
    let mut conn = state.open()?;
    let (user, before, after, toast) = crate::db::write_msg(&conn, |c| {
        let user = crate::repo::current_user(c).map_err(|e| e.to_string())?;
        let mut prefs = crate::repo::load_prefs(c, &user).map_err(|e| e.to_string())?;
        let before = prefs.clone();
        let toast = edit(crate::repo::language(c), &mut prefs)?;
        crate::repo::save_prefs(c, &user, &prefs).map_err(|e| e.to_string())?;
        Ok((user, before, prefs, toast))
    })?;
    let entry = UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(after) };
    let (view, token) = crate::undo::push_then_build(&mut conn, undo, entry, |c| {
        let user = crate::repo::current_user(c).map_err(|e| e.to_string())?;
        Ok(sv::view(crate::repo::language(c), &crate::repo::load_prefs(c, &user).map_err(|e| e.to_string())?))
    })?;
    Ok(SavedViewsChange { view, toast, undo: token })
}

#[tauri::command(async)]
pub fn get_saved_views(state: State<AppState>) -> IpcResult<SavedViewsView> {
    Ok(load(&state)?)
}

#[tauri::command]
pub async fn save_view(app: tauri::AppHandle, name: String, sort: String, mode: ViewMode, filters: SavedFilters) -> IpcResult<SavedViewsChange> {
    crate::writer::run(&app, "save_view", move |app| {
        let id = uuid::Uuid::new_v4().to_string();
        change(&tauri::Manager::state(app), &tauri::Manager::state(app), &tauri::Manager::state(app), |l, p| sv::save(l, p, id, &name, &sort, mode, filters))
    })
    .await
}

#[tauri::command]
pub async fn update_view(app: tauri::AppHandle, id: String, sort: String, mode: ViewMode, filters: SavedFilters) -> IpcResult<SavedViewsChange> {
    crate::writer::run(&app, "update_view", move |app| {
        change(&tauri::Manager::state(app), &tauri::Manager::state(app), &tauri::Manager::state(app), |l, p| sv::update(l, p, &id, &sort, mode, filters))
    })
    .await
}

#[tauri::command]
pub async fn rename_view(app: tauri::AppHandle, id: String, name: String) -> IpcResult<SavedViewsChange> {
    crate::writer::run(&app, "rename_view", move |app| {
        change(&tauri::Manager::state(app), &tauri::Manager::state(app), &tauri::Manager::state(app), |l, p| sv::rename(l, p, &id, &name))
    })
    .await
}

#[tauri::command]
pub async fn delete_view(app: tauri::AppHandle, id: String) -> IpcResult<SavedViewsChange> {
    crate::writer::run(&app, "delete_view", move |app| {
        change(&tauri::Manager::state(app), &tauri::Manager::state(app), &tauri::Manager::state(app), |l, p| sv::delete(l, p, &id))
    })
    .await
}

#[tauri::command]
pub async fn order_views(app: tauri::AppHandle, ids: Vec<String>) -> IpcResult<SavedViewsChange> {
    crate::writer::run(&app, "order_views", move |app| {
        change(&tauri::Manager::state(app), &tauri::Manager::state(app), &tauri::Manager::state(app), |l, p| sv::order(l, p, &ids))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, AppState) {
        let dir = std::env::temp_dir().join(format!("moth-saved-views-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir.clone(), AppState { data_dir: dir.clone(), repo_root: dir })
    }

    fn save(state: &AppState, undo: &UndoStore, wiping: &Wiping, name: &str) -> Result<SavedViewsChange, String> {
        let filters = SavedFilters { statuses: vec!["playing".into()], ..Default::default() };
        change(state, undo, wiping, |l, p| sv::save(l, p, format!("id-{name}"), name, "a_to_z", ViewMode::List, filters))
    }

    #[test]
    fn get_saved_views_on_an_empty_database_lists_none_and_still_has_its_labels() {
        let (dir, state) = scratch();
        let view = load(&state).unwrap();
        assert!(view.views.is_empty());
        assert!(!view.all_label.is_empty() && !view.save_label.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saving_a_view_keeps_it_for_the_next_load_and_its_token_undoes_it() {
        let (dir, state) = scratch();
        let (undo, wiping) = (UndoStore::default(), Wiping::default());
        let saved = save(&state, &undo, &wiping, "Short ones").unwrap();
        assert!(!saved.toast.is_empty() && !saved.undo.is_empty());
        let rows: Vec<_> = saved.view.views.iter().map(|v| (v.name.as_str(), v.sort.as_str(), v.mode, v.filter_count)).collect();
        assert_eq!(rows, [("Short ones", "a_to_z", ViewMode::List, 1)]);
        assert_eq!(load(&state).unwrap().views.len(), 1, "get_saved_views sees it");
        crate::undo::apply(&mut state.open().unwrap(), undo.take(&saved.undo).unwrap()).unwrap();
        assert!(load(&state).unwrap().views.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_refused_view_a_missing_id_or_a_save_during_a_delete_saves_nothing() {
        let (dir, state) = scratch();
        let (undo, wiping) = (UndoStore::default(), Wiping::default());
        let bad = change(&state, &undo, &wiping, |l, p| sv::save(l, p, "x".into(), "Odd", "no_such_sort", ViewMode::Grid, SavedFilters::default()));
        assert!(bad.is_err());
        assert!(change(&state, &undo, &wiping, |l, p| sv::delete(l, p, "missing")).is_err(), "deleting an unknown id is refused");
        wiping.begin();
        assert_eq!(save(&state, &undo, &wiping, "Later").unwrap_err(), "Moth is deleting its data, so this was stopped.");
        assert!(load(&state).unwrap().views.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
