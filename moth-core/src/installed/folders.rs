//! Game folders added in Settings: what is allowed (by the text of the path alone, so it is
//! checked the same way everywhere) and how a folder's children become installs. The impure layer
//! adds the checks that need the disk: it exists, is a directory, and is resolved past any symlink
//! before it is checked here.

use super::matcher::folder_game_name;
use super::{Found, Source};

/// A folder holds at most this many game folders; more than this is a mistake (a system folder).
pub const MAX_CHILDREN: usize = 2000;
pub const MAX_FOLDERS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NotAbsolute,
    Traversal,
    SystemFolder,
    HomeFolder,
    NotAFolder,
    Missing,
    TooMany,
    Unreadable,
}

impl Problem {
    pub fn message(self) -> &'static str {
        match self {
            Problem::NotAbsolute => crate::i18n::i18n_key("Choose a folder from the folder dialog; Moth needs its full location."),
            Problem::Traversal => crate::i18n::i18n_key("That location contains \"..\", so Moth can't tell which folder it means."),
            Problem::SystemFolder => crate::i18n::i18n_key("That is a system folder. Choose the folder your games are in instead."),
            Problem::HomeFolder => crate::i18n::i18n_key("That is your whole home folder. Choose the folder your games are in instead."),
            Problem::NotAFolder => crate::i18n::i18n_key("That is not a folder."),
            Problem::Missing => crate::i18n::i18n_key("That folder doesn't exist."),
            Problem::TooMany => crate::i18n::i18n_key("You can add up to 32 game folders."),
            Problem::Unreadable => crate::i18n::i18n_key("Moth can't read that folder."),
        }
    }

    /// The message in `lang`; `message` stays the English key so an error can be classified first.
    pub fn message_in(self, lang: crate::i18n::Lang) -> String {
        crate::i18n::tr(lang, self.message())
    }
}

fn windows_style(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with("\\\\") || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || windows_style(path)
}

/// Separators unified and trailing slashes dropped, for comparing. Case is kept: on Linux
/// `Games` and `games` are different folders.
fn canonical_text(path: &str) -> String {
    let unified = path.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    if trimmed.is_empty() { "/".to_string() } else { trimmed.to_string() }
}

/// Folded to lower case where the file system ignores case (Windows paths), else as it is.
fn comparable(path: &str) -> String {
    let canon = canonical_text(path);
    if windows_style(path) { canon.to_lowercase() } else { canon }
}

const FORBIDDEN_EXACT: [&str; 25] = [
    "/", "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/boot", "/dev", "/proc", "/sys", "/var", "/root", "/run", "/opt", "/home", "/mnt", "/media", "/system", "/library", "/applications", "/users", "/volumes", "/private", "/srv",
];
const FORBIDDEN_TREES: [&str; 8] = ["/etc", "/proc", "/sys", "/dev", "/boot", "/system", "/usr/bin", "/usr/lib"];
const WINDOWS_EXACT: [&str; 7] = ["users", "windows", "program files", "program files (x86)", "programdata", "$recycle.bin", "system volume information"];

fn under(path: &str, tree: &str) -> bool {
    path == tree || path.strip_prefix(tree).is_some_and(|rest| rest.starts_with('/'))
}

fn windows_drive_rest(path: &str) -> Option<&str> {
    let b = path.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':').then(|| path[2..].trim_start_matches('/'))
}

/// `//host/c$/rest` is the C: drive of another machine; `//?/C:/rest` is a drive path in long form.
fn unc_drive_rest(canon: &str) -> Option<String> {
    let unc = canon.strip_prefix("//")?;
    if let Some(long) = unc.strip_prefix("?/").or_else(|| unc.strip_prefix("./")) {
        return windows_drive_rest(long).map(|_| long.to_string());
    }
    let mut parts = unc.splitn(3, '/');
    let (_host, share, rest) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
    let drive = share.strip_suffix('$').filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_alphabetic());
    match (drive, share) {
        (Some(d), _) => Some(format!("{d}:/{rest}")),
        (None, "admin$") => Some("c:/windows".to_string()),
        (None, "ipc$") => Some("c:/windows".to_string()),
        _ => None,
    }
}

fn is_system(canon: &str) -> bool {
    let unc = unc_drive_rest(canon);
    let canon = unc.as_deref().unwrap_or(canon);
    if let Some(rest) = windows_drive_rest(canon) {
        let first = rest.split('/').next().unwrap_or("");
        let nested = rest.contains('/');
        return rest.is_empty() || (first == "windows") || (!nested && WINDOWS_EXACT.contains(&first));
    }
    FORBIDDEN_EXACT.contains(&canon) || FORBIDDEN_TREES.iter().any(|t| under(canon, t))
}

/// Whether `path` may be a game folder, judged by its text. `home` is refused as a whole.
pub fn check_text(path: &str, home: Option<&str>) -> Result<(), Problem> {
    let path = path.trim();
    if !is_absolute(path) {
        return Err(Problem::NotAbsolute);
    }
    if path.split(['/', '\\']).any(|part| part == "..") {
        return Err(Problem::Traversal);
    }
    if is_system(&canonical_text(path).to_lowercase()) {
        return Err(Problem::SystemFolder);
    }
    if home.filter(|h| !h.is_empty()).is_some_and(|h| same_folder(h, path)) {
        return Err(Problem::HomeFolder);
    }
    Ok(())
}

pub fn same_folder(a: &str, b: &str) -> bool {
    if windows_style(a) || windows_style(b) { canonical_text(a).to_lowercase() == canonical_text(b).to_lowercase() } else { comparable(a) == comparable(b) }
}

/// "…/Games/Hades" shown as "Hades", with the parent for context: "Hades  ·  /home/mira/Games".
pub fn label(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}

fn child_path(root: &str, name: &str) -> String {
    let sep = if windows_style(root) { '\\' } else { '/' };
    format!("{}{sep}{name}", root.trim_end_matches(['/', '\\']))
}

/// The game folders directly inside a user folder, named for matching. `children` are directory
/// names only (the scanner leaves out files and symlinks); hidden ones are skipped.
pub fn games_in(root: &str, children: &[String]) -> Vec<Found> {
    children
        .iter()
        .filter(|c| !c.is_empty() && !c.starts_with('.') && !c.starts_with('$'))
        .take(MAX_CHILDREN)
        .map(|c| (folder_game_name(c), c))
        .filter(|(name, _)| name.chars().any(char::is_alphanumeric))
        .map(|(name, c)| Found::named(Source::Folder, name, Some(child_path(root, c))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_game_folders_pass() {
        for ok in ["/home/mira/Games", "/mnt/games/SteamLibrary", "/opt/games", r"D:\Games", r"E:\Games\Heroic", "C:/Games", "/Users/mira/Games", r"\\nas\share\games", "/media/mira/Disk/Games"] {
            assert_eq!(check_text(ok, Some("/home/mira")), Ok(()), "{ok}");
        }
    }

    #[test]
    fn relative_traversal_and_empty_paths_are_refused() {
        assert_eq!(check_text("Games", None), Err(Problem::NotAbsolute));
        assert_eq!(check_text("", None), Err(Problem::NotAbsolute));
        assert_eq!(check_text("./Games", None), Err(Problem::NotAbsolute));
        assert_eq!(check_text("~/Games", None), Err(Problem::NotAbsolute));
        assert_eq!(check_text("/home/mira/../../etc", None), Err(Problem::Traversal));
        assert_eq!(check_text(r"D:\Games\..\Windows", None), Err(Problem::Traversal));
    }

    #[test]
    fn system_roots_and_trees_are_refused_on_every_os() {
        for bad in ["/", "//", "/etc", "/etc/", "/etc/ssh", "/usr", "/usr/lib/x", "/proc/1", "/sys", "/dev", "/boot", "/var", "/root", "/System/Library", "/Applications", "/Users", "/Volumes", r"C:\", "C:/", r"C:\Windows", r"c:\windows\system32", r"C:\Program Files", r"C:\Program Files (x86)\", r"C:\Users", r"C:\ProgramData"] {
            assert_eq!(check_text(bad, None), Err(Problem::SystemFolder), "{bad}");
        }
        assert_eq!(check_text(r"C:\Program Files\Epic Games", None), Ok(()), "a folder inside Program Files is a normal place for games");
        assert_eq!(check_text(r"C:\Users\Mira\Games", None), Ok(()));
    }

    #[test]
    fn the_home_folder_itself_is_refused_but_folders_in_it_are_not() {
        assert_eq!(check_text("/home/mira", Some("/home/mira")), Err(Problem::HomeFolder));
        assert_eq!(check_text("/home/mira/", Some("/home/mira")), Err(Problem::HomeFolder));
        assert_eq!(check_text(r"C:\Users\Mira", Some(r"c:\users\mira")), Err(Problem::HomeFolder));
        assert_eq!(check_text("/home/mira/Games", Some("/home/mira")), Ok(()));
    }

    #[test]
    fn folders_compare_without_regard_to_slashes_and_windows_case() {
        assert!(same_folder("/home/mira/Games/", "/home/mira/Games"));
        assert!(same_folder(r"D:\Games", "d:/games"));
        assert!(!same_folder("/a", "/b"));
        assert_eq!(label("/home/mira/Games/"), "Games");
        assert_eq!(label(r"D:\Games\Heroic"), "Heroic");
        assert_eq!(label("/"), "/");
    }

    #[test]
    fn folders_compare_by_case_only_where_the_file_system_does() {
        assert!(!same_folder("/home/mira/Games", "/home/mira/games"));
        assert!(same_folder(r"D:\Games", r"d:\GAMES"));
        assert_eq!(check_text("/home/mira/Games", Some("/home/mira/games")), Ok(()), "a different folder on Linux");
        assert_eq!(check_text("/home/Mira", Some("/home/Mira")), Err(Problem::HomeFolder));
        assert_eq!(check_text("/ETC", None), Err(Problem::SystemFolder), "system folders are refused whatever the case");
    }

    #[test]
    fn administrative_shares_and_long_paths_are_system_folders_too() {
        for bad in [r"\\nas\C$", r"\\nas\c$\Windows", r"\\nas\ADMIN$", r"\\nas\IPC$", r"\\?\C:\Windows", r"\\?\C:\"] {
            assert_eq!(check_text(bad, None), Err(Problem::SystemFolder), "{bad}");
        }
        for ok in [r"\\nas\share\games", r"\\nas\D$\Games", r"\\?\D:\Games"] {
            assert_eq!(check_text(ok, None), Ok(()), "{ok}");
        }
    }

    #[test]
    fn folders_whose_name_is_empty_after_cleaning_are_left_out() {
        let found = games_in("/g", &["___".into(), "---".into(), "-".into(), "Hades".into()]);
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Hades"]);
    }

    #[test]
    fn children_become_named_installs_with_full_paths_and_hidden_ones_are_left_out() {
        let found = games_in("/g", &["Hades_v1.2".into(), ".cache".into(), "Celeste".into(), String::new()]);
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Hades", "Celeste"]);
        assert_eq!(found[0].path.as_deref(), Some("/g/Hades_v1.2"));
        assert_eq!(games_in(r"D:\Games\", &["Celeste".into()])[0].path.as_deref(), Some(r"D:\Games\Celeste"));
        let many: Vec<String> = (0..MAX_CHILDREN + 50).map(|i| format!("g{i}")).collect();
        assert_eq!(games_in("/g", &many).len(), MAX_CHILDREN);
    }
}
