use std::time::Duration;

use moth_core::live::LiveSource;
#[cfg(target_os = "android")]
use moth_core::phone_timer::{removed, step, Memory, ONGOING_ID, QUESTION_ID};
use moth_core::phone_timer::{decide, Kind, RunningTimer, Shown};
use rusqlite::Connection;

#[cfg(target_os = "android")]
const ONGOING_CHANNEL: &str = "running_timer";
const EVERY: Duration = Duration::from_secs(60);

/// Whether the person wants a line while a game is recorded that is not a phone timer.
pub fn recording_note_on(conn: &Connection) -> bool {
    crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(KEY).copied()).unwrap_or(true)
}

const KEY: &str = "notify_recording";

/// What to show now for the saved live state; `asked` is the session the question went out for. A phone timer always gets its line; other recording only when the switch is on.
/// A game a paired device records is not this line's: it has its own, one per device (`playing_elsewhere.rs`).
pub fn shown_now(conn: &Connection, asked: Option<&str>) -> anyhow::Result<(Shown, Option<String>)> {
    let state = crate::live::read_state(conn)?;
    let note = recording_note_on(conn);
    let name_of = |appid: &str| crate::repo::game_name(conn, appid).ok().filter(|n| n != appid).unwrap_or_else(|| moth_core::i18n::tr(crate::repo::language(conn), "Your game"));
    if let Some(live) = state.live.as_ref().filter(|l| l.source == LiveSource::Timer || note) {
        let kind = if live.source == LiveSource::Timer { Kind::Timer } else { Kind::Own };
        let name = name_of(&live.appid);
        let timer = RunningTimer { kind, session_id: &live.session_id, name: &name, played_secs: live.played_secs(chrono::Utc::now()), paused: live.paused_at.is_some() };
        return Ok((decide(crate::repo::language(conn), Some(&timer), asked), Some(live.session_id.clone())));
    }
    Ok((Shown::default(), None))
}

#[cfg(target_os = "android")]
pub fn start(app: &tauri::AppHandle) {
    use tauri::Manager;
    use tauri_plugin_notification::{Channel, Importance, NotificationExt};

    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    let mut mem = Memory::at_start();
    let lang = app.try_state::<crate::commands::AppState>().and_then(|s| s.open().ok()).map(|c| crate::repo::language(&c)).unwrap_or_default();
    let (name, description) = (moth_core::i18n::tr(lang, "Running timer"), moth_core::i18n::tr(lang, "The line shown while a Moth timer runs"));
    let _ = app.notification().create_channel(Channel::builder(ONGOING_CHANNEL, name).description(description).importance(Importance::Low).build());
    tasks.spawn_loop("phone_timer", std::time::Duration::ZERO, EVERY, move |_| {
        let Some(state) = app.try_state::<crate::commands::AppState>() else { return };
        let Ok((shown, session)) = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| shown_now(&conn, mem.asked.as_deref())) else { return };
        let plan = step(&mem, &shown, session.as_deref());
        if let Some((title, body)) = plan.ongoing {
            let _ = app.notification().builder().id(ONGOING_ID).channel_id(ONGOING_CHANNEL).title(title).body(body).ongoing().silent().show();
            mem.on_screen = true;
        }
        let ids = plan.remove.ids();
        if !ids.is_empty() {
            let ok = app.notification().remove_active(ids).is_ok();
            removed(&mut mem, plan.remove, ok);
        }
        if let Some((title, body)) = plan.question {
            let _ = app.notification().builder().id(QUESTION_ID).title(title).body(body).auto_cancel().show();
            mem.asked = session;
        }
    });
}

#[cfg(not(target_os = "android"))]
pub fn start(_: &tauri::AppHandle) {
    let _ = EVERY;
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn with_no_timer_running_nothing_is_shown() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let (shown, session) = shown_now(&conn, None).unwrap();
        assert_eq!((shown, session), (Shown::default(), None));
    }

    fn heard(name: &str) {
        crate::peer_live::heard("dev-x", Some(moth_core::events::lan::PeerLive { appid: "123".into(), name: name.into(), start: chrono::Utc::now().to_rfc3339() }));
    }

    #[test]
    fn a_game_on_a_paired_device_leaves_the_timer_line_to_its_own_lines() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        heard("Celeste");
        assert_eq!(shown_now(&conn, None).unwrap(), (Shown::default(), None), "playing_elsewhere shows it");
        crate::peer_live::clear();
    }
}
