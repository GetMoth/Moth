//! The first-run GOG and Epic tiles: what this PC already holds for the store (GOG Galaxy's database,
//! Heroic's caches, or only the installed games the launcher scan finds) and whether a sign-in exists.
//! Read-only; the sign-in itself uses the existing connect commands. See src-tauri/README.md "GOG
//! Galaxy as a local library".

use moth_core::installed::Source;
use moth_core::stores::Store;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::galaxy_library::{self, LocalSource};
use crate::heroic_library::HeroicLibrary;
use crate::installed_scan::Env;
use crate::ipc::IpcResult;
use crate::repo::OwnedGame;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LocalStore {
    Gog,
    Epic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StoreLocalSource {
    Galaxy,
    Heroic,
    /// Only the games the launcher has installed here.
    Installed,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct StoreLocalRead {
    pub store: LocalStore,
    pub source: StoreLocalSource,
    /// Owned games found on this PC; for `installed` it is the installed count.
    pub games: u32,
    /// Total play minutes; none when the source holds no hours (installed only).
    pub minutes: Option<u64>,
    pub installed: u32,
    /// A store sign-in exists. The tile then shows the sign-in's own library, not this read.
    pub signed_in: bool,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The tile for one store from what the readers found. Pure.
pub fn build(store: LocalStore, games: &std::collections::HashMap<String, OwnedGame>, source: LocalSource, installed: u32, signed_in: bool) -> StoreLocalRead {
    if games.is_empty() {
        let source = if installed > 0 { StoreLocalSource::Installed } else { StoreLocalSource::None };
        return StoreLocalRead { store, source, games: installed, minutes: None, installed, signed_in };
    }
    let source = match source {
        LocalSource::Galaxy => StoreLocalSource::Galaxy,
        LocalSource::Heroic => StoreLocalSource::Heroic,
        LocalSource::None => StoreLocalSource::None,
    };
    let minutes = games.values().fold(0u64, |t, g| t.saturating_add(u64::try_from(g.playtime_minutes).unwrap_or(0)));
    StoreLocalRead { store, source, games: count(games.len()), minutes: Some(minutes), installed, signed_in }
}

fn read(app: &AppHandle, store: LocalStore) -> StoreLocalRead {
    let state = app.state::<AppState>();
    let env = Env::from_process(None, vec![]);
    let prefs = state.open_read().ok().and_then(|conn| crate::launcher_places::load(&conn).ok()).unwrap_or_default();
    let (library, gog_source, epic_source) = galaxy_library::merged(galaxy_library::read(&env.paths), crate::heroic_library::read(&env.paths, &prefs));
    let HeroicLibrary { gog, epic } = library;
    let (games, source, wanted, auth_file) = match store {
        LocalStore::Gog => (gog, gog_source, Store::Gog, "gog_auth.json"),
        LocalStore::Epic => (epic, epic_source, Store::Epic, "epic_auth.json"),
    };
    let scan = crate::installed_scan::scan(&env);
    let installed = count(scan.found.iter().filter(|f| f.store == Some(wanted) && matches!(f.source, Source::Epic | Source::Gog | Source::Heroic)).count());
    let signed_in = crate::secrets::present(&state.data_dir.join(auth_file)).unwrap_or(false);
    build(store, &games, source, installed, signed_in)
}

/// Reads this PC for one store again; the tile and the window regaining focus both land here.
#[tauri::command(async)]
pub fn first_run_store_read(app: AppHandle, store: LocalStore) -> IpcResult<StoreLocalRead> {
    Ok(read(&app, store))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn game(minutes: i64) -> OwnedGame {
        OwnedGame { name: "g".into(), playtime_minutes: minutes, installed: None }
    }

    #[test]
    fn a_read_with_games_sums_the_hours_and_names_its_source() {
        let games = HashMap::from([("gog:1".to_string(), game(60)), ("gog:2".to_string(), game(30))]);
        let r = build(LocalStore::Gog, &games, LocalSource::Galaxy, 1, false);
        assert_eq!((r.source, r.games, r.minutes, r.installed, r.signed_in), (StoreLocalSource::Galaxy, 2, Some(90), 1, false));
    }

    #[test]
    fn no_owned_games_falls_back_to_the_installed_count_with_no_hours() {
        let r = build(LocalStore::Epic, &HashMap::new(), LocalSource::None, 4, true);
        assert_eq!((r.source, r.games, r.minutes, r.signed_in), (StoreLocalSource::Installed, 4, None, true));
        let none = build(LocalStore::Epic, &HashMap::new(), LocalSource::None, 0, false);
        assert_eq!((none.source, none.games, none.minutes), (StoreLocalSource::None, 0, None));
    }
}
