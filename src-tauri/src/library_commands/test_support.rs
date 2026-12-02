use super::*;

pub(super) fn scratch_state(games: &[(&str, &str)]) -> (AppState, UndoStore) {
    let dir = std::env::temp_dir().join(format!("moth-card-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let state = AppState { data_dir: dir.clone(), repo_root: dir };
    let conn = state.open().unwrap();
    for (id, name) in games {
        repo::insert_local_game(&conn, id, name).unwrap();
    }
    (state, UndoStore::default())
}

pub(super) fn undo_it(state: &AppState, undo: &UndoStore, token: &str) {
    let mut conn = state.open().unwrap();
    crate::undo::apply(&mut conn, undo.take(token).unwrap()).unwrap();
}

pub(super) fn copies(change: &LibraryChange) -> Vec<(String, String)> {
    change.card.as_ref().unwrap().details.sections.copies.rows.iter().map(|r| (r.appid.clone(), r.ownership.clone())).collect()
}
