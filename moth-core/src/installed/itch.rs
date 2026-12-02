//! itch.io app installs. The app keeps them in butler's SQLite database (`db/butler.db`, table
//! `caves`); the impure scanner reads the rows and this maps them. Unverified against a real install.

use super::{Found, Source};
use crate::stores::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaveRow {
    pub game_id: i64,
    pub title: Option<String>,
    /// The install location's folder (`install_locations.path`).
    pub location: Option<String>,
    /// The game's own folder inside it (`caves.install_folder_name`).
    pub folder: Option<String>,
}

/// The SQL the scanner runs (read-only). Every column is optional because itch has changed its schema before.
pub const CAVES_SQL: &str = "SELECT c.game_id, g.title, l.path, c.install_folder_name FROM caves c LEFT JOIN games g ON g.id = c.game_id LEFT JOIN install_locations l ON l.id = c.install_location_id";

fn join(location: &str, folder: &str) -> String {
    let sep = if location.contains('\\') && !location.contains('/') { '\\' } else { '/' };
    format!("{}{sep}{folder}", location.trim_end_matches(['/', '\\']))
}

pub fn installs(rows: &[CaveRow]) -> Vec<Found> {
    let mut seen = std::collections::HashSet::new();
    rows.iter()
        .filter(|r| r.game_id > 0 && seen.insert(r.game_id))
        .map(|r| {
            let clean = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            let folder = clean(&r.folder);
            let path = match (clean(&r.location), &folder) {
                (Some(location), Some(folder)) => Some(join(&location, folder)),
                _ => None,
            };
            let name = clean(&r.title).or(folder).unwrap_or_else(|| format!("itch.io game {}", r.game_id));
            Found::with_id(Source::Itch, Store::Itch, r.game_id.to_string(), name, path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, title: Option<&str>, location: Option<&str>, folder: Option<&str>) -> CaveRow {
        CaveRow { game_id: id, title: title.map(String::from), location: location.map(String::from), folder: folder.map(String::from) }
    }

    #[test]
    fn a_cave_becomes_an_itch_install_with_its_full_folder() {
        let found = installs(&[row(7421, Some("Beeswing"), Some("/home/mira/.config/itch/apps/"), Some("beeswing"))]);
        assert_eq!(found[0].ids, ["7421"]);
        assert_eq!(found[0].path.as_deref(), Some("/home/mira/.config/itch/apps/beeswing"));
        assert_eq!(found[0].store, Some(Store::Itch));
        let win = installs(&[row(1, Some("A"), Some(r"C:\Users\m\AppData\Roaming\itch\apps"), Some("a"))]);
        assert_eq!(win[0].path.as_deref(), Some(r"C:\Users\m\AppData\Roaming\itch\apps\a"));
    }

    #[test]
    fn missing_columns_degrade_to_a_name_or_a_placeholder_and_repeats_collapse() {
        let found = installs(&[row(1, None, None, Some("folder-name")), row(2, None, None, None), row(1, Some("Dupe"), None, None), row(0, Some("Bad"), None, None)]);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].name.as_str(), found[0].path.as_deref()), ("folder-name", None));
        assert_eq!(found[1].name, "itch.io game 2");
    }
}
