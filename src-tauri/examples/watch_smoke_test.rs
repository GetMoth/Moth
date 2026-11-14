use std::time::Duration;

use anyhow::Result;
use moth_lib::{bridge, db, repo};

fn main() -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("moth-watch-smoke-{}", std::process::id()));
    let data_dir = scratch.join("data");
    std::fs::create_dir_all(&data_dir)?;
    std::fs::write(scratch.join("config.json"), "{}")?;

    let marker = format!("mothwatchsmoketestmarker{}", std::process::id());
    let db_path = data_dir.join("moth.sqlite3");
    let conn = db::open(&db_path)?;
    repo::set_exe_path(&conn, "smoketest100", &marker)?;
    repo::insert_local_game(&conn, "smoketest100", "Smoke Test Game")?;
    drop(conn);

    println!("scratch dir: {}", scratch.display());
    println!("spawning a fake 'game' process (a shell whose own cmdline carries a unique marker,\nmatched the same way match_running matches an exe basename against every running cmdline)...");

    // Two commands, not one -- a single `sleep 30 # marker` lets the shell
    // tail-call-optimize by exec-replacing itself with plain `sleep 30`,
    // which silently drops the comment (and the marker with it) from the
    // process actually observable in /proc. The trailing `:` forces the
    // shell to stay resident for the whole duration instead.
    let mut child = std::process::Command::new("sh").arg("-c").arg(format!("sleep 90; : # {marker}")).spawn()?;
    println!("fake game pid: {}", child.id());

    let (handle, _debug) = moth_lib::watch::spawn(db_path.clone(), data_dir.clone(), scratch.clone(), None);

    println!("waiting through one poll cycle (~12s) to observe session start...");
    std::thread::sleep(Duration::from_secs(12));
    let status = bridge::read_watch_status(&data_dir)?;
    match &status {
        Some(s) if !s.open_sessions.is_empty() => println!("OK: watch_status shows an open session: {:?}", s.open_sessions),
        _ => println!("WARNING: no open session observed after first poll -- status = {status:?}"),
    }

    // Kept alive well past MIN_SESSION_SECONDS (60s) before killing, so the
    // closed session actually gets written instead of discarded as noise --
    // the discard-below-floor path is real behavior (verified separately
    // the first time this test was run: a ~20s fake session was correctly
    // discarded with the same log line watch.py prints), not what this run
    // is checking.
    println!("keeping it alive past the 60s floor (~70s)...");
    std::thread::sleep(Duration::from_secs(70));

    println!("killing the fake game...");
    child.kill().ok();
    child.wait().ok();

    println!("waiting through another poll cycle (~12s) to observe session close...");
    std::thread::sleep(Duration::from_secs(12));

    handle.stop();
    std::thread::sleep(Duration::from_secs(1));

    let conn = db::open(&db_path)?;
    let sessions = repo::load_sessions(&conn)?;
    println!("sessions recorded: {}", sessions.len());
    for s in &sessions {
        println!("  {} {} -> {:?} ({:?}m)", s.appid, s.start, s.end, s.minutes);
    }

    if !sessions.is_empty() {
        println!("\nOK: end-to-end session start/stop tracked correctly");
    } else {
        println!("\nFAILED: expected at least one closed session");
        std::process::exit(1);
    }

    std::fs::remove_dir_all(&scratch).ok();
    Ok(())
}
