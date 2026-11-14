// Prints what the cover cache would do for a library shaped like a real one, with no network and
// no real data: it copies the given database into a fresh scratch dir, fills a synthetic art folder
// the way a synced library looks (Steam covers cached, Epic art synced except for a couple of games,
// nothing for GOG or hand-registered games), then shows the plan, the cover map and the Settings line.
//   cargo run --example art_smoke_test -- /path/to/library.sqlite3

use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use moth_lib::covers::{self, ArtGame, FillOptions};

const SYNTHETIC_JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 3, 132, 2, 88, 1, 1, 0x11, 0];
const EPIC_WITHOUT_ART: usize = 2;

fn image() -> Vec<u8> {
    let mut bytes = SYNTHETIC_JPEG.to_vec();
    bytes.resize(2048, 7);
    bytes
}

fn scratch_from(path: &std::path::Path) -> Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("moth_art_smoke_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(path, dir.join("moth.sqlite3")).with_context(|| format!("copying {}", path.display()))?;
    println!("scratch copy (never the real data dir): {}", dir.display());
    Ok(dir)
}

fn seed_art(art: &std::path::Path, games: &[ArtGame]) -> Result<()> {
    std::fs::create_dir_all(art)?;
    let mut epic = 0;
    for g in games {
        let key = g.appid.replace(':', "_");
        let file = if g.appid.chars().all(|c| c.is_ascii_digit()) {
            format!("{key}_cover.jpg")
        } else if g.appid.starts_with("epic:") {
            epic += 1;
            if epic > games.iter().filter(|x| x.appid.starts_with("epic:")).count() - EPIC_WITHOUT_ART {
                continue;
            }
            format!("{key}_portrait.jpg")
        } else {
            continue;
        };
        std::fs::write(art.join(file), image())?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let source = std::env::args_os().nth(1).map(std::path::PathBuf::from).context("usage: art_smoke_test <library.sqlite3>")?;
    let dir = scratch_from(&source)?;
    let conn = moth_lib::db::open(&dir.join("moth.sqlite3"))?;
    let games = covers::art_games(&conn)?;
    let art = dir.join("art");
    seed_art(&art, &games)?;
    let now = SystemTime::now();
    println!("games: {}", games.len());

    for lookup in [true, false] {
        let options = FillOptions { max_store: 40, max_lutris: 15, max_sgdb: 0, lookup, store_pace: Duration::ZERO, lutris_pace: Duration::ZERO, sgdb_pace: Duration::ZERO };
        let plan = covers::make_plan(&art, &games, now, options, false);
        println!("art_lookup {}: store jobs {:?}, lutris jobs {:?}", if lookup { "on" } else { "off" }, plan.store, plan.lutris);
    }

    let ids: Vec<String> = games.iter().map(|g| g.appid.clone()).collect();
    let urls = covers::cover_urls(&art, &ids);
    let bare: Vec<&str> = games.iter().filter(|g| !urls.contains_key(&g.appid)).map(|g| g.appid.as_str()).collect();
    println!("{}", moth_core::cover_view::art_report(moth_core::i18n::Lang::English, urls.len(), games.len()));
    println!("placeholder for now ({}): {bare:?}", bare.len());
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
