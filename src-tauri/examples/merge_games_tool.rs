// Folds duplicate game entries into one and unions overlapping sessions.
//   merge_games_tool --db <path> [--alias A --canonical C]... [--no-merge-overlaps] [--apply]
//   merge_games_tool --from-real-data <dir> ...   (rehearsal: copies the real data via Scratch into <dir>, never touches the original)
// Without --apply it works on a throwaway copy of the database and prints the report.
mod common;

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use moth_lib::merge::{self, MergeReport};
use rusqlite::Connection;

struct Args {
    db: Option<PathBuf>,
    from_real: Option<PathBuf>,
    pairs: Vec<(String, String)>,
    overlaps: bool,
    apply: bool,
}

fn parse_args() -> Result<Args> {
    let mut a = Args { db: None, from_real: None, pairs: vec![], overlaps: true, apply: false };
    let (mut aliases, mut canon) = (vec![], vec![]);
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().with_context(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--db" => a.db = Some(val("--db")?.into()),
            "--from-real-data" => a.from_real = Some(val("--from-real-data")?.into()),
            "--alias" => aliases.push(val("--alias")?),
            "--canonical" => canon.push(val("--canonical")?),
            "--merge-overlaps" => a.overlaps = true,
            "--no-merge-overlaps" => a.overlaps = false,
            "--apply" => a.apply = true,
            other => bail!("unknown argument {other}"),
        }
    }
    anyhow::ensure!(aliases.len() == canon.len(), "--alias and --canonical must come in pairs");
    a.pairs = aliases.into_iter().zip(canon).collect();
    Ok(a)
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let db = match (&args.db, &args.from_real) {
        (Some(db), None) => db.clone(),
        (None, Some(dir)) => rehearsal_copy(dir)?,
        _ => bail!("give exactly one of --db <path> or --from-real-data <dir>"),
    };
    anyhow::ensure!(db.exists(), "{} does not exist", db.display());

    let report = if args.apply {
        let backup = backup_name(&db);
        anyhow::ensure!(!backup.exists(), "{} already exists", backup.display());
        let src = Connection::open(&db)?;
        src.execute("VACUUM INTO ?1", [backup.to_str().context("non-UTF-8 path")?]).context("pre-merge backup failed; nothing was changed")?;
        drop(src);
        anyhow::ensure!(backup.exists(), "backup was not written; aborting");
        println!("backup: {}", backup.display());
        let conn = moth_lib::db::open(&db)?;
        let report = merge::merge_all(&conn, &args.pairs, args.overlaps)?;
        println!("APPLIED to {}", db.display());
        report
    } else {
        let dir = std::env::temp_dir().join(format!("moth_merge_dry_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let copy = dir.join("moth.sqlite3");
        Connection::open(&db)?.execute("VACUUM INTO ?1", [copy.to_str().context("non-UTF-8 path")?])?;
        let conn = moth_lib::db::open(&copy)?;
        let report = merge::merge_all(&conn, &args.pairs, args.overlaps);
        drop(conn);
        std::fs::remove_dir_all(&dir).ok();
        println!("DRY RUN on a throwaway copy of {}; nothing was changed", db.display());
        report?
    };
    print_report(&report);
    Ok(())
}

fn backup_name(db: &Path) -> PathBuf {
    let name = db.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    db.with_file_name(format!("{name}.pre-merge-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")))
}

fn rehearsal_copy(dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join("moth.sqlite3");
    anyhow::ensure!(!target.exists(), "{} already exists", target.display());
    let scratch = common::Scratch::from_real_data("merge")?;
    Connection::open(&scratch.db)?.execute("VACUUM INTO ?1", [target.to_str().context("non-UTF-8 path")?])?;
    Ok(target)
}

fn print_report(r: &MergeReport) {
    println!("\nsessions {} -> {}, minutes {:.1} -> {:.1} ({:.1} removed)", r.sessions_before, r.sessions_after, r.minutes_before, r.minutes_after, r.minutes_before - r.minutes_after);
    for p in &r.pairs {
        println!("\n== {} -> {}", p.alias, p.canonical);
        println!("   alias sessions before: {} ({:.1} min)", p.alias_sessions_before, p.alias_minutes_before);
        println!("   canonical sessions: {} ({:.1} min) -> {} ({:.1} min)", p.canonical_sessions_before, p.canonical_minutes_before, p.canonical_sessions_after, p.canonical_minutes_after);
        for m in &p.moved {
            println!("   {:<28} moved {:>3}  combined {:>3}  dropped (canonical kept) {:>3}", m.table, m.moved, m.combined, m.dropped);
        }
        println!("   overlap groups merged: {}, sessions deleted: {}, minutes removed: {:.1}", p.union.groups_merged, p.union.sessions_deleted, p.union.minutes_saved);
        for note in &p.notes {
            println!("   dropped: {note}");
        }
        println!("   exe path: {}", p.exe_note.as_deref().unwrap_or("alias had none"));
        println!("   recorded in game_identity: {}", if p.identity_recorded { "yes" } else { "already" });
    }
    println!("\n== overlapping sessions within one game (all games)");
    for o in &r.overlaps {
        println!("   {} ({}): {} groups merged, sessions {} -> {}, {:.1} min removed", o.name, o.appid, o.outcome.groups_merged, o.sessions_before, o.sessions_after, o.outcome.minutes_saved);
    }
    let (groups, minutes): (usize, f64) = r.overlaps.iter().fold((0, 0.0), |(g, m), o| (g + o.outcome.groups_merged, m + o.outcome.minutes_saved));
    println!("   total: {} games, {} groups, {:.1} min removed", r.overlaps.len(), groups, minutes);
    println!("\ncross-game overlaps (different games, left alone): {}", r.cross_game_overlaps);
}
