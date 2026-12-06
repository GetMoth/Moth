//! Heroic's own library caches as a fallback source for GOG and Epic: when a store has no sign-in in
//! Moth, the games Heroic already lists for it (and the play time Heroic recorded) fill the library. A
//! sign-in, once present, replaces these rows like any store answer. Only `store_cache/gog_library.json`,
//! `store_cache/legendary_library.json` and `store/timestamp.json` are opened; Heroic's token files
//! (`gog_store/auth.json`, `legendary/user.json`, `entitlements.json`, `config.json`, `Cookies`,
//! `Local Storage`) never are. See src-tauri/README.md "Heroic as a fallback library".

use std::collections::HashMap;

use moth_core::installed::heroic;
use moth_core::installed::launchers::Launcher;
use moth_core::installed::locations::PathEnv;

use crate::launcher_places::{places, LauncherPrefs};
use crate::repo::OwnedGame;

#[derive(Clone, Default)]
pub struct HeroicLibrary {
    pub gog: HashMap<String, OwnedGame>,
    pub epic: HashMap<String, OwnedGame>,
}

impl HeroicLibrary {
    pub fn is_empty(&self) -> bool {
        self.gog.is_empty() && self.epic.is_empty()
    }
}

fn read_text(path: &std::path::Path) -> Option<String> {
    crate::bounded::read_file_text(path, crate::bounded::LAUNCHER_FILE).ok()
}

/// Every Heroic place that is switched on, merged: the first place to list a game names it, the larger play time wins.
pub fn read(paths: &PathEnv, prefs: &LauncherPrefs) -> HeroicLibrary {
    let mut out = HeroicLibrary::default();
    if !prefs.heroic.enabled {
        return out;
    }
    for place in places(paths, &prefs.heroic, Launcher::Heroic) {
        let minutes = read_text(&place.join("store").join("timestamp.json")).map(|t| heroic::play_minutes(&t)).unwrap_or_default();
        let files: [(&str, &'static str, &str, &mut HashMap<String, OwnedGame>); 2] =
            [("gog_library.json", "gog", "gog", &mut out.gog), ("legendary_library.json", "legendary", "epic", &mut out.epic)];
        for (file, runner, prefix, target) in files {
            let Some(text) = read_text(&place.join("store_cache").join(file)) else { continue };
            for g in heroic::owned_library(runner, &text) {
                let played = i64::try_from(minutes.get(&g.app_name).copied().unwrap_or(0)).unwrap_or(0);
                let row = target.entry(format!("{prefix}:{}", g.app_name)).or_insert(OwnedGame { name: g.title.clone(), playtime_minutes: 0, installed: None });
                row.playtime_minutes = row.playtime_minutes.max(played);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::launch::Os;

    #[test]
    fn heroics_cached_libraries_and_play_time_become_rows_and_token_files_are_never_needed() {
        let home = std::env::temp_dir().join(format!("moth-heroic-{}", uuid::Uuid::new_v4()));
        let root = home.join(".config/heroic");
        std::fs::create_dir_all(root.join("store_cache")).unwrap();
        std::fs::create_dir_all(root.join("store")).unwrap();
        std::fs::write(root.join("store_cache/gog_library.json"), r#"{"games":[{"app_name":"11","title":"Witcher"}]}"#).unwrap();
        std::fs::write(root.join("store_cache/legendary_library.json"), r#"{"library":[{"app_name":"zz","title":"Fortnite"}]}"#).unwrap();
        std::fs::write(root.join("store/timestamp.json"), r#"{"11":{"totalPlayed":90}}"#).unwrap();
        let paths = PathEnv { os: Os::Linux, home: Some(home.to_string_lossy().into_owned()), vars: Default::default() };
        let lib = read(&paths, &LauncherPrefs::default());
        assert_eq!((lib.gog["gog:11"].name.as_str(), lib.gog["gog:11"].playtime_minutes), ("Witcher", 90));
        assert_eq!((lib.epic["epic:zz"].name.as_str(), lib.epic["epic:zz"].playtime_minutes), ("Fortnite", 0));
        let mut off = LauncherPrefs::default();
        off.heroic.enabled = false;
        assert!(read(&paths, &off).is_empty());
        std::fs::remove_dir_all(&home).ok();
    }
}
