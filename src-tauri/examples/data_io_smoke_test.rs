// Exports a scratch copy of the real database in all three formats into the scratch dir, prints
// sizes and row counts, plants a fake token in the scratch dir and checks it never reaches an export, restores the backup into an empty database and
// imports a generated CSV into the scratch copy. Never touches the real data dir, never runs
// delete-all or Steam validation.
mod common;

use anyhow::Result;
use moth_core::data_export::ExportKind;
use moth_lib::{backup, data_io, repo};

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("data_io")?;
    let mut conn = scratch.open_checked("sessions")?;
    let now = chrono::Local::now();
    let stamp = now.format("%Y-%m-%d").to_string();
    for kind in [ExportKind::Backup, ExportKind::Sessions, ExportKind::Library] {
        let (text, rows) = data_io::build_export(&conn, &scratch.dir, kind, &now.to_rfc3339())?;
        let path = scratch.dir.join(kind.file_name(&stamp));
        std::fs::write(&path, &text)?;
        println!("{:?}: {} rows, {} bytes -> {}", kind, rows, text.len(), path.file_name().unwrap().to_string_lossy());
        let lines = text.lines().count();
        println!("  first lines: {:?}", text.lines().take(2).collect::<Vec<_>>().iter().map(|l| l.chars().take(110).collect::<String>()).collect::<Vec<_>>());
        println!("  total lines {lines}");
    }
    let sentinel = "SMOKE-SENTINEL-TOKEN-0123456789";
    std::fs::write(scratch.dir.join("gog_auth.json"), format!("{{\"refresh_token\":\"{sentinel}\"}}"))?;
    for kind in [ExportKind::Backup, ExportKind::Sessions, ExportKind::Library] {
        let (text, _) = data_io::build_export(&conn, &scratch.dir, kind, "t")?;
        println!("{kind:?} contains the planted token: {}", text.contains(sentinel));
    }

    let (json, _) = data_io::build_export(&conn, &scratch.dir, ExportKind::Backup, &now.to_rfc3339())?;
    let doc = backup::parse(&json)?;
    let fresh = moth_lib::db::open(std::path::Path::new(":memory:"))?;
    let (summary, _) = backup::restore(&fresh, &doc, &stamp)?;
    println!("restore into an empty database: {} sessions added, {} games, {} library items, {} settings, {} conflicts", summary.sessions_added, summary.added_games, summary.library_items_restored, summary.settings_restored, summary.conflicts.len());
    let (again, _) = backup::restore(&fresh, &doc, &stamp)?;
    println!("restoring the same backup again: {} added, {} duplicates", again.sessions_added, again.sessions_duplicate);
    println!("sessions original/restored: {}/{}", repo::load_sessions(&conn)?.len(), repo::load_sessions(&fresh)?.len());

    let names: Vec<String> = doc.games.iter().take(2).map(|g| g.name.clone()).collect();
    let csv = format!("Title,Playtime,Status\n\"{}\",3h 30m,Completed\n\"{}\",12,\nBrand New Test Game,5,Wishlist\n", names.first().cloned().unwrap_or_default(), names.get(1).cloned().unwrap_or_default());
    let (s, _) = data_io::import_csv_text(&mut conn, &csv, &stamp).map_err(anyhow::Error::msg)?;
    println!("csv import on the scratch copy: added {}, matched {}, hours {}, kept from store {}, skipped {}", s.added_games, s.matched_existing, s.hours_imported, s.hours_kept_from_store, s.skipped.len());
    println!("sessions after the import (must be unchanged): {}", repo::load_sessions(&conn)?.len());
    Ok(())
}
