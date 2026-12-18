//! Where each launcher keeps its install records on each OS. Pure: the caller passes the home
//! folder and the environment variables it has, so every OS is testable on any machine. A location
//! that does not exist is the scanner's business; this only says where to look.

use std::collections::BTreeMap;

use crate::launch::Os;

#[derive(Debug, Clone)]
pub struct PathEnv {
    pub os: Os,
    pub home: Option<String>,
    /// The environment variables that matter: `APPDATA`, `PROGRAMDATA`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`.
    pub vars: BTreeMap<String, String>,
}

impl PathEnv {
    pub const VARS: [&'static str; 4] = ["APPDATA", "PROGRAMDATA", "XDG_DATA_HOME", "XDG_CONFIG_HOME"];

    fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }

    fn sep(&self) -> char {
        if self.os == Os::Windows { '\\' } else { '/' }
    }

    fn join(&self, base: &str, rest: &str) -> String {
        let sep = self.sep();
        let rest: String = rest.split('/').collect::<Vec<_>>().join(&sep.to_string());
        format!("{}{sep}{rest}", base.trim_end_matches(['/', '\\']))
    }

    fn under_home(&self, rest: &str) -> Option<String> {
        self.home.as_deref().filter(|h| !h.is_empty()).map(|h| self.join(h, rest))
    }

    fn windows_data(&self, var: &str, fallback: &str, rest: &str) -> String {
        self.join(self.var(var).unwrap_or(fallback), rest)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Locations {
    /// Folders holding `steamapps/` (libraries are read from each root's `libraryfolders.vdf`).
    pub steam_roots: Vec<String>,
    /// Folders of Epic's `*.item` manifests.
    pub epic_manifests: Vec<String>,
    /// Epic's native Linux launcher: its `installations.jsonl` files (a file, not a folder).
    pub epic_native: Vec<String>,
    /// GOG Galaxy's `galaxy-2.0.db` (Windows only; Galaxy has no Linux client).
    pub galaxy_dbs: Vec<String>,
    /// Heroic config folders (Epic and GOG games installed through Heroic).
    pub heroic: Vec<String>,
    pub lutris_dbs: Vec<String>,
    /// itch app folders; `db/butler.db` inside is the install database.
    pub itch: Vec<String>,
    /// Folders whose children are Xbox / Microsoft Store game folders.
    pub xbox: Vec<String>,
    /// Folders whose children are GOG game folders (macOS Galaxy keeps no registry).
    pub gog_folders: Vec<String>,
    /// Bottles' data folders (`library.yml`, `bottles/`).
    pub bottles: Vec<String>,
    /// Faugus Launcher's `games.json` files.
    pub faugus: Vec<String>,
    /// RetroArch playlist directories (`.lpl` files).
    pub retroarch_playlists: Vec<String>,
    /// EmuDeck default ROM roots.
    pub emudeck_roms: Vec<String>,
    /// EmuDeck settings files (`settings.sh` on Linux/Steam Deck, `settings.ps1` on Windows).
    pub emudeck_settings: Vec<String>,
    /// ES-DE default ROM roots.
    pub es_de_roms: Vec<String>,
    /// ES-DE `es_settings.xml` files.
    pub es_de_settings: Vec<String>,
}

fn some(items: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    items.into_iter().flatten().collect()
}

fn linux(env: &PathEnv) -> Locations {
    let data = |rest: &str| env.var("XDG_DATA_HOME").map(|d| env.join(d, rest));
    let config = |rest: &str| env.var("XDG_CONFIG_HOME").map(|d| env.join(d, rest));
    Locations {
        steam_roots: some([
            env.under_home(".steam/steam"),
            env.under_home(".local/share/Steam"),
            data("Steam"),
            env.under_home(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            env.under_home("snap/steam/common/.local/share/Steam"),
        ]),
        epic_native: some([env.under_home(".local/share/com.epicgames.eglv2/installations.jsonl"), data("com.epicgames.eglv2/installations.jsonl")]),
        heroic: some([env.under_home(".config/heroic"), config("heroic"), env.under_home(".var/app/com.heroicgameslauncher.hgl/config/heroic")]),
        lutris_dbs: some([env.under_home(".local/share/lutris/pga.db"), data("lutris/pga.db"), env.under_home(".var/app/net.lutris.Lutris/data/lutris/pga.db")]),
        itch: some([env.under_home(".config/itch"), config("itch"), env.under_home(".var/app/io.itch.itch/config/itch")]),
        bottles: some([env.under_home(".local/share/bottles"), data("bottles"), env.under_home(".var/app/com.usebottles.bottles/data/bottles")]),
        faugus: some([
            env.under_home(".local/share/faugus-launcher/games.json"),
            data("faugus-launcher/games.json"),
            env.under_home(".var/app/io.github.Faugus.faugus-launcher/data/faugus-launcher/games.json"),
            env.under_home(".config/faugus-launcher/games.json"),
            config("faugus-launcher/games.json"),
            env.under_home(".var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher/games.json"),
        ]),
        retroarch_playlists: some([
            env.under_home(".config/retroarch/playlists"),
            config("retroarch/playlists"),
            env.under_home(".var/app/org.libretro.RetroArch/config/retroarch/playlists"),
            env.under_home(".local/share/Steam/steamapps/common/RetroArch/playlists"),
            env.under_home(".steam/steam/steamapps/common/RetroArch/playlists"),
            data("Steam/steamapps/common/RetroArch/playlists"),
            env.under_home(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common/RetroArch/playlists"),
        ]),
        emudeck_roms: some([env.under_home("Emulation/roms"), env.home.as_deref().filter(|h| !h.is_empty()).map(|_| "/run/media/mmcblk0p1/Emulation/roms".into())]),
        emudeck_settings: some([
            env.under_home("emudeck/settings.sh"),
            env.under_home(".config/EmuDeck/settings.sh"),
            config("EmuDeck/settings.sh"),
            env.under_home(".var/app/com.emudeck.EmuDeck/config/EmuDeck/settings.sh"),
        ]),
        es_de_roms: some([env.under_home("ROMs")]),
        es_de_settings: some([
            env.under_home("ES-DE/settings/es_settings.xml"),
            env.under_home(".emulationstation/es_settings.xml"),
            env.under_home(".var/app/org.es_de.frontend/config/ES-DE/settings/es_settings.xml"),
            env.under_home(".var/app/org.es_de.frontend/data/ES-DE/settings/es_settings.xml"),
            config("ES-DE/settings/es_settings.xml"),
        ]),
        ..Locations::default()
    }
}

fn windows(env: &PathEnv) -> Locations {
    let roaming = |rest: &str| Some(env.windows_data("APPDATA", &env.home.as_deref().map_or_else(|| r"C:\Users\Default\AppData\Roaming".to_string(), |h| env.join(h, "AppData/Roaming")), rest));
    Locations {
        steam_roots: vec![r"C:\Program Files (x86)\Steam".into(), r"C:\Program Files\Steam".into()],
        epic_manifests: vec![env.windows_data("PROGRAMDATA", r"C:\ProgramData", "Epic/EpicGamesLauncher/Data/Manifests")],
        galaxy_dbs: vec![env.windows_data("PROGRAMDATA", r"C:\ProgramData", "GOG.com/Galaxy/storage/galaxy-2.0.db")],
        heroic: some([roaming("heroic")]),
        itch: some([roaming("itch")]),
        xbox: vec![r"C:\XboxGames".into()],
        retroarch_playlists: some([
            roaming("RetroArch/playlists"),
            Some(r"C:\RetroArch-Win64\playlists".into()),
            Some(r"C:\RetroArch\playlists".into()),
            Some(r"C:\Program Files (x86)\Steam\steamapps\common\RetroArch\playlists".into()),
            Some(r"C:\Program Files\Steam\steamapps\common\RetroArch\playlists".into()),
        ]),
        emudeck_roms: some([env.under_home("Emulation/roms")]),
        emudeck_settings: some([env.under_home("emudeck/settings.ps1"), roaming("EmuDeck/settings.ps1")]),
        es_de_roms: some([env.under_home("ROMs")]),
        es_de_settings: some([
            env.under_home("ES-DE/settings/es_settings.xml"),
            roaming("ES-DE/settings/es_settings.xml"),
            env.under_home(".emulationstation/es_settings.xml"),
        ]),
        ..Locations::default()
    }
}

fn mac(env: &PathEnv) -> Locations {
    let support = |rest: &str| env.under_home(&format!("Library/Application Support/{rest}"));
    Locations {
        steam_roots: some([support("Steam")]),
        epic_manifests: vec!["/Users/Shared/Epic/EpicGamesLauncher/Data/Manifests".into(), "/Users/Shared/Epic Games/Launcher/Data/Manifests".into()]
            .into_iter()
            .chain(support("Epic/EpicGamesLauncher/Data/Manifests"))
            .collect(),
        heroic: some([support("heroic")]),
        itch: some([support("itch")]),
        gog_folders: vec!["/Users/Shared/GOG.com/Galaxy/Applications".into()],
        retroarch_playlists: some([support("RetroArch/playlists")]),
        es_de_roms: some([env.under_home("ROMs")]),
        es_de_settings: some([
            env.under_home("ES-DE/settings/es_settings.xml"),
            env.under_home(".emulationstation/es_settings.xml"),
        ]),
        ..Locations::default()
    }
}

pub fn locations(env: &PathEnv) -> Locations {
    match env.os {
        Os::Linux => linux(env),
        Os::Windows => windows(env),
        Os::Mac => mac(env),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(os: Os, home: Option<&str>, vars: &[(&str, &str)]) -> PathEnv {
        PathEnv { os, home: home.map(String::from), vars: vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }

    #[test]
    fn linux_looks_where_steam_heroic_lutris_and_itch_live_including_flatpak_and_snap() {
        let l = locations(&env(Os::Linux, Some("/home/mira"), &[]));
        assert_eq!(
            l.steam_roots,
            [
                "/home/mira/.steam/steam",
                "/home/mira/.local/share/Steam",
                "/home/mira/.var/app/com.valvesoftware.Steam/.local/share/Steam",
                "/home/mira/snap/steam/common/.local/share/Steam",
            ]
        );
        assert_eq!(l.heroic, ["/home/mira/.config/heroic", "/home/mira/.var/app/com.heroicgameslauncher.hgl/config/heroic"]);
        assert_eq!(l.lutris_dbs, ["/home/mira/.local/share/lutris/pga.db", "/home/mira/.var/app/net.lutris.Lutris/data/lutris/pga.db"]);
        assert_eq!(l.itch, ["/home/mira/.config/itch", "/home/mira/.var/app/io.itch.itch/config/itch"]);
        assert_eq!(l.epic_native, ["/home/mira/.local/share/com.epicgames.eglv2/installations.jsonl"]);
        assert!(l.epic_manifests.is_empty() && l.xbox.is_empty());
        assert_eq!(l.bottles, ["/home/mira/.local/share/bottles", "/home/mira/.var/app/com.usebottles.bottles/data/bottles"]);
        assert_eq!(
            l.faugus,
            [
                "/home/mira/.local/share/faugus-launcher/games.json",
                "/home/mira/.var/app/io.github.Faugus.faugus-launcher/data/faugus-launcher/games.json",
                "/home/mira/.config/faugus-launcher/games.json",
                "/home/mira/.var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher/games.json",
            ]
        );
        assert!(l.retroarch_playlists.contains(&"/home/mira/.config/retroarch/playlists".to_string()));
        assert!(l.retroarch_playlists.contains(&"/home/mira/.var/app/org.libretro.RetroArch/config/retroarch/playlists".to_string()));
        assert!(l.retroarch_playlists.contains(&"/home/mira/.local/share/Steam/steamapps/common/RetroArch/playlists".to_string()));
        assert_eq!(l.emudeck_roms, ["/home/mira/Emulation/roms", "/run/media/mmcblk0p1/Emulation/roms"]);
        assert!(l.emudeck_settings.contains(&"/home/mira/emudeck/settings.sh".to_string()));
        assert!(l.emudeck_settings.contains(&"/home/mira/.config/EmuDeck/settings.sh".to_string()));
        assert_eq!(l.es_de_roms, ["/home/mira/ROMs"]);
        assert!(l.es_de_settings.contains(&"/home/mira/ES-DE/settings/es_settings.xml".to_string()));
        assert!(l.es_de_settings.contains(&"/home/mira/.var/app/org.es_de.frontend/config/ES-DE/settings/es_settings.xml".to_string()));
    }

    #[test]
    fn linux_honours_the_xdg_folders_and_survives_having_no_home() {
        let l = locations(&env(Os::Linux, Some("/home/mira"), &[("XDG_DATA_HOME", "/data/xdg"), ("XDG_CONFIG_HOME", "/data/cfg/")]));
        assert!(l.steam_roots.contains(&"/data/xdg/Steam".to_string()) && l.heroic.contains(&"/data/cfg/heroic".to_string()));
        assert!(l.lutris_dbs.contains(&"/data/xdg/lutris/pga.db".to_string()));
        assert!(l.epic_native.contains(&"/data/xdg/com.epicgames.eglv2/installations.jsonl".to_string()));
        let none = locations(&env(Os::Linux, None, &[]));
        assert_eq!(none, Locations::default());
        assert_eq!(locations(&env(Os::Linux, Some(""), &[])), Locations::default());
    }

    #[test]
    fn windows_uses_program_data_app_data_and_the_xbox_games_folder() {
        let l = locations(&env(Os::Windows, Some(r"C:\Users\Mira"), &[("APPDATA", r"C:\Users\Mira\AppData\Roaming"), ("PROGRAMDATA", r"D:\ProgramData")]));
        assert_eq!(l.epic_manifests, [r"D:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests"]);
        assert_eq!(l.itch, [r"C:\Users\Mira\AppData\Roaming\itch"]);
        assert_eq!(l.heroic, [r"C:\Users\Mira\AppData\Roaming\heroic"]);
        assert_eq!(l.xbox, [r"C:\XboxGames"]);
        assert!(l.steam_roots.iter().all(|r| r.starts_with(r"C:\Program Files")));
    }

    #[test]
    fn windows_falls_back_without_environment_variables() {
        let l = locations(&env(Os::Windows, Some(r"C:\Users\Mira"), &[]));
        assert_eq!(l.epic_manifests, [r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests"]);
        assert_eq!(l.itch, [r"C:\Users\Mira\AppData\Roaming\itch"]);
    }

    #[test]
    fn only_linux_has_a_native_epic_launcher_record() {
        assert!(locations(&env(Os::Windows, Some(r"C:\Users\Mira"), &[])).epic_native.is_empty());
        assert!(locations(&env(Os::Mac, Some("/Users/mira"), &[])).epic_native.is_empty());
    }

    #[test]
    fn mac_uses_application_support_and_the_shared_folders() {
        let l = locations(&env(Os::Mac, Some("/Users/mira"), &[]));
        assert_eq!(l.steam_roots, ["/Users/mira/Library/Application Support/Steam"]);
        assert_eq!(l.itch, ["/Users/mira/Library/Application Support/itch"]);
        assert!(l.epic_manifests.contains(&"/Users/Shared/Epic/EpicGamesLauncher/Data/Manifests".to_string()));
        assert_eq!(l.gog_folders, ["/Users/Shared/GOG.com/Galaxy/Applications"]);
    }
}
