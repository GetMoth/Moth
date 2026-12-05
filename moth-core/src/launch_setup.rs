//! "How it starts" on the game card (Phase 14b): the one line that says how Play starts a game, and the
//! choices behind "Change". Pure: the caller lists the install folder's files and hands over the plan's
//! inputs. See MOTH_V20_SPEC.md "Phase 14".

use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::launch::Os;
use crate::launch_plan::{direct_possible, is_windows_program, plan, runs_natively, LaunchPlan, PlanInput, SetupReason};

/// One file in a game's install folder, as the folder walk found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFile {
    /// Absolute path.
    pub path: String,
    /// Path inside the install folder, `/`-separated.
    pub rel: String,
    pub size: u64,
    /// Linux: the file may be run (an execute bit). Ignored on Windows.
    pub executable: bool,
}

/// Words that make a program a helper, not the game: uninstallers, crash reporters, redistributables,
/// setup and update tools, anti-cheat and browser helpers. Matched against the whole words of the file
/// name (split at separators, case changes and digits), so `Crashlands` or `CrashBandicoot` stay games.
const HELPER_WORDS: [&str; 15] = ["setup", "install", "installer", "updater", "update", "report", "reporter", "helper", "redist", "vcredist", "prereq", "prereqs", "eac", "cef", "touchup"];

/// Long, unambiguous helper names that may be fused or split by a separator or case (`UnityCrashHandler64`,
/// `crash_handler`, `DotNet`): looked for in the name with separators removed.
const HELPER_RUNS: [&str; 14] = [
    "uninstall", "dxsetup", "dxwebsetup", "directx", "dotnet", "easyanticheat", "battleye", "crashreporter", "crashhandler", "crashpad", "crashsender", "ue4prereq", "ueprereq", "cefprocess",
];

fn words(stem: &str) -> Vec<String> {
    let chars: Vec<char> = stem.chars().collect();
    let mut out = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]).filter(char::is_ascii_alphanumeric);
        let next = chars.get(i + 1).copied();
        let boundary = prev.is_some_and(|p| {
            (p.is_ascii_lowercase() && c.is_ascii_uppercase()) || (p.is_ascii_alphabetic() != c.is_ascii_alphabetic()) || (p.is_ascii_uppercase() && c.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
        });
        if boundary && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn is_helper(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let words = words(stem);
    let joined: String = words.concat();
    HELPER_RUNS.iter().any(|run| joined.contains(run))
        || words.iter().any(|w| HELPER_WORDS.contains(&w.as_str()) || (w.starts_with("unins") && w[5..].bytes().all(|b| b.is_ascii_digit())))
}

fn key(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Whether a file could start a game on this OS.
pub fn could_be_program(f: &FolderFile, os: Os) -> bool {
    if is_helper(file_name(&f.rel)) {
        return false;
    }
    let name = file_name(&f.rel).to_ascii_lowercase();
    match os {
        Os::Windows => is_windows_program(&name),
        Os::Linux => {
            let native_ext = [".sh", ".x86_64", ".x86", ".appimage", ".bin"].iter().any(|e| name.ends_with(e)) || !name.contains('.');
            // A Windows program runs through Proton here (Phase 14c).
            (native_ext && f.executable && runs_natively(&name, os)) || is_windows_program(&name)
        }
        Os::Mac => false,
    }
}

/// The programs in an install folder that could start the game, best first, at most `MAX_CANDIDATES`:
/// the launcher record's program, then names like the game's, then shallow and large files.
pub const MAX_CANDIDATES: usize = 12;

pub fn candidates(files: &[FolderFile], game_name: &str, record: Option<&str>, os: Os) -> Vec<FolderFile> {
    let game = key(game_name);
    let score = |f: &FolderFile| -> (u8, u8, u8, usize, std::cmp::Reverse<u64>) {
        let stem = key(file_name(&f.rel).rsplit_once('.').map_or(file_name(&f.rel), |(s, _)| s));
        let named = !game.is_empty() && !stem.is_empty() && (game.contains(&stem) || stem.contains(&game));
        // On Linux a native build beats a Windows one in the same folder.
        let foreign = os != Os::Windows && is_windows_program(&f.rel);
        (u8::from(record != Some(f.path.as_str())), u8::from(foreign), u8::from(!named), f.rel.matches('/').count(), std::cmp::Reverse(f.size))
    };
    let mut list: Vec<&FolderFile> = files.iter().filter(|f| could_be_program(f, os) || record == Some(f.path.as_str())).collect();
    list.sort_by_key(|f| score(f));
    list.into_iter().take(MAX_CANDIDATES).cloned().collect()
}

/// The words for where a launcher URL goes.
fn opens_in(lang: Lang, url: &str) -> String {
    let name = match url.split(':').next().unwrap_or("") {
        "steam" => "Steam",
        "heroic" => "Heroic",
        "lutris" => "Lutris",
        "goggalaxy" => "GOG Galaxy",
        "com.epicgames.launcher" => return tr(lang, "Opens in the Epic Games Launcher."),
        "shell" => return tr(lang, "Opens in the Xbox app."),
        _ => return tr(lang, "Opens in its launcher."),
    };
    tr_with(lang, "Opens in {}.", &[name])
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgramChoice {
    /// Absolute path, sent back when chosen.
    pub path: String,
    /// The path inside the install folder ("x64/Hades.exe").
    pub label: String,
    pub recommended: bool,
}

/// "How it starts", for the game card and its dialog.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LaunchSetupView {
    /// "Opens in Heroic." / "Starts Hades.exe directly." / "Play records with a timer: ..."
    pub line: String,
    /// "Change" is offered: no launcher can start this game, so Moth does, and there is a folder to
    /// choose its program from.
    pub editable: bool,
    pub programs: Vec<ProgramChoice>,
    /// The program Moth starts (the person's choice, else the install's own, else the best candidate).
    pub program: Option<String>,
    /// The arguments as one line, quoted where needed.
    pub args: String,
    /// Why Moth can't start the chosen program here yet, when that's the case.
    pub note: Option<String>,
    /// Linux, Windows games only: the folded Advanced part (environment variables, another Proton).
    pub advanced: Option<AdvancedView>,
    /// Emulated games (Phase 14e): the emulators found for its system, and this game's own choice.
    pub emu: Option<EmuSetup>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmuSetup {
    pub choices: Vec<crate::emulation::EmuChoice>,
    /// This game's own emulator; `None` follows its system's.
    pub chosen: Option<String>,
    /// "Like the other SNES games"
    pub default_label: String,
}

/// "How it starts" for an emulated game.
pub fn emulated_view(lang: Lang, line: String, choices: Vec<crate::emulation::EmuChoice>, chosen: Option<String>, system: Option<&str>) -> LaunchSetupView {
    let default_label = match system {
        Some(system) => tr_with(lang, "Like the other {} games", &[system]),
        None => tr(lang, "Like the other emulated games"),
    };
    LaunchSetupView {
        line,
        editable: false,
        programs: vec![],
        program: None,
        args: String::new(),
        note: None,
        advanced: None,
        emu: (!choices.is_empty()).then_some(EmuSetup { choices, chosen, default_label }),
    }
}

/// "Advanced" in "How it starts", for a Windows game on Linux. Closed by default.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AdvancedView {
    pub title: String,
    pub env_label: String,
    pub env_hint: String,
    /// `NAME=value`, one per line.
    pub env: String,
    pub proton_label: String,
    /// The default's label: umu's own Proton, kept up to date by umu-launcher.
    pub default_proton: String,
    pub protons: Vec<crate::proton::ProtonChoice>,
    /// The chosen Proton's path; `None` is the default.
    pub proton: Option<String>,
}

pub struct SetupInput<'a> {
    pub plan: PlanInput<'a>,
    pub game_name: &'a str,
    pub files: &'a [FolderFile],
    /// The Proton builds found on this computer (Linux).
    pub protons: &'a [crate::proton::ProtonChoice],
    pub lang: crate::i18n::Lang,
}

fn join_args(args: &[String]) -> String {
    args.iter().map(|a| crate::launch_plan::quote_arg(a)).collect::<Vec<_>>().join(" ")
}

/// The line for a plan, in plain words.
pub fn describe(lang: Lang, p: &LaunchPlan) -> String {
    match p {
        LaunchPlan::Url(url) => opens_in(lang, url),
        LaunchPlan::Spawn(program) => tr_with(lang, "Starts {} directly.", &[program.file_name()]),
        LaunchPlan::Timer => tr(lang, "Play records with a timer: Moth can't start this game."),
        LaunchPlan::Proton(program) => tr_with(lang, "Starts {} through Proton.", &[program.file_name()]),
        LaunchPlan::NeedsSetup(SetupReason::ChooseProgram) => tr(lang, "Choose its program so Moth can start it."),
        LaunchPlan::NeedsSetup(SetupReason::NeedsUmu) => tr(lang, "Play records with a timer until umu-launcher is installed."),
    }
}

pub fn view(inp: &SetupInput) -> LaunchSetupView {
    let p = &inp.plan;
    let editable = direct_possible(p);
    let record = p.install.program.as_ref().map(|r| r.path.as_str());
    let found = if editable { candidates(inp.files, inp.game_name, record, p.os) } else { vec![] };
    let config = p.config.filter(|_| editable);
    let pinned = config.filter(|c| !c.program.is_empty());
    let current = pinned.map(|c| c.program.clone()).or_else(|| record.map(String::from)).or_else(|| found.first().map(|f| f.path.clone()));
    let mut programs: Vec<ProgramChoice> = found.iter().enumerate().map(|(i, f)| ProgramChoice { path: f.path.clone(), label: f.rel.clone(), recommended: i == 0 }).collect();
    if let Some(c) = current.as_ref().filter(|c| editable && !programs.iter().any(|x| &x.path == *c)) {
        let label = p.install.folder.as_deref().and_then(|f| c.strip_prefix(f)).map(|r| r.trim_start_matches(['/', '\\']).replace('\\', "/")).unwrap_or_else(|| c.clone());
        programs.insert(0, ProgramChoice { path: c.clone(), label, recommended: false });
    }
    let args = pinned.map(|c| join_args(&c.args)).or_else(|| p.install.program.as_ref().map(|r| join_args(&r.args))).unwrap_or_default();
    let windows_here = editable && p.os == Os::Linux && current.as_deref().is_some_and(is_windows_program);
    let note = (windows_here && !p.umu).then(|| tr(inp.lang, "Windows games need umu-launcher to start on Linux. Until then Play uses a timer."));
    let chosen = plan(p);
    let line = match (&chosen, config) {
        (LaunchPlan::Proton(_), Some(c)) => crate::proton::runs_through(inp.lang, c.proton.as_deref(), c.remembered),
        (LaunchPlan::Proton(_), None) => crate::proton::runs_through(inp.lang, None, false),
        _ => describe(inp.lang, &chosen),
    };
    let advanced = windows_here.then(|| AdvancedView {
        title: tr(inp.lang, "Advanced"),
        env_label: tr(inp.lang, "Environment variables"),
        env_hint: tr(inp.lang, "One per line, like DXVK_HUD=fps. Most games need none."),
        env: config.map(|c| crate::proton::env_lines(&c.env)).unwrap_or_default(),
        proton_label: "Proton".into(),
        default_proton: tr(inp.lang, "UMU-Proton (kept up to date by umu-launcher)"),
        protons: inp.protons.to_vec(),
        proton: config.and_then(|c| c.proton.clone()),
    });
    LaunchSetupView { line, editable, programs: if editable { programs } else { vec![] }, program: current.filter(|_| editable), args: if editable { args } else { String::new() }, note, advanced, emu: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::Source;
    use crate::launch::InstalledVia;
    use crate::launch_plan::{InstallFacts, LaunchConfig, Program};

    fn file(path: &str, rel: &str, size: u64) -> FolderFile {
        FolderFile { path: path.into(), rel: rel.into(), size, executable: true }
    }

    #[test]
    fn candidates_skip_helpers_and_put_the_record_and_the_games_name_first() {
        let files = [
            file(r"C:\G\Hades\unins000.exe", "unins000.exe", 1_000_000),
            file(r"C:\G\Hades\x64\Hades.exe", "x64/Hades.exe", 50_000_000),
            file(r"C:\G\Hades\x64\CrashReporter.exe", "x64/CrashReporter.exe", 9_000_000),
            file(r"C:\G\Hades\Launcher.exe", "Launcher.exe", 60_000_000),
            file(r"C:\G\Hades\_redist\vc_redist.x64.exe", "_redist/vc_redist.x64.exe", 20_000_000),
            file(r"C:\G\Hades\readme.txt", "readme.txt", 10),
        ];
        let c = candidates(&files, "Hades", None, Os::Windows);
        assert_eq!(c.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["x64/Hades.exe", "Launcher.exe"]);
        let c = candidates(&files, "Hades", Some(r"C:\G\Hades\Launcher.exe"), Os::Windows);
        assert_eq!(c[0].rel, "Launcher.exe", "the launcher's own record first");
    }

    #[test]
    fn helpers_are_told_by_whole_words_not_by_letters_inside_a_game_name() {
        let ok = |n: &str| could_be_program(&file(&format!("C:\\G\\{n}"), n, 1), Os::Windows);
        for game in ["Crashlands.exe", "CrashBandicootNSaneTrilogy.exe", "Crash.exe", "Reportage.exe", "Installation.exe"] {
            assert!(ok(game), "{game} is a game");
        }
        for helper in ["UnityCrashHandler64.exe", "dxsetup.exe", "crash_handler.exe", "CrashReporter.exe", "unins000.exe", "setup.exe", "Installer.exe", "updater.exe", "vc_redist.x64.exe", "UE4PrereqSetup_x64.exe", "BugReport.exe", "HelperTool.exe", "DotNetFx.exe"] {
            assert!(!ok(helper), "{helper} is not the game");
        }
        let files = [file("/g/Crashlands.exe", "Crashlands.exe", 10), file("/g/UnityCrashHandler64.exe", "UnityCrashHandler64.exe", 99)];
        assert_eq!(candidates(&files, "Crashlands", None, Os::Windows).iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["Crashlands.exe"]);
    }

    #[test]
    fn on_linux_only_runnable_native_files_count() {
        let mut not_exec = file("/g/x/Game.x86_64", "Game.x86_64", 9);
        not_exec.executable = false;
        let files = [file("/g/x/start.sh", "start.sh", 1), not_exec, file("/g/x/Game.exe", "Game.exe", 99), file("/g/x/lib.so", "lib.so", 99), file("/g/x/data/game", "data/game", 5)];
        let c = candidates(&files, "Game", None, Os::Linux);
        assert_eq!(c.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["data/game", "start.sh", "Game.exe"], "a Windows build runs through Proton, after the native ones");
    }

    fn input<'a>(appid: &'a str, install: &'a InstallFacts, via: Option<&'a InstalledVia>, config: Option<&'a LaunchConfig>, files: &'a [FolderFile]) -> SetupInput<'a> {
        SetupInput { plan: PlanInput { appid, os: Os::Linux, installed_via: via, install, config, umu: false }, game_name: "Celeste", files, protons: &[], lang: crate::i18n::Lang::English }
    }

    #[test]
    fn the_line_says_how_play_starts_and_only_games_moth_starts_are_editable() {
        let none = InstallFacts::default();
        let v = view(&input("1145360", &none, None, None, &[]));
        assert_eq!((v.line.as_str(), v.editable), ("Opens in Steam.", false));
        let via = InstalledVia::Heroic { runner: "gog".into(), app_name: "1".into() };
        let gog = InstallFacts { source: Some(Source::Gog), folder: Some("/g/hades".into()), program: Some(Program::bare("/g/hades/Hades.exe")), xbox_app: None };
        let v = view(&input("gog:1", &gog, Some(&via), None, &[]));
        assert_eq!((v.line.as_str(), v.editable, v.programs.len()), ("Opens in Heroic.", false, 0), "a launcher can start it, so there is nothing to choose");

        let manual = InstallFacts { source: Some(Source::Manual), folder: Some("/g/celeste".into()), program: Some(Program::bare("/g/celeste/Celeste")), xbox_app: None };
        let files = [file("/g/celeste/Celeste", "Celeste", 10)];
        let v = view(&input("local:celeste", &manual, None, None, &files));
        assert_eq!((v.line.as_str(), v.editable, v.program.as_deref(), v.programs.len()), ("Starts Celeste directly.", true, Some("/g/celeste/Celeste"), 1));
        let folder_only = InstallFacts { program: None, ..manual.clone() };
        let v = view(&input("local:celeste", &folder_only, None, None, &files));
        assert_eq!((v.line.as_str(), v.program.as_deref()), ("Choose its program so Moth can start it.", Some("/g/celeste/Celeste")), "the best candidate is preselected");
    }

    #[test]
    fn the_line_the_note_and_the_advanced_labels_leave_in_the_readers_language() {
        let de = |mut i: SetupInput<'_>| {
            i.lang = Lang::German;
            view(&i)
        };
        let none = InstallFacts::default();
        assert_eq!(de(input("1145360", &none, None, None, &[])).line, "Öffnet sich in Steam.");
        let manual = InstallFacts { source: Some(Source::Manual), folder: Some("/g/celeste".into()), program: Some(Program::bare("/g/celeste/Celeste")), xbox_app: None };
        let files = [file("/g/celeste/Celeste", "Celeste", 10)];
        assert_eq!(de(input("local:celeste", &manual, None, None, &files)).line, "Startet Celeste direkt.");
        let folder_only = InstallFacts { program: None, ..manual.clone() };
        assert_eq!(de(input("local:celeste", &folder_only, None, None, &files)).line, "Wähle sein Programm, damit Moth es starten kann.");
        let hades = InstallFacts { source: Some(Source::Manual), folder: Some("/g/hades".into()), program: Some(Program::bare("/g/hades/Hades.exe")), xbox_app: None };
        let v = de(input("local:hades", &hades, None, None, &[]));
        assert_eq!(v.line, "Spielen zeichnet mit einem Timer auf, bis umu-launcher installiert ist.");
        assert_eq!(v.note.as_deref(), Some("Windows-Spiele brauchen umu-launcher, um unter Linux zu starten. Bis dahin nutzt Spielen einen Timer."));
        let a = v.advanced.unwrap();
        assert_eq!((a.title.as_str(), a.env_label.as_str()), ("Erweitert", "Umgebungsvariablen"));
        assert_eq!(a.env_hint, "Eine pro Zeile, etwa DXVK_HUD=fps. Die meisten Spiele brauchen keine.");
        assert_eq!(a.default_proton, "UMU-Proton (von umu-launcher aktuell gehalten)");
        assert_eq!(describe(Lang::German, &LaunchPlan::Url("com.epicgames.launcher://apps/x".into())), "Öffnet sich im Epic Games Launcher.");
        assert_eq!(describe(Lang::German, &LaunchPlan::Timer), "Spielen zeichnet mit einem Timer auf: Moth kann dieses Spiel nicht starten.");
        let emu = |system| emulated_view(Lang::German, String::new(), vec![crate::emulation::EmuChoice { id: "retroarch".into(), label: "RetroArch".into() }], None, system).emu.unwrap().default_label;
        assert_eq!((emu(Some("SNES")), emu(None)), ("Wie die anderen SNES-Spiele".to_string(), "Wie die anderen emulierten Spiele".to_string()));
    }

    #[test]
    fn a_saved_choice_shows_with_its_arguments_and_a_windows_program_on_linux_gets_a_note() {
        let manual = InstallFacts { source: Some(Source::Manual), folder: Some("/g/hades".into()), program: Some(Program::bare("/g/hades/Hades.exe")), xbox_app: None };
        let v = view(&input("local:hades", &manual, None, None, &[]));
        assert_eq!(v.line, "Play records with a timer until umu-launcher is installed.");
        assert!(v.note.unwrap().contains("umu-launcher"));
        assert!(v.advanced.is_some(), "a Windows game on Linux has the Advanced fold");
        let protons = [crate::proton::ProtonChoice { name: "GE-Proton9-20".into(), path: "/c/GE-Proton9-20".into() }];
        let mut with_umu = input("local:hades", &manual, None, None, &[]);
        with_umu.plan.umu = true;
        with_umu.protons = &protons;
        let v = view(&with_umu);
        assert_eq!((v.line.as_str(), v.note), ("Runs through Proton.", None));
        assert_eq!(v.advanced.unwrap().protons.len(), 1);
        let ge = LaunchConfig { program: "/g/hades/Hades.exe".into(), args: vec![], working_dir: None, proton: Some("/c/GE-Proton9-20".into()), env: vec![("DXVK_HUD".into(), "fps".into())], remembered: true };
        with_umu.plan.config = Some(&ge);
        let v = view(&with_umu);
        assert_eq!(v.line, "Runs through GE-Proton9-20 (it didn't start with the default).");
        assert_eq!(v.advanced.unwrap().env, "DXVK_HUD=fps");
        let cfg = LaunchConfig { program: "/g/hades/bin/hades".into(), args: vec!["-w".into(), "Mira K".into()], working_dir: None, proton: None, env: vec![], remembered: false };
        let v = view(&input("local:hades", &manual, None, Some(&cfg), &[]));
        assert_eq!((v.line.as_str(), v.args.as_str(), v.note.as_deref()), ("Starts hades directly.", r#"-w "Mira K""#, None));
        assert_eq!(v.programs[0].label, "bin/hades");
    }
}
