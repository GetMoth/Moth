use anyhow::Result;
use moth_lib::{db, launchers, repo, watch};

fn main() -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("moth-heroic-watch-smoke-{}", std::process::id()));
    let data_dir = scratch.join("data");
    std::fs::create_dir_all(&data_dir)?;
    println!("scratch data dir (never the real one): {}", data_dir.display());

    let db_path = data_dir.join("moth.sqlite3");
    let conn = db::open(&db_path)?;

    let heroic_dir = launchers::default_heroic_config_dir().expect("HOME must be set");
    println!("reading real Heroic config dir: {}", heroic_dir.display());

    let gog_games = launchers::read_heroic_gog_games(&heroic_dir)?;
    println!("heroic GOG installed games found: {}", gog_games.len());
    for g in &gog_games {
        println!("  appid={} name={:?} dir={:?} exe={:?}", g.appid, g.name, g.directory, g.executable);
    }

    let epic_games = launchers::read_heroic_epic_games(&heroic_dir)?;
    println!("heroic Epic (legendary) installed games found: {}", epic_games.len());

    let mut discovered = gog_games;
    discovered.extend(epic_games);
    repo::sync_discovered_games(&conn, &discovered)?;

    let exe_paths = repo::load_exe_paths(&conn)?;
    let game_dirs = repo::load_game_dirs(&conn)?;
    println!("\nscratch DB after sync: exe_paths={} game_dirs={}", exe_paths.len(), game_dirs.len());
    for (appid, dir) in &game_dirs {
        println!("  game_dirs: {appid} -> {dir}");
    }

    let core_keeper = game_dirs.iter().find(|(appid, _)| appid.as_str() == "gog:1084933262");
    match core_keeper {
        Some((appid, dir)) => println!("\nOK: Core Keeper landed in game_dirs as {appid} -> {dir}"),
        None => println!("\nWARNING: gog:1084933262 not found in game_dirs -- is Core Keeper installed via Heroic GOG on this machine right now?"),
    }

    println!("\nsnapshotting real running processes (read-only) to check the matcher against whatever is actually running...");
    let mut sys = watch::Procs::default();
    watch::refresh_processes(&mut sys);
    let processes = watch::running_processes(&sys);

    let core_keeper_pid = processes.iter().find(|(_, c)| c.to_lowercase().contains("corekeeper.exe") && !c.to_lowercase().contains("crashhandler") && !c.to_lowercase().contains("crashpad"));
    match core_keeper_pid {
        Some((pid, cmdline)) => println!("found a live Core Keeper process: pid={pid} cmdline={cmdline}"),
        None => println!("no live CoreKeeper.exe process found right now (matcher will still be exercised against whatever else is running)"),
    }

    let matched = moth_core::process_match::match_by_directory(&game_dirs, &processes);
    println!("\nmatch_by_directory resolved appids: {matched:?}");

    if matched.contains("gog:1084933262") {
        println!("\nOK: end-to-end -- Heroic GOG import + Wine-path directory matching resolved the running Core Keeper process to gog:1084933262");
    } else if core_keeper.is_some() && core_keeper_pid.is_some() {
        println!("\nFAILED: Core Keeper is installed and running but the matcher did not resolve it");
        std::process::exit(1);
    } else {
        println!("\nSKIPPED strict end-to-end assertion: Core Keeper not both installed-in-DB and running right now");
    }

    std::fs::remove_dir_all(&scratch).ok();
    Ok(())
}
