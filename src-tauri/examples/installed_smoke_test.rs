//! Runs the installed-game scan against a synthetic launcher tree built in a scratch folder and
//! prints what it finds. Never reads a real launcher or data folder: the environment is injected.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use moth_core::installed::locations::PathEnv;
use moth_core::launch::Os;
use moth_lib::installed_run::run_scan;
use moth_lib::installed_scan::{Env, NoRegistry};
use moth_lib::wiping::Wiping;
use moth_lib::{db, installed_store, repo};

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
    std::fs::write(path, text)?;
    Ok(())
}

fn acf(appid: &str, name: &str) -> String {
    format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n")
}

fn build_tree(home: &Path, games: &Path) -> Result<()> {
    let steamapps = home.join(".local/share/Steam/steamapps");
    for (id, name) in [("1245620", "ELDEN RING"), ("1030300", "Hollow Knight Silksong"), ("228980", "Steamworks Common Redistributables")] {
        write(&steamapps.join(format!("appmanifest_{id}.acf")), &acf(id, name))?;
        std::fs::create_dir_all(steamapps.join("common").join(name))?;
    }
    write(&home.join(".config/heroic/legendaryConfig/legendary/installed.json"), r#"{"Sugar":{"app_name":"Sugar","title":"Hades II","install_path":"/synthetic/hades2","executable":"h2.exe"}}"#)?;
    std::fs::create_dir_all(games.join("Celeste_v1.4"))?;
    std::fs::create_dir_all(games.join("Mystery Prototype"))?;
    Ok(())
}

fn main() -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("moth-installed-smoke-{}", std::process::id()));
    let (home, games) = (scratch.join("home"), scratch.join("games"));
    build_tree(&home, &games)?;
    println!("synthetic tree (never a real launcher folder): {}", scratch.display());

    let mut conn = db::open(Path::new(":memory:"))?;
    for (appid, name) in [("1245620", "Elden Ring"), ("1030300", "Hollow Knight: Silksong"), ("epic:Sugar", "Hades II"), ("local:celeste", "Celeste"), ("local:never-installed", "Never Installed")] {
        repo::insert_local_game(&conn, appid, name)?;
    }
    let env = Env {
        paths: PathEnv { os: Os::Linux, home: Some(home.to_string_lossy().into_owned()), vars: BTreeMap::new() },
        registry: Box::new(NoRegistry),
        epic_wine_prefix: None,
        folders: vec![games.to_string_lossy().into_owned()],
        launchers: Default::default(),
    };
    let (summary, applied) = run_scan(&mut conn, &env, &Wiping::default()).map_err(anyhow::Error::msg)?;
    println!("{}  ({} found, {} matched, took {} ms)", summary.line, summary.found, summary.matched, summary.took_ms);
    println!("changes: {} added, {} removed", applied.added, applied.removed);
    for s in &summary.sources {
        println!("  {}: {}", s.label, s.count);
    }
    println!("unmatched installs: {:?}", summary.unmatched);
    let mut rows: Vec<_> = installed_store::load_installed(&conn)?.into_iter().collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    for (appid, row) in rows {
        println!("  installed {appid} via {} at {}", row.source, row.path.unwrap_or_default());
    }
    std::fs::remove_dir_all(&scratch).ok();
    Ok(())
}
