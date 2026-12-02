// Prints the whole typed Tonight view and a summary,
// from a scratch copy of the real database.
mod common;

use anyhow::Result;
use moth_lib::{repo, tonight, views};

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("tonight")?;
    let conn = scratch.open_checked("sessions")?;

    let tables = common::Scratch::tables_present(&conn, &["prefs_set_aside", "prefs_worth_noting"])?;
    println!("new tables present: {tables:?}");

    let user = repo::current_user(&conn)?;
    let prefs = repo::load_prefs(&conn, &user)?;
    let steam_id = repo::linked_steam_id(&conn)?;
    let sessions = repo::load_sessions(&conn)?;
    let games = views::compute_games(&conn, &scratch.dir, steam_id.as_deref(), &sessions, &prefs)?;
    println!("games: {}, queue size: {}", games.len(), prefs.selected.len());

    let view = tonight::build_view(&conn, &scratch.dir)?;
    println!("\n=== TonightView ===\n{}", serde_json::to_string_pretty(&view)?);
    let now_game = view.now.game.as_ref().map_or("none", |g| g.name.as_str());
    println!("\n=== summary ===");
    println!("now: {:?} / {now_game}", view.now.state);
    for s in &view.picks.slots {
        println!("picks {}: {}", s.label, s.picks.len());
    }
    println!("up next: {}", view.up_next.items.len());
    let bars: usize = view.plan.lane_rows.iter().map(|l| l.bars.len()).sum();
    println!("plan: {} lanes, {bars} bars, {} late", view.plan.lane_rows.len(), view.plan.late_count);
    println!("week total: {}", view.week.total_label);
    println!("radar: {} shown of {}", view.radar.items.len(), view.radar.total);

    let wishlist = games.iter().filter(|g| g.ownership == "wishlist").count();
    let dated = games.iter().filter(|g| g.ownership == "wishlist" && g.release_status.days_until.is_some()).count();
    println!("wishlist games in the library: {wishlist}, with a release day: {dated}");
    for appid in &prefs.selected {
        if let Some(g) = games.iter().find(|g| &g.appid == appid) {
            println!("queue {}: played {}, hltb_main {:?}, prediction {:?}", g.name, g.played_hours, g.hltb_main, g.prediction);
        }
    }

    Ok(())
}
