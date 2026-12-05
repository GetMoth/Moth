use super::*;

#[tauri::command]
pub async fn library_set_status(app: tauri::AppHandle, appid: String, status: String, before_moth: Option<bool>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_status", move |app| library_set_status_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, status, before_moth)).await
}

pub fn library_set_status_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, status: String, before_moth: Option<bool>) -> Change {
    wiping.check()?;
    let status = Status::from_key(&status).filter(|s| *s != Status::Wishlist).ok_or("not a status you can pick")?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        if w.card(&appid).is_none() {
            return Err(format!("no game {appid}"));
        }
        let members = w.members(&appid);
        let played: f64 = members.iter().filter_map(|m| w.card(m)).map(|c| c.played_hours).sum();
        if !status_allowed(status, played) {
            let label = moth_core::i18n::tr(w.lang(), status.label());
            return Err(if played > 0.0 { moth_core::i18n::tr_with(w.lang(), "{} doesn't fit a game with this much play.", &[&label]) } else { moth_core::i18n::tr_with(w.lang(), "{} doesn't fit a game with no play.", &[&label]) });
        }
        if before_moth == Some(true) && status != Status::Finished {
            return Err("only a finished game can be finished before Moth".into());
        }
        library_ops::set_status(prefs, &members, status, &w.today().to_string());
        if before_moth == Some(true) {
            library_ops::set_finished_before_moth(prefs, &members, true);
            return Ok(toasts::finished_before_moth_set(w.lang(), &name_of(w, &appid), true));
        }
        Ok(toasts::status_set(w.lang(), &name_of(w, &appid), status.label()))
    })
}

/// Moves an already finished game between "finished now" and "finished before Moth".
#[tauri::command]
pub async fn library_set_finished_before_moth(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_finished_before_moth", move |app| library_set_finished_before_moth_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub fn library_set_finished_before_moth_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        if w.card(&appid).is_none() {
            return Err(format!("no game {appid}"));
        }
        let members = w.members(&appid);
        if !members.iter().any(|m| prefs.completed.contains_key(m)) {
            return Err("this game isn't finished".into());
        }
        library_ops::set_finished_before_moth(prefs, &members, on);
        Ok(toasts::finished_before_moth_set(w.lang(), &name_of(w, &appid), on))
    })
}

#[tauri::command]
pub async fn library_set_up_next(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_up_next", move |app| library_set_up_next_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub(crate) fn set_up_next_change(state: &AppState, undo: &UndoStore, appid: &str, on: bool) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        let members = w.members(appid);
        if !on {
            library_ops::up_next_remove(prefs, &members);
            return Ok(toasts::up_next_set(w.lang(), &name_of(w, appid), false));
        }
        library_ops::up_next_add(prefs, &members);
        Ok(crate::library::up_next_toast(w, appid, &name_of(w, appid)))
    })
}

pub fn library_set_up_next_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    set_up_next_change(&state, &undo, &appid, on)
}

#[tauri::command]
pub async fn library_move_to_front(app: tauri::AppHandle, appid: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_move_to_front", move |app| library_move_to_front_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub(crate) fn move_to_front_change(state: &AppState, undo: &UndoStore, appid: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::move_to_front(prefs, &w.members(appid));
        Ok(toasts::first_in_up_next(w.lang(), &name_of(w, appid)))
    })
}

pub fn library_move_to_front_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String) -> Change {
    wiping.check()?;
    move_to_front_change(&state, &undo, &appid)
}

#[tauri::command]
pub async fn library_set_release_alert(app: tauri::AppHandle, appid: String, on: bool) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_release_alert", move |app| library_set_release_alert_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, on)).await
}

pub(crate) fn release_alert_change(state: &AppState, undo: &UndoStore, appid: &str, on: bool) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_release_alert(prefs, &w.members(appid), on);
        Ok(toasts::release_alert_set(w.lang(), &name_of(w, appid), on))
    })
}

pub fn library_set_release_alert_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, on: bool) -> Change {
    wiping.check()?;
    release_alert_change(&state, &undo, &appid, on)
}

/// `lane` is 0-based; `None` goes back to Auto.
#[tauri::command]
pub async fn library_set_pin(app: tauri::AppHandle, appid: String, lane: Option<i64>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_pin", move |app| library_set_pin_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, lane)).await
}

pub(crate) fn pin_change(state: &AppState, undo: &UndoStore, appid: &str, lane: Option<i64>) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_pin(prefs, &w.members(appid), lane)?;
        Ok(toasts::pin_set(w.lang(), &name_of(w, appid), lane))
    })
}

pub fn library_set_pin_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, lane: Option<i64>) -> Change {
    wiping.check()?;
    pin_change(&state, &undo, &appid, lane)
}

/// `due` is an ISO date; `None` clears it.
#[tauri::command]
pub async fn library_set_due(app: tauri::AppHandle, appid: String, due: Option<String>) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_due", move |app| library_set_due_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, due)).await
}

pub(crate) fn due_change(state: &AppState, undo: &UndoStore, appid: &str, due: Option<&str>) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        known(w, appid)?;
        library_ops::set_due(prefs, &w.members(appid), due)?;
        Ok(toasts::due_set(w.lang(), &name_of(w, appid), due.is_some()))
    })
}

pub fn library_set_due_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, due: Option<String>) -> Change {
    wiping.check()?;
    due_change(&state, &undo, &appid, due.as_deref())
}

/// `mode` is `finish_run` or `new_run`; `length` is `main`, `extras` or `complete`. The date is set with `library_set_due`.
#[tauri::command]
pub async fn library_set_goal(app: tauri::AppHandle, appid: String, mode: String, length: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_goal", move |app| library_set_goal_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, mode, length)).await
}

pub fn library_set_goal_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, mode: String, length: String) -> Change {
    wiping.check()?;
    let mode = match mode.as_str() {
        "finish_run" => moth_core::goal::Mode::FinishRun,
        "new_run" => moth_core::goal::Mode::NewRun,
        _ => return Err("mode must be finish_run or new_run".to_string()),
    };
    let length = match length.as_str() {
        "main" => moth_core::goal::Length::Main,
        "extras" => moth_core::goal::Length::Extras,
        "complete" => moth_core::goal::Length::Complete,
        _ => return Err("length must be main, extras or complete".to_string()),
    };
    change(&state, &undo, Some(&appid), |w, prefs| {
        known(w, &appid)?;
        library_ops::set_goal(prefs, &w.members(&appid), mode, length, chrono::Local::now().date_naive())?;
        Ok(toasts::game_goal_set(w.lang(), &name_of(w, &appid)))
    })
}

#[tauri::command]
pub async fn library_fix_hours(app: tauri::AppHandle, appid: String, fix: HoursFix) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_fix_hours", move |app| library_fix_hours_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, fix)).await
}

pub fn library_fix_hours_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, fix: HoursFix) -> Change {
    wiping.check()?;
    change(&state, &undo, Some(&appid), |w, prefs| {
        let members = w.members(&appid);
        let cards: Vec<_> = members.iter().filter_map(|m| w.card(m)).collect();
        let primary = cards.first().ok_or("no such game")?;
        let tracked = primary.played_hours - primary.hour_fix;
        let others: f64 = cards.iter().skip(1).map(|c| c.played_hours).sum();
        let live = w.live.as_ref().filter(|l| members.contains(&l.appid)).map_or(0.0, |l| l.played_secs(chrono::Utc::now()) / 3600.0);
        library_ops::fix_hours(prefs, &members, &fix, tracked, others, live)?;
        Ok(toasts::hours_fixed(w.lang(), &name_of(w, &appid), matches!(fix, HoursFix::UseTracked)))
    })
}

pub(crate) fn copy_ownership_change(state: &AppState, undo: &UndoStore, appid: &str, copy_appid: &str, kind: &str) -> Change {
    change(state, undo, Some(appid), |w, prefs| {
        library_ops::set_copy_ownership(prefs, &w.members(appid), copy_appid, kind)?;
        let label = moth_core::game_card::ownership_label(kind).unwrap_or(kind);
        Ok(toasts::copy_ownership_set(w.lang(), &name_of(w, appid), moth_core::stores::store_of(copy_appid), label))
    })
}

/// One copy's ownership: Digital, Physical, Game Pass, PS Plus or Borrowed.
#[tauri::command]
pub async fn library_set_copy_ownership(app: tauri::AppHandle, appid: String, copy_appid: String, kind: String) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_set_copy_ownership", move |app| library_set_copy_ownership_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, copy_appid, kind)).await
}

pub fn library_set_copy_ownership_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, copy_appid: String, kind: String) -> Change {
    wiping.check()?;
    copy_ownership_change(&state, &undo, &appid, &copy_appid, &kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_commands::test_support::*;

    #[test]
    fn ownership_is_set_per_copy_shows_on_the_card_and_undoes() {
        let (state, undo) = scratch_state(&[("1", "Hades"), ("gog:1", "Hades")]);
        let done = copy_ownership_change(&state, &undo, "1", "gog:1", "physical").unwrap();
        assert_eq!(copies(&done), [("1".to_string(), "digital".to_string()), ("gog:1".to_string(), "physical".to_string())]);
        assert!(done.toast.contains("GOG") && done.toast.contains("Physical"), "{}", done.toast);
        let done2 = copy_ownership_change(&state, &undo, "1", "1", "game_pass").unwrap();
        assert_eq!(copies(&done2)[0].1, "game_pass");
        assert_eq!(copies(&done2)[1].1, "physical", "the other copy keeps its own");
        assert!(copy_ownership_change(&state, &undo, "1", "epic:x", "borrowed").is_err());
        assert!(copy_ownership_change(&state, &undo, "1", "1", "stolen").is_err());
        undo_it(&state, &undo, &done2.undo);
        let (_, w) = load(&state).unwrap();
        assert_eq!(library::card_view(&w, "1").unwrap().details.sections.copies.rows[0].ownership, "digital");
        undo_it(&state, &undo, &done.undo);
        let (_, w) = load(&state).unwrap();
        assert!(w.prefs.ownership.is_empty());
        std::fs::remove_dir_all(&state.data_dir).ok();
    }
}
