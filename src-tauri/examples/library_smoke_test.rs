// Prints the Library view's summary and one game card per status from a
// scratch copy of the real database, then checks the numbers add up.
mod common;

use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::status::Status;
use moth_lib::library::{self, World};

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("library")?;
    let conn = scratch.open_checked("sessions")?;
    let w = World::load(&conn, &scratch.dir)?;
    let started = std::time::Instant::now();
    let view = library::library_view(&w);
    println!("library view built in {:?}", started.elapsed());
    println!("\n=== LibraryView: {} / {} ===", view.title, view.sub);
    println!("tiles: {} (owned visible {}), cards loaded: {}, groups: {}", view.tiles.len(), view.total, w.cards.len(), w.groups.len());
    for b in &view.band {
        println!("band {:<9} {:>5}  {:.3}  {}", b.key, b.count_label, b.share, b.share_label);
    }
    let exclusive: u32 = view.band.iter().filter(|b| b.key != "queue").map(|b| b.count).sum();
    println!("exclusive statuses add up: {exclusive} vs total {} -> {}", view.total, if exclusive == view.total { "ok" } else { "MISMATCH" });
    for s in &view.filters.statuses {
        println!("filter {:<7} {}", s.key, s.count);
    }
    println!("shelves: {:?}", view.filters.shelves.iter().map(|s| (&s.value, s.count)).collect::<Vec<_>>());
    println!("time for you: {:?}", view.filters.time_for_you.iter().map(|b| (&b.label, b.count)).collect::<Vec<_>>());
    println!("stores: {:?}", view.filters.stores.iter().map(|s| (&s.value, s.count)).collect::<Vec<_>>());
    println!("genres: {} distinct, top {:?}", view.filters.genres.len(), view.filters.genres.iter().take(5).map(|g| (&g.value, g.count)).collect::<Vec<_>>());

    let multi: Vec<_> = view.tiles.iter().filter(|t| t.copies > 1).collect();
    println!("\nmulti-copy games: {}", multi.len());
    for t in multi.iter().take(8) {
        println!("  {} -> {} copies on {:?}, {} played", t.name, t.copies, t.stores, t.played_hours);
    }
    let bad: Vec<_> = view.tiles.iter().filter(|t| !t.played_hours.is_finite() || t.played_hours < 0.0 || !t.glow.pull.is_finite() || t.percent.is_some_and(|p| p > 100)).collect();
    println!("tiles with NaN/negative/over-100 numbers: {}", bad.len());
    let ranks_ok = view.tiles.iter().map(|t| t.ranks.a_to_z).max().is_none_or(|m| m as usize + 1 == view.tiles.len());
    println!("a-to-z ranks are a full permutation: {ranks_ok}");
    println!("Up next: {:?}", view.tiles.iter().filter_map(|t| t.up_next.map(|n| (n, &t.name))).collect::<BTreeMap<_, _>>());
    println!("tiles by meta shape:");
    for t in view.tiles.iter().take(12) {
        println!("  [{:<8}] {:<40} | {} | {}", t.status.key(), t.name, t.meta, t.sub);
    }

    println!("\n=== one card per status ===");
    for status in [Status::Playing, Status::Endless, Status::Never, Status::Finished, Status::Aside, Status::Dropped, Status::Wishlist] {
        let Some(t) = view.tiles.iter().find(|t| t.status == status && !t.hidden) else {
            println!("\n--- {}: none in this library ---", status.key());
            continue;
        };
        let card = library::card_view(&w, &t.appid).expect("card for a listed game");
        println!("\n--- {}: {} ---", status.key(), t.name);
        println!("{}", serde_json::to_string_pretty(&card)?);
    }

    let alerting: Vec<_> = view.tiles.iter().filter(|t| !library::store_mismatches(&w, &w.members(&t.appid)).is_empty()).collect();
    println!("\ngames with a store-hours alert: {}", alerting.len());
    for t in alerting.iter().take(5) {
        let card = library::card_view(&w, &t.appid).expect("card");
        println!("  {} ({} played): {}", t.name, t.played_hours, serde_json::to_string(&card.alerts)?);
    }
    for t in multi.iter().take(2) {
        let card = library::card_view(&w, &t.appid).expect("card");
        println!("\ncopies card {}: header {:?}", t.name, card.header.copies.as_ref().map(|c| &c.label));
        println!("  where: {}", serde_json::to_string(&card.overview.where_hours)?);
        println!("  bar: {}", serde_json::to_string(&card.overview.bar)?);
    }
    println!("swap: {}", serde_json::to_string(&library::swap_view(&w))?);
    let log = library::log_session_view(&w);
    println!("log session: {} games, default {:?}, from {}, stores {:?}", log.games.len(), log.default_appid, log.default_from, log.stores);
    let add = library::add_game_view(&w, "hades");
    println!("add game 'hades': hits {:?}, manual {:?}, blocked {:?}", add.hits.iter().map(|h| &h.label).collect::<Vec<_>>(), add.manual_name, add.blocked);
    Ok(())
}
