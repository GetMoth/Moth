// Builds the v21 Rewind (typed, moth-core rewind_view) from a scratch copy of
// the real database for the year and for August 2026, and prints which
// chapters play, whether it is playable, chapter 11 (achievements) and chapter 6 (moments).
mod common;

use anyhow::Result;
use moth_core::rewind_view::{ChapterBody, RewindScope, RewindView};
use moth_lib::{rewind, year};

fn summary(label: &str, v: &RewindView) {
    println!("\n=== {label}: {} ===", v.title);
    let ids: Vec<u32> = v.chapters.iter().map(|c| c.id).collect();
    println!("plays: {ids:?} ({} of 17), content chapters {}, playable {}, button \"{}\"", ids.len(), v.content_chapters, v.playable, v.action_label);
    let skipped: Vec<u32> = (1..=17).filter(|i| !ids.contains(i)).collect();
    println!("skipped: {skipped:?}");
    for c in &v.chapters {
        println!("  {} {} | {} | {}", c.counter, c.label, c.kicker, c.headline);
    }
    for c in &v.chapters {
        match &c.body {
            ChapterBody::Achievements { unlocked, perfect, line, games } => {
                println!("ch 11: unlocked {unlocked}, perfect {perfect}, \"{line}\"");
                for g in games {
                    println!("   {} {} {}", g.game.name, g.line, g.tally);
                }
            }
            ChapterBody::Moments { items, .. } => {
                println!("ch 6:");
                for m in items {
                    println!("   {} {}", m.date_label, m.text);
                }
            }
            ChapterBody::Devices { rows, store_strip, .. } => {
                let devices: f64 = rows.iter().map(|r| r.hours).sum();
                let stores: f64 = store_strip.iter().map(|s| s.hours).sum();
                println!("ch 8: device hours {devices:.1}, store hours {stores:.1} ({} stores)", store_strip.len());
            }
            ChapterBody::AllTime(a) => {
                println!("ch 13: {} = before {:?} + {:?}", a.total_label, a.before_label, a.years.iter().map(|y| format!("{} {}", y.label, y.hours_label)).collect::<Vec<_>>());
            }
            ChapterBody::Share(s) => {
                println!("share: {} (@{:?}) · {} | leads {:?} | nudge {}", s.name, s.handle, s.period_label, s.leads.iter().map(|l| format!("{}={}", l.key, l.big)).collect::<Vec<_>>(), s.show_nudge);
                if let Some(l) = s.leads.first() {
                    println!("   stats {:?} footer {:?}", l.stats.iter().map(|x| format!("{} {}", x.value, x.label)).collect::<Vec<_>>(), l.footer);
                }
            }
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("rewind_view")?;
    let conn = scratch.open_checked("sessions")?;

    let stored = moth_lib::bridge::read_achievements(&scratch.dir)?;
    let with_history = stored.values().filter(|v| v.get("history").and_then(|h| h.as_array()).is_some_and(|h| !h.is_empty())).count();
    let multi = stored.values().filter(|v| v.get("history").and_then(|h| h.as_array()).is_some_and(|h| h.len() >= 2)).count();
    println!("achievement entries: {} (with a total: {}, with history: {with_history}, with 2+ snapshots: {multi})", stored.len(), stored.values().filter(|v| v.get("total").is_some_and(|t| t.is_number())).count());
    let yv = year::build_view(&conn, &scratch.dir, Default::default())?;
    for t in yv.games.treemap.iter().flat_map(|t| t.tiles.iter()) {
        println!("played {} ({}): achievements entry {}", t.game.name, t.game.appid, stored.get(&t.game.appid).map_or("none".to_string(), |v| v.to_string()));
    }
    summary("year", &rewind::build_view(&conn, &scratch.dir, RewindScope::Year { year: chrono::Datelike::year(&chrono::Local::now()) - 1 })?);
    summary("August 2026", &rewind::build_view(&conn, &scratch.dir, RewindScope::Month { year: 2026, month: 8 })?);

    println!("\n=== months ===");
    for m in rewind::month_list(&conn, &scratch.dir)? {
        println!("{} {} {} games playable {}", m.label, m.hours_label, m.games, m.playable);
    }
    println!("\n=== nudges ===");
    for n in rewind::nudge_list(&conn, &scratch.dir)? {
        println!("{} | {} | {}", n.key, n.title, n.line);
    }
    let card = &year::build_view(&conn, &scratch.dir, Default::default())?.card.rewind;
    println!("\nYear card entry: playable {} \"{}\"", card.playable, card.label);
    Ok(())
}
