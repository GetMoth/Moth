// Measures event-log compaction and own-chunk packing (register A14) on a generated two-year history,
// in scratch folders under the temp dir (never the real data dir). Usage: compaction_bench [days] [passes_per_day]
//
// Memory: on Linux each step below resets the process's peak (`/proc/self/clear_refs`) and prints how far the peak
// (`VmHWM`) rose above the resident size it started from. The pass that packs is asserted to stay under
// `PACKING_PEAK_LIMIT` whatever the history length: it holds one piece's events at a time.
//
// One device D plays every day: sessions (some edited, some removed), settings and list churn, store minutes
// rising, PlayStation polls. Its history is sealed as the chunks a real install leaves in a shared folder, one
// per sync pass with something new. Then:
//   1. a fresh device catches up from those chunks (before; its own compaction is held off, so this is import only),
//   2. an install that is D (its log imported, then given D's id and export marks) runs passes with compaction
//      and packing not due (before), one compaction run, one pass that packs, and passes again (after),
//   3. a fresh device catches up from the packed folder (after).
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Result;
use moth_core::events::chunk::{chunk_name, seal, SyncKey};
use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Payload, Precision, SessionAmended, SessionRecorded, Source, Writer};
use moth_lib::{db, device_sync};
use rusqlite::{params, Connection};
use serde_json::json;

const DAY: u64 = 86_400_000;

/// What the pass that packs may add to the process's peak resident memory: 16 pieces' worth, for one piece's JSON,
/// parsed events and sealed copy, the listing of every own chunk, and SQLite's page cache.
const PACKING_PEAK_LIMIT: u64 = 16 * moth_core::events::repack::PIECE_BYTES;

fn status_kb(field: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    text.lines().find_map(|l| l.strip_prefix(field)).and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
}

/// Runs `f` and answers its result with how far the peak resident size rose above the resident size before it
/// (bytes; `None` where `/proc` does not say).
fn peak_of<T>(f: impl FnOnce() -> Result<T>) -> Result<(T, Option<u64>)> {
    // Freed heap the allocator still holds would be reused without raising the peak, hiding a step's cost.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe { malloc_trim(0) };
    }
    let reset = std::fs::write("/proc/self/clear_refs", "5").is_ok();
    let before = status_kb("VmRSS:");
    let out = f()?;
    let peak = status_kb("VmHWM:");
    Ok((out, before.zip(peak).filter(|_| reset).map(|(b, p)| p.saturating_sub(b) * 1024)))
}

fn mib(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "n/a".to_string(), |b| format!("{:.1}", b as f64 / 1_048_576.0))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

fn set(key: String, value: serde_json::Value) -> Payload {
    Payload::Fact(Fact::Set { key, value })
}

/// The generated history: events per pass, oldest first.
fn history(device: &DeviceId, days: u64, passes_per_day: u64, now_ms: u64) -> Result<Vec<Vec<Event>>> {
    let mut writer = Writer::new(device.clone(), u64::MAX / 4);
    let mut rng = Rng(7);
    let start = now_ms - days * DAY;
    let mut passes = Vec::new();
    let mut sessions: Vec<EventId> = Vec::new();
    let mut store_minutes = vec![0u64; 40];
    for day in 0..days {
        let mut today: Vec<(u64, Payload, Source)> = Vec::new();
        let at = |hour: u64, minute: u64| start + day * DAY + hour * 3_600_000 + minute * 60_000;
        for n in 0..(1 + rng.next(4)) {
            let appid = (100 + rng.next(40)).to_string();
            let begin = chrono::DateTime::from_timestamp_millis((at(18 + n, 0)) as i64).unwrap().to_rfc3339();
            let minutes = 20 + rng.next(120);
            let r = SessionRecorded { appid: appid.clone(), start: begin, end: None, minutes: Some(minutes as f64), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, basis: None, recovered: false };
            today.push((at(19 + n, rng.next(60)), Payload::Fact(Fact::SessionRecorded(r)), Source::PcWatcher));
            let slot = (appid.parse::<usize>().unwrap() - 100) % store_minutes.len();
            store_minutes[slot] += minutes;
            today.push((at(23, n), set(format!("pref:shared_minutes:{appid}"), json!(store_minutes[slot])), Source::User));
        }
        for n in 0..(4 + rng.next(10)) {
            today.push((at(10 + n % 10, n), set(format!("pref:prefs_hour_fixes:{}", 100 + rng.next(25)), json!(rng.next(300))), Source::User));
        }
        if day.is_multiple_of(7) {
            today.push((at(9, 0), set("pref:prefs_scalar:hours_per_week".into(), json!(5 + rng.next(20))), Source::User));
        }
        if day.is_multiple_of(3) {
            let appid = 100 + rng.next(400);
            today.push((at(12, 0), set(format!("pref:shared_games:{appid}"), json!(format!("Generated game {appid}"))), Source::User));
        }
        for poll in 0..6 {
            today.push((at(poll * 4, 5), Payload::Fact(Fact::ConsolePoll { account: "me".into(), at: (at(poll * 4, 5) / 1000) as i64, unreadable: vec![], removed: vec![], fresh: false }), Source::PsnPoll));
        }
        today.sort_by_key(|(wall, _, _)| *wall);
        let per_pass = (today.len() as u64).div_ceil(passes_per_day).max(1) as usize;
        for (nth, group) in today.chunks(per_pass).enumerate() {
            let mut events = Vec::new();
            for (wall, payload, source) in group {
                let event = writer.write(*wall, *source, Precision::Measured, Attribution::Exact, payload.clone())?;
                if matches!(event.payload, Payload::Fact(Fact::SessionRecorded(_))) {
                    sessions.push(event.id.clone());
                }
                events.push(event);
            }
            if nth == 0 && day.is_multiple_of(3) {
                if let Some(target) = sessions.get(sessions.len().saturating_sub(2)).cloned() {
                    let wall = group.last().unwrap().0 + 1;
                    events.push(writer.write(wall, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(Fact::SessionAmended(SessionAmended { minutes: Some(30.0), ..SessionAmended::of(target) })))?);
                }
            }
            if nth == 0 && day.is_multiple_of(10) {
                if let Some(target) = sessions.pop() {
                    let wall = group.last().unwrap().0 + 2;
                    events.push(writer.write(wall, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(Fact::Reverted { target }))?);
                }
            }
            passes.push(events);
        }
    }
    Ok(passes)
}

fn write_chunks(dir: &Path, key: &SyncKey, device: &DeviceId, passes: &[Vec<Event>]) -> Result<(u64, usize)> {
    let own = dir.join("Moth").join("devices").join(device.as_str());
    std::fs::create_dir_all(&own)?;
    let mut next = 1;
    let mut files = 0;
    for events in passes.iter().filter(|e| !e.is_empty()) {
        let last = events.last().unwrap().id.seq;
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)?;
        std::fs::write(own.join(chunk_name(next, last)), seal(key, nonce, device, next, last, events).map_err(|e| anyhow::anyhow!("{e}"))?)?;
        next = last + 1;
        files += 1;
    }
    Ok((next - 1, files))
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn chunks_of(dir: &Path, device: &DeviceId) -> (usize, u64) {
    let own = dir.join("Moth").join("devices").join(device.as_str());
    let files: Vec<_> = std::fs::read_dir(own).map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("chunk-")).collect()).unwrap_or_default();
    (files.len(), files.iter().map(|e| e.metadata().map(|m| m.len()).unwrap_or(0)).sum())
}

fn rows(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0))?)
}

fn kinds(conn: &Connection) -> Result<String> {
    let mut stmt = conn.prepare("SELECT kind, count(*) FROM event_log GROUP BY kind ORDER BY count(*) DESC")?;
    let out: Vec<String> = stmt.query_map([], |r| Ok(format!("{}={}", r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(out.join(" "))
}

/// The database's size once its free pages are dropped (`VACUUM INTO` a scratch copy).
fn packed_size(conn: &Connection, scratch: &Path) -> Result<u64> {
    let copy = scratch.join(format!("size-{}.sqlite3", uuid::Uuid::new_v4().simple()));
    conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    let size = std::fs::metadata(&copy)?.len();
    std::fs::remove_file(copy)?;
    Ok(size)
}

fn mark(conn: &Connection, key: &str, value: impl ToString) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![key, value.to_string()])?;
    Ok(())
}

fn median_ms(runs: usize, mut f: impl FnMut() -> Result<()>) -> Result<f64> {
    let mut samples = Vec::new();
    for _ in 0..runs {
        let t = Instant::now();
        f()?;
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Ok(samples[samples.len() / 2])
}

/// A fresh install whose own daily compaction is not due yet, so a first pass only takes in.
fn fresh(path: &Path, now: u64) -> Result<Connection> {
    let conn = db::open(path)?;
    mark(&conn, "log_compacted_at", now)?;
    Ok(conn)
}

fn catch_up(scratch: &Path, label: &str, from: &Path, key: &SyncKey, now: u64) -> Result<(f64, i64, Option<u64>)> {
    let place = scratch.join(format!("place-{label}"));
    copy_tree(from, &place)?;
    let conn = fresh(&scratch.join(format!("{label}.sqlite3")), now)?;
    let t = Instant::now();
    let ((), peak) = peak_of(|| device_sync::sync_folder(&conn, &place, key).map(drop))?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("catch-up {label}: peak +{} MiB", mib(peak));
    Ok((ms, rows(&conn)?, peak))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let days: u64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(730);
    let passes_per_day: u64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(12);
    let scratch: PathBuf = std::env::temp_dir().join(format!("moth_compaction_bench_{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let key = SyncKey::from_bytes([9; 32]);
    let fp = key.fingerprint();
    let device = DeviceId::new("dbenchdevice0000000000000000000000")?;
    let now = chrono::Utc::now().timestamp_millis() as u64;

    let passes = history(&device, days, passes_per_day, now)?;
    let folder = scratch.join("folder");
    let (last, files) = write_chunks(&folder, &key, &device, &passes)?;
    drop(passes);
    println!("history: {days} days, {last} events in {files} chunks; resident {} MiB", mib(status_kb("VmRSS:").map(|k| k * 1024)));

    let (before_catch_up, caught_rows, _) = catch_up(&scratch, "fresh-before", &folder, &key, now)?;

    let conn = fresh(&scratch.join("d.sqlite3"), now)?;
    let source = scratch.join("import");
    copy_tree(&folder, &source)?;
    device_sync::sync_folder(&conn, &source, &key)?;
    let first_id: String = conn.query_row("SELECT value FROM install WHERE key = 'device_id'", [], |r| r.get(0))?;
    conn.execute("UPDATE install SET value = ?1 WHERE key = 'device_id'", [device.as_str()])?;
    // The id the install had before it became D wrote only seeds (stamped at time 0); as a paired device it would
    // cap compaction at its last contact, so it is forgotten, as the person would forget a retired device.
    mark(&conn, &format!("peer_forgotten:{first_id}"), now)?;
    let now_secs = now / 1000;
    for (k, v) in [(format!("sync_out:{fp}"), last), (format!("own_verified@sync_out:{fp}"), last), (format!("own_recheck_at@sync_out:{fp}"), now_secs), ("log_compacted_at".into(), now), (format!("own_repacked_at@sync_out:{fp}"), now)] {
        mark(&conn, &k, v)?;
    }
    device_sync::sync_folder(&conn, &folder, &key)?;

    let (rows_before, size_before, chunks_before, kinds_before) = (rows(&conn)?, packed_size(&conn, &scratch)?, chunks_of(&folder, &device), kinds(&conn)?);
    let pass_before = median_ms(5, || device_sync::sync_folder(&conn, &folder, &key).map(|_| ()))?;

    conn.execute("DELETE FROM install WHERE key IN ('log_compacted_at', ?1)", [format!("own_repacked_at@sync_out:{fp}")])?;
    let t = Instant::now();
    let (_, compaction_peak) = peak_of(|| moth_lib::compaction::run_if_due(&conn, chrono::Utc::now().timestamp_millis() as u64, &|| false))?;
    let compaction_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let (_, packing_peak) = peak_of(|| device_sync::sync_folder(&conn, &folder, &key))?;
    let compacting_pass = t.elapsed().as_secs_f64() * 1000.0;
    let mut extra_runs = 0;
    while conn.query_row("SELECT count(*) FROM install WHERE key = ?1", [format!("own_repacked_at@sync_out:{fp}")], |r| r.get::<_, i64>(0))? == 0 && extra_runs < 20 {
        device_sync::sync_folder(&conn, &folder, &key)?;
        extra_runs += 1;
    }

    let (rows_after, size_after, chunks_after, kinds_after) = (rows(&conn)?, packed_size(&conn, &scratch)?, chunks_of(&folder, &device), kinds(&conn)?);
    let pass_after = median_ms(5, || device_sync::sync_folder(&conn, &folder, &key).map(|_| ()))?;
    let (after_catch_up, fresh_rows, catch_up_peak) = catch_up(&scratch, "fresh-after", &folder, &key, now)?;

    println!("                                   before        after");
    println!("event_log rows                {:>10} {:>12}", rows_before, rows_after);
    println!("database bytes (vacuumed)     {:>10} {:>12}", size_before, size_after);
    println!("own chunk files               {:>10} {:>12}", chunks_before.0, chunks_after.0);
    println!("own chunk bytes               {:>10} {:>12}", chunks_before.1, chunks_after.1);
    println!("steady folder pass, ms        {:>10.1} {:>12.1}", pass_before, pass_after);
    println!("new device catch-up, ms       {:>10.1} {:>12.1}", before_catch_up, after_catch_up);
    println!("new device event_log rows     {:>10} {:>12}", caught_rows, fresh_rows);
    println!("compaction run: {compaction_ms:.1} ms; the pass that packed: {compacting_pass:.1} ms (+{extra_runs} more passes to finish packing)");
    println!("kinds before: {kinds_before}");
    println!("kinds after:  {kinds_after}");
    println!("peak memory above resident, MiB: compaction run {}, the pass that packed {}, catch-up from pieces {}", mib(compaction_peak), mib(packing_peak), mib(catch_up_peak));
    anyhow::ensure!(packing_peak.is_none_or(|p| p <= PACKING_PEAK_LIMIT), "the pass that packed raised peak memory by {} MiB, over the {} MiB bound", mib(packing_peak), PACKING_PEAK_LIMIT / 1_048_576);
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(())
}
