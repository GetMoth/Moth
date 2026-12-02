// Runs the unmatched-programs flow on a scratch copy of the real data dir (never the real one): the one-time import of
// pending_matches.json through db::open, then what the Needs-you inbox would show, then an Add and an Undo.
mod common;

use anyhow::Result;
use chrono::{Duration, Utc};
use moth_core::unmatched::UnmatchedGame;
use moth_lib::{pending_matches as pm, repo};

const POLL: f64 = 10.0 / 60.0;

fn seen(conn: &rusqlite::Connection, key: &str, minutes: i64) -> Result<()> {
    let start = Utc::now() - Duration::minutes(minutes + 1);
    for i in 0..minutes * 6 {
        pm::record_sightings(conn, &[(key.to_string(), format!("{key}/game.exe"))].into(), POLL, start + Duration::seconds(10 * i))?;
    }
    Ok(())
}

fn show(conn: &rusqlite::Connection, label: &str) -> Result<()> {
    let view = pm::build_view(conn)?;
    println!("{label}: {} Needs-you item(s)", view.items.len());
    for i in &view.items {
        println!("  [{}] {} -- {} ({} / {})", i.id, i.title, i.sub, i.add_label, i.ignore_label);
    }
    Ok(())
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("pending")?;
    let legacy = scratch.dir.join("pending_matches.json");
    println!("pending_matches.json in the copy: {}", if legacy.exists() { std::fs::read_to_string(&legacy)?.trim().to_string() } else { "absent".into() });
    let conn = moth_lib::db::open(&scratch.db)?;
    println!("after db::open: file present = {}, imported copy present = {}", legacy.exists(), scratch.dir.join("pending_matches.json.imported").exists());
    println!("carried over from the old file: {} entries", pm::load_all(&conn)?.len());
    show(&conn, "real data")?;

    let key = "/scratch/Games/Smoke Test Game";
    seen(&conn, key, 25)?;
    show(&conn, "after a 25 minute sighting")?;
    let sessions = repo::load_sessions(&conn)?.len();
    let picker = moth_core::unmatched::picker(moth_core::i18n::Lang::English, "Smoke Test Game", "smoke", &pm::candidates(&conn, "smoke")?);
    println!("picker: {} / hits {} / {:?}", picker.title, picker.hits.len(), picker.new_game_label);

    let done = pm::add(&conn, key, &UnmatchedGame::NewGame { name: "Smoke Test Game".into() }, Utc::now())?;
    println!("add: {}", done.toast);
    let rows = repo::load_sessions(&conn)?;
    println!("sessions {sessions} -> {}; folder mapped = {}", rows.len(), repo::load_game_dirs(&conn)?.values().any(|d| d == key));
    anyhow::ensure!(rows.len() == sessions + 1 && pm::load_all(&conn)?.is_empty(), "add should save one session and clear the question");
    pm::revert(&conn, done.reverse)?;
    anyhow::ensure!(repo::load_sessions(&conn)?.len() == sessions && pm::load_all(&conn)?.len() == 1, "undo should restore the question");
    println!("undo: the question is back, session removed");

    let ignored = pm::ignore(&conn, key)?;
    seen(&conn, key, 10)?;
    anyhow::ensure!(pm::load_all(&conn)?.is_empty(), "an ignored program must not return");
    pm::revert(&conn, ignored.reverse)?;
    show(&conn, "after undoing Ignore")?;
    println!("OK");
    Ok(())
}
