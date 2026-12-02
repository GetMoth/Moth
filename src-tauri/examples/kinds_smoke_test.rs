// Classifies a scratch copy of a library (MOTH_SMOKE_DATA_DIR points at a prepared folder; never the
// real data) offline, from names alone, and prints what it hides and why, what it keeps that looks
// suspicious, and the Library counts that follow.
mod common;

use anyhow::Result;
use moth_lib::game_kinds::{ensure, load_rows};
use moth_lib::library::{self, World};

const SUSPICIOUS: [&str; 12] = ["tool", "editor", "sdk", "server", "pack", "content", "expansion", "bonus", "beta", "playtest", "demo", "test"];

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("kinds")?;
    let conn = scratch.open_checked("owned_games")?;
    ensure(&conn, &scratch.dir)?;
    let rows = load_rows(&conn)?;
    let mut owned: Vec<(String, String)> = conn.prepare("SELECT appid, name FROM owned_games")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    owned.sort_by_key(|(_, name)| name.to_lowercase());
    println!("\n=== hidden by default ({} of {} entries) ===", rows.values().filter(|r| r.kind.hidden_by_default()).count(), owned.len());
    for (appid, name) in &owned {
        if let Some(r) = rows.get(appid).filter(|r| r.kind.hidden_by_default()) {
            let parent = r.parent.as_ref().and_then(|p| owned.iter().find(|(a, _)| a == p)).map_or(String::new(), |(_, n)| format!("  (belongs to {n})"));
            println!("  {:<10} {:<44} {}{parent}", r.reason, name, appid);
        }
    }
    println!("\n=== kept visible but labelled or worth a look ===");
    for (appid, name) in &owned {
        let lower = name.to_lowercase();
        let kind = rows.get(appid).map(|r| r.kind);
        let suspicious = SUSPICIOUS.iter().any(|w| lower.split(|c: char| !c.is_alphanumeric()).any(|t| t == *w));
        if kind.is_some_and(|k| !k.hidden_by_default()) && (suspicious || kind != Some(moth_core::game_kind::Kind::Game)) {
            println!("  {:<6} {:<44} {}", kind.map_or("?", |k| k.key()), name, appid);
        }
    }
    let w = World::load(&conn, &scratch.dir)?;
    let view = library::library_view(&w);
    let count = |k: &str| view.filters.statuses.iter().find(|s| s.key == k).map_or(0, |s| s.count);
    println!("\nLibrary header: {} | all {} | Not games {} | Hidden {} | wishlist {}", view.title, count("all"), count("notgame"), count("hidden"), count("wish"));
    anyhow::ensure!(view.total == count("all"), "header total and the All filter disagree");
    Ok(())
}
