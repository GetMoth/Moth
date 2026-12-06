// MANUAL, real network: runs the Steam sync (`sync::run`, the same code `sync_library`/`sync_store` use) in a scratch
// repo root and data dir with small per-run limits, then prints what was stored. Never touches the real data dir; the
// only thing read from the repo is the Steam key and SteamID in files/config.json.
use anyhow::Result;
use moth_lib::steam_stats::SteamNet;
use moth_lib::sync::{run, SyncEnv};
use moth_lib::sync_control::SyncControl;
use moth_lib::{db, repo};

fn main() -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("moth-sync-library-smoke-{}", std::process::id()));
    let repo_root = scratch.join("repo");
    let data_dir = scratch.join("data");
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(moth_lib::paths::config_path(&repo_root).parent().expect("config dir"))?;
    println!("scratch dirs (never the real ones): {}", scratch.display());

    let real = moth_lib::json_io::read_json(&moth_lib::paths::config_path(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")))?;
    let mut config = serde_json::json!({"lookup_limit_per_run": 2, "achievements_limit_per_run": 6, "art_limit_per_run": 2});
    for key in ["steam_api_key", "steam_id"] {
        config[key] = real.get(key).cloned().expect("key in files/config.json");
    }
    moth_lib::json_io::write_json(&moth_lib::paths::config_path(&repo_root), &config)?;

    let control = SyncControl::default();
    let gate = control.gate(&moth_lib::wiping::Wiping::default());
    let net = SteamNet::default();
    let connectors = moth_lib::key_http::ConnectorNet::default();
    let env = SyncEnv { read_this_pc: false, repo_root: &repo_root, data_dir: &data_dir, net: &net, connectors: &connectors, gate: &gate, keyless_steam: moth_core::steam_openid::STEAM_PROFILE_SHIPPED };
    let summary = run(&env, Some(moth_core::stores::Store::Steam), &|p| println!("  {}", p.text)).map_err(anyhow::Error::msg)?;
    println!("{}\nnotes: {:?}\nfailures: {:?}\ncounts: {:?}", summary.toast, summary.notes, summary.failures, summary.counts);

    let conn = db::open(&data_dir.join("moth.sqlite3"))?;
    println!("owned_games rows: {}", repo::load_owned_games(&conn, config["steam_id"].as_str().unwrap_or_default())?.len());
    let stored = moth_lib::json_io::read_json(&data_dir.join("achievements.json"))?;
    let with_rarity = stored.as_object().map_or(0, |m| m.values().filter(|e| e.get("percent_fetched_at").is_some_and(|p| !p.is_null())).count());
    println!("achievements.json: {} entries, {with_rarity} with rarity", stored.as_object().map_or(0, |m| m.len()));
    std::fs::remove_dir_all(&scratch).ok();
    Ok(())
}
