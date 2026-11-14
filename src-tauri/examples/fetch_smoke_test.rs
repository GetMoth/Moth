use anyhow::Result;
use moth_lib::fetch;

fn main() -> Result<()> {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let config = moth_lib::json_io::read_json(&repo_root.join("files").join("config.json"))?;
    let api_key = config.get("steam_api_key").and_then(|v| v.as_str());
    let steam_id = config.get("steam_id").and_then(|v| v.as_str());

    match (api_key, steam_id) {
        (Some(key), Some(id)) => {
            println!("\ncalling Steam Web API for account {id}...");
            let games = fetch::fetch_owned_games(key, id)?;
            println!("owned games: {}", games.len());
            let mut by_playtime = games.clone();
            by_playtime.sort_by_key(|g| std::cmp::Reverse(g.playtime_forever));
            for g in by_playtime.iter().take(5) {
                println!("  {} -- {}h", g.name, g.playtime_forever / 60);
            }
            println!("\nOK: Steam library fetch and install-manifest scan both worked");
        }
        _ => println!("\nno steam_api_key/steam_id in config.json, skipping live API call"),
    }

    let epic_wine_prefix = config.get("epic_wine_prefix").and_then(|v| v.as_str());
    println!("\nepic install dirs (local manifest scan, no auth): {:?}", fetch::epic_installed_dirs(epic_wine_prefix));

    let data_dir = repo_root.join("files").join("data");
    println!("\nrefreshing epic auth token (this rotates the stored refresh token on success)...");
    match fetch::epic_refresh(&data_dir, &moth_lib::wiping::Wiping::default())? {
        Some(auth) => {
            println!("OK: epic refresh succeeded");
            let owned = fetch::fetch_epic_library(&auth, epic_wine_prefix)?;
            println!("epic owned games: {}", owned.len());
            for (appid, game) in owned.iter().take(5) {
                println!("  {appid}: {} (installed: {:?})", game.name, game.installed);
            }
        }
        None => println!("epic refresh returned None (no stored auth, or the refresh token was rejected)"),
    }

    Ok(())
}
