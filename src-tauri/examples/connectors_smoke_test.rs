// No network. Builds the Stores section from a scratch copy of the database (never the real one) twice:
// as the copy is, then with fake itch.io and OpenXBL keys planted in the scratch folder and two invented
// accounts linked, and prints every store row's state. Also checks the library and the exports still
// build with the connected accounts and hold no planted key.
mod common;

use anyhow::Result;
use moth_core::permission::PermissionState;
use moth_core::stores::Store;
use moth_lib::repo::{self, OwnedGame};

const FAKE_KEYS: [(&str, &str, &str); 2] = [("itch", "SMOKEFAKEITCHKEY0123456789abcdef", "4242"), ("xbox", "smoke-fake-openxbl-0123456789-abcdef", "2533")];

fn print_rows(label: &str, conn: &rusqlite::Connection, scratch: &common::Scratch) -> Result<()> {
    let view = moth_lib::settings::build_view(conn, &scratch.dir, &scratch.dir, PermissionState::Unasked)?;
    println!("\n=== Stores ({label}): {} ===", view.stores.status.sub);
    for r in &view.stores.rows {
        let actions: Vec<_> = r.actions.iter().map(|a| a.label.as_str()).collect();
        println!("{:<16} connected={:<5} by_hand={:<5} flow={:<14} {} | {} | {:?}", r.name, r.connected, r.by_hand, format!("{:?}", r.connect_flow), r.sub, r.health.as_ref().map_or("-", |h| h.label.as_str()), actions);
    }
    Ok(())
}

fn plant(conn: &mut rusqlite::Connection, scratch: &common::Scratch) -> Result<()> {
    for (id, key, user) in FAKE_KEYS {
        std::fs::write(scratch.dir.join(format!("{id}_auth.json")), format!(r#"{{"api_key":"{key}","user_id":"{user}","username":"smoke-{id}"}}"#))?;
        let store = moth_core::api_key::key_store(id).expect("a key store");
        moth_lib::key_connector::link_account(conn, store, user)?;
        let minutes = if store == Store::Xbox { 90 } else { 0 };
        let games = [(store.appid("1"), OwnedGame { name: format!("Invented {} game", store.name()), playtime_minutes: minutes, installed: None })].into();
        repo::replace_owned_games(conn, &moth_core::api_key::bucket(store, user), &games)?;
    }
    Ok(())
}

/// A dry run (`MOTH_SMOKE_DATA_DIR` set to an empty folder) starts from a fresh database instead of a copy.
fn fresh_dry_run_database() -> Result<()> {
    if let Some(dir) = std::env::var_os("MOTH_SMOKE_DATA_DIR") {
        let db = std::path::Path::new(&dir).join("moth.sqlite3");
        if !db.exists() {
            std::fs::create_dir_all(&dir)?;
            moth_lib::db::open(&db)?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    fresh_dry_run_database()?;
    let scratch = common::Scratch::from_real_data("connectors")?;
    let mut conn = scratch.open_checked("sessions")?;
    print_rows("as copied", &conn, &scratch)?;
    plant(&mut conn, &scratch)?;
    print_rows("itch.io and Xbox connected", &conn, &scratch)?;

    let world = moth_lib::library::World::load(&conn, &scratch.dir)?;
    let mine: Vec<_> = world.cards.iter().filter(|c| c.appid.starts_with("itch:") || c.appid.starts_with("xbox:")).map(|c| (&c.appid, &c.name, c.played_hours, c.store_minutes)).collect();
    println!("\nlibrary cards from the new accounts: {mine:?}");
    anyhow::ensure!(mine.len() == 2, "both connected accounts must show in the library");

    for kind in [moth_core::data_export::ExportKind::Backup, moth_core::data_export::ExportKind::Library, moth_core::data_export::ExportKind::Sessions] {
        let (text, rows) = moth_lib::data_io::build_export(&conn, &scratch.dir, kind, "smoke")?;
        let leaked = FAKE_KEYS.iter().any(|(_, key, _)| text.contains(key));
        println!("export {kind:?}: {rows} rows, planted key present: {leaked}");
        anyhow::ensure!(!leaked, "an export held a key");
    }
    for (id, _, _) in FAKE_KEYS {
        let store = moth_core::api_key::key_store(id).expect("a key store");
        moth_lib::key_connector::disconnect(&scratch.dir, &conn, store)?;
    }
    print_rows("disconnected again", &conn, &scratch)?;
    println!("owned_games rows kept after disconnect: {}", conn.query_row("SELECT count(*) FROM owned_games WHERE store_account LIKE 'itch:%' OR store_account LIKE 'xbox:%'", [], |r| r.get::<_, i64>(0))?);
    Ok(())
}
