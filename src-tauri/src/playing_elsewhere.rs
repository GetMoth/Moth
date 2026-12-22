//! "Playing <game> on <device>" on the phone while another of the person's devices records a game: the Rust
//! glue around `moth_core::playing_elsewhere`. The phone learns of the game from the `live` line in the LAN
//! hello (`peer_live.rs`): the open app's pass over the saved peers hears it every minute, and the
//! background look (`android_background::playingNote`) asks the peers for their hello alone when nothing was
//! heard lately (`lan_sync::ask_live`). Kotlin (`PlayingLine.kt`) shows what the plan says, beside the phone's
//! own "Playing" line. No server, no push: a phone that cannot reach the device on the LAN shows nothing.
//! See src-tauri/README.md "Games on your other devices".
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::Path;

use moth_core::playing_elsewhere::{self as pure, ElsewhereIn, ElsewherePlan, Heard, SWITCH_KEY};
use rusqlite::Connection;

/// The switch in Settings → Notifications; on out of the box.
pub fn on(conn: &Connection) -> bool {
    crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(SWITCH_KEY).copied()).unwrap_or(true)
}

/// Whether the phone's periodic job should keep running for these lines.
pub fn job_wanted(conn: &Connection) -> bool {
    pure::job_wanted(on(conn), crate::lan_sync::peers(conn).map(|p| p.len()).unwrap_or(0))
}

/// One look: asks the saved peers over the LAN first when on an unmetered network and nothing was
/// heard from any of them lately, then plans the lines from what this process has heard.
pub fn look(conn: &Connection, data_dir: &Path, now_ms: i64, unmetered: bool) -> ElsewherePlan {
    let on = on(conn);
    if unmetered {
        let peers = crate::lan_sync::peers(conn).unwrap_or_default();
        if pure::should_ask(on, peers.len(), crate::peer_live::last_heard_age()) {
            ask(conn, data_dir, &peers);
        }
    }
    plan_now(conn, on, now_ms)
}

/// Asks every saved peer for its hello. A peer that is off or unreachable is only logged: its old line, if
/// any, goes stale on its own. Never makes a sync key, and waits while the keystore was locked a moment ago.
fn ask(conn: &Connection, data_dir: &Path, peers: &[String]) {
    if crate::secrets::background_paused() {
        return;
    }
    let Some(key) = crate::device_sync::existing_key(&crate::device_sync::key_path(data_dir)) else { return };
    for entry in peers {
        match crate::lan_sync::ask_live(conn, &key, entry) {
            Ok(()) => log::debug!("live line asked peer={}", moth_core::diag_log::value(entry)),
            Err(e) => log::debug!("live line not asked peer={} reason={}", moth_core::diag_log::value(entry), moth_core::diag_log::value(&format!("{e:#}"))),
        }
    }
}

/// The lines for what this process last heard, without asking anyone.
pub fn plan_now(conn: &Connection, on: bool, now_ms: i64) -> ElsewherePlan {
    let lang = crate::repo::language(conn);
    let own_device = crate::session_events::device_id(conn).map(|d| d.as_str().to_string()).unwrap_or_default();
    let own_appid = crate::live::read_state(conn).ok().and_then(|s| s.live).map(|l| l.appid);
    let names = crate::sync_peers::peer_names(conn).unwrap_or_default();
    let all = crate::peer_live::all_heard();
    let heard: Vec<Heard> = all.iter().map(|(device, live, age)| Heard { device, name: names.get(device).map(String::as_str), live, age_secs: *age }).collect();
    pure::plan(&ElsewhereIn { lang, on, own_device: &own_device, own_appid: own_appid.as_deref(), heard: &heard, now_ms })
}

/// The open app heard a paired device's game start, change or end, or the switch moved: asks the phone for a
/// look soon (`PlayingLine.checkSoon`, about 30 seconds), which shows or removes the lines.
pub fn look_soon() {
    #[cfg(target_os = "android")]
    if let Err(e) = crate::android_bridge::check_playing_soon() {
        log::debug!("playing look not asked reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::events::lan::PeerLive;

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn heard(device: &str, appid: &str, name: &str) {
        crate::peer_live::heard(device, Some(PeerLive { appid: appid.into(), name: name.into(), start: chrono::Utc::now().to_rfc3339() }));
    }

    #[test]
    fn a_game_on_a_paired_device_gets_its_line_unless_the_switch_is_off() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = mem();
        assert!(on(&conn), "on out of the box");
        heard("dpc", "1145360", "Hades");
        let now = chrono::Utc::now().timestamp_millis();
        let p = plan_now(&conn, on(&conn), now);
        assert_eq!(p.show.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Playing Hades on another device"]);
        assert_eq!(p.recheck_ms, Some(pure::RECHECK_MS));
        let user = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &user, SWITCH_KEY, false).unwrap();
        assert!(!on(&conn));
        let off = look(&conn, Path::new("/nonexistent"), now, true);
        assert!(off.show.is_empty() && off.gone.len() == pure::SLOTS);
        crate::peer_live::clear();
    }

    #[test]
    fn forgetting_a_device_removes_its_line_at_the_next_look_not_when_it_goes_stale() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = mem();
        heard("dpc", "1145360", "Hades");
        heard("ddeck", "292030", "The Witcher 3");
        let now = chrono::Utc::now().timestamp_millis();
        let before = plan_now(&conn, true, now);
        assert_eq!(before.show.len(), 2);
        crate::sync_peers::forget(&conn, "dpc").unwrap();
        let after = plan_now(&conn, true, now);
        assert_eq!(after.show.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Playing The Witcher 3 on another device"]);
        let hades = before.show.iter().find(|n| n.title.starts_with("Playing Hades on")).expect("the PC's line before").id;
        assert!(after.gone.contains(&hades), "the forgotten device's id is removed");
        assert!(crate::peer_live::elsewhere(None).is_some_and(|e| e.device == "ddeck"), "Tonight no longer shows the PC's game");
        crate::peer_live::clear();
    }

    #[test]
    fn this_phone_s_own_id_and_its_own_game_never_get_a_line() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = mem();
        let own = crate::session_events::device_id(&conn).unwrap();
        heard(own.as_str(), "1", "Celeste");
        let now = chrono::Utc::now().timestamp_millis();
        assert!(plan_now(&conn, true, now).show.is_empty(), "a hello under this install's own id");
        heard("dpc", "2", "Hades");
        conn.execute("INSERT OR REPLACE INTO local_games (appid, name) VALUES ('2', 'Hades')", []).unwrap();
        crate::live::with_state(&conn, |s| {
            s.live = Some(moth_core::live::Live { appid: "2".into(), session_id: "s1".into(), start: chrono::Utc::now(), source: moth_core::live::LiveSource::Timer, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        })
        .unwrap();
        assert!(plan_now(&conn, true, now).show.is_empty(), "the phone records that game itself");
        crate::peer_live::clear();
    }

    #[test]
    fn the_job_runs_for_these_lines_only_with_a_peer_to_ask() {
        let conn = mem();
        assert!(!job_wanted(&conn));
        crate::lan_sync::store_peers(&conn, &["192.168.1.20".to_string()]).unwrap();
        assert!(job_wanted(&conn));
        let user = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &user, SWITCH_KEY, false).unwrap();
        assert!(!job_wanted(&conn));
    }

    #[test]
    fn a_look_with_no_key_asks_nobody_and_still_plans() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = mem();
        crate::lan_sync::store_peers(&conn, &["127.0.0.1:9".to_string()]).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-elsewhere-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = look(&conn, &dir, chrono::Utc::now().timestamp_millis(), true);
        assert!(p.show.is_empty());
        assert!(!dir.join("sync_key").exists() && !dir.join("sync_key.sealed").exists(), "a look never makes a key");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_metered_look_does_not_probe_lan_peers_and_still_plans() {
        let _lock = crate::peer_live::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::peer_live::clear();
        let conn = mem();
        let dir = std::env::temp_dir().join(format!("moth-elsewhere-metered-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = moth_core::events::chunk::SyncKey::from_bytes([19; 32]);
        crate::device_sync::adopt_key(&crate::device_sync::key_path(&dir), &key.to_code()).unwrap();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        crate::lan_sync::store_peers(&conn, &[addr.to_string()]).unwrap();

        let p = look(&conn, &dir, chrono::Utc::now().timestamp_millis(), false);
        assert!(p.show.is_empty());
        assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock), "no TCP probe on metered network");
        std::fs::remove_dir_all(&dir).ok();
    }
}
