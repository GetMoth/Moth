// Downloads up to 5 real Steam covers into a scratch dir (never the real data dir) and prints
// what was fetched, what the URL map says, and a second run to show nothing is fetched twice.
mod common;

use std::time::{Duration, SystemTime};

use anyhow::Result;
use moth_lib::art_fetch::Endpoints;
use moth_lib::covers::{self, FillOptions, HttpFetcher};

const LIMIT: usize = 5;

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("covers")?;
    let conn = scratch.open_checked("sessions")?;
    let games: Vec<covers::ArtGame> = covers::art_games(&conn)?.into_iter().filter(|g| g.appid.bytes().all(|b| b.is_ascii_digit())).collect();
    let art = scratch.dir.join("art");
    println!("owned Steam games: {}", games.len());

    let options = |max_store| FillOptions { max_store, max_lutris: 0, max_sgdb: 0, lookup: false, store_pace: Duration::from_millis(300), lutris_pace: Duration::ZERO, sgdb_pace: Duration::ZERO };
    let first = covers::fill(&art, &games, &HttpFetcher::new(), &Endpoints::default(), SystemTime::now(), options(LIMIT), &|| false);
    println!("first run: {first:?}");
    let mut files: Vec<_> = std::fs::read_dir(&art)?.filter_map(Result::ok).map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect();
    files.sort();
    for (name, len) in &files {
        println!("  {name}: {len} bytes");
    }

    let ids: Vec<String> = games.iter().map(|g| g.appid.clone()).collect();
    let urls = covers::cover_urls(&art, &ids);
    let local = urls.values().filter(|u| u.starts_with("art:") || u.starts_with("http://art.")).count();
    println!("url map: {} entries, {} local art urls, {} cdn fallbacks", urls.len(), local, urls.len() - local);
    for (a, u) in urls.iter().filter(|(_, u)| !u.starts_with("https:")).take(LIMIT) {
        println!("  {a} -> {u}");
    }

    let second = covers::fill(&art, &games, &HttpFetcher::new(), &Endpoints::default(), SystemTime::now(), options(0), &|| false);
    println!("run with cap 0 plans {} (cap respected)", second.planned);
    Ok(())
}
