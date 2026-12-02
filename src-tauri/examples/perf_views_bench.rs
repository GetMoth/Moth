// Times every view builder the first paint calls against a generated scratch database
// (never the real data dir). Usage: perf_views_bench [games] [sessions] [years]
// `years` spreads the sessions over that many years and over the whole library instead of 30 games
// in 2026. MOTH_BENCH_TRACE=1 also prints every statement the views ran, how often and its query plan.
// MOTH_BENCH_KEEP=1 keeps the generated data dir (for startup_bench).
mod common;
#[path = "common/sql_trace.rs"]
mod sql_trace;

use std::collections::HashMap;
use std::time::Instant;

use anyhow::Result;
use moth_lib::{db, library, repo, tonight, year};
use rusqlite::params;
use serde_json::json;

fn time<T>(label: &str, runs: usize, mut f: impl FnMut() -> Result<T>) -> Result<()> {
    f()?;
    let mut samples: Vec<f64> = Vec::new();
    for _ in 0..runs {
        let t = Instant::now();
        f()?;
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("{label:<34} median {:>7.2} ms   max {:>7.2} ms", samples[samples.len() / 2], samples[samples.len() - 1]);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let games: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(200);
    let sessions: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(70);
    let years: Option<usize> = args.get(3).and_then(|a| a.parse().ok()).filter(|y| *y > 0);
    let dir = std::env::temp_dir().join(format!("moth_perfviews_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("art"))?;
    let db_path = dir.join("moth.sqlite3");
    let conn = db::open(&db_path)?;
    let uuid = repo::current_user(&conn)?;
    conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', '76561198000000001')", params![uuid])?;
    let mut owned = HashMap::new();
    let mut genres = serde_json::Map::new();
    let mut achievements = serde_json::Map::new();
    let mut release = serde_json::Map::new();
    let genre_names = ["Action", "RPG", "Indie", "Strategy", "Puzzle", "Adventure", "Simulation", "Racing"];
    for i in 0..games {
        let appid = (100_000 + i * 10).to_string();
        owned.insert(appid.clone(), repo::OwnedGame { name: format!("Generated Game Number {i}"), playtime_minutes: ((i * 37) % 3000) as i64, installed: None });
        genres.insert(appid.clone(), json!({"genres": [genre_names[i % 8], genre_names[(i * 3 + 1) % 8]], "type": "game"}));
        if i % 3 == 0 {
            let list: Vec<_> = (0..40).map(|n| json!({"id": format!("ACH_{n}"), "unlocked": n % 3 == 0, "percent": 50.0 - n as f64})).collect();
            let history: Vec<_> = (0..15).map(|n| json!({"at": format!("2026-0{}-{:02}", 1 + n % 9, 1 + n), "unlocked": n})).collect();
            achievements.insert(appid.clone(), json!({"total": 40, "unlocked": 14, "list": list, "history": history, "fetched_at": "2026-10-10"}));
        }
        if i % 25 == 0 {
            release.insert(appid.clone(), json!({"date": "Dec 1, 2026", "coming_soon": true}));
        }
        repo::upsert_hltb_time(&conn, &appid, Some(8.0 + (i % 40) as f64), Some(14.0 + (i % 50) as f64), Some(30.0), false)?;
    }
    repo::replace_owned_games(&conn, "76561198000000001", &owned)?;
    db::write(&conn, |conn| {
        for i in 0..sessions {
            let (appid, start, end) = match years {
                None => {
                    let (day, month) = (1 + (i % 28), 1 + (i / 28) % 9);
                    let at = |h: u32| format!("2026-{month:02}-{day:02}T{h}:{:02}:00+02:00", i % 60);
                    ((100_000 + (i % 30) * 10).to_string(), at(20), at(22))
                }
                Some(y) => {
                    let first = chrono::NaiveDate::from_ymd_opt(2026 - y as i32 + 1, 1, 1).unwrap();
                    let day = first + chrono::Days::new((i * 365 * y / sessions.max(1)) as u64);
                    let at = |h: u32| format!("{day}T{h}:{:02}:{:02}+02:00", i % 60, (i / 60) % 60);
                    ((100_000 + ((i * 7) % games) * 10).to_string(), at(20), at(22))
                }
            };
            repo::append_session(conn, &repo::NewSession { appid: &appid, start: &start, end: &end, minutes: 120.0, source: Some("detected"), edited: false, kind: repo::KIND_AUTO, device: None })?;
        }
        Ok::<_, anyhow::Error>(())
    })?;
    std::fs::write(dir.join("genres.json"), serde_json::to_string_pretty(&genres)?)?;
    std::fs::write(dir.join("achievements.json"), serde_json::to_string_pretty(&achievements)?)?;
    std::fs::write(dir.join("release_dates.json"), serde_json::to_string_pretty(&release)?)?;
    let mut prefs = repo::load_prefs(&conn, &uuid)?;
    prefs.selected = (0..8).map(|i| (100_000 + i * 70).to_string()).collect();
    repo::save_prefs(&conn, &uuid, &prefs)?;
    for i in 0..games {
        let key = 100_000 + i * 10;
        std::fs::File::create(dir.join("art").join(format!("{key}_library.jpg")))?.set_len(60_000)?;
    }
    drop(conn);

    println!("generated: {games} games, {sessions} sessions over {} in {}", years.map_or("2026, 30 games".to_string(), |y| format!("{y} years")), dir.display());
    std::thread::sleep(std::time::Duration::from_millis(2300));
    let conn = db::open(&db_path)?;
    moth_lib::views::compute_games(&conn, &dir, Some("76561198000000001"), &repo::load_sessions(&conn)?, &repo::load_prefs(&conn, &uuid)?)?;
    drop(conn);

    time("db::open (migrations check)", 30, || db::open(&db_path))?;
    let conn = db::open(&db_path)?;
    if std::env::var_os("MOTH_BENCH_TRACE").is_some() {
        sql_trace::report(&conn, &[
            ("Tonight", &|| tonight::build_view(&conn, &dir).map(drop)),
            ("Library", &|| library::World::load(&conn, &dir).map(|w| drop(library::library_view(&w)))),
            ("Game card", &|| library::World::load(&conn, &dir).map(|w| drop(library::card_view(&w, "100000")))),
            ("Year", &|| year::build_view(&conn, &dir, Default::default()).map(drop)),
            ("Settings", &|| moth_lib::settings::build_view(&conn, &dir, &dir, Default::default()).map(drop)),
        ])?;
    }
    time("Tonight build_view", 15, || tonight::build_view(&conn, &dir))?;
    time("Library World::load", 15, || library::World::load(&conn, &dir))?;
    let w = library::World::load(&conn, &dir)?;
    time("Library library_view(world)", 15, || Ok(library::library_view(&w)))?;
    let json_len = serde_json::to_string(&library::library_view(&w))?.len();
    println!("   library view JSON bytes: {json_len}");
    time("Game card_view(world)", 15, || Ok(library::card_view(&w, "100000")))?;
    time("Year build_view", 15, || year::build_view(&conn, &dir, Default::default()))?;
    time("  Year input (sessions+games)", 15, || year::input(&conn, &w, Default::default()))?;
    let yin = year::input(&conn, &w, Default::default())?;
    time("  Year moth_core build", 15, || Ok(moth_core::year_view::build(&yin)))?;
    time("  Year annotate", 15, || {
        let mut v = moth_core::year_view::build(&yin);
        moth_lib::rewind::annotate_year(&conn, &w, yin.clone(), &mut v)?;
        Ok(())
    })?;
    time("Rewind (year view w/ annotate)", 1, || year::build_view(&conn, &dir, Default::default()))?;
    let saved = moth_lib::rewind::saved_list(&conn, &dir)?.len();
    println!("   saved Rewinds after saved_list: {saved}");
    time("  Year annotate (all Rewinds saved)", 15, || {
        let mut v = moth_core::year_view::build(&yin);
        moth_lib::rewind::annotate_year(&conn, &w, yin.clone(), &mut v)?;
        Ok(())
    })?;
    time("Year build_view (all Rewinds saved)", 15, || year::build_view(&conn, &dir, Default::default()))?;
    time("Settings build_view", 15, || moth_lib::settings::build_view(&conn, &dir, &dir, Default::default()))?;
    time("repo::load_sessions", 30, || repo::load_sessions(&conn))?;
    time("repo::load_prefs", 30, || repo::load_prefs(&conn, &uuid))?;
    time("get_cover_urls (scan art/)", 30, || {
        let appids: Vec<String> = (0..games).map(|i| (100_000 + i * 10).to_string()).collect();
        Ok(moth_lib::covers::cover_urls(&dir.join("art"), &appids))
    })?;
    time("read genres.json", 30, || moth_lib::bridge::read_genres(&dir))?;
    time("read achievements.json", 30, || moth_lib::bridge::read_achievements(&dir))?;
    if std::env::var_os("MOTH_BENCH_KEEP").is_some() {
        println!("kept: {}", dir.display());
    } else {
        std::fs::remove_dir_all(&dir).ok();
    }
    let _ = common::Scratch::tables_present;
    Ok(())
}
