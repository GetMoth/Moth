//! Genres, themes and play modes for any store's game (Phase 12h): GOG's GamesDB keeps one record per
//! game per store (`/platforms/{steam|gog|epic}/external_releases/{id}`), with IGDB-style genres
//! ("Role-playing (RPG)"), themes ("Science fiction", "Open world") and game modes ("Co-operative").
//! This module reads that record and folds its words, and Steam's own genres, into the Library's
//! vocabulary: one label per idea ("RPG", "Sci-Fi", "Co-op"), whatever the store called it.

use serde_json::Value;

/// What the GamesDB says about one game, in its own words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GamesDbTags {
    pub genres: Vec<String>,
    pub themes: Vec<String>,
    pub modes: Vec<String>,
    /// Operating system slugs: `windows`, `osx`, `linux`.
    pub os: Vec<String>,
}

/// The GamesDB address for a Moth appid: bare numbers are Steam, `gog:` and `epic:` their stores.
/// `None` for hand-added games and stores the GamesDB doesn't list.
pub fn gamesdb_release_url(base: &str, appid: &str) -> Option<String> {
    let (platform, id) = match appid.split_once(':') {
        None if !appid.is_empty() && appid.bytes().all(|b| b.is_ascii_digit()) => ("steam", appid),
        Some(("gog", id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => ("gog", id),
        Some(("epic", id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => ("epic", id),
        _ => return None,
    };
    Some(format!("{base}/platforms/{platform}/external_releases/{id}"))
}

/// A name that is either a plain string or a localised map (`{"*": "Action", "en-US": "Action"}`).
fn text(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Object(m) => m.get("*").or_else(|| m.get("en-US")).or_else(|| m.values().find(|x| x.is_string()))?.as_str()?.to_string(),
        _ => return None,
    };
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn names(root: &Value, key: &str) -> Vec<String> {
    let list = root.get("game").and_then(|g| g.get(key)).filter(|v| v.is_array()).or_else(|| root.get(key));
    list.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.get("name").and_then(text).or_else(|| text(x))).collect()).unwrap_or_default()
}

/// Reads a GamesDB release. `None` when the body isn't a release at all.
pub fn parse_gamesdb(body: &str) -> Option<GamesDbTags> {
    let root: Value = serde_json::from_str(body).ok()?;
    if !root.is_object() {
        return None;
    }
    let os = root
        .get("supported_operating_systems")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("slug").and_then(Value::as_str).map(str::to_lowercase).or_else(|| text(x).map(|s| s.to_lowercase()))).collect())
        .unwrap_or_default();
    Some(GamesDbTags { genres: names(&root, "genres"), themes: names(&root, "themes"), modes: names(&root, "game_modes"), os })
}

/// Lower case, letters and digits only: "Role-playing (RPG)" and "role playing rpg" are one key.
fn key(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// Store words for a genre or theme, by `key`, and the Library's label. `""` leaves the word out.
const GENRE_WORDS: &[(&str, &str)] = &[
    ("4x", "4X"),
    ("action", "Action"),
    ("actionadventure", "Action-Adventure"),
    ("adventure", "Adventure"),
    ("arcade", "Arcade"),
    ("boardgame", "Card Game"),
    ("business", "Business"),
    ("cardboardgame", "Card Game"),
    ("cardgame", "Card Game"),
    ("casual", "Casual"),
    ("citybuilder", "City Builder"),
    ("comedy", "Comedy"),
    ("coop", ""),
    ("cooperative", ""),
    ("drama", "Drama"),
    ("dungeoncrawler", "Dungeon Crawler"),
    ("earlyaccess", "Early Access"),
    ("educational", "Educational"),
    ("erotic", ""),
    ("exploration", "Exploration"),
    ("fantasy", "Fantasy"),
    ("fighting", "Fighting"),
    ("freetoplay", "Free to Play"),
    ("hackandslash", "Hack and Slash"),
    ("hackandslashbeatemup", "Hack and Slash"),
    ("historical", "Historical"),
    ("horror", "Horror"),
    ("indie", "Indie"),
    ("kids", "Family"),
    ("massivelymultiplayer", ""),
    ("metroidvania", "Metroidvania"),
    ("moba", "MOBA"),
    ("multiplayer", ""),
    ("music", "Music"),
    ("mystery", "Mystery"),
    ("nonfiction", "Non-fiction"),
    ("nudity", ""),
    ("openworld", "Open World"),
    ("party", "Party"),
    ("pinball", "Pinball"),
    ("platform", "Platformer"),
    ("platformer", "Platformer"),
    ("pointandclick", "Point and Click"),
    ("puzzle", "Puzzle"),
    ("quiztrivia", "Trivia"),
    ("racing", "Racing"),
    ("realtimestrategy", "RTS"),
    ("realtimestrategyrts", "RTS"),
    ("roguelike", "Roguelike"),
    ("roguelite", "Rogue-Lite"),
    ("roleplaying", "RPG"),
    ("roleplayingrpg", "RPG"),
    ("romance", "Romance"),
    ("rpg", "RPG"),
    ("rts", "RTS"),
    ("sandbox", "Sandbox"),
    ("sciencefiction", "Sci-Fi"),
    ("scifi", "Sci-Fi"),
    ("sexualcontent", ""),
    ("shooter", "Shooter"),
    ("simulation", "Simulation"),
    ("simulator", "Simulation"),
    ("singleplayer", ""),
    ("space", "Space"),
    ("sport", "Sports"),
    ("sports", "Sports"),
    ("stealth", "Stealth"),
    ("strategy", "Strategy"),
    ("survival", "Survival"),
    ("tactical", "Tactical"),
    ("thriller", "Thriller"),
    ("towerdefense", "Tower Defense"),
    ("turnbased", "Turn-Based"),
    ("turnbasedstrategy", "Turn-Based Strategy"),
    ("turnbasedstrategytbs", "Turn-Based Strategy"),
    ("visualnovel", "Visual Novel"),
    ("warfare", "War"),
];

/// The Library's label for a store's genre or theme word: a known word gets its label, a word Moth
/// doesn't know is kept as the store wrote it without a trailing explanation in brackets, and adult
/// words and play modes (those are features) go.
pub fn genre_label(word: &str) -> Option<String> {
    let trimmed = word.trim();
    let plain = trimmed.split_once('(').map_or(trimmed, |(head, _)| head.trim());
    let lookup = |k: &str| GENRE_WORDS.binary_search_by(|(w, _)| w.cmp(&k)).ok().map(|i| GENRE_WORDS[i].1);
    let (full_key, plain_key) = (key(trimmed), key(plain));
    if full_key.is_empty() {
        return None;
    }
    match lookup(&full_key).or_else(|| lookup(&plain_key)) {
        Some(label) => Some(label).filter(|l| !l.is_empty()).map(String::from),
        None => Some(if plain.is_empty() { trimmed } else { plain }.to_string()),
    }
}

/// Every genre for a game: Steam's genres, then the GamesDB's genres and themes, one label each,
/// first-seen order.
pub fn genres<'a>(words: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for label in words.into_iter().filter_map(|w| genre_label(w)) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&label)) {
            out.push(label);
        }
    }
    out
}

/// The features a GamesDB game mode counts for (the same labels as Steam's categories give).
pub fn mode_features(mode: &str) -> &'static [&'static str] {
    match key(mode).as_str() {
        "singleplayer" => &["Single Player"],
        "multiplayer" => &["Multiplayer"],
        "cooperative" | "coop" => &["Co-op", "Multiplayer"],
        "splitscreen" => &["Split Screen", "Local Multiplayer", "Multiplayer"],
        "massivelymultiplayeronlinemmo" | "massivelymultiplayeronline" | "mmo" => &["MMO", "Online Multiplayer", "Multiplayer"],
        "battleroyale" => &["Battle Royale", "Online Multiplayer", "Multiplayer"],
        _ => &[],
    }
}

/// GamesDB operating-system slugs as Steam's platform keys (`osx` is Steam's `mac`).
pub fn os_platform_keys(os: &[String]) -> Vec<String> {
    os.iter()
        .filter_map(|s| match key(s).as_str() {
            "windows" => Some("windows"),
            "osx" | "mac" | "macos" => Some("mac"),
            "linux" => Some("linux"),
            _ => None,
        })
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_cover_steam_gog_and_epic_and_nothing_else() {
        let b = "https://gamesdb.gog.com";
        assert_eq!(gamesdb_release_url(b, "1145360").as_deref(), Some("https://gamesdb.gog.com/platforms/steam/external_releases/1145360"));
        assert_eq!(gamesdb_release_url(b, "gog:1207658924").as_deref(), Some("https://gamesdb.gog.com/platforms/gog/external_releases/1207658924"));
        assert_eq!(gamesdb_release_url(b, "epic:4fe75bbc5a674f4f9b356b5c90567da5").as_deref(), Some("https://gamesdb.gog.com/platforms/epic/external_releases/4fe75bbc5a674f4f9b356b5c90567da5"));
        for no in ["local:zzz", "itch:12", "gog:../1", "epic:a/b", "", "12a"] {
            assert_eq!(gamesdb_release_url(b, no), None, "{no}");
        }
    }

    #[test]
    fn a_release_gives_genres_themes_modes_and_systems_in_either_name_shape() {
        let body = r#"{"supported_operating_systems":[{"slug":"windows"},{"slug":"osx"}],
            "game":{"genres":[{"name":{"*":"Role-playing (RPG)","en-US":"Role-playing (RPG)"}},{"name":{"en-US":"Indie"}}],
                    "themes":[{"name":{"*":"Science fiction"}}],
                    "game_modes":[{"name":"Single player","slug":"single-player"},{"name":"Co-operative"}]}}"#;
        let t = parse_gamesdb(body).unwrap();
        assert_eq!(t.genres, ["Role-playing (RPG)", "Indie"]);
        assert_eq!(t.themes, ["Science fiction"]);
        assert_eq!(t.modes, ["Single player", "Co-operative"]);
        assert_eq!(t.os, ["windows", "osx"]);
        assert_eq!(parse_gamesdb(r#"{"genres":[{"name":"Action"}]}"#).unwrap().genres, ["Action"], "top-level lists count too");
        assert_eq!(parse_gamesdb("not json"), None);
        assert_eq!(parse_gamesdb("[1]"), None);
    }

    #[test]
    fn store_words_fold_into_one_label_each() {
        let words: Vec<String> = ["Action", "Co-op", "RPG", "Role-playing (RPG)", "Science fiction", "Simulator", "Simulation", "Hack and slash/Beat 'em up", "Massively Multiplayer", "Erotic", "Open world", "Deckbuilder", "4X (explore, expand, exploit, and exterminate)", "Roguelike (something new)"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(genres(&words), ["Action", "RPG", "Sci-Fi", "Simulation", "Hack and Slash", "Open World", "Deckbuilder", "4X", "Roguelike"]);
    }

    #[test]
    fn the_word_table_is_sorted_by_key_for_the_binary_search() {
        assert!(GENRE_WORDS.windows(2).all(|w| w[0].0 < w[1].0), "unsorted or duplicate key");
        assert!(GENRE_WORDS.iter().all(|(k, _)| *k == key(k)), "every key is already a key");
    }

    #[test]
    fn modes_and_systems_use_the_same_words_as_steam() {
        assert_eq!(mode_features("Co-operative"), ["Co-op", "Multiplayer"]);
        assert_eq!(mode_features("Split screen"), ["Split Screen", "Local Multiplayer", "Multiplayer"]);
        assert_eq!(mode_features("Massively Multiplayer Online (MMO)"), ["MMO", "Online Multiplayer", "Multiplayer"]);
        assert!(mode_features("Something new").is_empty());
        assert_eq!(os_platform_keys(&["windows".into(), "osx".into(), "linux".into(), "amiga".into()]), ["windows", "mac", "linux"]);
        let order = crate::store_details::feature_order();
        for mode in ["Single player", "Multiplayer", "Co-operative", "Split screen", "MMO", "Battle Royale"] {
            assert!(mode_features(mode).iter().all(|f| order.contains(f)), "{mode} uses a label the filter knows");
        }
    }
}
