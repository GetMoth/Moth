// Times, in a fresh process and in `lib.rs`'s order, the Rust work `manage_state` and `setup` do on the main thread
// before the window is shown, then the commands `main.tsx` waits for before the first frame, against a data dir
// prepared by `perf_views_bench` (MOTH_BENCH_KEEP=1). The steps are copied here (`setup` needs a Tauri app), so keep
// them in step with `lib.rs`. The login entry is not written: only its database read is timed.
// Usage: startup_bench <data dir>. Never point it at the real data dir: it opens and migrates the database.
use std::path::PathBuf;
use std::time::Instant;

use anyhow::Result;
use moth_lib::{db, repo};

fn step<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("{label:<44} {:>8.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    out
}

fn main() -> Result<()> {
    let dir: PathBuf = std::env::args().nth(1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("usage: startup_bench <data dir>"))?;
    anyhow::ensure!(dir.join("moth.sqlite3").exists(), "no moth.sqlite3 in {}", dir.display());
    let db_path = dir.join("moth.sqlite3");
    let main_thread = Instant::now();
    step("diag::startup (first db::open inside)", || moth_lib::diag::startup(None, &dir, &dir));
    step("updates::prime", || moth_lib::updates::prime(&dir));
    step("move_steam_credentials (opens only with config.json)", || {
        if !moth_lib::paths::config_path(&dir).exists() {
            return Ok(());
        }
        let conn = db::open(&db_path)?;
        moth_lib::steam_setup::migrate_legacy(&dir, &dir, &conn).map(drop)
    })?;
    step("lan_sync::start (db::open + listening)", || db::open(&db_path).and_then(|c| moth_lib::lan_sync::listening(&c)))?;
    println!("{:<44} {:>8.2} ms", "setup on the main thread", main_thread.elapsed().as_secs_f64() * 1000.0);
    step("writer job: desktop::reconcile (open + read)", || {
        let conn = db::open(&db_path)?;
        let user = repo::current_user(&conn)?;
        repo::load_settings_toggles(&conn, &user).map(drop)
    })?;
    let read = || -> Result<rusqlite::Connection> {
        let conn = db::open(&db_path)?;
        conn.pragma_update(None, "query_only", true)?;
        Ok(conn)
    };
    let first_frame = Instant::now();
    step("get_shell_prefs", || read().and_then(|c| moth_lib::settings::shell_prefs(&c)).map(drop))?;
    step("ui_copy", || read().map(|c| drop(moth_core::i18n::ui_copy(repo::language(&c)))))?;
    step("get_cover_urls", || {
        let conn = read()?;
        // `covers::known_appids`, which is crate-private.
        let mut stmt = conn.prepare("SELECT appid FROM owned_games UNION SELECT appid FROM local_games UNION SELECT appid FROM shared_games UNION SELECT appid FROM sessions UNION SELECT appid FROM prefs_wishlist")?;
        let appids: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok::<_, anyhow::Error>(moth_lib::covers::cover_urls(&dir.join("art"), &appids).len())
    })?;
    step("list_licences (held_here)", || read().map(|c| moth_lib::licences::held_here(&c).len()))?;
    println!("{:<44} {:>8.2} ms", "commands before the first frame, one after another", first_frame.elapsed().as_secs_f64() * 1000.0);
    Ok(())
}
