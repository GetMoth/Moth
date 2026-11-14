// Runs store-hours placement on a scratch copy of the real database (never the
// real data dir): migrates it, prints the pending deltas with their suggested
// spreads, applies the suggestions to the copy and checks the result.
mod common;

use anyhow::Result;
use moth_lib::placement::Loaded;
use moth_lib::repo;

fn overlaps(rows: &[repo::SessionRow]) -> Vec<String> {
    let spans: Vec<_> = rows.iter().filter_map(|r| Some((r, moth_lib::dateutil::parse_dt(&r.start), moth_lib::dateutil::parse_dt(r.end.as_deref()?)))).collect();
    let mut found = vec![];
    for (i, (a, a0, a1)) in spans.iter().enumerate() {
        for (b, b0, b1) in &spans[i + 1..] {
            if a0 < b1 && b0 < a1 {
                found.push(format!("{} {a0} - {a1} overlaps {} {b0} - {b1}", a.appid, b.appid));
            }
        }
    }
    found
}

fn tracked(rows: &[repo::SessionRow], appid: &str, pair: &[moth_core::domain::Snapshot]) -> f64 {
    let (from, to) = (pair[0].at, pair[1].at);
    rows.iter().filter(|r| r.appid == appid && (from..=to).contains(&moth_lib::dateutil::parse_dt(&r.start).with_timezone(&chrono::Local).date_naive())).filter_map(|r| r.minutes).sum()
}

fn run_scenario(conn: &mut rusqlite::Connection) -> Result<()> {
    let before = repo::load_sessions(conn)?;
    let loaded = Loaded::load(conn)?;
    let pending = loaded.pending();
    let view = loaded.view();
    println!("sessions now: {}", before.len());
    println!("pending deltas: {}  (inbox items: {})", pending.len(), view.groups.len());
    for g in &view.groups {
        println!("\n[{}] {}", g.key, g.title);
        for q in &g.questions {
            println!("  - {} ({}): {}", q.game, q.hours_label, q.basis_note);
            for d in &q.days {
                println!("      {}  {:>4} min  from {}", d.label, d.minutes, d.start_time);
            }
            println!("      other days: {}", q.other_days.iter().map(|d| d.label.as_str()).collect::<Vec<_>>().join(", "));
            assert_eq!(q.days.iter().map(|d| d.minutes).sum::<u32>(), q.minutes, "spread does not sum to the delta");
        }
    }
    assert!(!pending.is_empty(), "the scenario should leave deltas pending");
    let (undo, summary) = moth_lib::placement::place_suggested(conn, None).map_err(anyhow::Error::msg)?;
    println!("\nbulk: {summary}");
    let after = repo::load_sessions(conn)?;
    let placed: Vec<_> = after.iter().filter(|s| s.source.as_deref() == Some("store-hours")).collect();
    println!("placed sessions: {} totalling {:.0} min (pending was {:.0} min)", placed.len(), placed.iter().filter_map(|s| s.minutes).sum::<f64>(), pending.iter().map(|d| d.minutes.round()).sum::<f64>());
    for p in &placed {
        println!("  {} {} - {} ({})", p.appid, &p.start[..16], &p.end.as_deref().unwrap_or("")[11..16], p.kind);
    }
    let clashes: Vec<String> = overlaps(&after).into_iter().filter(|c| placed.iter().any(|p| c.contains(&p.start[..19]))).collect();
    println!("overlaps involving placed sessions: {clashes:?}");
    assert!(clashes.is_empty(), "a placed session overlaps recorded play");
    println!("still pending after placing: {}", Loaded::load(conn)?.pending().len());
    moth_lib::undo::apply(conn, undo)?;
    println!("after undo: sessions {} (was {}), pending {}", repo::load_sessions(conn)?.len(), before.len(), Loaded::load(conn)?.pending().len());
    println!("OK");
    Ok(())
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("placement")?;
    let mut conn = scratch.open_checked("sessions")?;
    let account = repo::linked_steam_id(&conn)?.unwrap_or_default();
    let snaps = repo::load_snapshots(&conn, &account)?;
    println!("snapshots: {:?}", snaps.iter().map(|s| s.at.to_string()).collect::<Vec<_>>());
    let first = snaps.iter().map(|s| s.at).min();
    let sessions_before = repo::load_sessions(&conn)?;
    println!("sessions: {} ({} .. {})", sessions_before.len(), sessions_before.first().map_or("-", |s| &s.start[..10]), sessions_before.last().map_or("-", |s| &s.start[..10]));
    println!("overlaps among existing sessions: {:?}", overlaps(&sessions_before));

    for pair in snaps.windows(2) {
        let moved: Vec<_> = pair[1].games.iter().filter_map(|(a, m)| pair[0].games.get(a).filter(|p| *m > **p).map(|p| format!("{a}: store +{}m, Moth recorded {:.0}m", m - p, tracked(&sessions_before, a, pair)))).collect();
        println!("store movement {} -> {}: {} games {:?}", pair[0].at, pair[1].at, moved.len(), moved);
    }

    let loaded = Loaded::load(&conn)?;
    let pending = loaded.pending();
    let view = loaded.view();
    println!("\npending deltas: {}  (inbox items: {})", pending.len(), view.groups.len());
    assert!(pending.iter().all(|d| Some(d.to_at) != first), "a delta came from the first snapshot");
    for g in &view.groups {
        println!("\n[{}] {}", g.key, g.title);
        for q in &g.questions {
            println!("  - {} ({}): {}", q.game, q.hours_label, q.basis_note);
            for d in &q.days {
                println!("      {}  {:>4} min  from {}", d.label, d.minutes, d.start_time);
            }
            assert_eq!(q.days.iter().map(|d| d.minutes).sum::<u32>(), q.minutes, "spread does not sum to the delta");
        }
    }

    if pending.is_empty() {
        println!("nothing pending on the real data: every store movement is explained by recorded sessions, or is below the 30 minute floor");
        println!("\n--- scenario on the scratch copy: pretend Moth was off, by deleting the sessions of 782330 and 2001120 before 2026-08-25 ---");
        conn.execute("DELETE FROM sessions WHERE appid IN ('782330', '2001120') AND start < '2026-08-25'", [])?;
        return run_scenario(&mut conn);
    }
    let (_, summary) = moth_lib::placement::place_suggested(&conn, None).map_err(anyhow::Error::msg)?;
    println!("\nbulk: {summary}");
    let after = repo::load_sessions(&conn)?;
    let added: Vec<_> = after.iter().filter(|s| s.source.as_deref() == Some("store-hours")).collect();
    println!("placed sessions: {} totalling {:.0} min", added.len(), added.iter().filter_map(|s| s.minutes).sum::<f64>());
    let total_pending: f64 = pending.iter().map(|d| d.minutes.round()).sum();
    println!("pending total {total_pending} min");
    let clashes = overlaps(&after);
    println!("overlaps after placing: {clashes:?}");
    assert!(clashes.len() <= overlaps(&sessions_before).len(), "placing created an overlap");
    println!("still pending after placing: {}", Loaded::load(&conn)?.pending().len());
    println!("OK");
    Ok(())
}
