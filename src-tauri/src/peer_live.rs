use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use moth_core::events::lan::{live_is_fresh, PeerLive};
use rusqlite::Connection;

static CHANGED: AtomicBool = AtomicBool::new(false);

static SEEN: Mutex<BTreeMap<String, (PeerLive, i64)>> = Mutex::new(BTreeMap::new());

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn seen() -> std::sync::MutexGuard<'static, BTreeMap<String, (PeerLive, i64)>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What this device is recording now, for the hello it sends: the live game unless it is paused, with its name.
pub fn own(conn: &Connection) -> Result<Option<PeerLive>> {
    let state = crate::live::read_state(conn)?;
    let Some(live) = state.live.filter(|l| l.paused_at.is_none()) else { return Ok(None) };
    Ok(Some(PeerLive { appid: live.appid.clone(), name: crate::repo::game_name(conn, &live.appid)?, start: (live.start + chrono::Duration::milliseconds((live.paused_secs * 1000.0) as i64)).to_rfc3339() }.cut()))
}

/// A hello from a paired device arrived: remember the game it is recording, or forget the one it was.
pub fn heard(device: &str, live: Option<PeerLive>) {
    let mut seen = seen();
    match live.and_then(PeerLive::accepted) {
        Some(live) => {
            let same = seen.get(device).is_some_and(|(before, _)| *before == live);
            seen.insert(device.to_string(), (live, now_secs()));
            if !same {
                CHANGED.store(true, Ordering::SeqCst);
            }
        }
        None => {
            if seen.remove(device).is_some() {
                CHANGED.store(true, Ordering::SeqCst);
            }
        }
    }
}

/// Whether a peer's game appeared, changed or ended since this was last asked, so the screens can be told once.
pub fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

pub struct Elsewhere {
    pub device: String,
    pub live: PeerLive,
}

/// The game a paired device is recording that this device is not: the most recently heard one that has not gone stale, with the device's id.
pub fn elsewhere(skip_appid: Option<&str>) -> Option<Elsewhere> {
    let mut seen = seen();
    seen.retain(|_, (_, at)| live_is_fresh(now_secs() - *at));
    seen.iter()
        .filter(|(_, (live, _))| Some(live.appid.as_str()) != skip_appid)
        .max_by_key(|(_, (_, at))| *at)
        .map(|(device, (live, _))| Elsewhere { device: device.clone(), live: live.clone() })
}

#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn clear() {
    seen().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(appid: &str) -> PeerLive {
        PeerLive { appid: appid.into(), name: "Hades".into(), start: "2026-11-07T21:00:00+00:00".into() }
    }

    #[test]
    fn a_peer_s_game_shows_until_its_next_hello_says_nothing() {
        let _only = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        heard("pc", Some(line("1145360")));
        assert_eq!(elsewhere(None).unwrap().live.appid, "1145360");
        heard("pc", None);
        assert!(elsewhere(None).is_none());
    }

    #[test]
    fn a_bad_line_is_dropped_and_clears_what_the_device_said_before() {
        let _only = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        heard("pc", Some(line("1")));
        heard("pc", Some(PeerLive { appid: String::new(), ..line("1") }));
        assert!(elsewhere(None).is_none());
    }

    #[test]
    fn the_game_this_device_is_already_recording_is_not_shown_again_as_elsewhere() {
        let _only = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        heard("pc", Some(line("1145360")));
        assert!(elsewhere(Some("1145360")).is_none());
        assert!(elsewhere(Some("2")).is_some());
    }
}
