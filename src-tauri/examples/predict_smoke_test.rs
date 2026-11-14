// Verifies the HowLongToBeat estimate's real output against a scratch copy of the
// real database (MOTH_V2_SPEC.md Phase 1), straight from views::compute_games.
mod common;

use anyhow::Result;
use moth_lib::{repo, views};

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("predict")?;
    let conn = scratch.open_checked("sessions")?;

    let user = repo::current_user(&conn)?;
    let prefs = repo::load_prefs(&conn, &user)?;
    let steam_id = repo::linked_steam_id(&conn)?;
    let sessions = repo::load_sessions(&conn)?;
    let games = views::compute_games(&conn, &scratch.dir, steam_id.as_deref(), &sessions, &prefs)?;
    println!("owned+visible games: {}", games.len());

    let finished = games.iter().filter(|g| g.completed_at.is_some()).count();
    let with_main = games.iter().filter(|g| g.hltb_main.is_some()).count();
    let with_prediction = games.iter().filter(|g| g.prediction.is_some()).count();
    println!("finished (completed_at set): {finished}");
    println!("with an hltb_main value: {with_main}");
    println!("with a prediction: {with_prediction}");

    println!("\n=== sample predictions ===");
    for g in games.iter().filter(|g| g.prediction.is_some()).take(10) {
        println!("{:<32} played={:<6} hltb_main={:<6?} -> {}", g.name, g.played_hours, g.hltb_main, serde_json::to_string(&g.prediction)?);
    }

    println!("\n=== games with hltb_main but no prediction (should be: no HowLongToBeat main time) ===");
    for g in games.iter().filter(|g| g.hltb_main.is_some() && g.prediction.is_none()).take(5) {
        println!("{}", g.name);
    }

    Ok(())
}
