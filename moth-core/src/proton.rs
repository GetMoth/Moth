//! Windows games on Linux, with no setup (Phase 14c). Moth's own path is one command, `umu-run`
//! (umu-launcher): it downloads and updates Proton and the Steam runtime by itself, so Moth keeps
//! no list of versions and asks nothing. Pure: the caller says where umu-run, GameMode and the
//! Proton builds are, and reads `/etc/os-release`.
//!
//! Checked against umu-launcher's README (v1.4.4) and Heroic's source:
//! - `WINEPREFIX` (Moth: `<data>/prefixes/<appid>`), `GAMEID` (default `umu-default`), `STORE`
//!   (`gog`, `egs`, `amazon`, `itchio`, ... or `none`) and `PROTONPATH` (default UMU-Proton).
//! - The umu id comes from `https://umu.openwinecomponents.org/umu_api.php?codename=<id>&store=<store>`,
//!   which answers `[{"title": "...", "umu_id": "umu-..."}]` (what Heroic's `getUmuId` reads).
//! - Packaged as `umu-launcher` on Arch (`pacman`), Nobara (`dnf`) and nixpkgs (since 25.05).

use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::ipc_error::{written, Classified, ErrorCode};
use crate::launch_plan::Program;
use crate::stores::{external_id, Store};

/// umu's own default, used when the umu database has no entry for the game.
pub const DEFAULT_GAMEID: &str = "umu-default";
pub const UMU_API: &str = "https://umu.openwinecomponents.org/umu_api.php";
pub const UMU_RELEASES: &str = "https://github.com/Open-Wine-Components/umu-launcher/releases";

/// umu's store name for a game's store; `none` for a game with no store (hand-added).
pub fn umu_store(appid: &str) -> &'static str {
    match Store::of(appid) {
        Store::Gog => "gog",
        Store::Epic => "egs",
        Store::Itch => "itchio",
        Store::Steam => "steam",
        _ => "none",
    }
}

/// The umu database lookup for a game, when its store is one umu knows.
pub fn lookup_url(appid: &str) -> Option<String> {
    let store = umu_store(appid);
    if store == "none" {
        return None;
    }
    let codename = external_id(appid).to_lowercase();
    let mut url = url::Url::parse(UMU_API).ok()?;
    url.query_pairs_mut().append_pair("codename", &codename).append_pair("store", store);
    Some(url.into())
}

/// The first umu id in the database's answer; `None` when it has none.
pub fn parse_lookup(json: &str) -> Option<String> {
    let rows: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    rows.iter().find_map(|r| r.get("umu_id")?.as_str().map(str::trim).filter(|id| id.starts_with("umu-") && id.len() < 64).map(String::from))
}

/// Environment variable names Moth passes: upper-case letters, digits and `_`.
pub fn env_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') && !name.as_bytes()[0].is_ascii_digit()
}

/// Names Moth sets itself; the person's Advanced list can't override them.
const OWN_NAMES: [&str; 5] = ["WINEPREFIX", "GAMEID", "STORE", "PROTONPATH", "MOTH_LAUNCH"];

fn refused(lang: Lang, english: &str, arg: &str) -> Classified {
    written(ErrorCode::Invalid, tr_with(lang, english, &[arg]))
}

/// "Advanced" environment lines, `NAME=value` one per line; blank lines are skipped. A refusal is
/// written in `lang`.
pub fn parse_env_lines(lang: Lang, text: &str) -> Result<Vec<(String, String)>, Classified> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some((name, value)) = line.split_once('=') else { return Err(refused(lang, "\"{}\" needs a name, = and a value.", line)) };
        let name = name.trim();
        if !env_name_ok(name) {
            return Err(refused(lang, "\"{}\" isn't a variable name: use capital letters, digits and _.", name));
        }
        if OWN_NAMES.contains(&name) {
            return Err(refused(lang, "Moth sets {} itself.", name));
        }
        out.retain(|(n, _)| n != name);
        out.push((name.to_string(), value.to_string()));
    }
    Ok(out)
}

const CODE_RUNNING_NAMES: [&str; 18] = [
    "PATH",
    "BASH_ENV",
    "ENV",
    "GAMEMODERUNEXEC",
    "WINELOADER",
    "WINESERVER",
    "WINEDLLPATH",
    "VK_ADD_LAYER_PATH",
    "VK_ADD_IMPLICIT_LAYER_PATH",
    "VK_LAYER_PATH",
    "VK_INSTANCE_LAYERS",
    "VK_ICD_FILENAMES",
    "VK_DRIVER_FILES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_LAYERS_ENABLE",
    "VK_IMPLICIT_LAYER_PATH",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
];

const CODE_RUNNING_PREFIXES: [&str; 2] = ["LD_", "PYTHON"];

fn runs_code(name: &str) -> bool {
    CODE_RUNNING_NAMES.contains(&name) || CODE_RUNNING_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// What to tell the person before they save variables that make a program run other code, or none when the lines are plain.
pub fn env_warning(lang: Lang, env: &[(String, String)]) -> Option<String> {
    let names: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).filter(|n| runs_code(n)).collect();
    if names.is_empty() {
        return None;
    }
    Some(tr_with(lang, "{} can make the game start other programs or load other code. Save only if you wrote this line yourself.", &[&names.join(", ")]))
}

pub fn env_lines(env: &[(String, String)]) -> String {
    env.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("\n")
}

/// Everything a Proton start needs besides the game's own program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonRun {
    /// Path of `umu-run`.
    pub umu: String,
    /// Path of `gamemoderun`, when Feral's GameMode is installed.
    pub gamemode: Option<String>,
    pub prefix: String,
    pub game_id: String,
    pub store: String,
    /// A Proton build other than umu's default.
    pub proton: Option<String>,
    pub env: Vec<(String, String)>,
}

/// The command Moth runs: no shell, a program and its arguments, plus environment variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// `[gamemoderun] umu-run <game.exe> <args…>` with umu's variables. GameMode is a bonus, never a
/// requirement: without it the game starts as it is.
pub fn command(run: &ProtonRun, game: &Program) -> Command {
    let mut args: Vec<String> = Vec::new();
    let program = match &run.gamemode {
        Some(gm) => {
            args.push(run.umu.clone());
            gm.clone()
        }
        None => run.umu.clone(),
    };
    args.push(game.path.clone());
    args.extend(game.args.iter().cloned());
    let mut env: Vec<(String, String)> = run.env.iter().filter(|(n, _)| env_name_ok(n) && !OWN_NAMES.contains(&n.as_str())).cloned().collect();
    env.push(("WINEPREFIX".into(), run.prefix.clone()));
    env.push(("GAMEID".into(), run.game_id.clone()));
    env.push(("STORE".into(), run.store.clone()));
    if let Some(p) = &run.proton {
        env.push(("PROTONPATH".into(), p.clone()));
    }
    Command { program, args, env }
}

/// A Proton build found on this computer, offered in Advanced and as a fix.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProtonChoice {
    /// "GE-Proton9-20"
    pub name: String,
    pub path: String,
}

/// A folder name that looks like a Proton build (Steam's own "Proton 9.0", GE-Proton, UMU-Proton...).
pub fn looks_like_proton(name: &str) -> bool {
    name.to_ascii_lowercase().contains("proton")
}

/// The name shown for a Proton path: its folder name.
pub fn proton_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// The words for how a Windows game runs on Linux.
pub fn runs_through(lang: Lang, proton: Option<&str>, remembered: bool) -> String {
    match (proton, remembered) {
        (Some(p), true) => tr_with(lang, "Runs through {} (it didn't start with the default).", &[&proton_name(p)]),
        (Some(p), false) => tr_with(lang, "Runs through {}.", &[&proton_name(p)]),
        (None, _) => tr(lang, "Runs through Proton."),
    }
}

/// What `/etc/os-release` says about the distribution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OsRelease {
    pub id: String,
    pub id_like: Vec<String>,
    pub name: String,
}

pub fn parse_os_release(text: &str) -> OsRelease {
    let mut out = OsRelease::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().trim_matches('"').trim_matches('\'');
        match k.trim() {
            "ID" => out.id = v.to_ascii_lowercase(),
            "ID_LIKE" => out.id_like = v.split_whitespace().map(str::to_ascii_lowercase).collect(),
            "PRETTY_NAME" => out.name = v.to_string(),
            "NAME" if out.name.is_empty() => out.name = v.to_string(),
            _ => {}
        }
    }
    out
}

/// The card shown when a Windows game needs umu-launcher and it isn't installed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UmuHelp {
    pub title: String,
    pub body: String,
    /// The install command for this distribution, when its package is known.
    pub command: Option<String>,
    /// Said instead of a command: where to get it.
    pub link: Option<String>,
    pub link_label: String,
    pub copy_label: String,
    pub check_label: String,
    /// Until it is installed, Play keeps the timer.
    pub timer_note: String,
}

/// The install command for a distribution, from umu-launcher's own packaging notes.
fn install_command(os: &OsRelease) -> Option<String> {
    let family = |names: &[&str]| names.iter().any(|n| os.id == *n || os.id_like.iter().any(|l| l == n));
    if family(&["arch"]) {
        Some("sudo pacman -S umu-launcher".into())
    } else if os.id == "nobara" {
        Some("sudo dnf install umu-launcher".into())
    } else if os.id == "nixos" {
        Some("Add pkgs.umu-launcher to environment.systemPackages in your NixOS configuration".into())
    } else {
        None
    }
}

pub fn umu_help(lang: crate::i18n::Lang, os_release: &str) -> UmuHelp {
    let os = parse_os_release(os_release);
    let command = install_command(&os);
    UmuHelp {
        title: crate::i18n::tr(lang, "Windows games need umu-launcher."),
        body: crate::i18n::tr(lang, "It runs Windows games through Proton and updates Proton itself."),
        link: command.is_none().then(|| UMU_RELEASES.to_string()),
        command,
        link_label: crate::i18n::tr(lang, "Get umu-launcher"),
        copy_label: crate::i18n::tr(lang, "Copy"),
        check_label: crate::i18n::tr(lang, "Try again"),
        timer_note: crate::i18n::tr(lang, "Until then, Play records this game with a timer."),
    }
}

/// The one status line in Settings → Tracking (Linux only).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProtonStatus {
    pub line: String,
    pub ok: bool,
    /// "Show details" / "How"
    pub action: String,
}

pub fn status(lang: crate::i18n::Lang, umu_found: bool) -> ProtonStatus {
    if umu_found {
        ProtonStatus { line: tr(lang, "Windows games run through Proton"), ok: true, action: tr(lang, "Show details") }
    } else {
        ProtonStatus { line: tr(lang, "Windows games need umu-launcher"), ok: false, action: tr(lang, "How") }
    }
}

/// What the support check found on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosisIn {
    /// umu-run's version text, when it is installed.
    pub umu: Option<String>,
    pub umu_found: bool,
    /// Vulkan driver files in `/usr/share/vulkan/icd.d` and `/etc/vulkan/icd.d`.
    pub vulkan_drivers: u32,
    /// Free space where the prefixes live.
    pub free_bytes: Option<u64>,
    pub gamemode: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DiagnosisLine {
    pub label: String,
    pub value: String,
    pub ok: bool,
    /// What to do, said once, when the line isn't fine.
    pub fix: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Diagnosis {
    pub title: String,
    pub lines: Vec<DiagnosisLine>,
    /// The card to show when umu-launcher is missing.
    pub help: Option<UmuHelp>,
}

/// Less free space than this where the prefixes live is worth a line: a prefix plus Proton's files
/// need a few GB.
pub const LOW_DISK_BYTES: u64 = 5 * 1024 * 1024 * 1024;

fn gb(lang: crate::i18n::Lang, bytes: u64) -> String {
    let n = crate::i18n::decimal(lang, bytes as f64 / 1024.0 / 1024.0 / 1024.0, 1);
    crate::i18n::tr_with(lang, "{} GB free", &[&n])
}

pub fn diagnosis(lang: crate::i18n::Lang, d: &DiagnosisIn, os_release: &str) -> Diagnosis {
    let line = |label: &str, value: String, ok: bool, fix: Option<String>| DiagnosisLine { label: label.into(), value, ok, fix: if ok { None } else { fix } };
    let found = tr(lang, "Found");
    let umu = match (&d.umu, d.umu_found) {
        (Some(v), true) => line("umu-launcher", tr_with(lang, "Found · {}", &[v]), true, None),
        (None, true) => line("umu-launcher", found.clone(), true, None),
        _ => line("umu-launcher", tr(lang, "Not installed"), false, Some(tr(lang, "Install it with the command below."))),
    };
    let vulkan = if d.vulkan_drivers > 0 {
        line("Vulkan", tr(lang, "Available"), true, None)
    } else {
        line("Vulkan", tr(lang, "No Vulkan driver found"), false, Some(tr(lang, "Install your graphics card's Vulkan driver (Mesa for AMD and Intel, NVIDIA driver for NVIDIA).")))
    };
    let disk_label = tr(lang, "Disk space for Windows games");
    let disk = match d.free_bytes {
        Some(b) if b >= LOW_DISK_BYTES => line(&disk_label, gb(lang, b), true, None),
        Some(b) => line(&disk_label, gb(lang, b), false, Some(tr(lang, "Free a few GB where Moth keeps its data. Proton files need room."))),
        None => line(&disk_label, tr(lang, "Unknown"), true, None),
    };
    let gamemode = if d.gamemode { line("GameMode", found, true, None) } else { line("GameMode", tr(lang, "Optional, not installed"), true, None) };
    Diagnosis { title: tr(lang, "Windows games support"), lines: vec![umu, vulkan, disk, gamemode], help: (!d.umu_found).then(|| umu_help(lang, os_release)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lookup_asks_by_store_and_lower_case_codename() {
        assert_eq!(lookup_url("gog:1207658924").as_deref(), Some("https://umu.openwinecomponents.org/umu_api.php?codename=1207658924&store=gog"));
        assert_eq!(lookup_url("epic:Catnip").as_deref(), Some("https://umu.openwinecomponents.org/umu_api.php?codename=catnip&store=egs"));
        assert_eq!(lookup_url("local:celeste"), None);
        assert_eq!(umu_store("itch:42"), "itchio");
        assert_eq!(parse_lookup(r#"[{"title":"Borderlands 3","umu_id":"umu-397540"}]"#).as_deref(), Some("umu-397540"));
        assert_eq!(parse_lookup("[]"), None);
        assert_eq!(parse_lookup(r#"[{"umu_id":"rm -rf"}]"#), None, "only umu ids");
    }

    #[test]
    fn the_command_is_umu_run_with_its_variables_and_gamemode_when_present() {
        let game = Program { path: "/g/Hades/Hades.exe".into(), args: vec!["-dx11".into()], working_dir: None };
        let mut run = ProtonRun { umu: "/usr/bin/umu-run".into(), gamemode: None, prefix: "/d/prefixes/local_hades".into(), game_id: DEFAULT_GAMEID.into(), store: "none".into(), proton: None, env: vec![("DXVK_HUD".into(), "fps".into()), ("WINEPREFIX".into(), "/evil".into())] };
        let c = command(&run, &game);
        assert_eq!(c.program, "/usr/bin/umu-run");
        assert_eq!(c.args, ["/g/Hades/Hades.exe", "-dx11"]);
        assert!(c.env.contains(&("WINEPREFIX".into(), "/d/prefixes/local_hades".into())) && !c.env.contains(&("WINEPREFIX".into(), "/evil".into())));
        assert!(c.env.contains(&("DXVK_HUD".into(), "fps".into())) && c.env.contains(&("GAMEID".into(), "umu-default".into())));
        assert!(!c.env.iter().any(|(n, _)| n == "PROTONPATH"));
        run.gamemode = Some("/usr/bin/gamemoderun".into());
        run.proton = Some("/home/m/.steam/steam/compatibilitytools.d/GE-Proton9-20".into());
        let c = command(&run, &game);
        assert_eq!((c.program.as_str(), c.args[0].as_str()), ("/usr/bin/gamemoderun", "/usr/bin/umu-run"));
        assert!(c.env.contains(&("PROTONPATH".into(), "/home/m/.steam/steam/compatibilitytools.d/GE-Proton9-20".into())));
    }

    #[test]
    fn advanced_lines_are_checked() {
        assert_eq!(parse_env_lines(Lang::English, "DXVK_HUD=fps\n\nPROTON_USE_WINED3D=1\nDXVK_HUD=full").unwrap(), [("PROTON_USE_WINED3D".to_string(), "1".to_string()), ("DXVK_HUD".to_string(), "full".to_string())]);
        assert!(parse_env_lines(Lang::English, "lower=1").is_err());
        assert!(parse_env_lines(Lang::English, "NOVALUE").is_err());
        assert!(parse_env_lines(Lang::English, "WINEPREFIX=/x").unwrap_err().message.contains("Moth sets"));
        assert!(parse_env_lines(Lang::English, "A B=1").is_err());
        assert!(!env_name_ok("1A") && env_name_ok("A1_B"));
        assert_eq!(env_warning(Lang::English, &parse_env_lines(Lang::English, "DXVK_HUD=fps").unwrap()), None);
        for name in ["BASH_ENV", "GAMEMODERUNEXEC", "PYTHONHOME", "PYTHONUSERBASE", "WINEDLLPATH", "VK_LAYER_PATH", "VK_ICD_FILENAMES", "LD_DEBUG", "PYTHONINSPECT"] {
            assert!(env_warning(Lang::English, &parse_env_lines(Lang::English, &format!("{name}=/tmp/x")).unwrap()).is_some(), "{name} does not warn");
        }
        let warned = env_warning(Lang::English, &parse_env_lines(Lang::English, "DXVK_HUD=fps\nLD_PRELOAD=/tmp/x.so\nPATH=/tmp").unwrap()).unwrap();
        assert!(warned.starts_with("LD_PRELOAD, PATH can make"));
        assert_eq!(env_lines(&parse_env_lines(Lang::English, "A=1\nB=x=y").unwrap()), "A=1\nB=x=y");
    }

    #[test]
    fn the_install_command_fits_the_distribution() {
        assert_eq!(umu_help(crate::i18n::Lang::English, "ID=cachyos\nID_LIKE=arch\n").command.as_deref(), Some("sudo pacman -S umu-launcher"));
        assert_eq!(umu_help(crate::i18n::Lang::English, "ID=arch").command.as_deref(), Some("sudo pacman -S umu-launcher"));
        assert_eq!(umu_help(crate::i18n::Lang::English, "ID=nobara\nID_LIKE=\"rhel centos fedora\"").command.as_deref(), Some("sudo dnf install umu-launcher"));
        assert!(umu_help(crate::i18n::Lang::English, "ID=nixos").command.unwrap().contains("pkgs.umu-launcher"));
        let ubuntu = umu_help(crate::i18n::Lang::English, "ID=ubuntu\nID_LIKE=debian");
        assert_eq!((ubuntu.command, ubuntu.link.as_deref()), (None, Some(UMU_RELEASES)));
        assert_eq!(parse_os_release("PRETTY_NAME=\"Fedora Linux 41\"\nID=fedora").name, "Fedora Linux 41");
    }

    #[test]
    fn the_diagnosis_says_what_to_do_once_per_line_that_isnt_fine() {
        let d = diagnosis(crate::i18n::Lang::English, &DiagnosisIn { umu: Some("1.4.4".into()), umu_found: true, vulkan_drivers: 2, free_bytes: Some(80 * 1024 * 1024 * 1024), gamemode: false }, "ID=arch");
        assert!(d.lines.iter().all(|l| l.ok && l.fix.is_none()));
        assert_eq!(d.lines[0].value, "Found · 1.4.4");
        assert_eq!(d.lines[3].value, "Optional, not installed");
        assert!(d.help.is_none());
        let bad = diagnosis(crate::i18n::Lang::English, &DiagnosisIn { umu: None, umu_found: false, vulkan_drivers: 0, free_bytes: Some(1024), gamemode: true }, "ID=arch");
        assert_eq!(bad.lines.iter().filter(|l| l.fix.is_some()).count(), 3);
        assert!(bad.help.is_some());
    }

    #[test]
    fn the_status_line_and_names() {
        assert!(status(crate::i18n::Lang::English, true).ok && !status(crate::i18n::Lang::English, false).ok);
        assert_eq!(status(crate::i18n::Lang::English, false).line, "Windows games need umu-launcher");
        assert_eq!(proton_name("/x/compatibilitytools.d/GE-Proton9-20/"), "GE-Proton9-20");
        assert_eq!(runs_through(Lang::English, Some("/x/GE-Proton9-20"), true), "Runs through GE-Proton9-20 (it didn't start with the default).");
        assert_eq!(runs_through(Lang::English, None, false), "Runs through Proton.");
        for (german, english) in [(runs_through(Lang::German, Some("/x/GE"), true), "Runs through GE (it didn't start with the default)."), (runs_through(Lang::German, Some("/x/GE"), false), "Runs through GE."), (runs_through(Lang::German, None, false), "Runs through Proton.")] {
            assert_ne!(german, english, "the line is in the reader's language");
        }
        assert!(runs_through(Lang::German, Some("/x/GE-Proton9-20"), false).contains("GE-Proton9-20"));
        assert!(looks_like_proton("Proton 9.0") && looks_like_proton("GE-Proton9-20") && !looks_like_proton("wine-ge"));
    }
}
