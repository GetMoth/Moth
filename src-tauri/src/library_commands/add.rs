use super::*;

/// Where a new game goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AddTo {
    Library,
    Wishlist,
}

fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() { Err("name is required".to_string()) } else { Ok(n.to_string()) }
}

/// A wishlist game becomes a Library game by leaving the wishlist.
pub(super) fn adopt_wishlist(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        prefs.wishlist.retain(|a| a != appid);
        Ok(toasts::game_added(w.lang(), &name_of(w, appid), false))
    })
}

fn add_by_name(state: &AppState, undo: &UndoStore, name: &str, to: AddTo) -> Change {
    let (mut conn, w) = load(state)?;
    if w.cards.iter().any(|c| c.ownership != "wishlist" && c.name.to_lowercase() == name.to_lowercase()) {
        return Err(moth_core::i18n::tr_with(w.lang(), "{} is already in your Library.", &[name]));
    }
    let local_before = repo::load_local_games(&conn).map_err(err)?;
    let before = w.prefs.clone();
    let mut after = before.clone();
    let appid = match to {
        AddTo::Library => {
            crate::commands::refuse_merged_alias(&conn, name)?;
            let appid = crate::commands::resolve_or_create_appid(&conn, name, None)?;
            after.wishlist.retain(|a| *a != appid);
            appid
        }
        AddTo::Wishlist => {
            crate::commands::refuse_merged_alias(&conn, name)?;
            crate::commands::add_to_wishlist_cmd(&conn, &mut after, name, None, &chrono::Local::now().date_naive().to_string())?
        }
    };
    let created = !local_before.contains_key(&appid);
    let mut entries = vec![];
    if created {
        entries.push(UndoEntry::Import { session_ids: vec![], local_games: vec![appid.clone()] });
    }
    if after.wishlist != before.wishlist {
        entries.push(save_prefs_change(&conn, before, after)?);
    }
    let shown = repo::game_name(&conn, &appid).ok().filter(|n| *n != appid).unwrap_or_else(|| name.to_string());
    let toast = toasts::game_added(repo::language(&conn), &shown, to == AddTo::Wishlist);
    respond(state, &mut conn, undo, UndoEntry::Many(entries), Some(&appid), toast)
}

#[tauri::command]
pub async fn library_add_game(app: tauri::AppHandle, name: String, appid: Option<String>, to: AddTo) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_add_game", move |app| library_add_game_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), name, appid, to)).await
}

pub fn library_add_game_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, name: String, appid: Option<String>, to: AddTo) -> Change {
    wiping.check()?;
    match appid.filter(|a| !a.is_empty()) {
        Some(appid) if to == AddTo::Library => adopt_wishlist(&state, &undo, &appid),
        _ => add_by_name(&state, &undo, &clean_name(&name)?, to),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_wishlisted_game_to_the_library_takes_it_off_the_wishlist() {
        let dir = std::env::temp_dir().join(format!("moth-add-wish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let undo = UndoStore::default();
        add_by_name(&state, &undo, "Silksong", AddTo::Wishlist).unwrap();
        let conn = state.open().unwrap();
        let user = repo::current_user(&conn).unwrap();
        assert_eq!(repo::load_prefs(&conn, &user).unwrap().wishlist.len(), 1);
        let done = add_by_name(&state, &undo, "Silksong", AddTo::Library).unwrap();
        assert!(done.toast.contains("Silksong"));
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.wishlist.is_empty(), "it is in the Library now, not on the wishlist");
        let w = World::load(&conn, &dir).unwrap();
        assert!(w.cards.iter().any(|c| c.name == "Silksong" && c.ownership != "wishlist"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
