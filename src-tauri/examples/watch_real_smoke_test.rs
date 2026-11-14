//! Starts the real watcher against a scratch copy of a DB (MOTH_SMOKE_DATA_DIR, never the real data dir)
//! and prints what it did: the status file, the watcher's debug log and its last snapshot.
use std::time::Duration;

use anyhow::Result;
use moth_lib::{bridge, watch};

#[path = "common/mod.rs"]
mod common;

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("watch_real")?;
    let (handle, debug) = watch::spawn(scratch.db.clone(), scratch.dir.clone(), scratch.dir.clone(), None);
    std::thread::sleep(Duration::from_secs(15));
    println!("watch status: {:?}", bridge::read_watch_status(&scratch.dir)?);
    println!("health: {:?}", debug.health());
    println!("log file:\n{}", std::fs::read_to_string(scratch.dir.join("logs").join("watcher.log")).unwrap_or_default());
    for (ts, line) in debug.lines() {
        println!("debug log {ts} {line}");
    }
    let snap = debug.snapshot();
    println!("tracked {} processes {} running {:?}", snap.tracked_count, snap.process_count, snap.running);
    handle.stop();
    Ok(())
}
