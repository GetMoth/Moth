// MOTH_V2_SPEC.md Phase 8 smoke test -- see the Done note for full detail; runs only against a scratch copy, never files/data/moth.sqlite3.
mod common;

use anyhow::Result;
use moth_lib::{fetch, repo, views};

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("wishlist")?;
    let conn = scratch.open_checked("sessions")?;

    let tables = common::Scratch::tables_present(&conn, &["prefs_wishlist_alerts"])?;
    println!("new table present: {tables:?}");

    let uuid = repo::current_user(&conn)?;
    let prefs = repo::load_prefs(&conn, &uuid)?;
    println!("real wishlist appids ({}): {:?}", prefs.wishlist.len(), prefs.wishlist);
    let steam_appids: Vec<&String> = prefs.wishlist.iter().filter(|a| !a.contains(':')).collect();
    println!("of those, bare-numeric (Steam-fetchable) appids: {steam_appids:?}");

    let sessions = repo::load_sessions(&conn)?;
    let steam_id = repo::linked_steam_id(&conn)?;
    let games = views::compute_games(&conn, &scratch.dir, steam_id.as_deref(), &sessions, &prefs)?;
    let wishlist_games: Vec<_> = games.iter().filter(|g| g.ownership == "wishlist").collect();
    println!("wishlist entries seen by compute_games: {}", wishlist_games.len());
    for g in &wishlist_games {
        println!("  {} -> release_status={:?} match_pct={:?} alert={:?}", g.name, g.release_status, g.wishlist_match_pct, g.wishlist_alert);
    }

    let view = moth_lib::tonight::build_view(&conn, &scratch.dir)?;
    println!("radar: {} shown of {}", view.radar.items.len(), view.radar.total);

    // Real, read-only Steam appdetails call against Dota 2's appid (570); see the Done note for what actually came back.
    let mut probe = std::collections::HashMap::new();
    probe.insert("570".to_string(), repo::OwnedGame { name: "Dota 2 (Phase 8 smoke test)".to_string(), playtime_minutes: 0, installed: None });
    std::fs::write(scratch.dir.join("genres.json"), "{}")?;
    let summary = fetch::fetch_appdetails_cache(&scratch.dir, &probe, Some(1), &moth_lib::sync_control::Gate::default())?;
    println!("fetch_appdetails_cache(appid=570): checked={} failed={} left={}", summary.checked, summary.failed, summary.left);
    let release_dates = moth_lib::bridge::read_release_dates(&scratch.dir)?;
    println!("release_dates.json now holds: {release_dates:?}");

    // Re-run: needs_release_date_fetch must now say "no more work" once a real date is cached (the gate-on-value fix).
    let summary2 = fetch::fetch_appdetails_cache(&scratch.dir, &probe, Some(1), &moth_lib::sync_control::Gate::default())?;
    println!("second run (should be a no-op if a real date was cached): checked={} left={}", summary2.checked, summary2.left);

    Ok(())
}
