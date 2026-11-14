// OFFLINE. Shows what the game card and Rewind chapter 11 make of the per-achievement lists in achievements.json, on a
// scratch copy of the data dir (never the real one, and no network). If no entry has a list yet (no sync has fetched
// rarity), up to three count-only entries get a SYNTHETIC list in the scratch copy so the mapping has something to show.
mod common;

use anyhow::Result;
use moth_core::rewind_view::{ChapterBody, RewindScope};
use moth_lib::library::{card_view, World};
use moth_lib::{bridge, rewind};
use serde_json::{json, Value};

fn synthetic_list(total: usize, unlocked: usize) -> Value {
    let items: Vec<Value> = (0..total).map(|i| json!({"id": format!("ACH_{i}"), "unlocked": i < unlocked, "percent": 80.0 * 0.93f64.powi(i as i32 * 3 + 1) })).collect();
    Value::Array(items)
}

fn seed(dir: &std::path::Path) -> Result<Vec<String>> {
    let mut doc = moth_lib::json_io::read_json(&dir.join("achievements.json"))?;
    let Some(map) = doc.as_object_mut() else { return Ok(vec![]) };
    if map.values().any(|e| e.get("list").is_some_and(|l| l.as_array().is_some_and(|a| !a.is_empty()))) {
        return Ok(vec![]);
    }
    let mut seeded = vec![];
    for (appid, entry) in map.iter_mut() {
        let (Some(total), Some(unlocked)) = (entry["total"].as_u64(), entry["unlocked"].as_u64()) else { continue };
        if total == 0 || seeded.len() >= 3 {
            continue;
        }
        entry["list"] = synthetic_list(total as usize, unlocked as usize);
        seeded.push(appid.clone());
    }
    moth_lib::json_io::write_json(&dir.join("achievements.json"), &doc)?;
    Ok(seeded)
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("rarity")?;
    let conn = scratch.open_checked("sessions")?;
    let seeded = seed(&scratch.dir)?;
    if !seeded.is_empty() {
        println!("no entry had a list: seeded SYNTHETIC percentages into the scratch copy for {seeded:?}");
    }
    let stored = bridge::read_achievements(&scratch.dir)?;
    let with_list: Vec<&String> = stored.iter().filter(|(_, v)| v.get("list").is_some_and(|l| l.as_array().is_some_and(|a| !a.is_empty()))).map(|(k, _)| k).collect();
    println!("achievement entries: {}, with a per-achievement list: {}", stored.len(), with_list.len());

    let world = World::load(&conn, &scratch.dir)?;
    for appid in with_list.iter().take(5) {
        let Some(card) = card_view(&world, appid) else { continue };
        let Some(a) = card.achievements else {
            println!("{appid}: card has no achievements tab (setting off, or the game is not in the library)");
            continue;
        };
        println!("\n{} ({appid}): {} · {} · {} · last: {:?}", card.header.name, a.line, a.percent_label, a.source, a.last);
        println!("  bands: {:?}", a.bands.iter().map(|b| format!("{} {}", b.label, b.count_label)).collect::<Vec<_>>());
        println!("  rarest: {:?}\n  next easiest: {:?}", a.rarest, a.next_easiest);
    }

    let view = rewind::build_view(&conn, &scratch.dir, RewindScope::Year { year: chrono::Datelike::year(&chrono::Local::now()) - 1 })?;
    let ch11 = view.chapters.iter().find_map(|c| match &c.body {
        ChapterBody::Achievements { unlocked, perfect, line, .. } => Some((unlocked, perfect, line.clone())),
        _ => None,
    });
    match ch11 {
        Some((unlocked, perfect, line)) => println!("\nRewind ch 11: unlocked {unlocked}, 100% games {perfect}\n  \"{line}\""),
        None => println!("\nRewind ch 11 does not play for this data (no achievements gained this year)"),
    }
    Ok(())
}
