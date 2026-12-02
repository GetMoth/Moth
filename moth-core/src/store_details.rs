//! What a store says a game supports (Phase 12h): the Library's Platform and Features filters.
//! Steam's appdetails answer carries `categories` (numbered: 2 is Single-player, 38 Online Co-op...)
//! and `platforms` (`{windows, mac, linux}`); the sync keeps the raw numbers and names, and this
//! module turns them into the few words the filter shows. Many Steam categories fold into one
//! feature, and one category can count for several ("Online Co-op" is Co-op, Online Multiplayer and
//! Multiplayer). Numbers Moth doesn't know are ignored, so a new Steam category never shows up raw.

/// Each feature and the Steam category numbers that count for it, in the filter's order: alphabetical,
/// VR last. Battle Royale has no Steam category; only the GamesDB's game modes give it.
const FEATURES: [(&str, &[u32]); 18] = [
    ("Achievements", &[22]),
    ("Battle Royale", &[]),
    ("Cloud Saves", &[23]),
    ("Co-op", &[9, 38, 39, 48]),
    ("Competitive", &[36, 37, 47, 49]),
    ("Controller Support", &[18, 28]),
    ("Cross Platform", &[27]),
    ("Family Sharing", &[62]),
    ("In-App Purchases", &[35]),
    ("Local Multiplayer", &[24, 37, 39, 47, 48]),
    ("MMO", &[20]),
    ("Mod Support", &[30]),
    ("Multiplayer", &[1, 9, 20, 24, 27, 36, 37, 38, 39, 44, 47, 48, 49]),
    ("Online Multiplayer", &[20, 27, 36, 38]),
    ("Remote Play Together", &[44]),
    ("Single Player", &[2]),
    ("Split Screen", &[24, 37, 39]),
    ("VR", &[31, 53, 54]),
];

/// Platform keys as Steam names them, with their labels, in the filter's order.
const PLATFORMS: [(&str, &str); 3] = [("windows", "Windows"), ("mac", "Mac"), ("linux", "Linux")];

/// The features a game's store categories add up to, in the filter's order.
pub fn features(categories: &[u32]) -> Vec<String> {
    with_modes(categories, &[])
}

/// The features from Steam's categories and the GamesDB's game modes together, in the filter's order.
pub fn with_modes(categories: &[u32], modes: &[String]) -> Vec<String> {
    let from_modes: Vec<&str> = modes.iter().flat_map(|m| crate::game_tags::mode_features(m).iter().copied()).collect();
    FEATURES.iter().filter(|(label, ids)| ids.iter().any(|id| categories.contains(id)) || from_modes.contains(label)).map(|(label, _)| label.to_string()).collect()
}

/// Every feature label in the filter's order.
pub fn feature_order() -> Vec<&'static str> {
    FEATURES.iter().map(|(label, _)| *label).collect()
}

/// The platform labels for Steam's platform keys, in the filter's order; unknown keys are dropped.
pub fn platforms(keys: &[String]) -> Vec<String> {
    PLATFORMS.iter().filter(|(key, _)| keys.iter().any(|k| k.eq_ignore_ascii_case(key))).map(|(_, label)| label.to_string()).collect()
}

/// Every platform label in the filter's order.
pub fn platform_order() -> Vec<&'static str> {
    PLATFORMS.iter().map(|(_, label)| *label).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_fold_into_features_and_one_can_count_for_several() {
        assert_eq!(features(&[2, 38, 28, 22, 23]), ["Achievements", "Cloud Saves", "Co-op", "Controller Support", "Multiplayer", "Online Multiplayer", "Single Player"]);
        assert_eq!(features(&[39]), ["Co-op", "Local Multiplayer", "Multiplayer", "Split Screen"]);
        assert_eq!(features(&[53]), ["VR"]);
        assert!(features(&[29, 9999]).is_empty(), "trading cards and unknown numbers are not features");
    }

    #[test]
    fn game_modes_add_to_the_categories_without_doubling() {
        let modes = ["Single player".to_string(), "Battle Royale".to_string()];
        assert_eq!(with_modes(&[2, 22], &modes), ["Achievements", "Battle Royale", "Multiplayer", "Online Multiplayer", "Single Player"]);
    }

    #[test]
    fn a_game_with_no_steam_answer_gets_its_features_from_the_gamesdb_modes_alone() {
        let modes = ["Single player".to_string(), "Co-operative".to_string(), "Split screen".to_string()];
        assert_eq!(with_modes(&[], &modes), ["Co-op", "Local Multiplayer", "Multiplayer", "Single Player", "Split Screen"]);
        assert!(with_modes(&[], &[]).is_empty());
    }

    #[test]
    fn the_feature_order_is_alphabetical_with_vr_last() {
        let order = feature_order();
        let mut sorted = order[..order.len() - 1].to_vec();
        sorted.sort_by_key(|l| l.to_lowercase());
        assert_eq!(&order[..order.len() - 1], sorted.as_slice());
        assert_eq!(order.last(), Some(&"VR"));
    }

    #[test]
    fn platforms_keep_the_filter_order_and_drop_unknown_keys() {
        let keys = ["linux".to_string(), "windows".to_string(), "dreamcast".to_string()];
        assert_eq!(platforms(&keys), ["Windows", "Linux"]);
        assert_eq!(platform_order(), ["Windows", "Mac", "Linux"]);
    }
}
