//! How Play starts a game (Phase 14): through its store or launcher (a URL), by starting its program
//! directly, or with a timer when nothing can start it. Pure: the caller gathers what it knows about
//! the install (`InstallFacts`) and carries out the answer. See MOTH_V20_SPEC.md "Phase 14".

use serde::Serialize;

use crate::installed::Source;
use crate::launch::{launch_url, InstalledVia, Os};
use crate::stores::Store;

/// A program Moth can start: an absolute path, its arguments (never a shell line) and the folder it
/// runs in (`None`: the program's own folder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Program {
    pub path: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
}

impl Program {
    pub fn bare(path: impl Into<String>) -> Program {
        Program { path: path.into(), args: vec![], working_dir: None }
    }

    /// The file name, for the confirmation and the failure note.
    pub fn file_name(&self) -> &str {
        self.path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(&self.path)
    }
}

/// What Moth knows about where a game is installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallFacts {
    pub source: Option<Source>,
    /// The install folder; for a program added by hand, the program's folder.
    pub folder: Option<String>,
    /// The program that starts the game, when a launcher's own record or the person named one.
    pub program: Option<Program>,
    /// Xbox / Microsoft Store games on Windows: what starts them through the Xbox app
    /// (`shell:AppsFolder\<family>!<app>`, `handoff::xbox_app_url`), Phase 14d.
    pub xbox_app: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupReason {
    /// Moth knows the game's folder but not which program in it starts the game.
    ChooseProgram,
    /// A Windows program on Linux, and umu-launcher isn't installed (Phase 14c).
    NeedsUmu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPlan {
    /// Ask a store or launcher to start it.
    Url(String),
    /// Start the program directly.
    Spawn(Program),
    /// A Windows program on Linux: start it through `umu-run` in its own prefix (Phase 14c).
    Proton(Program),
    /// Nothing can start it: Play records with a timer.
    Timer,
    /// Moth could start it once someone says how.
    NeedsSetup(SetupReason),
}

/// The program the person chose for a game no launcher can start ("How it starts", Phase 14b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    /// Absolute path of the chosen program.
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
    /// Linux, Windows games: a Proton other than umu's default (`PROTONPATH`).
    pub proton: Option<String>,
    /// Linux, Windows games: extra environment variables (names checked by `proton::env_name_ok`).
    pub env: Vec<(String, String)>,
    /// The Proton was kept because a fix made the game start (`start_failure`).
    pub remembered: bool,
}

pub struct PlanInput<'a> {
    pub appid: &'a str,
    pub os: Os,
    pub installed_via: Option<&'a InstalledVia>,
    pub install: &'a InstallFacts,
    pub config: Option<&'a LaunchConfig>,
    /// `umu-run` is installed (Linux).
    pub umu: bool,
}

/// A Windows program, by its extension.
pub fn is_windows_program(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".exe")
}

/// Whether this OS can start the program as it is. Windows programs on Linux need Proton (14c); macOS
/// apps are started through their launchers for now.
pub fn runs_natively(path: &str, os: Os) -> bool {
    let lower = path.to_ascii_lowercase();
    match os {
        Os::Windows => is_windows_program(&lower),
        Os::Linux => !is_windows_program(&lower) && !lower.ends_with(".bat") && !lower.ends_with(".msi"),
        Os::Mac => false,
    }
}

/// Installs a launcher made and keeps: that launcher is on this computer and starts the game.
fn launcher_install(source: Option<Source>) -> bool {
    matches!(source, Some(Source::Steam | Source::Gog | Source::Epic | Source::Itch | Source::Xbox | Source::Heroic | Source::Lutris))
}

/// The launcher URL Play uses when another launcher can start the game: Steam always; a game Heroic or
/// Lutris installed; a game its own store's launcher installed. `None` when Moth starts it or nothing can.
pub fn launcher_url(input: &PlanInput) -> Option<String> {
    if input.install.source == Some(Source::Xbox) && input.os == Os::Windows {
        if let Some(app) = &input.install.xbox_app {
            return Some(app.clone());
        }
    }
    let owned = Store::of(input.appid) == Store::Steam || input.installed_via.is_some() || launcher_install(input.install.source);
    owned.then(|| launch_url(input.appid, input.installed_via, input.os)).flatten()
}

/// Whether "How it starts" applies: Moth starts the game itself because no launcher can, and it has an
/// install folder to choose a program from.
pub fn direct_possible(input: &PlanInput) -> bool {
    launcher_url(input).is_none() && input.install.folder.is_some() && !matches!(Store::of(input.appid), Store::Steam | Store::Epic)
}

/// The plan (Nenad, 2026-10-16: "always launch games through other launcher if its available"):
/// 1. another launcher can start it (Steam, Heroic, Lutris, GOG Galaxy, the Epic launcher): through it;
/// 2. else the program the person chose, or the one the install names (a hand-added program, a GOG
///    play task in a plain folder), when it runs natively here: Moth starts it;
/// 3. a hand-added folder with no program: Moth needs to be told which program;
/// 4. else the store's URL (a game not installed here), else a timer.
pub fn plan(input: &PlanInput) -> LaunchPlan {
    if let Some(url) = launcher_url(input) {
        return LaunchPlan::Url(url);
    }
    let install = input.install;
    let chosen = input.config.filter(|c| direct_possible(input) && !c.program.is_empty()).map(|c| Program { path: c.program.clone(), args: c.args.clone(), working_dir: c.working_dir.clone() });
    match chosen.or_else(|| install.program.clone()) {
        Some(p) if runs_natively(&p.path, input.os) => return LaunchPlan::Spawn(p),
        Some(p) if input.os == Os::Linux && is_windows_program(&p.path) => return if input.umu { LaunchPlan::Proton(p) } else { LaunchPlan::NeedsSetup(SetupReason::NeedsUmu) },
        Some(_) => {}
        None if install.source == Some(Source::Manual) && install.folder.is_some() => return LaunchPlan::NeedsSetup(SetupReason::ChooseProgram),
        None => {}
    }
    launch_url(input.appid, input.installed_via, input.os).map_or(LaunchPlan::Timer, LaunchPlan::Url)
}

/// Splits one line of arguments the way a shell would quote them, without ever running a shell:
/// whitespace separates, double or single quotes group, quotes themselves are dropped.
pub fn split_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// One argument as `split_args` reads it back: plain when it has nothing to protect, else in quote
/// runs (`"` itself is carried in single quotes, since the splitter has no escapes).
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'') {
        return arg.to_string();
    }
    if arg.is_empty() {
        return "\"\"".into();
    }
    let mut out = String::new();
    let mut rest = arg;
    while !rest.is_empty() {
        match rest.find('"') {
            Some(0) => {
                out.push_str("'\"'");
                rest = &rest[1..];
            }
            Some(at) => {
                out.push_str(&format!("\"{}\"", &rest[..at]));
                rest = &rest[at..];
            }
            None => {
                out.push_str(&format!("\"{rest}\""));
                rest = "";
            }
        }
    }
    out
}

/// A relative path from an install record, joined to the install folder. `None` for an absolute path
/// or one that climbs out of the folder (`..`), which no honest record needs.
pub fn inside(folder: &str, relative: &str) -> Option<String> {
    let rel = relative.trim();
    let windows_abs = rel.len() > 1 && rel.as_bytes()[1] == b':';
    if rel.is_empty() || rel.starts_with(['/', '\\']) || windows_abs {
        return None;
    }
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    let sep = if folder.contains('\\') && !folder.contains('/') { '\\' } else { '/' };
    Some(format!("{}{sep}{}", folder.trim_end_matches(['/', '\\']), parts.join(&sep.to_string())))
}

/// GOG's `goggame-<id>.info`: the primary play task (a file task in the game category), as a program
/// inside `folder`.
pub fn gog_play_task(info_json: &str, folder: &str) -> Option<Program> {
    let root: serde_json::Value = serde_json::from_str(info_json).ok()?;
    let tasks = root.get("playTasks")?.as_array()?;
    let is_file_game = |t: &&serde_json::Value| {
        t.get("type").and_then(|v| v.as_str()).is_none_or(|s| s == "FileTask") && t.get("category").and_then(|v| v.as_str()).is_none_or(|s| s == "game")
    };
    let task = tasks
        .iter()
        .filter(is_file_game)
        .find(|t| t.get("isPrimary").and_then(|v| v.as_bool()) == Some(true))
        .or_else(|| tasks.iter().find(is_file_game))?;
    let path = inside(folder, task.get("path")?.as_str()?)?;
    let args = task.get("arguments").and_then(|v| v.as_str()).map(split_args).unwrap_or_default();
    let working_dir = task.get("workingDir").and_then(|v| v.as_str()).filter(|w| !w.trim().is_empty()).and_then(|w| inside(folder, w));
    Some(Program { path, args, working_dir })
}

/// Why a start Moth made failed, for the one-sentence note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnError {
    NotFound,
    NotAllowed,
    Other,
}

/// What happened to a game Moth started that ended quickly.
pub struct StartOutcome<'a> {
    pub spawn_error: Option<SpawnError>,
    /// Seconds from start until the game's last process ended.
    pub secs: f64,
    pub exit_ok: bool,
    /// The end of the game's output, for recognising known causes.
    pub log_tail: &'a str,
}

/// A game that is gone within 10 seconds, or ends with an error within the first minute, didn't start.
pub const FAILED_WITHIN_SECS: f64 = 10.0;
pub const ERROR_WITHIN_SECS: f64 = 60.0;

pub fn start_failed(o: &StartOutcome) -> bool {
    o.spawn_error.is_some() || o.secs < FAILED_WITHIN_SECS || (!o.exit_ok && o.secs < ERROR_WITHIN_SECS)
}

/// The cause behind a failed start (`start_failure`), from the spawn error or the end of its output.
pub fn failure_cause(o: &StartOutcome) -> crate::start_failure::Cause {
    use crate::start_failure::{classify, Cause};
    match o.spawn_error {
        Some(SpawnError::NotFound) => Cause::FileGone,
        Some(SpawnError::NotAllowed) => Cause::NotAllowed,
        Some(SpawnError::Other) => Cause::ClosedRightAway,
        None => classify(o.log_tail),
    }
}

/// One sentence on why a start failed.
pub fn failure_reason(lang: crate::i18n::Lang, o: &StartOutcome, file: &str) -> String {
    if o.spawn_error == Some(SpawnError::Other) {
        return crate::i18n::tr_with(lang, "Moth couldn't start {}.", &[file]);
    }
    crate::start_failure::sentence(lang, failure_cause(o), file)
}

#[cfg(test)]
mod tests {
    #[test]
    fn quoting_arguments_and_splitting_them_again_is_lossless() {
        let args: Vec<String> = ["", "plain", "two words", "it's", "say \"hi\"", "a\"b'c d", "\"", "'", "tab\there", "-flag=a b", "  lead"].iter().map(|s| s.to_string()).collect();
        let line = args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ");
        assert_eq!(split_args(&line), args);
        for a in &args {
            assert_eq!(split_args(&quote_arg(a)), std::slice::from_ref(a), "{a:?}");
        }
        assert_eq!(quote_arg("plain"), "plain");
    }

    use super::*;

    fn facts(source: Source, folder: Option<&str>, program: Option<&str>) -> InstallFacts {
        InstallFacts { source: Some(source), folder: folder.map(String::from), program: program.map(Program::bare), xbox_app: None }
    }

    fn plan_of(appid: &str, os: Os, via: Option<&InstalledVia>, install: &InstallFacts) -> LaunchPlan {
        plan(&PlanInput { appid, os, installed_via: via, install, config: None, umu: false })
    }

    fn is_url(p: &LaunchPlan, scheme: &str) -> bool {
        matches!(p, LaunchPlan::Url(u) if u.starts_with(scheme))
    }

    #[test]
    fn another_launcher_always_starts_the_game_when_it_can() {
        let f = facts(Source::Folder, Some("/g/hades"), Some("/g/hades/Hades"));
        assert_eq!(plan_of("1145360", Os::Linux, None, &f), LaunchPlan::Url("steam://rungameid/1145360".into()), "Steam, even found in a folder");
        let via = InstalledVia::Heroic { runner: "gog".into(), app_name: "1207658924".into() };
        assert!(is_url(&plan_of("gog:1207658924", Os::Linux, Some(&via), &facts(Source::Gog, Some("/g/hades"), Some("/g/hades/Hades"))), "heroic://"));
        let galaxy = facts(Source::Gog, Some(r"C:\GOG\Hades"), Some(r"C:\GOG\Hades\Hades.exe"));
        assert!(is_url(&plan_of("gog:1", Os::Windows, None, &galaxy), "goggalaxy://"), "GOG Galaxy installed it, so Galaxy starts it");
        let epic = facts(Source::Epic, Some(r"C:\Epic\Game"), Some(r"C:\Epic\Game\Game.exe"));
        assert!(is_url(&plan_of("epic:abc", Os::Windows, None, &epic), "com.epicgames.launcher://"));
    }

    #[test]
    fn an_xbox_game_on_windows_starts_through_the_xbox_app() {
        let mut xbox = facts(Source::Xbox, Some(r"C:\XboxGames\Forza"), Some(r"C:\XboxGames\Forza\Content\Forza.exe"));
        xbox.xbox_app = Some(r"shell:AppsFolder\Microsoft.Forza_8wekyb3d8bbwe!Game".into());
        assert_eq!(plan_of("xbox:1", Os::Windows, None, &xbox), LaunchPlan::Url(r"shell:AppsFolder\Microsoft.Forza_8wekyb3d8bbwe!Game".into()));
        xbox.xbox_app = None;
        assert_eq!(plan_of("xbox:1", Os::Windows, None, &xbox), LaunchPlan::Spawn(Program::bare(r"C:\XboxGames\Forza\Content\Forza.exe")), "no app id: Moth starts the program");
    }

    #[test]
    fn moth_starts_it_only_when_no_launcher_can() {
        let manual = facts(Source::Manual, Some("/opt/game"), Some("/opt/game/start.sh"));
        assert_eq!(plan_of("local:game", Os::Linux, None, &manual), LaunchPlan::Spawn(Program::bare("/opt/game/start.sh")));
        let gog_folder = facts(Source::Folder, Some("/g/hades"), Some("/g/hades/start.sh"));
        assert_eq!(plan_of("gog:1", Os::Linux, None, &gog_folder), LaunchPlan::Spawn(Program::bare("/g/hades/start.sh")), "a GOG game in a plain folder, no launcher");
        let windows_on_linux = facts(Source::Manual, Some("/g"), Some("/g/Game.exe"));
        assert_eq!(plan_of("local:game", Os::Linux, None, &windows_on_linux), LaunchPlan::NeedsSetup(SetupReason::NeedsUmu), "no umu-launcher: say how to get it");
        let with_umu = plan(&PlanInput { appid: "local:game", os: Os::Linux, installed_via: None, install: &windows_on_linux, config: None, umu: true });
        assert_eq!(with_umu, LaunchPlan::Proton(Program::bare("/g/Game.exe")), "a Windows program on Linux runs through Proton");
        assert_eq!(plan_of("local:game", Os::Windows, None, &windows_on_linux), LaunchPlan::Spawn(Program::bare("/g/Game.exe")));
        assert_eq!(plan_of("local:game", Os::Mac, None, &manual), LaunchPlan::Timer);
        let folder_only = facts(Source::Manual, Some("/opt/game"), None);
        assert_eq!(plan_of("local:game", Os::Linux, None, &folder_only), LaunchPlan::NeedsSetup(SetupReason::ChooseProgram));
        assert_eq!(plan_of("local:other", Os::Linux, None, &InstallFacts::default()), LaunchPlan::Timer);
        assert!(is_url(&plan_of("gog:9", Os::Windows, None, &InstallFacts::default()), "goggalaxy://"), "not installed here: the store's page");
    }

    #[test]
    fn the_persons_program_applies_only_where_moth_starts_the_game() {
        let chosen = LaunchConfig { program: "/opt/game/bin/game".into(), args: vec!["-w".into()], working_dir: None, proton: None, env: vec![], remembered: false };
        let manual = facts(Source::Manual, Some("/opt/game"), Some("/opt/game/start.sh"));
        let p = plan(&PlanInput { appid: "local:game", os: Os::Linux, installed_via: None, install: &manual, config: Some(&chosen), umu: false });
        assert_eq!(p, LaunchPlan::Spawn(Program { path: "/opt/game/bin/game".into(), args: vec!["-w".into()], working_dir: None }));
        let via = InstalledVia::Lutris("game".into());
        let input = PlanInput { appid: "local:game", os: Os::Linux, installed_via: Some(&via), install: &manual, config: Some(&chosen), umu: false };
        assert!(is_url(&plan(&input), "lutris:"), "a launcher can: the choice waits");
        assert!(!direct_possible(&input));
    }

    #[test]
    fn an_advanced_only_config_leaves_the_program_to_the_install() {
        let advanced = LaunchConfig { program: String::new(), args: vec![], working_dir: None, proton: Some("/p/GE".into()), env: vec![], remembered: false };
        let manual = facts(Source::Manual, Some("/opt/game"), Some("/opt/game/start.sh"));
        let p = plan(&PlanInput { appid: "local:game", os: Os::Linux, installed_via: None, install: &manual, config: Some(&advanced), umu: false });
        assert_eq!(p, LaunchPlan::Spawn(Program { path: "/opt/game/start.sh".into(), args: vec![], working_dir: None }));
    }

    #[test]
    fn arguments_split_like_a_shell_without_one() {
        assert_eq!(split_args(r#"-windowed  --name "Mira K" '' -x"#), ["-windowed", "--name", "Mira K", "", "-x"]);
        assert!(split_args("   ").is_empty());
        assert_eq!(split_args("a;rm -rf ~"), ["a;rm", "-rf", "~"], "no shell meaning, just words");
    }

    #[test]
    fn record_paths_stay_inside_their_folder() {
        assert_eq!(inside("/g/hades/", "bin/Hades").as_deref(), Some("/g/hades/bin/Hades"));
        assert_eq!(inside(r"C:\GOG\Hades", r"x64\Hades.exe").as_deref(), Some(r"C:\GOG\Hades\x64\Hades.exe"));
        for bad in ["../evil", "/usr/bin/sh", r"C:\Windows\cmd.exe", "a/../../b", "", "."] {
            assert_eq!(inside("/g/hades", bad), None, "{bad}");
        }
    }

    #[test]
    fn the_gog_primary_play_task_is_the_program() {
        let info = r#"{"gameId":"1","playTasks":[
            {"category":"tool","isPrimary":false,"path":"Tools/Editor.exe","type":"FileTask"},
            {"category":"game","isPrimary":true,"path":"x64\\Hades.exe","arguments":"-windowed \"-name Mira\"","workingDir":"x64","type":"FileTask"},
            {"category":"document","path":"manual.pdf","type":"FileTask"}]}"#;
        let p = gog_play_task(info, r"C:\GOG\Hades").unwrap();
        assert_eq!(p.path, r"C:\GOG\Hades\x64\Hades.exe");
        assert_eq!(p.args, ["-windowed", "-name Mira"]);
        assert_eq!(p.working_dir.as_deref(), Some(r"C:\GOG\Hades\x64"));
        assert_eq!(gog_play_task(r#"{"playTasks":[{"category":"game","path":"../x.exe","type":"FileTask"}]}"#, "/g"), None);
        assert_eq!(gog_play_task("not json", "/g"), None);
        let no_primary = gog_play_task(r#"{"playTasks":[{"category":"game","path":"start.sh","type":"FileTask"}]}"#, "/g/game").unwrap();
        assert_eq!(no_primary.path, "/g/game/start.sh");
    }

    #[test]
    fn a_start_failed_when_it_was_gone_fast_or_erred_early() {
        let o = |secs: f64, exit_ok: bool| StartOutcome { spawn_error: None, secs, exit_ok, log_tail: "" };
        assert!(start_failed(&o(3.0, true)));
        assert!(start_failed(&o(30.0, false)));
        assert!(!start_failed(&o(30.0, true)), "a quick clean quit is a choice");
        assert!(!start_failed(&o(600.0, false)), "a crash an hour in is still play");
    }

    #[test]
    fn failure_reasons_are_one_plain_sentence() {
        let gone = StartOutcome { spawn_error: Some(SpawnError::NotFound), secs: 0.0, exit_ok: false, log_tail: "" };
        assert_eq!(failure_reason(crate::i18n::Lang::English, &gone, "Hades.exe"), "Hades.exe is no longer in its folder.");
        let lib = StartOutcome { spawn_error: None, secs: 1.0, exit_ok: false, log_tail: "./game: error while loading shared libraries: libSDL2.so" };
        assert_eq!(failure_reason(crate::i18n::Lang::English, &lib, "game"), "The game is missing a library it needs on this system.");
        let plain = StartOutcome { spawn_error: None, secs: 1.0, exit_ok: false, log_tail: "" };
        assert_eq!(failure_reason(crate::i18n::Lang::English, &plain, "game"), "The game closed right after starting.");
    }
}
