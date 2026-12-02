use serde::{Deserialize, Serialize};

use super::exchange::Role;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "PairingDeviceKind"))]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Pc,
    Phone,
    Deck,
    Tv,
}

impl DeviceKind {
    /// The word after the profile name: "Mira's phone".
    pub fn noun(self) -> &'static str {
        match self {
            Self::Pc => "PC",
            Self::Phone => "phone",
            Self::Deck => "Steam Deck",
            Self::Tv => "TV",
        }
    }

    /// The platform line under a name in the connecting frame.
    pub fn platform(self, os: &str) -> String {
        match self {
            Self::Pc => os.to_string(),
            Self::Phone => "Android".into(),
            Self::Deck => "Steam Deck".into(),
            Self::Tv => "Android TV".into(),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Pc => "desktop",
            Self::Phone => "device-mobile",
            Self::Deck => "game-controller",
            Self::Tv => "television-simple",
        }
    }
}

/// "Mira's PC"; the handheld is "Steam Deck" on its own. Duplicates among `taken` get a number ("Mira's PC 2").
pub fn device_name(profile: &str, kind: DeviceKind, taken: &[String]) -> String {
    let profile = profile.trim();
    let base = if kind == DeviceKind::Deck {
        kind.noun().to_string()
    } else if profile.is_empty() {
        format!("My {}", kind.noun())
    } else if profile.ends_with('s') || profile.ends_with('S') {
        format!("{profile}' {}", kind.noun())
    } else {
        format!("{profile}'s {}", kind.noun())
    };
    numbered(&base, taken)
}

/// `base`, or `base 2`, `base 3` ... the first that is not in `taken`.
pub fn numbered(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|candidate| !taken.iter().any(|t| t == candidate))
        .unwrap_or_else(|| base.to_string())
}

/// What each device holds, sent (sealed) before anything is shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub games: u32,
    pub sessions: u32,
    pub devices: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    pub mine: Counts,
    pub theirs: Counts,
    /// The device whose sync key the group keeps.
    pub key_giver: Role,
}

/// The device with more devices in its sync group gives the key, so the larger group is never orphaned; a tie goes to the
/// device that showed the code.
pub fn choose_giver(offerer: &Counts, joiner: &Counts) -> Role {
    if joiner.devices > offerer.devices {
        Role::Joiner
    } else {
        Role::Offerer
    }
}

pub fn merge_preview(mine: Counts, theirs: Counts, my_role: Role) -> MergePreview {
    let (offerer, joiner) = match my_role {
        Role::Offerer => (&mine, &theirs),
        Role::Joiner => (&theirs, &mine),
    };
    MergePreview { mine, theirs, key_giver: choose_giver(offerer, joiner) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(games: u32, devices: u32) -> Counts {
        Counts { games, sessions: games * 3, devices }
    }

    #[test]
    fn names_are_profile_plus_device_and_duplicates_are_numbered() {
        assert_eq!(device_name("Mira", DeviceKind::Pc, &[]), "Mira's PC");
        assert_eq!(device_name("Mira", DeviceKind::Phone, &[]), "Mira's phone");
        assert_eq!(device_name("Mira", DeviceKind::Deck, &[]), "Steam Deck");
        assert_eq!(device_name("Mira", DeviceKind::Pc, &["Mira's PC".into()]), "Mira's PC 2");
        assert_eq!(device_name("Mira", DeviceKind::Pc, &["Mira's PC".into(), "Mira's PC 2".into()]), "Mira's PC 3");
        assert_eq!(device_name("Chris", DeviceKind::Phone, &[]), "Chris' phone");
        assert_eq!(device_name("", DeviceKind::Phone, &[]), "My phone");
    }

    #[test]
    fn the_larger_group_gives_the_key_and_ties_go_to_the_offerer() {
        assert_eq!(choose_giver(&counts(5, 3), &counts(9, 1)), Role::Offerer);
        assert_eq!(choose_giver(&counts(5, 1), &counts(9, 3)), Role::Joiner);
        assert_eq!(choose_giver(&counts(5, 1), &counts(9, 1)), Role::Offerer);
    }

    #[test]
    fn the_preview_is_the_same_from_both_sides() {
        let a = merge_preview(counts(1250, 1), counts(311, 1), Role::Offerer);
        let b = merge_preview(counts(311, 1), counts(1250, 1), Role::Joiner);
        assert_eq!(a.key_giver, b.key_giver);
        assert_eq!(a.mine, b.theirs);
    }
}
