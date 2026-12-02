//! What the machine says about itself that decides how Moth presents: a Steam Deck, Steam's
//! game-mode session, and whether the battery is the power source. Read-only and never fails;
//! a missing file or variable is just "no". Rationale in app/README.md, "Controller input (13d)".

use std::fs;
use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PlatformHints {
    /// A Steam Deck: `SteamDeck=1`, or the board vendor is Valve.
    pub deck: bool,
    /// Running inside Steam's game-mode session (`SteamGamepadUI=1`).
    pub game_mode: bool,
    /// `Some(true)` on battery, `Some(false)` on mains, `None` with no battery or no answer.
    pub on_battery: Option<bool>,
    /// A phone build (Android): the phone companion layout trims what only a computer can use.
    pub phone: bool,
}

fn flag(env: &dyn Fn(&str) -> Option<String>, name: &str) -> bool {
    env(name).is_some_and(|v| v.trim() == "1")
}

fn read(root: &Path, rel: &str) -> Option<String> {
    fs::read_to_string(root.join(rel)).ok().map(|s| s.trim().to_string())
}

fn board_is_valve(root: &Path) -> bool {
    read(root, "sys/class/dmi/id/board_vendor").is_some_and(|v| v.eq_ignore_ascii_case("valve"))
}

fn on_battery(root: &Path) -> Option<bool> {
    let dir = fs::read_dir(root.join("sys/class/power_supply")).ok()?;
    let mut seen = false;
    let mut discharging = false;
    for entry in dir.flatten() {
        let p = entry.path();
        let kind = fs::read_to_string(p.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        seen = true;
        if fs::read_to_string(p.join("status")).is_ok_and(|s| s.trim() == "Discharging") {
            discharging = true;
        }
    }
    seen.then_some(discharging)
}

/// `root` is `/` outside tests; `env` is the process environment outside tests.
pub fn hints(env: &dyn Fn(&str) -> Option<String>, root: &Path) -> PlatformHints {
    PlatformHints {
        deck: flag(env, "SteamDeck") || board_is_valve(root),
        game_mode: flag(env, "SteamGamepadUI"),
        on_battery: on_battery(root),
        phone: cfg!(any(target_os = "android", target_os = "ios")),
    }
}

#[tauri::command(async)]
pub fn get_platform_hints() -> PlatformHints {
    hints(&|k| std::env::var(k).ok(), Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| map.get(k).cloned()
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("moth-hints-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn an_empty_machine_is_not_a_deck() {
        let root = scratch("empty");
        assert_eq!(hints(&env(&[]), &root), PlatformHints { deck: false, game_mode: false, on_battery: None, phone: false });
    }

    #[test]
    fn the_steam_variables_are_read() {
        let root = scratch("env");
        let h = hints(&env(&[("SteamDeck", "1"), ("SteamGamepadUI", "1")]), &root);
        assert!(h.deck && h.game_mode);
        let h = hints(&env(&[("SteamDeck", "0"), ("SteamGamepadUI", "")]), &root);
        assert!(!h.deck && !h.game_mode);
    }

    #[test]
    fn a_valve_board_is_a_deck_without_the_variable() {
        let root = scratch("dmi");
        write(&root, "sys/class/dmi/id/board_vendor", "Valve\n");
        assert!(hints(&env(&[]), &root).deck);
        write(&root, "sys/class/dmi/id/board_vendor", "ASUSTeK\n");
        assert!(!hints(&env(&[]), &root).deck);
    }

    #[test]
    fn the_battery_decides_on_battery() {
        let root = scratch("bat");
        write(&root, "sys/class/power_supply/AC/type", "Mains\n");
        assert_eq!(hints(&env(&[]), &root).on_battery, None);
        write(&root, "sys/class/power_supply/BAT1/type", "Battery\n");
        write(&root, "sys/class/power_supply/BAT1/status", "Discharging\n");
        assert_eq!(hints(&env(&[]), &root).on_battery, Some(true));
        write(&root, "sys/class/power_supply/BAT1/status", "Charging\n");
        assert_eq!(hints(&env(&[]), &root).on_battery, Some(false));
        write(&root, "sys/class/power_supply/BAT1/status", "Full\n");
        assert_eq!(hints(&env(&[]), &root).on_battery, Some(false));
    }
}
