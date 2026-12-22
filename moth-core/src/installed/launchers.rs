//! "Launchers on this computer" in Settings → Stores (Phase 14a2). Heroic, Lutris, Bottles and
//! Faugus Launcher are local launchers, not stores: there is nothing to sign in to, so "connecting"
//! one means Moth finds it, says so, and uses its games. Pure: the caller says where each launcher
//! was found and how many games each place holds.

use serde::Serialize;

use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};

/// The local launchers Moth reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Launcher {
    Heroic,
    Lutris,
    Bottles,
    Faugus,
}

impl Launcher {
    pub const ALL: [Launcher; 4] = [Launcher::Heroic, Launcher::Lutris, Launcher::Bottles, Launcher::Faugus];

    pub fn id(self) -> &'static str {
        match self {
            Launcher::Heroic => "heroic",
            Launcher::Lutris => "lutris",
            Launcher::Bottles => "bottles",
            Launcher::Faugus => "faugus",
        }
    }

    pub fn from_id(id: &str) -> Option<Launcher> {
        Launcher::ALL.into_iter().find(|l| l.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Launcher::Heroic => "Heroic",
            Launcher::Lutris => "Lutris",
            Launcher::Bottles => "Bottles",
            Launcher::Faugus => "Faugus Launcher",
        }
    }

    fn markers(self) -> &'static [&'static str] {
        match self {
            Launcher::Heroic => &["legendaryConfig", "gog_store", "nile_config", "sideload_apps", "store_cache"],
            Launcher::Lutris => &["pga.db"],
            Launcher::Bottles => &["library.yml", "bottles"],
            Launcher::Faugus => &["games.json"],
        }
    }
}

/// A Flatpak install keeps its files under `~/.var/app/<id>/`.
pub fn is_flatpak(path: &str) -> bool {
    path.replace('\\', "/").contains("/.var/app/")
}

/// Whether a folder the person chose looks like this launcher's, from its children's names.
pub fn looks_like(launcher: Launcher, children: &[String]) -> bool {
    children.iter().any(|c| launcher.markers().iter().any(|m| c.eq_ignore_ascii_case(m)))
}

/// Why a chosen folder was refused, in one sentence.
pub fn not_its_folder(lang: Lang, launcher: Launcher) -> String {
    match launcher {
        Launcher::Heroic => tr(lang, "That isn't a Heroic folder: Heroic's folder holds legendaryConfig, gog_store or sideload_apps."),
        Launcher::Lutris => tr(lang, "That isn't a Lutris folder: Lutris's folder holds its pga.db."),
        Launcher::Bottles => tr(lang, "That isn't a Bottles folder: Bottles's folder holds library.yml or bottles."),
        Launcher::Faugus => tr(lang, "That isn't a Faugus Launcher folder: Faugus Launcher's folder holds games.json."),
    }
}

/// One place a launcher's records were read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub games: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherIn {
    pub launcher: Launcher,
    /// Every place found, the person's chosen folder included.
    pub places: Vec<Place>,
    pub enabled: bool,
    /// The folder the person chose, if any.
    pub chosen: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LauncherRow {
    pub id: String,
    pub name: String,
    /// "Found · 23 games", "Found (Flatpak) · 23 games", "Found in 2 places · 30 games", "Not found".
    pub status: String,
    pub found: bool,
    /// "Use Heroic's games".
    pub use_label: String,
    pub on: bool,
    pub choose_label: String,
    /// The folder the person chose, shown under the row.
    pub chosen: Option<String>,
    pub forget_label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OtherLaunchers {
    pub title: String,
    /// "Lutris"
    pub names: String,
    pub sub: String,
    pub show: String,
    pub hide: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LaunchersView {
    pub title: String,
    pub sub: String,
    /// Found launchers first; the rest sit behind `other` until it is opened.
    pub rows: Vec<LauncherRow>,
    pub other: Option<OtherLaunchers>,
}

fn status(lang: Lang, l: &LauncherIn) -> String {
    let total: u32 = l.places.iter().map(|p| p.games).sum();
    let games = tr_plural(lang, total.into(), "1 game", "{} games");
    match l.places.as_slice() {
        [] => tr(lang, "Not found"),
        [one] if is_flatpak(&one.path) => tr_with(lang, "Found (Flatpak) · {}", &[&games]),
        [_] => tr_with(lang, "Found · {}", &[&games]),
        many => tr_plural_with(lang, many.len() as i64, "Found in 1 place · {2}", "Found in {1} places · {2}", &[&games]),
    }
}

fn row(lang: Lang, l: &LauncherIn) -> LauncherRow {
    let name = l.launcher.name();
    LauncherRow {
        id: l.launcher.id().into(),
        name: name.into(),
        status: status(lang, l),
        found: !l.places.is_empty(),
        use_label: tr_with(lang, "Use {}'s games", &[name]),
        on: l.enabled,
        choose_label: tr(lang, "Choose its folder…"),
        chosen: l.chosen.clone(),
        forget_label: tr(lang, "Forget this folder"),
    }
}

pub fn view(lang: Lang, launchers: &[LauncherIn]) -> LaunchersView {
    let mut rows: Vec<LauncherRow> = launchers.iter().map(|l| row(lang, l)).collect();
    rows.sort_by_key(|r| !r.found);
    let missing: Vec<&str> = rows.iter().filter(|r| !r.found).map(|r| r.name.as_str()).collect();
    let other = (!missing.is_empty()).then(|| OtherLaunchers {
        title: tr(lang, "Other launchers"),
        names: missing.join(", "),
        sub: tr(lang, "Not found on this computer. If one is installed somewhere else, choose its folder."),
        show: tr(lang, "Show"),
        hide: tr(lang, "Hide"),
    });
    LaunchersView {
        title: tr(lang, "Launchers on this computer"),
        sub: tr(lang, "Games they installed start through them. Nothing to sign in to."),
        rows,
        other,
    }
}

pub fn use_toast(lang: Lang, launcher: Launcher, on: bool) -> String {
    let name = launcher.name();
    if on {
        tr_with(lang, "Moth uses {}'s games again.", &[name])
    } else {
        tr_with(lang, "Moth leaves {}'s games alone. Their sessions stay.", &[name])
    }
}

pub fn folder_toast(lang: Lang, launcher: Launcher, chosen: Option<&str>) -> String {
    let name = launcher.name();
    match chosen {
        Some(path) => tr_with(lang, "Moth reads {} from {} too.", &[name, path]),
        None => tr_with(lang, "Moth looks for {} in the usual places only.", &[name]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(launcher: Launcher, places: &[(&str, u32)]) -> LauncherIn {
        LauncherIn { launcher, places: places.iter().map(|(p, g)| Place { path: (*p).into(), games: *g }).collect(), enabled: true, chosen: None }
    }

    #[test]
    fn the_status_says_where_it_was_found_and_how_many_games() {
        let v = view(Lang::English, &[
            input(Launcher::Heroic, &[("/home/m/.var/app/com.heroicgameslauncher.hgl/config/heroic", 23)]),
            input(Launcher::Lutris, &[("/home/m/.local/share/lutris/pga.db", 1)]),
        ]);
        assert_eq!(v.rows[0].status, "Found (Flatpak) · 23 games");
        assert_eq!(v.rows[1].status, "Found · 1 game");
        assert_eq!(v.rows[0].use_label, "Use Heroic's games");
        assert!(v.other.is_none());
        let both = view(Lang::English, &[input(Launcher::Heroic, &[("/a/heroic", 3), ("/home/m/.var/app/x/heroic", 4)])]);
        assert_eq!(both.rows[0].status, "Found in 2 places · 7 games");
    }

    #[test]
    fn a_launcher_that_isnt_found_sits_behind_other_launchers() {
        let v = view(Lang::English, &[input(Launcher::Lutris, &[]), input(Launcher::Heroic, &[(r"C:\Users\M\AppData\Roaming\heroic", 2)])]);
        assert_eq!(v.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["heroic", "lutris"], "found first");
        assert_eq!(v.rows[1].status, "Not found");
        let other = v.other.expect("a dead row is folded away");
        assert_eq!(other.names, "Lutris");
    }

    #[test]
    fn a_chosen_folder_must_look_like_the_launchers() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(looks_like(Launcher::Heroic, &names(&["config.json", "gog_store"])));
        assert!(looks_like(Launcher::Lutris, &names(&["pga.db", "games"])));
        assert!(!looks_like(Launcher::Lutris, &names(&["gog_store"])));
        assert!(!looks_like(Launcher::Heroic, &[]));
        assert!(not_its_folder(Lang::English, Launcher::Lutris).contains("pga.db"));
    }

    #[test]
    fn toasts_say_what_changed() {
        assert_eq!(use_toast(Lang::English, Launcher::Heroic, false), "Moth leaves Heroic's games alone. Their sessions stay.");
        assert_eq!(folder_toast(Lang::English, Launcher::Lutris, Some("/mnt/lutris")), "Moth reads Lutris from /mnt/lutris too.");
        assert_eq!(Launcher::from_id("lutris"), Some(Launcher::Lutris));
        assert!(is_flatpak(r"C:\x\.var\app\y") && !is_flatpak("/home/m/.config/heroic"));
    }

    #[test]
    fn a_german_reader_gets_the_launcher_rows_in_german() {
        let v = view(Lang::German, &[input(Launcher::Heroic, &[("/a/heroic", 3)]), input(Launcher::Lutris, &[])]);
        assert!(!v.title.contains("Launchers on") && !v.rows[0].status.contains("Found") && v.rows[0].status.contains('3'), "{} / {}", v.title, v.rows[0].status);
        assert!(!use_toast(Lang::German, Launcher::Heroic, true).contains("again"));
    }
}
