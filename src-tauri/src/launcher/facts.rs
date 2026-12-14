use std::path::{Path, PathBuf};

use moth_core::i18n::{tr, tr_with};
use moth_core::installed::programs::check_launch_text;
use moth_core::installed::Source;
use moth_core::launch_plan::{self, failure_reason, InstallFacts, Program, SpawnError, StartOutcome};
use moth_core::start_failure::{Cause, StartFix};
use moth_core::stores::{external_id, Store};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;


/// What a failed start tells the screen.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LaunchFailure {
    pub appid: String,
    pub name: String,
    /// One sentence: why it didn't start.
    pub reason: String,
    pub cause: Cause,
    /// What to try, best first (Phase 14c): the card shows the first and folds the rest.
    pub fixes: Vec<StartFix>,
}

/// The first start of a program the person picked by hand asks once.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct StartConfirm {
    pub file: String,
    pub folder: String,
}

/// The `goggame-<id>.info` file in a GOG install folder: the one for this game's id first, else any.
pub(super) fn gog_info(folder: &Path, gog_id: &str) -> Option<String> {
    let wanted = format!("goggame-{gog_id}.info");
    let exact = folder.join(&wanted);
    if let Some(info) = crate::installed_scan::read_capped(&exact) {
        return Some(info);
    }
    let entries = std::fs::read_dir(folder).ok()?;
    let name = entries.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("goggame-") && n.ends_with(".info")).min()?;
    crate::installed_scan::read_capped(&folder.join(name))
}

/// What Moth knows about where `appid` is installed, for the launch plan.
pub fn facts(conn: &Connection, appid: &str) -> anyhow::Result<InstallFacts> {
    let row: Option<(String, Option<String>)> = conn.query_row("SELECT source, path FROM installed_games WHERE appid = ?1", [appid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((source, path)) = row else { return Ok(InstallFacts::default()) };
    let source = Source::from_id(&source);
    let Some(path) = path else { return Ok(InstallFacts { source, ..Default::default() }) };
    if source == Some(Source::Manual) {
        let program: Option<String> = conn.query_row("SELECT path FROM exe_paths WHERE appid = ?1", [appid], |r| r.get(0)).optional()?;
        if program.as_deref() == Some(path.as_str()) && Path::new(&path).is_file() {
            let folder = Path::new(&path).parent().map(|p| p.to_string_lossy().into_owned());
            return Ok(InstallFacts { source, folder, program: Some(Program::bare(path)), xbox_app: None });
        }
        return Ok(InstallFacts { source, folder: Some(path), program: None, xbox_app: None });
    }
    let program = (Store::of(appid) == Store::Gog).then(|| gog_info(Path::new(&path), external_id(appid))).flatten().and_then(|info| launch_plan::gog_play_task(&info, &path));
    let xbox_app = (source == Some(Source::Xbox)).then(|| xbox_app(Path::new(&path))).flatten();
    Ok(InstallFacts { source, folder: Some(path), program, xbox_app })
}

/// An Xbox / Microsoft Store game's Xbox-app start (`shell:AppsFolder\<family>!<app>`), from its
/// package manifest (Phase 14d).
pub fn xbox_app(folder: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let manifest = ["Content/appxmanifest.xml", "appxmanifest.xml"].iter().find_map(|f| crate::installed_scan::read_capped(&folder.join(f)))?;
    let identity = moth_core::handoff::package_identity(&manifest)?;
    let utf16: Vec<u8> = identity.publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let digest = Sha256::digest(&utf16);
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest[..8]);
    Some(moth_core::handoff::xbox_app_url(&identity, &moth_core::handoff::publisher_id(first)))
}

/// Whether the person already said yes to starting this program for this game.
pub fn trusted(conn: &Connection, appid: &str, program: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row("SELECT 1 FROM launch_trust WHERE appid = ?1 AND program = ?2", params![appid, program], |_| Ok(())).optional()?.is_some())
}

pub fn trust(conn: &Connection, appid: &str, program: &str) -> anyhow::Result<()> {
    conn.execute("INSERT OR IGNORE INTO launch_trust (appid, program, at) VALUES (?1, ?2, ?3)", params![appid, program, chrono::Utc::now().to_rfc3339()])?;
    Ok(())
}

/// A program the person picked by hand (not one a launcher's record named) asks once before it starts.
pub fn needs_confirm(conn: &Connection, appid: &str, install: &InstallFacts, program: &Program) -> anyhow::Result<Option<StartConfirm>> {
    if install.source != Some(Source::Manual) || trusted(conn, appid, &program.path)? {
        return Ok(None);
    }
    let folder = Path::new(&program.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Some(StartConfirm { file: program.file_name().to_string(), folder }))
}

pub(super) fn spawn_error(e: &std::io::Error) -> SpawnError {
    match e.kind() {
        std::io::ErrorKind::NotFound => SpawnError::NotFound,
        std::io::ErrorKind::PermissionDenied => SpawnError::NotAllowed,
        _ => SpawnError::Other,
    }
}

pub(super) fn reason_now(lang: moth_core::i18n::Lang, err: SpawnError, file: &str) -> String {
    failure_reason(lang, &StartOutcome { spawn_error: Some(err), secs: 0.0, exit_ok: false, log_tail: "" }, file)
}

/// Why `checked_program` refused a program: the English sentence, which picks the error code, and the
/// same sentence in the reader's language, which is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramRefusal {
    pub english: String,
    pub text: String,
}

impl ProgramRefusal {
    fn new(lang: moth_core::i18n::Lang, say: impl Fn(moth_core::i18n::Lang) -> String) -> ProgramRefusal {
        ProgramRefusal { english: say(moth_core::i18n::Lang::English), text: say(lang) }
    }

    /// The command error: classified on the English sentence, showing the translated one.
    pub fn ipc(self) -> crate::ipc::IpcError {
        crate::ipc::IpcError::from(moth_core::ipc_error::written(moth_core::ipc_error::classify(&self.english).code, self.text))
    }
}

impl From<ProgramRefusal> for String {
    fn from(r: ProgramRefusal) -> String {
        r.text
    }
}

fn resolve(test: &'static str, path: &Path) -> Option<PathBuf> {
    if crate::flatpak::sandboxed() {
        return crate::flatpak::host_resolve(test, path);
    }
    std::fs::canonicalize(path).ok().filter(|p| if test == "-f" { p.is_file() } else { p.is_dir() })
}

/// The safety checks, right before starting: the file still exists, is still inside the folder Moth
/// recorded for the game, and is not a shell or a system program. Answers the resolved path.
pub fn checked_program(lang: moth_core::i18n::Lang, program: &Program, folder: Option<&str>) -> Result<PathBuf, ProgramRefusal> {
    let file = program.file_name().to_string();
    let resolved = resolve("-f", Path::new(&program.path)).ok_or_else(|| ProgramRefusal::new(lang, |l| reason_now(l, SpawnError::NotFound, &file)))?;
    let shown = crate::installed_scan::strip_verbatim(&resolved.to_string_lossy());
    check_launch_text(&shown).map_err(|_| ProgramRefusal::new(lang, |l| tr_with(l, "Moth won't start {}: it isn't a game's own program.", &[file.as_str()])))?;
    if let Some(folder) = folder {
        let root = resolve("-d", Path::new(folder)).ok_or_else(|| ProgramRefusal::new(lang, |l| tr(l, "The game's folder is no longer there.")))?;
        if !resolved.starts_with(&root) {
            return Err(ProgramRefusal::new(lang, |l| tr_with(l, "{} is no longer inside the game's folder.", &[file.as_str()])));
        }
    }
    Ok(resolved)
}

/// An emulator Moth starts for an emulated game: a real file, resolved, and not a shell or an
/// interpreter. Unlike a game's program it may live in the system's own folders (`/usr/bin/retroarch`,
/// `/usr/bin/flatpak`), and it has no game folder to stay inside.
pub fn checked_emulator(lang: moth_core::i18n::Lang, path: &str) -> Result<PathBuf, ProgramRefusal> {
    let program = Program::bare(path);
    let file = program.file_name().to_string();
    let resolved = resolve("-f", Path::new(path)).ok_or_else(|| ProgramRefusal::new(lang, |l| reason_now(l, SpawnError::NotFound, &file)))?;
    let shown = crate::installed_scan::strip_verbatim(&resolved.to_string_lossy());
    match check_launch_text(&shown) {
        Ok(()) | Err(moth_core::installed::programs::ProgramProblem::SystemProgram) => Ok(resolved),
        Err(_) => Err(ProgramRefusal::new(lang, |l| tr_with(l, "Moth won't start {}: it isn't a game's own program.", &[file.as_str()]))),
    }
}

pub(super) fn working_dir(program: &Program, resolved: &Path, folder: Option<&str>) -> PathBuf {
    let own = || resolved.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let Some(wd) = program.working_dir.as_deref() else { return own() };
    let (Some(wd), Some(root)) = (resolve("-d", Path::new(wd)), folder.and_then(|f| resolve("-d", Path::new(f)))) else { return own() };
    if wd.starts_with(&root) {
        wd
    } else {
        own()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::test_support::*;

    #[cfg(unix)]
    #[test]
    fn an_emulator_may_be_a_system_program_but_never_a_shell_or_a_missing_file() {
        let which = |name: &str| String::from_utf8(std::process::Command::new("sh").arg("-c").arg(format!("command -v {name}")).output().unwrap().stdout).unwrap().trim().to_string();
        let lang = moth_core::i18n::Lang::English;
        let sleep = which("sleep");
        assert_eq!(checked_emulator(lang, &sleep).unwrap(), std::fs::canonicalize(&sleep).unwrap(), "resolved, wherever the system keeps it");
        assert!(checked_emulator(lang, &which("sh")).is_err(), "a shell is no emulator");
        assert!(checked_emulator(lang, "/no/such/retroarch").is_err());
        assert!(checked_emulator(lang, "/tmp").is_err(), "a folder is not a program");
    }

    #[test]
    fn a_refusal_takes_its_code_from_the_english_and_shows_the_translation() {
        use moth_core::ipc_error::ErrorCode;
        let ipc = ProgramRefusal { english: "Game.exe not found".into(), text: "Game.exe introuvable".into() }.ipc();
        assert_eq!((ipc.code, ipc.message.as_str()), (ErrorCode::NotFound, "Game.exe introuvable"));
        let swapped = ProgramRefusal { english: "Game.exe introuvable".into(), text: "Game.exe not found".into() }.ipc();
        assert_eq!(swapped.code, ErrorCode::Internal, "the shown text is never read for the code");
    }

    #[test]
    fn the_program_must_still_be_inside_its_folder_and_not_a_shell() {
        let dir = temp("check");
        let game = dir.join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("run-game"), b"").unwrap();
        std::fs::write(dir.join("outside"), b"").unwrap();
        let folder = game.to_string_lossy().into_owned();
        assert!(checked_program(moth_core::i18n::Lang::English, &Program::bare(game.join("run-game").to_string_lossy()), Some(&folder)).is_ok());
        let err = checked_program(moth_core::i18n::Lang::English, &Program::bare(dir.join("outside").to_string_lossy()), Some(&folder)).unwrap_err().text;
        assert_eq!(err, "outside is no longer inside the game's folder.");
        let gone = checked_program(moth_core::i18n::Lang::English, &Program::bare(game.join("missing").to_string_lossy()), Some(&folder)).unwrap_err().text;
        assert_eq!(gone, "missing is no longer in its folder.");
        let lang = moth_core::i18n::Lang::German;
        let german = checked_program(lang, &Program::bare(game.join("missing").to_string_lossy()), Some(&folder)).unwrap_err().text;
        assert_eq!(german, reason_now(lang, SpawnError::NotFound, "missing"));
        assert_ne!(german, gone);
        assert_eq!(checked_program(lang, &Program::bare(game.join("missing").to_string_lossy()), Some(&folder)).unwrap_err().english, gone, "the English sentence stays for the error code");
        let outside = checked_program(lang, &Program::bare(dir.join("outside").to_string_lossy()), Some(&folder)).unwrap_err().text;
        assert_eq!(outside, tr_with(lang, "{} is no longer inside the game's folder.", &["outside"]));
        assert_ne!(outside, err);
        let no_folder = checked_program(lang, &Program::bare(game.join("run-game").to_string_lossy()), Some(&dir.join("gone").to_string_lossy())).unwrap_err().text;
        assert_eq!(no_folder, tr(lang, "The game's folder is no longer there."));
        assert_ne!(no_folder, "The game's folder is no longer there.");
        std::fs::write(game.join("bash"), b"").unwrap();
        assert!(checked_program(moth_core::i18n::Lang::English, &Program::bare(game.join("bash").to_string_lossy()), Some(&folder)).unwrap_err().text.contains("isn't a game's own program"));
        let shell = checked_program(lang, &Program::bare(game.join("bash").to_string_lossy()), Some(&folder)).unwrap_err().text;
        assert_eq!(shell, tr_with(lang, "Moth won't start {}: it isn't a game's own program.", &["bash"]));
        assert!(!shell.contains("isn't a game's own program"), "{shell}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn install_facts_come_from_the_installed_row_the_hand_picked_program_and_gogs_info_file() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("facts");
        std::fs::write(dir.join("start-game"), b"").unwrap();
        let program = dir.join("start-game").to_string_lossy().into_owned();
        crate::installed_store::mark_manual(&conn, "local:x", Some(&program), "2026-10-16").unwrap();
        crate::repo::set_exe_path(&conn, "local:x", &program).unwrap();
        let f = facts(&conn, "local:x").unwrap();
        assert_eq!((f.source, f.program.as_ref().map(|p| p.path.as_str()), f.folder.as_deref()), (Some(Source::Manual), Some(program.as_str()), Some(dir.to_string_lossy().as_ref())));

        let gog = dir.join("Hades");
        std::fs::create_dir_all(&gog).unwrap();
        std::fs::write(gog.join("goggame-1207658924.info"), r#"{"playTasks":[{"category":"game","isPrimary":true,"path":"Hades","arguments":"-x","type":"FileTask"}]}"#).unwrap();
        conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES ('gog:1207658924', 'gog', ?1, 'd', 'd')", [gog.to_string_lossy()]).unwrap();
        let g = facts(&conn, "gog:1207658924").unwrap();
        assert_eq!(g.program.unwrap(), Program { path: gog.join("Hades").to_string_lossy().into_owned(), args: vec!["-x".into()], working_dir: None });
        assert_eq!(facts(&conn, "local:none").unwrap(), InstallFacts::default());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_xbox_games_app_id_comes_from_its_manifest() {
        let dir = temp("xbox");
        std::fs::create_dir_all(dir.join("Content")).unwrap();
        std::fs::write(
            dir.join("Content/appxmanifest.xml"),
            r#"<Package><Identity Name="Microsoft.624F8B84B80" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1"/><Applications><Application Id="Game"/></Applications></Package>"#,
        )
        .unwrap();
        assert_eq!(xbox_app(&dir).as_deref(), Some(r"shell:AppsFolder\Microsoft.624F8B84B80_8wekyb3d8bbwe!Game"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_hand_picked_program_asks_once() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let manual = InstallFacts { source: Some(Source::Manual), folder: Some("/g".into()), program: Some(Program::bare("/g/run-game")), xbox_app: None };
        let p = manual.program.clone().unwrap();
        assert_eq!(needs_confirm(&conn, "local:x", &manual, &p).unwrap(), Some(StartConfirm { file: "run-game".into(), folder: "/g".into() }));
        trust(&conn, "local:x", "/g/run-game").unwrap();
        assert_eq!(needs_confirm(&conn, "local:x", &manual, &p).unwrap(), None);
        let gog = InstallFacts { source: Some(Source::Gog), ..manual.clone() };
        assert_eq!(needs_confirm(&conn, "gog:1", &gog, &p).unwrap(), None, "a launcher's own record needs no question");
    }
}
