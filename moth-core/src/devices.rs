use std::collections::BTreeMap;

pub const PC: &str = "PC";
/// The device name a phone's sessions carry (the Android usage import writes it).
pub const PHONE: &str = "Phone";

/// Whether a session's device is the phone. Phone play is the one play a store's lifetime hours cannot hold.
pub fn is_phone(device: Option<&str>) -> bool {
    device == Some(PHONE)
}

/// Whether a session is phone play a store total cannot hold: on the phone, and not hours placed to cover a store's count.
pub fn is_phone_play(device: Option<&str>, placed: bool) -> bool {
    is_phone(device) && !placed
}

/// Where a store's play usually happens, for hours recorded before Moth was
/// watching (v20 `DEFDEV`).
pub fn store_default_device(store: &str) -> &'static str {
    match store {
        "Xbox" => "Xbox Series X",
        "PlayStation" => "PS5",
        "Nintendo" => "Switch",
        "Google Play" => "Phone",
        _ => PC,
    }
}

/// A PlayStation console by its device name ("PS5", "PS4", "PS5 Pro"): they share the PlayStation logo.
pub(crate) fn is_playstation(device: &str) -> bool {
    device.strip_prefix("PS").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Phosphor icon name (without `ph-`) for a device.
pub fn device_icon(device: &str) -> &'static str {
    match device {
        "Phone" => "device-mobile",
        "Steam Deck" | "Switch" => "game-controller",
        "Xbox Series X" => "television-simple",
        d if is_playstation(d) => "television-simple",
        d if crate::cloud::is_cloud_device(d) => "cloud",
        _ => "desktop",
    }
}

/// The bundled logo for a device's platform, by key; `generic` for anything without one.
pub fn device_logo(device: &str) -> &'static str {
    match device {
        PC => "pc",
        "Steam Deck" => "steam_deck",
        "Phone" => "android",
        "Switch" => "switch",
        "Xbox Series X" => "xbox",
        d if is_playstation(d) => "playstation",
        _ => "generic",
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DeviceShare {
    pub device: String,
    pub hours: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DeviceSplit {
    pub devices: Vec<DeviceShare>,
    /// Lifetime hours Moth didn't record, credited to the store's usual device.
    pub before_moth_hours: f64,
    pub before_moth_device: String,
}

/// v20 §10.7: recorded hours by device, plus the game's hours from before
/// Moth (total minus recorded) on the main store's usual device, so the
/// split always adds up to the game's total.
pub fn device_split(recorded: &BTreeMap<String, f64>, game_total_hours: f64, main_store: &str) -> DeviceSplit {
    let mut by: BTreeMap<String, f64> = recorded.clone();
    let recorded_total: f64 = recorded.values().sum();
    let before = f64::max(0.0, game_total_hours - recorded_total);
    let device = store_default_device(main_store);
    if before > 0.05 {
        *by.entry(device.to_string()).or_insert(0.0) += before;
    }
    let mut devices: Vec<DeviceShare> = by.into_iter().map(|(device, hours)| DeviceShare { device, hours }).collect();
    devices.sort_by(|a, b| b.hours.total_cmp(&a.hours));
    DeviceSplit { devices, before_moth_hours: if before > 0.05 { before } else { 0.0 }, before_moth_device: device.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_before_moth_go_to_the_stores_usual_device() {
        let rec = BTreeMap::from([("Steam Deck".to_string(), 4.0)]);
        let s = device_split(&rec, 10.0, "Steam");
        assert_eq!(s.devices, vec![DeviceShare { device: "PC".into(), hours: 6.0 }, DeviceShare { device: "Steam Deck".into(), hours: 4.0 }]);
        assert_eq!(s.before_moth_hours, 6.0);
        let total: f64 = s.devices.iter().map(|d| d.hours).sum();
        assert_eq!(total, 10.0);
    }

    #[test]
    fn every_playstation_console_gets_the_playstation_logo_and_the_console_icon() {
        for d in ["PS5", "PS4", "PS5 Pro", "PS3"] {
            assert_eq!((device_logo(d), device_icon(d)), ("playstation", "television-simple"), "{d}");
        }
        assert_eq!(device_logo("PSP"), "generic");
        assert_eq!(device_logo("Xbox Series X"), "xbox");
    }

    #[test]
    fn console_stores_map_to_their_console() {
        assert_eq!(device_split(&BTreeMap::new(), 3.0, "PlayStation").devices[0].device, "PS5");
        assert_eq!(store_default_device("GOG"), "PC");
    }
}
