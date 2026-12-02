//! Libraries from other trackers and Linux launchers, read into the same import rows as a CSV or a
//! Playnite export. Pure: the file's text in, rows out; src-tauri finds and reads the files. The
//! formats, where they were checked and how sure that is: `README.md` next to this file.

pub mod bottles;
pub mod faugus;
pub mod infinite_backlog;
pub mod rawg;
pub mod yaml;

use serde_json::Value;

use crate::data_io::MAX_NAME_CHARS;
use crate::json_read::clean_text;

/// Games read from one file; a library past this is refused rather than half imported.
pub const MAX_GAMES: usize = crate::playnite::MAX_GAMES;

/// Hours from a count of seconds, kept only when it is a plausible total.
pub fn hours_from_seconds(seconds: f64) -> Option<f64> {
    let hours = seconds / 3600.0;
    (hours.is_finite() && hours > 0.0 && hours <= 100_000.0).then_some(hours)
}

/// A game's name from the first of `fields` that holds text.
pub(crate) fn name_of(game: &Value, fields: &[&str]) -> Option<String> {
    fields.iter().find_map(|f| clean_text(game.get(*f), MAX_NAME_CHARS))
}

/// Store launchers people install inside a Wine prefix next to their games, by name (`name_key`).
const LAUNCHER_NAMES: [&str; 21] = [
    "battlenet",
    "battlenetlauncher",
    "blizzardbattlenet",
    "eaapp",
    "eadesktop",
    "origin",
    "epicgames",
    "epicgameslauncher",
    "epicgamesstore",
    "goggalaxy",
    "ubisoftconnect",
    "uplay",
    "rockstarlauncher",
    "rockstargameslauncher",
    "amazongames",
    "wargaminggamecenter",
    "steam",
    "itch",
    "itchio",
    "eaapplauncher",
    "launcher",
];

/// The same launchers by their program's name without `.exe` (`name_key`).
const LAUNCHER_PROGRAMS: [&str; 13] = ["battlenet", "battlenetlauncher", "ealauncher", "eadesktop", "origin", "epicgameslauncher", "galaxyclient", "ubisoftconnect", "upc", "uplay", "amazongames", "wgc", "steam"];

/// Installers, uninstallers and helpers Bottles and Faugus list next to games (`name_key` parts).
const HELPER_PARTS: [&str; 8] = ["unins", "setup", "installer", "redist", "crashhandler", "crashreport", "uninstall", "dxwebsetup"];

/// A store launcher, installer or helper program rather than a game, from its name and its
/// program file's name (either may be empty).
pub fn is_launcher(name: &str, program: &str) -> bool {
    let name = crate::data_io::name_key(name);
    let stem = program.rsplit(['/', '\\']).next().unwrap_or("");
    let stem = crate::data_io::name_key(stem.strip_suffix(".exe").or_else(|| stem.strip_suffix(".EXE")).unwrap_or(stem));
    LAUNCHER_NAMES.contains(&name.as_str()) || LAUNCHER_PROGRAMS.contains(&stem.as_str()) || HELPER_PARTS.iter().any(|h| name.starts_with(h) || stem.starts_with(h) || stem.contains(h))
}

/// JSON text with a byte-order mark allowed.
pub(crate) fn json(text: &str) -> Option<Value> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchers_and_installers_are_told_from_games() {
        let launchers = [("Battle.net", ""), ("Anything", "Battle.net.exe"), ("EA app", "EADesktop.exe"), ("My Galaxy", "GalaxyClient.exe"), ("unins000", ""), ("Hades", r"C:\Games\Hades\unins000.exe"), ("Setup", "setup.exe")];
        for (name, program) in launchers {
            assert!(is_launcher(name, program), "{name} {program}");
        }
        for (name, program) in [("Hades", "Hades.exe"), ("Diablo IV", "Diablo IV Launcher.exe"), ("Steamworld Dig", "SteamWorldDig.exe"), ("Galaxy on Fire", "")] {
            assert!(!is_launcher(name, program), "{name} {program}");
        }
    }
}
