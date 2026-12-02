//! The phone's home-screen widget snapshot (G2). Rust computes it with the pure half
//! (`moth_core::phone_glance`) from the same input Tonight uses and writes it as `phone_glance.json` into
//! the data folder; the Kotlin widget (`MothWidget.kt`) only reads and shows it. It is written whenever
//! the phone records play or syncs (a nudge from those passes), when Moth goes to the background, every
//! quarter hour while Moth runs, and by the background job when the snapshot is old
//! (`android_background.rs`). After each write Kotlin is told to redraw the widgets.
//! See src-tauri/README.md "Phone widget and playing line".
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use moth_core::phone_glance::{self, Glance, PlayingIn};
use rusqlite::Connection;

/// One snapshot at a time; a nudge while one is written waits and then writes again with the newer data.
static WRITING: Mutex<()> = Mutex::new(());

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(phone_glance::FILE)
}

/// The snapshot on disk; `None` when there is none or it cannot be read.
pub fn read(data_dir: &Path) -> Option<Glance> {
    serde_json::from_slice(&std::fs::read(path(data_dir)).ok()?).ok()
}

/// `(package, game name)` for every app paired with a library game.
fn paired_games(conn: &Connection) -> Result<Vec<(String, String)>> {
    Ok(crate::phone_usage::mapped_packages(conn)?.into_iter().map(|(package, appid)| {
        let name = crate::repo::game_name(conn, &appid).ok().filter(|n| !n.is_empty()).unwrap_or(appid);
        (package, name)
    }).collect())
}

pub fn build(conn: &Connection, data_dir: &Path, now_ms: i64) -> Result<Glance> {
    let input = crate::tonight::tonight_input(conn, data_dir)?;
    let view = moth_core::tonight_view::build(&input);
    let games = paired_games(conn)?;
    let playing = PlayingIn { on: crate::phone_timer::recording_note_on(conn), games: &games };
    Ok(phone_glance::glance(&input, &view, &playing, now_ms))
}

/// Writes a fresh snapshot, keeping the last look's events while the paired games are the same. Answers
/// whether anything the widget shows changed since the last one.
pub fn write(conn: &Connection, data_dir: &Path, now_ms: i64) -> Result<bool> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut fresh = build(conn, data_dir, now_ms)?;
    let old = read(data_dir);
    if let Some(old) = old.as_ref().filter(|old| old.playing.titles == fresh.playing.titles) {
        fresh.playing.last_look = old.playing.last_look.clone();
    }
    let shown = |g: &Glance| Glance { made_at_ms: 0, playing: phone_glance::Playing { last_look: None, ..g.playing.clone() }, ..g.clone() };
    let changed = old.is_none_or(|old| shown(&old) != shown(&fresh));
    crate::cover_files::write_atomic(&path(data_dir), &serde_json::to_vec(&fresh)?)?;
    Ok(changed)
}

/// The "Playing" line for the events Kotlin read from `read_from_ms` (`phone_glance::note_since_last_look`);
/// the snapshot keeps what the next look needs. No snapshot: no line, nothing written.
pub fn playing_note(data_dir: &Path, events: &[moth_core::phone_usage::UsageEvent], read_from_ms: i64, now_ms: i64) -> phone_glance::NotePlan {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut glance = read(data_dir);
    let (plan, keep) = phone_glance::note_since_last_look(glance.as_ref(), events, read_from_ms, now_ms);
    if let Some(g) = glance.as_mut() {
        g.playing.last_look = keep;
        let written = serde_json::to_vec(g).map_err(anyhow::Error::from).and_then(|bytes| crate::cover_files::write_atomic(&path(data_dir), &bytes).map_err(anyhow::Error::from));
        if let Err(e) = written {
            log::warn!("last look not kept reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    }
    plan
}

/// Makes the snapshot again and tells the widgets; also tells the background job whether the consoles
/// need it (G6) or the lines for games on the paired devices do (`playing_elsewhere`).
#[cfg(target_os = "android")]
pub fn refresh(app: &tauri::AppHandle) {
    use tauri::Manager;
    let (Some(state), Some(wiping)) = (app.try_state::<crate::commands::AppState>(), app.try_state::<crate::wiping::Wiping>()) else { return };
    if wiping.active() {
        return;
    }
    let Ok(conn) = state.open() else { return };
    let now_ms = chrono::Utc::now().timestamp_millis();
    match write(&conn, &state.data_dir, now_ms) {
        Ok(changed) => {
            // "consoles" tells Kotlin the job has Rust work to keep it for: the consoles or other devices' games.
            let consoles = crate::unofficial_connectors::background_wanted(&conn) || crate::playing_elsewhere::job_wanted(&conn);
            if let Err(e) = crate::android_bridge::glance_written(&state.data_dir, changed, consoles) {
                log::warn!("widget not told reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            }
        }
        Err(e) => log::warn!("widget snapshot not written reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
    }
}

/// Something the widget shows may have changed: write the snapshot soon, off this thread.
pub fn nudge(app: &tauri::AppHandle) {
    #[cfg(target_os = "android")]
    if let Some(tasks) = crate::tasks::Tasks::of(app) {
        let app = app.clone();
        tasks.spawn_job("phone_glance", move |_| refresh(&app));
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

/// On the phone: a snapshot soon after start, then every quarter hour while Moth runs.
pub fn start(app: &tauri::AppHandle) {
    #[cfg(target_os = "android")]
    if let Some(tasks) = crate::tasks::Tasks::of(app) {
        let app = app.clone();
        tasks.spawn_loop("phone_glance", std::time::Duration::from_secs(3), std::time::Duration::from_secs(15 * 60), move |_| refresh(&app));
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-glance-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_snapshot_names_paired_games_and_reports_only_real_changes() {
        let dir = scratch();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::repo::insert_local_game(&conn, "local:g", "Genshin Impact").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.genshin", "local:g").unwrap();
        assert!(write(&conn, &dir, 1_000).unwrap(), "the first snapshot is a change");
        let g = read(&dir).expect("written");
        assert_eq!(g.playing.titles["com.example.genshin"], "Playing Genshin Impact");
        assert!(g.playing.on, "the recording switch is on out of the box");
        assert_eq!((g.tonight.as_str(), g.week.as_str()), ("Today", "This week"));
        assert!(!write(&conn, &dir, 2_000).unwrap(), "only the time moved");
        assert_eq!(read(&dir).unwrap().made_at_ms, 2_000);
        crate::phone_usage::map_package(&conn, "com.example.other", "local:g").unwrap();
        assert!(write(&conn, &dir, 3_000).unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_look_keeps_what_the_next_needs_and_a_fresh_snapshot_keeps_it_until_the_games_change() {
        use moth_core::phone_glance::{LOOK_BACK_MS, LOOK_OVERLAP_MS};
        use moth_core::phone_usage::{UsageEvent, UsageKind};
        const MIN: i64 = 60_000;
        let dir = scratch();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::repo::insert_local_game(&conn, "local:g", "Genshin Impact").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.genshin", "local:g").unwrap();
        write(&conn, &dir, 1_000).unwrap();
        let resumed = UsageEvent { package: "com.example.genshin".into(), at_ms: 10 * MIN, kind: UsageKind::Resumed };
        let first = playing_note(&dir, std::slice::from_ref(&resumed), 20 * MIN - LOOK_BACK_MS, 20 * MIN);
        assert_eq!(first.show.as_ref().map(|s| s.since_ms), Some(10 * MIN));
        let kept = read(&dir).unwrap().playing.last_look.expect("kept");
        assert_eq!(kept.read_from_ms, 20 * MIN - LOOK_OVERLAP_MS, "the first look read 6 h, so the next reads only since it");
        let again = playing_note(&dir, &[], kept.read_from_ms, 24 * MIN);
        assert_eq!(again.show.map(|s| s.since_ms), Some(10 * MIN), "the start comes from the kept events, not a 6 h read");
        assert!(!write(&conn, &dir, 2_000).unwrap(), "the kept events are not a change for the widget");
        assert!(read(&dir).unwrap().playing.last_look.is_some());
        crate::phone_usage::map_package(&conn, "com.example.other", "local:g").unwrap();
        assert!(write(&conn, &dir, 3_000).unwrap());
        assert_eq!(read(&dir).unwrap().playing.last_look, None, "other games: the next look reads 6 h again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_rewrite_between_the_kotlin_read_and_the_look_loses_the_line_only_until_the_next_look() {
        use moth_core::phone_glance::{LOOK_BACK_MS, READ_ALL};
        use moth_core::phone_usage::{UsageEvent, UsageKind};
        const MIN: i64 = 60_000;
        let dir = scratch();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::repo::insert_local_game(&conn, "local:g", "Genshin Impact").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.genshin", "local:g").unwrap();
        write(&conn, &dir, 1_000).unwrap();
        let timeline = [UsageEvent { package: "com.example.genshin".into(), at_ms: 10 * MIN, kind: UsageKind::Resumed }];
        // What `PlayingLine.kt` reads: from the later of 6 h ago and the snapshot's `read_from_ms`, up to now.
        let kotlin_read = |now: i64| {
            let from = read(&dir).and_then(|g| g.playing.last_look).map_or(0, |l| l.read_from_ms).max(now - LOOK_BACK_MS);
            (timeline.iter().filter(|e| e.at_ms >= from && e.at_ms < now).cloned().collect::<Vec<_>>(), from)
        };
        let look = |(events, from): (Vec<UsageEvent>, i64), now: i64| playing_note(&dir, &events, from, now).show;
        for now in [20 * MIN, 22 * MIN, 24 * MIN] {
            assert_eq!(look(kotlin_read(now), now).map(|s| s.since_ms), Some(10 * MIN));
        }
        assert!(kotlin_read(26 * MIN).0.is_empty(), "rechecks read only the last minutes");
        let cut_short = kotlin_read(26 * MIN);
        crate::repo::insert_local_game(&conn, "local:h", "Honkai").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.honkai", "local:h").unwrap();
        write(&conn, &dir, 2_000).unwrap();
        assert_eq!(read(&dir).unwrap().playing.last_look, None, "the new pairing dropped last_look");
        assert!(look(cut_short, 26 * MIN).is_none(), "the look that raced the rewrite misses the line");
        assert_eq!(read(&dir).unwrap().playing.last_look.map(|l| l.read_from_ms), Some(READ_ALL));
        let full = kotlin_read(28 * MIN);
        assert_eq!(full.0.len(), 1, "the next look reads 6 h");
        let back = look(full, 28 * MIN).expect("the line is back");
        assert_eq!((back.since_ms, back.title.as_str()), (10 * MIN, "Playing Genshin Impact"));
        assert_eq!(look(kotlin_read(30 * MIN), 30 * MIN).map(|s| s.since_ms), Some(10 * MIN), "and keeps its start after");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_looks_that_raced_one_rewrite_lose_the_line_only_until_the_next_look() {
        use moth_core::phone_glance::{LOOK_BACK_MS, READ_ALL};
        use moth_core::phone_usage::{UsageEvent, UsageKind};
        const MIN: i64 = 60_000;
        let dir = scratch();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::repo::insert_local_game(&conn, "local:g", "Genshin Impact").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.genshin", "local:g").unwrap();
        write(&conn, &dir, 1_000).unwrap();
        let timeline = [UsageEvent { package: "com.example.genshin".into(), at_ms: 10 * MIN, kind: UsageKind::Resumed }];
        let kotlin_read = |now: i64| {
            let from = read(&dir).and_then(|g| g.playing.last_look).map_or(0, |l| l.read_from_ms).max(now - LOOK_BACK_MS);
            (timeline.iter().filter(|e| e.at_ms >= from && e.at_ms < now).cloned().collect::<Vec<_>>(), from)
        };
        let look = |(events, from): (Vec<UsageEvent>, i64), now: i64| playing_note(&dir, &events, from, now).show;
        for now in (12..=32).step_by(2).map(|m| m * MIN) {
            assert_eq!(look(kotlin_read(now), now).map(|s| s.since_ms), Some(10 * MIN));
        }
        // The `moth-playing` worker and the periodic job read the snapshot within milliseconds of each other...
        let (worker, job) = (kotlin_read(34 * MIN), kotlin_read(34 * MIN + 5));
        assert!(worker.0.is_empty() && job.0.is_empty(), "both read only since the last look");
        // ...and a new pairing rewrites it, dropping `last_look`, before either reaches Rust.
        crate::repo::insert_local_game(&conn, "local:h", "Honkai").unwrap();
        crate::phone_usage::map_package(&conn, "com.example.honkai", "local:h").unwrap();
        write(&conn, &dir, 2_000).unwrap();
        assert!(look(worker, 34 * MIN).is_none());
        assert!(look(job, 34 * MIN + 5).is_none());
        assert_eq!(read(&dir).unwrap().playing.last_look.map(|l| l.read_from_ms), Some(READ_ALL), "the second look kept the first one's full-read marker");
        for now in (36..=50).step_by(2).map(|m| m * MIN) {
            let back = look(kotlin_read(now), now).unwrap_or_else(|| panic!("no line at {} min", now / MIN));
            assert_eq!((back.since_ms, back.title.as_str()), (10 * MIN, "Playing Genshin Impact"));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_look_without_a_snapshot_shows_nothing_and_writes_nothing() {
        let dir = scratch();
        assert!(playing_note(&dir, &[], 0, 1_000).show.is_none());
        assert!(read(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_file_reads_as_none() {
        let dir = scratch();
        assert!(read(&dir).is_none());
        std::fs::write(path(&dir), b"not json").unwrap();
        assert!(read(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
