//! Which programs Moth will watch for when a game is added by hand. The watcher recognises a game
//! by its program's file name in the process list, so a shell, a system program or a name like
//! `game.exe` would "match" processes that are not the game. Judged by the text of the path alone,
//! so it behaves the same on every OS. See src-tauri/README.md "Installed games".

/// A name this short could be a fragment of any other process name.
pub const MIN_NAME_LEN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramProblem {
    Shell,
    SystemProgram,
    TooShort,
    TooGeneric,
    NoName,
}

impl ProgramProblem {
    pub fn message(self) -> &'static str {
        match self {
            ProgramProblem::Shell => crate::i18n::i18n_key("That is a shell or system tool, not a game. Choose the game's own program, or its folder instead."),
            ProgramProblem::SystemProgram => crate::i18n::i18n_key("That program lives in a system folder. Choose the game's own program, or its folder instead."),
            ProgramProblem::TooShort => crate::i18n::i18n_key("That program's name is too short for Moth to recognise reliably. Choose the game's folder instead."),
            ProgramProblem::TooGeneric => crate::i18n::i18n_key("That program's name is too common (like game.exe or launcher.exe) for Moth to tell it from other programs. Choose the game's folder instead."),
            ProgramProblem::NoName => crate::i18n::i18n_key("Choose the game's program, not a folder."),
        }
    }

    /// The message in `lang`; `message` stays the English key so an error can be classified first.
    pub fn message_in(self, lang: crate::i18n::Lang) -> String {
        crate::i18n::tr(lang, self.message())
    }
}

const TOOLS: [&str; 34] = [
    "sh", "bash", "zsh", "fish", "dash", "ksh", "csh", "tcsh", "env", "sudo", "su", "wine", "wine64", "wine-preloader", "wine64-preloader", "python", "python3", "perl", "ruby", "node",
    "cmd.exe", "powershell.exe", "pwsh.exe", "pwsh", "explorer.exe", "svchost.exe", "wscript.exe", "cscript.exe", "mshta.exe", "rundll32.exe", "regsvr32.exe", "msiexec.exe", "conhost.exe", "services.exe",
];

const GENERIC: [&str; 22] = [
    "game.exe", "launcher.exe", "main.exe", "start.exe", "run.sh", "setup.exe", "game", "launcher", "main", "start", "setup", "install.exe", "update.exe", "updater.exe", "play.exe", "launch.exe", "client.exe", "app.exe", "start.sh", "play.sh", "launch.sh", "game.sh",
];

const SYSTEM_TREES: [&str; 14] = [
    "/usr/bin", "/bin", "/sbin", "/usr/sbin", "/usr/libexec", "/lib", "/lib64", "/usr/lib", "/etc", "/proc", "/sys", "/dev", "/run/current-system", "/system",
];

fn unified(path: &str) -> String {
    let path = path.trim();
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    path.replace('\\', "/").to_lowercase()
}

fn under(path: &str, tree: &str) -> bool {
    path.strip_prefix(tree).is_some_and(|rest| rest.starts_with('/'))
}

fn in_system_tree(path: &str) -> bool {
    let bytes = path.as_bytes();
    let on_drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if on_drive {
        let rest = path[2..].trim_start_matches('/');
        return rest.starts_with("windows/");
    }
    SYSTEM_TREES.iter().any(|t| under(path, t))
}

/// Whether the file at `path` may be hand-added as a game's program.
pub fn check_program_text(path: &str) -> Result<(), ProgramProblem> {
    let path = unified(path);
    let name = path.rsplit('/').next().unwrap_or("");
    if name.is_empty() {
        return Err(ProgramProblem::NoName);
    }
    if TOOLS.contains(&name) {
        return Err(ProgramProblem::Shell);
    }
    if in_system_tree(&path) {
        return Err(ProgramProblem::SystemProgram);
    }
    if name.chars().count() < MIN_NAME_LEN {
        return Err(ProgramProblem::TooShort);
    }
    if GENERIC.contains(&name) {
        return Err(ProgramProblem::TooGeneric);
    }
    Ok(())
}

/// Whether Moth may start the file at `path` as a game (Phase 14): never a shell, an interpreter or a
/// system program. Looser than `check_program_text`, which also refuses names too common to watch for:
/// starting `game.exe` from its own install folder is fine.
pub fn check_launch_text(path: &str) -> Result<(), ProgramProblem> {
    let path = unified(path);
    let name = path.rsplit('/').next().unwrap_or("");
    if name.is_empty() {
        return Err(ProgramProblem::NoName);
    }
    if TOOLS.contains(&name) {
        return Err(ProgramProblem::Shell);
    }
    if in_system_tree(&path) {
        return Err(ProgramProblem::SystemProgram);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_a_game_refuses_shells_and_system_programs_but_not_common_names() {
        assert_eq!(check_launch_text("/home/m/Games/Hades/game.exe"), Ok(()));
        assert_eq!(check_launch_text("/home/m/Games/x/start.sh"), Ok(()));
        assert_eq!(check_launch_text("/usr/bin/steam"), Err(ProgramProblem::SystemProgram));
        assert_eq!(check_launch_text("/home/m/bin/bash"), Err(ProgramProblem::Shell));
        assert_eq!(check_launch_text(r"C:\Windows\System32\notepad.exe"), Err(ProgramProblem::SystemProgram));
        assert_eq!(check_launch_text("/home/m/Games/"), Err(ProgramProblem::NoName));
    }

    #[test]
    fn shells_and_system_tools_are_refused_wherever_they_live() {
        for p in ["/bin/sh", "/usr/bin/bash", "/home/m/bin/zsh", "/nix/store/abc-fish/bin/fish", r"C:\Windows\System32\cmd.exe", r"C:\Tools\PowerShell.exe", r"D:\x\explorer.exe", "svchost.exe", r"\\?\C:\Windows\System32\svchost.exe", "/usr/bin/python3", "/usr/bin/wine64"] {
            assert_eq!(check_program_text(p), Err(ProgramProblem::Shell), "{p}");
        }
    }

    #[test]
    fn programs_inside_system_folders_are_refused() {
        for p in ["/usr/bin/htop", "/bin/ls-game", "/sbin/something", "/usr/lib/steam/steam", "/etc/thing", "/proc/self/exe", r"C:\Windows\notepad.exe", r"c:/windows/system32/calc.exe", r"\\?\C:\Windows\System32\mmc.exe", "/run/current-system/sw/bin/hades"] {
            assert_eq!(check_program_text(p), Err(ProgramProblem::SystemProgram), "{p}");
        }
        assert_eq!(check_program_text(r"C:\Windows2\Game\Hades.exe"), Ok(()));
        assert_eq!(check_program_text("/usr/binx/hades"), Ok(()));
    }

    #[test]
    fn short_and_generic_names_are_refused() {
        for p in ["/g/a.s", "/g/df", "/g/x.e", r"C:\g\ab"] {
            assert_eq!(check_program_text(p), Err(ProgramProblem::TooShort), "{p}");
        }
        for p in ["/g/Game.exe", r"C:\Games\Launcher.exe", "/g/MAIN.EXE", "/g/start.exe", "/g/run.sh", "/g/Setup.exe", "/g/game", "/g/updater.exe"] {
            assert_eq!(check_program_text(p), Err(ProgramProblem::TooGeneric), "{p}");
        }
        assert_eq!(check_program_text("/g/"), Err(ProgramProblem::NoName));
    }

    #[test]
    fn a_games_own_program_passes_including_names_that_merely_contain_a_generic_word() {
        for p in ["/games/df/df.exe", r"C:\Games\Hades\Hades.exe", "/opt/Hades/Hades", "/g/EpicGamesLauncher.exe", "/g/Balatro.sh", "/g/main-menu.exe", r"\\?\D:\Games\Celeste\Celeste.exe", "/g/ゲーム.exe"] {
            assert_eq!(check_program_text(p), Ok(()), "{p}");
        }
    }
}
