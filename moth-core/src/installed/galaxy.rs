//! GOG Galaxy's own library as a source for GOG and Epic: titles and minutes from rows the caller
//! read out of `galaxy-2.0.db`. Pure: plain rows in, plain games out. See src-tauri/README.md
//! "GOG Galaxy as a local library".

use std::collections::HashMap;

pub const MAX_MINUTES: i64 = 1_000_000_000;

/// One `LibraryReleases` row joined with its flags, title and play time. A `None` is a missing or
/// NULL value; Galaxy also writes `-1` for "not known yet", which counts as unknown, not false.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GalaxyRow {
    pub release_key: String,
    pub title: Option<String>,
    pub minutes: Option<i64>,
    pub is_owned: Option<i64>,
    pub is_hidden: Option<i64>,
    pub is_visible: Option<i64>,
    pub is_dlc: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GalaxyStore {
    Gog,
    Epic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalaxyGame {
    pub store: GalaxyStore,
    /// The release key after its platform prefix: the GOG product id, or Epic's artifact id.
    pub id: String,
    pub title: String,
    /// `None` when Galaxy holds no play time for the game (not the same as a measured 0).
    pub minutes: Option<u64>,
}

fn store_and_id(key: &str) -> Option<(GalaxyStore, &str)> {
    let (platform, id) = key.split_once('_')?;
    let store = match platform {
        "gog" => GalaxyStore::Gog,
        "epic" => GalaxyStore::Epic,
        _ => return None,
    };
    (!id.is_empty()).then_some((store, id))
}

/// The GOG and Epic games the person owns: owned, not hidden, shown in the library, not DLC. Rows of
/// other stores (Steam, Xbox, ...) are ignored. A repeated release keeps the larger play time.
pub fn owned_games(rows: &[GalaxyRow]) -> Vec<GalaxyGame> {
    let mut by_key: HashMap<(GalaxyStore, String), GalaxyGame> = HashMap::new();
    for r in rows {
        let Some((store, id)) = store_and_id(&r.release_key) else { continue };
        if r.is_owned != Some(1) || r.is_hidden == Some(1) || r.is_visible == Some(0) || r.is_dlc == Some(1) {
            continue;
        }
        let Some(title) = r.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) else { continue };
        let minutes = r.minutes.filter(|m| *m >= 0).map(|m| m.min(MAX_MINUTES) as u64);
        let game = by_key.entry((store, id.to_string())).or_insert_with(|| GalaxyGame { store, id: id.to_string(), title: title.to_string(), minutes: None });
        game.minutes = game.minutes.max(minutes);
    }
    let mut out: Vec<GalaxyGame> = by_key.into_values().collect();
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, title: &str) -> GalaxyRow {
        GalaxyRow { release_key: key.into(), title: Some(title.into()), is_owned: Some(1), is_hidden: Some(0), is_visible: Some(1), is_dlc: Some(0), ..Default::default() }
    }

    #[test]
    fn keeps_owned_gog_and_epic_and_drops_the_rest() {
        let mut dlc = row("gog_2", "Expansion");
        dlc.is_dlc = Some(1);
        let mut hidden = row("gog_3", "Hidden");
        hidden.is_hidden = Some(1);
        let mut shared = row("steam_4", "Steam game");
        shared.minutes = Some(10);
        let mut not_owned = row("epic_5", "Game Pass");
        not_owned.is_owned = Some(0);
        let mut unknown_owned = row("gog_6", "Unknown owner");
        unknown_owned.is_owned = None;
        let mut played = row("epic_7", "Played");
        played.minutes = Some(90);
        let mut unknown_flags = row("gog_8", "Flags unknown");
        (unknown_flags.is_dlc, unknown_flags.is_visible, unknown_flags.is_hidden) = (Some(-1), Some(-1), None);
        let got = owned_games(&[row("gog_1", "Witcher"), dlc, hidden, shared, not_owned, unknown_owned, played, unknown_flags]);
        let names: Vec<&str> = got.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(names, ["Flags unknown", "Played", "Witcher"]);
        assert_eq!(got[1].store, GalaxyStore::Epic);
        assert_eq!(got[1].minutes, Some(90));
        assert_eq!(got[2].minutes, None);
    }

    #[test]
    fn minutes_are_unknown_when_missing_or_negative_and_capped() {
        let mut neg = row("gog_1", "A");
        neg.minutes = Some(-1);
        let mut zero = row("gog_2", "B");
        zero.minutes = Some(0);
        let mut huge = row("gog_3", "C");
        huge.minutes = Some(i64::MAX);
        let got = owned_games(&[neg, zero, huge]);
        assert_eq!((got[0].minutes, got[1].minutes, got[2].minutes), (None, Some(0), Some(MAX_MINUTES as u64)));
    }

    #[test]
    fn repeated_release_keeps_the_larger_time_and_bad_keys_or_titles_are_skipped() {
        let mut a = row("epic_x", "Fortnite");
        a.minutes = Some(5);
        let mut b = a.clone();
        b.minutes = Some(50);
        let mut blank = row("gog_9", "   ");
        blank.minutes = Some(1);
        let got = owned_games(&[a, b, blank, row("nokey", "X"), row("gog_", "Empty id")]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].minutes, Some(50));
    }
}
