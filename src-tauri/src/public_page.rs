//! The public page preview's backend: gathers the share switches, the name,
//! the handle and Year's input, and hands them to
//! `moth_core::public_page`. No network, no link: see that module.

use crate::ipc::IpcResult;
use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;
use tauri::State;

use moth_core::public_page::{self, PublicPageInput, PublicPageView};
use moth_core::year_view::YearQuery;

use crate::commands::AppState;
use crate::library::World;
use crate::repo;

pub fn build_view(conn: &Connection, data_dir: &Path) -> Result<PublicPageView> {
    let world = World::shared(conn, data_dir)?;
    let year = crate::year::input(conn, &world, YearQuery::default())?;
    let last_year = moth_core::rewind_view::RewindScope::Year { year: chrono::Datelike::year(&world.today()) - 1 };
    let rewind = moth_core::rewind_view::RewindEntry { playable: crate::rewind::plays(conn, data_dir, last_year), ..crate::year::build_view(conn, data_dir, YearQuery::default())?.card.rewind };
    let flags = crate::rewind::share_flags(&world);
    let public = world.toggles.get("public_rewind_link").copied().unwrap_or(true);
    let profile = repo::load_profile(conn)?;
    let handle = crate::profile::load_handle(conn, &profile.uuid)?;
    let name = profile.display_name;
    Ok(public_page::build(&year, &PublicPageInput { name, avatar_url: crate::avatar::url(data_dir), handle, public, share: flags, rewind }))
}

#[tauri::command(async)]
pub fn get_public_page_view(state: State<AppState>) -> IpcResult<PublicPageView> {
    Ok(build_view(&*state.open_read()?, &state.data_dir).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-page-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    #[test]
    fn no_handle_means_no_address_and_a_saved_profile_shows_name_and_address() {
        let (dir, conn) = scratch();
        let out = build_view(&conn, &dir).unwrap();
        assert!(out.handle.is_none() && out.address.is_none() && out.name == "You");
        crate::profile::save_local_profile(&conn, "Mira", "mira.plays").unwrap().unwrap();
        let v = build_view(&conn, &dir).unwrap();
        assert_eq!((v.name.as_str(), v.handle.as_deref(), v.address.as_deref()), ("Mira", Some("mira.plays"), Some("moth.gg/mira.plays")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_rewind_button_is_enabled_only_when_last_years_rewind_plays() {
        let (dir, conn) = scratch();
        repo::insert_local_game(&conn, "local:a", "A").unwrap();
        let start = chrono::Local::now() - chrono::Duration::days(40);
        let (s, e) = (start.to_rfc3339(), (start + chrono::Duration::minutes(60)).to_rfc3339());
        repo::append_session(&conn, &repo::NewSession { appid: "local:a", start: &s, end: &e, minutes: 60.0, source: None, edited: false, kind: repo::KIND_AUTO, device: None }).unwrap();
        let v = build_view(&conn, &dir).unwrap();
        assert!(!v.rewind_playable, "a recent month plays but last year has nothing to show");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_private_banner_follows_the_public_link_switch() {
        let (dir, conn) = scratch();
        let user = repo::current_user(&conn).unwrap();
        assert!(!build_view(&conn, &dir).unwrap().private);
        repo::set_settings_toggle(&conn, &user, "public_rewind_link", false).unwrap();
        let v = build_view(&conn, &dir).unwrap();
        assert!(v.private && v.banner.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }
}
