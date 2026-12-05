//! Save backups through Ludusavi (G7). Moth keeps no save database of its own: it finds Ludusavi
//! (github.com/mtkennerly/ludusavi, MIT), asks it to back up one game after a session ends or when
//! the card's "Back up now" is pressed, and remembers the answer per game. Restoring and deleting
//! stay in Ludusavi. Pure: where to look, the arguments, reading Ludusavi's `--api` answers, when a
//! backup is due and every word the card and Settings show. Running the program is
//! `src-tauri/src/save_backups.rs`; see src-tauri/README.md "Save backups through Ludusavi".
//!
//! The answers follow Ludusavi's documented `--api` output (`docs/schema/general-output.yaml`,
//! `src/report.rs`, read 2026-11-14): `{"errors": {...}, "overall": {...}, "games": {<title>: ...}}`.
//! Fields that are false or empty are left out by Ludusavi, so every one is optional here.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::connector_state::relative_age;
use crate::i18n::{decimal, tr, tr_with, Lang};
use crate::launch::Os;
use crate::live::{EndReason, LiveSource};
use crate::stores::{external_id, Store};

/// Ludusavi's home page, for the "isn't found" line. Moth downloads nothing.
pub const PAGE: &str = "https://github.com/mtkennerly/ludusavi";
pub const FLATPAK_ID: &str = "com.github.mtkennerly.ludusavi";
/// The device-local Settings switch "Back up saves after playing" (off out of the box).
pub const TOGGLE_KEY: &str = "backup_saves";
/// How long each run may take before it is stopped. A first `find` may download Ludusavi's manifest.
pub const FIND_TIMEOUT_SECS: u64 = 120;
pub const BACKUP_TIMEOUT_SECS: u64 = 600;
pub const LIST_TIMEOUT_SECS: u64 = 30;
pub const VERSION_TIMEOUT_SECS: u64 = 10;
/// Two sessions of one game ending closer together than this get one backup.
pub const MIN_GAP_SECS: i64 = 120;
/// An answer longer than this is not read.
pub const MAX_ANSWER_BYTES: usize = 16 << 20;

/// The program's file name on this system.
pub fn program_name(os: Os) -> &'static str {
    if os == Os::Windows {
        "ludusavi.exe"
    } else {
        "ludusavi"
    }
}

/// How the Ludusavi Moth uses was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    /// The person picked the program in Settings.
    Chosen,
    /// On `PATH`.
    Path,
    /// One of the usual install places (`places`).
    Place,
    /// Installed from Flathub; started with `flatpak run`.
    Flatpak,
}

/// A usual install place: a program file, or (for Flatpak) the folder whose presence means it is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub flatpak: bool,
}

/// The usual install places beyond `PATH`, in the order they are tried: Cargo and `~/.local/bin` on
/// Linux, then Flathub's per-user and system installs; Winget's link, Scoop and Cargo on Windows.
/// The installation guide lists these (`docs/help/installation.md`). macOS is not a target.
pub fn places(os: Os, home: Option<&str>, local_app_data: Option<&str>) -> Vec<Place> {
    let file = |path: String| Place { path, flatpak: false };
    let mut out = Vec::new();
    match os {
        Os::Windows => {
            if let Some(local) = local_app_data.filter(|l| !l.is_empty()) {
                out.push(file(format!("{local}\\Microsoft\\WinGet\\Links\\ludusavi.exe")));
                out.push(file(format!("{local}\\Microsoft\\WinGet\\Packages\\mtkennerly.ludusavi_Microsoft.Winget.Source_8wekyb3d8bbwe\\ludusavi.exe")));
            }
            if let Some(home) = home.filter(|h| !h.is_empty()) {
                out.push(file(format!("{home}\\scoop\\shims\\ludusavi.exe")));
                out.push(file(format!("{home}\\scoop\\apps\\ludusavi\\current\\ludusavi.exe")));
                out.push(file(format!("{home}\\.cargo\\bin\\ludusavi.exe")));
            }
        }
        Os::Linux => {
            if let Some(home) = home.filter(|h| !h.is_empty()) {
                out.push(file(format!("{home}/.cargo/bin/ludusavi")));
                out.push(file(format!("{home}/.local/bin/ludusavi")));
                out.push(Place { path: format!("{home}/.local/share/flatpak/app/{FLATPAK_ID}"), flatpak: true });
            }
            out.push(Place { path: format!("/var/lib/flatpak/app/{FLATPAK_ID}"), flatpak: true });
        }
        Os::Mac => {}
    }
    out
}

/// Whether a game can have saves on a PC that Ludusavi would know: not a console title, an emulated
/// game or a phone game.
pub fn has_pc_saves(appid: &str) -> bool {
    !matches!(Store::of(appid), Store::PlayStation | Store::Switch | Store::Emulated) && !appid.starts_with("phone:")
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
}

/// `find`: Ludusavi's title for a game. The Steam or GOG id wins over the name (Ludusavi tries the
/// id, then the exact name, then the name with case, "edition" and year suffixes and some symbols
/// ignored). `--backup` keeps to titles it knows how to back up. `--try-manifest-update` lets it
/// answer offline from the manifest it already has.
pub fn find_args(appid: &str, name: &str) -> Vec<String> {
    let mut out = strings(&["--try-manifest-update", "find", "--api", "--backup", "--normalized"]);
    let id = external_id(appid);
    let flag = match Store::of(appid) {
        Store::Steam => Some("--steam-id"),
        Store::Gog => Some("--gog-id"),
        _ => None,
    };
    if let Some(flag) = flag.filter(|_| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())) {
        out.push(flag.to_string());
        out.push(id.to_string());
    }
    out.push("--".into());
    out.push(name.to_string());
    out
}

/// `backup` of that one title, into the backup folder set in Ludusavi, without its confirmation prompt.
pub fn backup_args(title: &str) -> Vec<String> {
    let mut out = strings(&["--try-manifest-update", "backup", "--api", "--force", "--"]);
    out.push(title.to_string());
    out
}

/// `backups`: where that title's backups are.
pub fn backups_args(title: &str) -> Vec<String> {
    let mut out = strings(&["--no-manifest-update", "backups", "--api", "--"]);
    out.push(title.to_string());
    out
}

/// The version from `ludusavi --version` ("ludusavi 0.31.0"); `None` when the program isn't Ludusavi.
pub fn version_of(stdout: &str) -> Option<String> {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let (name, version) = line.split_once(char::is_whitespace)?;
    let version = version.trim();
    (name.eq_ignore_ascii_case("ludusavi") && version.starts_with(|c: char| c.is_ascii_digit())).then(|| version.to_string())
}

fn document(stdout: &str) -> Option<Value> {
    let text = stdout.trim();
    if text.is_empty() || text.len() > MAX_ANSWER_BYTES {
        return None;
    }
    serde_json::from_str::<Value>(text).ok().filter(Value::is_object)
}

fn unknown_games(doc: &Value) -> bool {
    doc.pointer("/errors/unknownGames").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
}

/// What `find` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Found(String),
    /// Ludusavi doesn't know the game (`errors.unknownGames`, or no title).
    Unknown,
    /// No JSON: blank, cut off or not Ludusavi's.
    Unreadable,
}

/// The best-scored title of a `find --api` answer (`{"games": {"Title": {"score": 1.0}}}`); on a tie
/// the first by name.
pub fn parse_find(stdout: &str) -> Lookup {
    let Some(doc) = document(stdout) else { return Lookup::Unreadable };
    let Some(games) = doc.get("games").and_then(Value::as_object) else { return Lookup::Unreadable };
    let score = |v: &Value| v.get("score").and_then(Value::as_f64).unwrap_or(0.0);
    let mut best: Option<(&String, f64)> = None;
    for (title, v) in games {
        let s = score(v);
        if best.is_none_or(|(t, b)| s > b || (s == b && title < t)) {
            best = Some((title, s));
        }
    }
    match best {
        Some((title, _)) if !title.trim().is_empty() => Lookup::Found(title.clone()),
        _ => Lookup::Unknown,
    }
}

/// What `backup` answered for the one game asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupAnswer {
    /// Backed up (or unchanged since the last backup, which Ludusavi doesn't copy again).
    Saved { files: u32, bytes: u64 },
    /// Some files or registry keys failed; the rest were backed up.
    Partial { files: u32, bytes: u64, failed: u32 },
    /// Ludusavi knows the game but found no saves on this computer.
    NoSaves,
    Unknown,
    /// Turned off in Ludusavi's game list (`decision: "Ignored"`).
    Ignored,
    /// Ludusavi stopped before it got to the game (`decision: "Cancelled"`, or any other answer that isn't "Processed").
    Cancelled,
    Unreadable,
}

fn count_entries(entries: Option<&Value>) -> (u32, u64, u32) {
    let Some(map) = entries.and_then(Value::as_object) else { return (0, 0, 0) };
    let flag = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let (mut done, mut bytes, mut failed) = (0u32, 0u64, 0u32);
    for v in map.values().filter(|v| !flag(v, "ignored")) {
        if flag(v, "failed") {
            failed += 1;
        } else {
            done += 1;
            bytes += v.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        }
    }
    (done, bytes, failed)
}

/// Reads a `backup --api` answer for `title`. Files that Ludusavi ignored don't count; registry keys
/// (Windows) count as saved items but not as files.
pub fn parse_backup(stdout: &str, title: &str) -> BackupAnswer {
    let Some(doc) = document(stdout) else { return BackupAnswer::Unreadable };
    if unknown_games(&doc) {
        return BackupAnswer::Unknown;
    }
    let Some(games) = doc.get("games").and_then(Value::as_object) else { return BackupAnswer::Unreadable };
    let game = games.get(title).or_else(|| (games.len() == 1).then(|| games.values().next()).flatten());
    let Some(game) = game else { return BackupAnswer::NoSaves };
    match game.get("decision").and_then(Value::as_str) {
        Some("Processed") | None => {}
        Some("Ignored") => return BackupAnswer::Ignored,
        Some(_) => return BackupAnswer::Cancelled,
    }
    let (files, bytes, failed_files) = count_entries(game.get("files"));
    let (keys, _, failed_keys) = count_entries(game.get("registry"));
    let failed = failed_files + failed_keys;
    if failed > 0 {
        BackupAnswer::Partial { files, bytes, failed }
    } else if files == 0 && keys == 0 {
        BackupAnswer::NoSaves
    } else {
        BackupAnswer::Saved { files, bytes }
    }
}

/// The folder of a `backups --api` answer (`games.<title>.backupPath`).
pub fn parse_backup_folder(stdout: &str, title: &str) -> Option<String> {
    let doc = document(stdout)?;
    let games = doc.get("games")?.as_object()?;
    let game = games.get(title).or_else(|| (games.len() == 1).then(|| games.values().next()).flatten())?;
    game.get("backupPath")?.as_str().map(str::trim).filter(|p| !p.is_empty()).map(str::to_string)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    BackedUp,
    NoSaves,
    NotKnown,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The program couldn't be started (gone, not runnable).
    NotStarted,
    TimedOut,
    /// No answer Moth could read.
    NoAnswer,
    /// Some files or registry keys couldn't be copied.
    Entries,
    /// Turned off in Ludusavi. Records written before the split say `skipped` and read as this.
    #[serde(alias = "skipped")]
    Ignored,
    Cancelled,
    /// A kind this version doesn't know (written by a newer one); reads as `NoAnswer`.
    #[serde(other)]
    Other,
}

/// One game's last backup, as kept in `save_backups.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRecord {
    pub at: DateTime<Utc>,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    #[serde(default)]
    pub files: u32,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub failed_entries: u32,
    /// Ludusavi's title for the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The game's backup folder, as Ludusavi last named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The last time a backup worked, kept through later failures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ok: Option<DateTime<Utc>>,
}

impl BackupRecord {
    pub fn ok(&self) -> bool {
        self.outcome == Outcome::BackedUp
    }
}

/// How one run went, from the start of the program to its last answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Lookup(Lookup),
    Backup { title: String, answer: BackupAnswer },
    NotStarted,
    TimedOut,
}

/// The record a run leaves, keeping the folder and the last good backup of the one before it.
pub fn record(run: &Run, at: DateTime<Utc>, previous: Option<&BackupRecord>, folder: Option<String>) -> BackupRecord {
    let mut r = BackupRecord {
        at,
        outcome: Outcome::Failed,
        failure: None,
        files: 0,
        bytes: 0,
        failed_entries: 0,
        title: previous.and_then(|p| p.title.clone()),
        folder: folder.or_else(|| previous.and_then(|p| p.folder.clone())),
        last_ok: previous.and_then(|p| p.last_ok),
    };
    let fail = |r: &mut BackupRecord, f: Failure| {
        r.outcome = Outcome::Failed;
        r.failure = Some(f);
    };
    match run {
        Run::NotStarted => fail(&mut r, Failure::NotStarted),
        Run::TimedOut => fail(&mut r, Failure::TimedOut),
        Run::Lookup(Lookup::Unreadable) => fail(&mut r, Failure::NoAnswer),
        Run::Lookup(Lookup::Unknown) => r.outcome = Outcome::NotKnown,
        Run::Lookup(Lookup::Found(title)) => {
            r.title = Some(title.clone());
            fail(&mut r, Failure::NoAnswer);
        }
        Run::Backup { title, answer } => {
            r.title = Some(title.clone());
            match answer {
                BackupAnswer::Saved { files, bytes } => {
                    (r.outcome, r.files, r.bytes, r.last_ok) = (Outcome::BackedUp, *files, *bytes, Some(at));
                }
                BackupAnswer::Partial { files, bytes, failed } => {
                    (r.files, r.bytes, r.failed_entries) = (*files, *bytes, *failed);
                    fail(&mut r, Failure::Entries);
                }
                BackupAnswer::NoSaves => r.outcome = Outcome::NoSaves,
                BackupAnswer::Unknown => r.outcome = Outcome::NotKnown,
                BackupAnswer::Ignored => fail(&mut r, Failure::Ignored),
                BackupAnswer::Cancelled => fail(&mut r, Failure::Cancelled),
                BackupAnswer::Unreadable => fail(&mut r, Failure::NoAnswer),
            }
        }
    }
    r
}

/// Whether a session that just ended should start a backup: the switch is on, Ludusavi is here, the
/// game is a PC game whose process Moth followed and that closed (not a timer, an idle stop or a
/// sleep: the game may still be open), the session was long enough to keep, no backup of it is
/// running, and the last one isn't from the last two minutes.
#[allow(clippy::too_many_arguments)]
pub fn due_after_session(switch_on: bool, found: bool, appid: &str, source: LiveSource, reason: EndReason, kept: bool, running: bool, last_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    switch_on && found && has_pc_saves(appid) && source.follows_process() && reason == EndReason::GameExited && kept && !running && last_at.is_none_or(|t| (now - t).num_seconds() >= MIN_GAP_SECS)
}

/// "512 KB", "4.2 MB", "1.3 GB".
pub fn size_text(lang: Lang, bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB * KB {
        tr_with(lang, "{} KB", &[&((b / KB).ceil().max(1.0) as u64).to_string()])
    } else if b < KB * KB * KB {
        tr_with(lang, "{} MB", &[&decimal(lang, b / KB / KB, 1)])
    } else {
        tr_with(lang, "{} GB", &[&decimal(lang, b / KB / KB / KB, 1)])
    }
}

fn age(lang: Lang, at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    relative_age(lang, (now - at).num_seconds())
}

/// The sentence for a failure, for the card's second line and the toast.
pub fn failure_text(lang: Lang, r: &BackupRecord) -> String {
    match r.failure.unwrap_or(Failure::NoAnswer) {
        Failure::NotStarted => tr(lang, "Ludusavi couldn't be started."),
        Failure::TimedOut => tr(lang, "Ludusavi took too long and was stopped."),
        Failure::NoAnswer | Failure::Other => tr(lang, "Ludusavi gave no answer Moth could read."),
        Failure::Entries => tr_with(lang, "Ludusavi couldn't copy some saves ({}).", &[&r.failed_entries.to_string()]),
        Failure::Ignored => tr(lang, "This game is turned off in Ludusavi. Turn it on there to back it up."),
        Failure::Cancelled => tr(lang, "Ludusavi stopped before backing up this game. Try again."),
    }
}

/// The game card's save-backup lines and buttons (Details tab). Every word is here.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SaveBackupCard {
    pub title: String,
    /// "Saves backed up 3 h ago", or what went wrong and when.
    pub line: String,
    pub sub: Option<String>,
    pub failed: bool,
    pub back_up_label: String,
    /// Shown on the button while a backup runs.
    pub busy_label: String,
    /// Only when Ludusavi has named the game's backup folder.
    pub folder_label: Option<String>,
    /// Restoring is Ludusavi's: this opens it.
    pub ludusavi_label: String,
}

pub fn card(lang: Lang, r: Option<&BackupRecord>, now: DateTime<Utc>) -> SaveBackupCard {
    let checked = |r: &BackupRecord| tr_with(lang, "Backup ran {}", &[&age(lang, r.at, now)]);
    let (line, sub, failed) = match r {
        None => (tr(lang, "Saves not backed up yet"), Some(tr(lang, "Ludusavi keeps the copies. Restoring stays in Ludusavi.")), false),
        Some(r) => match r.outcome {
            Outcome::BackedUp => (tr_with(lang, "Saves backed up {}", &[&age(lang, r.at, now)]), (r.bytes > 0).then(|| size_text(lang, r.bytes)), false),
            Outcome::NoSaves => (tr(lang, "Ludusavi found no saves for this game"), Some(checked(r)), false),
            Outcome::NotKnown => (tr(lang, "Ludusavi doesn't know this game"), Some(checked(r)), false),
            Outcome::Failed => {
                let mut sub = failure_text(lang, r);
                if let Some(ok) = r.last_ok {
                    sub = format!("{sub} {}", tr_with(lang, "Last backed up {}.", &[&age(lang, ok, now)]));
                }
                (tr_with(lang, "Save backup failed {}", &[&age(lang, r.at, now)]), Some(sub), true)
            }
        },
    };
    SaveBackupCard {
        title: tr(lang, "Save backups"),
        line,
        sub,
        failed,
        back_up_label: tr(lang, "Back up now"),
        busy_label: tr(lang, "Backing up…"),
        folder_label: r.and_then(|r| r.folder.as_ref()).map(|_| tr(lang, "Open backup folder")),
        ludusavi_label: tr(lang, "Restore in Ludusavi"),
    }
}

/// The toast after "Back up now".
pub fn toast(lang: Lang, r: &BackupRecord) -> String {
    match r.outcome {
        Outcome::BackedUp => tr(lang, "Saves backed up."),
        Outcome::NoSaves => tr(lang, "Ludusavi found no saves for this game."),
        Outcome::NotKnown => tr(lang, "Ludusavi doesn't know this game."),
        Outcome::Failed => failure_text(lang, r),
    }
}

/// What the Settings rows know: the program found (its path, or "Flatpak") and the one picked by hand.
#[derive(Debug, Clone, Default)]
pub struct SettingsIn<'a> {
    pub found: Option<(&'a str, FoundBy)>,
    pub chosen: Option<&'a str>,
    pub on: bool,
}

/// Settings → Tracking, "Save backups": where Ludusavi is, the switch, and picking it by hand.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SaveBackupSettings {
    pub title: String,
    pub sub: String,
    pub found: bool,
    /// "Uses Ludusavi at /usr/bin/ludusavi", or that it isn't found.
    pub status: String,
    pub switch_label: String,
    pub switch_sub: String,
    pub on: bool,
    pub choose_label: String,
    /// The program picked by hand, with the button that forgets it.
    pub chosen: Option<String>,
    pub forget_label: String,
    /// Only while Ludusavi isn't found: the link to its page.
    pub page_label: Option<String>,
}

pub fn settings(lang: Lang, i: &SettingsIn) -> SaveBackupSettings {
    let status = match i.found {
        Some((_, FoundBy::Flatpak)) => tr(lang, "Uses Ludusavi from Flathub."),
        Some((path, _)) => tr_with(lang, "Uses Ludusavi at {}.", &[path]),
        None if i.chosen.is_some() => tr(lang, "The Ludusavi you picked can't be started."),
        None => tr(lang, "Ludusavi isn't found on this computer. Moth backs up saves through it and downloads nothing itself."),
    };
    SaveBackupSettings {
        title: tr(lang, "Save backups"),
        sub: tr(lang, "Ludusavi copies a game's saves to its backup folder. Restoring stays in Ludusavi."),
        found: i.found.is_some(),
        status,
        switch_label: tr(lang, "Back up saves after playing"),
        switch_sub: tr(lang, "When a game closes, Ludusavi backs it up in the background."),
        on: i.on,
        choose_label: tr(lang, "Choose Ludusavi…"),
        chosen: i.chosen.map(str::to_string),
        forget_label: tr(lang, "Forget"),
        page_label: i.found.is_none().then(|| tr(lang, "Ludusavi's page")),
    }
}

/// The toast after the switch changes.
pub fn switch_toast(lang: Lang, on: bool) -> String {
    tr_with(lang, if on { "{} turned on." } else { "{} turned off." }, &[&tr(lang, "Back up saves after playing")])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn usual_places_follow_the_installation_guide() {
        let linux = places(Os::Linux, Some("/home/deck"), None);
        assert_eq!(linux[0], Place { path: "/home/deck/.cargo/bin/ludusavi".into(), flatpak: false });
        assert!(linux.contains(&Place { path: format!("/home/deck/.local/share/flatpak/app/{FLATPAK_ID}"), flatpak: true }));
        assert_eq!(linux.last().unwrap(), &Place { path: format!("/var/lib/flatpak/app/{FLATPAK_ID}"), flatpak: true });
        assert_eq!(places(Os::Linux, None, None).len(), 1, "no home: only the system Flatpak");
        let win = places(Os::Windows, Some("C:\\Users\\a"), Some("C:\\Users\\a\\AppData\\Local"));
        assert_eq!(win[0].path, "C:\\Users\\a\\AppData\\Local\\Microsoft\\WinGet\\Links\\ludusavi.exe");
        assert!(win.iter().any(|p| p.path == "C:\\Users\\a\\scoop\\shims\\ludusavi.exe"));
        assert!(win.iter().all(|p| !p.flatpak));
        assert!(places(Os::Mac, Some("/Users/a"), None).is_empty());
        assert_eq!(program_name(Os::Windows), "ludusavi.exe");
    }

    #[test]
    fn find_prefers_the_store_id_and_ends_options_before_the_name() {
        assert_eq!(find_args("620", "Portal 2"), ["--try-manifest-update", "find", "--api", "--backup", "--normalized", "--steam-id", "620", "--", "Portal 2"]);
        assert_eq!(find_args("gog:1207658930", "Hades")[5..], ["--gog-id", "1207658930", "--", "Hades"]);
        assert_eq!(find_args("epic:4b5461ca", "--Quail")[5..], ["--", "--Quail"], "an Epic id is not Ludusavi's; a name like a flag stays a name");
        assert_eq!(find_args("gog:abc", "X")[5..], ["--", "X"], "only numeric GOG ids");
        assert_eq!(backup_args("Portal 2"), ["--try-manifest-update", "backup", "--api", "--force", "--", "Portal 2"]);
        assert_eq!(backups_args("Portal 2"), ["--no-manifest-update", "backups", "--api", "--", "Portal 2"]);
    }

    #[test]
    fn find_answers_are_read() {
        assert_eq!(parse_find(include_str!("../testdata/ludusavi_find.json")), Lookup::Found("Portal 2".into()));
        assert_eq!(parse_find(include_str!("../testdata/ludusavi_find_several.json")), Lookup::Found("Hades II".into()), "best score wins");
        assert_eq!(parse_find(include_str!("../testdata/ludusavi_find_unknown.json")), Lookup::Unknown);
        assert_eq!(parse_find(""), Lookup::Unreadable);
        assert_eq!(parse_find("error: unexpected argument '--backup' found"), Lookup::Unreadable);
        assert_eq!(parse_find(r#"{"games": {"B": {"score": null}, "A": {}}}"#), Lookup::Found("A".into()), "a tie goes to the first name");
    }

    #[test]
    fn backup_answers_are_counted() {
        assert_eq!(parse_backup(include_str!("../testdata/ludusavi_backup_ok.json"), "Portal 2"), BackupAnswer::Saved { files: 2, bytes: 5_242_980 }, "the ignored file doesn't count");
        assert_eq!(parse_backup(include_str!("../testdata/ludusavi_backup.json"), "foo"), BackupAnswer::Partial { files: 1, bytes: 100, failed: 2 }, "a failed file and a failed registry key");
        assert_eq!(parse_backup(include_str!("../testdata/ludusavi_backup_nothing.json"), "Portal 2"), BackupAnswer::NoSaves);
        assert_eq!(parse_backup(include_str!("../testdata/ludusavi_find_unknown.json"), "Quail Game"), BackupAnswer::Unknown);
        assert_eq!(parse_backup(r#"{"games": {"X": {"decision": "Ignored", "change": "Same", "files": {}, "registry": {}}}}"#, "X"), BackupAnswer::Ignored);
        assert_eq!(parse_backup(r#"{"games": {"X": {"decision": "Cancelled", "change": "Same", "files": {}, "registry": {}}}}"#, "X"), BackupAnswer::Cancelled);
        assert_eq!(parse_backup(r#"{"games": {"X": {"decision": "Processed", "change": "New", "files": {}, "registry": {"HKEY_CURRENT_USER/Software/X": {"change": "New"}}}}}"#, "X"), BackupAnswer::Saved { files: 0, bytes: 0 }, "registry-only saves");
        assert_eq!(parse_backup("   ", "X"), BackupAnswer::Unreadable);
        assert_eq!(parse_backup("[1, 2]", "X"), BackupAnswer::Unreadable);
    }

    #[test]
    fn the_backup_folder_is_read_from_backups() {
        assert_eq!(parse_backup_folder(include_str!("../testdata/ludusavi_backups.json"), "Portal 2").as_deref(), Some("/home/deck/ludusavi-backup/Portal 2"));
        assert_eq!(parse_backup_folder(r#"{"games": {}}"#, "Portal 2"), None, "no backups yet");
    }

    #[test]
    fn version_says_whether_the_program_is_ludusavi() {
        assert_eq!(version_of("ludusavi 0.31.0\n").as_deref(), Some("0.31.0"));
        assert_eq!(version_of("\nLudusavi v0.31.0"), None);
        assert_eq!(version_of("umu-launcher 1.2.6"), None);
        assert_eq!(version_of(""), None);
    }

    #[test]
    fn records_keep_the_folder_and_the_last_good_backup_through_a_failure() {
        let ok = record(&Run::Backup { title: "Portal 2".into(), answer: BackupAnswer::Saved { files: 2, bytes: 10 } }, t("2026-11-14T08:00:00Z"), None, Some("/b/Portal 2".into()));
        assert!(ok.ok());
        assert_eq!((ok.files, ok.bytes, ok.last_ok, ok.title.as_deref()), (2, 10, Some(t("2026-11-14T08:00:00Z")), Some("Portal 2")));
        let failed = record(&Run::TimedOut, t("2026-11-14T09:00:00Z"), Some(&ok), None);
        assert_eq!((failed.outcome, failed.failure), (Outcome::Failed, Some(Failure::TimedOut)));
        assert_eq!((failed.folder.as_deref(), failed.last_ok, failed.title.as_deref()), (Some("/b/Portal 2"), ok.last_ok, Some("Portal 2")));
        let partial = record(&Run::Backup { title: "foo".into(), answer: BackupAnswer::Partial { files: 1, bytes: 100, failed: 2 } }, t("2026-11-14T09:00:00Z"), None, None);
        assert_eq!((partial.failure, partial.failed_entries, partial.last_ok), (Some(Failure::Entries), 2, None));
        assert_eq!(record(&Run::Lookup(Lookup::Unknown), t("2026-11-14T09:00:00Z"), None, None).outcome, Outcome::NotKnown);
        assert_eq!(record(&Run::Lookup(Lookup::Unreadable), t("2026-11-14T09:00:00Z"), None, None).failure, Some(Failure::NoAnswer));
        assert_eq!(record(&Run::NotStarted, t("2026-11-14T09:00:00Z"), None, None).failure, Some(Failure::NotStarted));
        let json = serde_json::to_string(&ok).unwrap();
        assert_eq!(serde_json::from_str::<BackupRecord>(&json).unwrap(), ok);
        assert!(serde_json::from_str::<BackupRecord>(r#"{"at": "2026-11-14T08:00:00Z", "outcome": "no_saves"}"#).is_ok(), "old or short records still read");
    }

    #[test]
    fn a_backup_is_due_only_when_a_followed_pc_game_closes() {
        let now = t("2026-11-14T10:00:00Z");
        let due = |switch: bool, appid: &str, source: LiveSource, reason: EndReason, last: Option<&str>| due_after_session(switch, true, appid, source, reason, true, false, last.map(t), now);
        assert!(due(true, "620", LiveSource::Detected, EndReason::GameExited, None));
        assert!(due(true, "gog:1", LiveSource::Launched, EndReason::GameExited, Some("2026-11-14T09:00:00Z")));
        assert!(!due(false, "620", LiveSource::Detected, EndReason::GameExited, None), "switch off");
        assert!(!due(true, "620", LiveSource::Timer, EndReason::Stopped, None), "a timer follows no game");
        assert!(!due(true, "620", LiveSource::Detected, EndReason::Idle, None), "the game may still be open");
        assert!(!due(true, "620", LiveSource::Detected, EndReason::Slept, None));
        assert!(!due(true, "ps:CUSA1", LiveSource::Detected, EndReason::GameExited, None), "console");
        assert!(!due(true, "620", LiveSource::Detected, EndReason::GameExited, Some("2026-11-14T09:59:00Z")), "one backup for two quick sessions");
        assert!(!due_after_session(true, false, "620", LiveSource::Detected, EndReason::GameExited, true, false, None, now), "no Ludusavi");
        assert!(!due_after_session(true, true, "620", LiveSource::Detected, EndReason::GameExited, false, false, None, now), "too short to keep");
        assert!(!due_after_session(true, true, "620", LiveSource::Detected, EndReason::GameExited, true, true, None, now), "one is running");
    }

    #[test]
    fn the_card_says_when_and_what_went_wrong() {
        let now = t("2026-11-14T10:00:00Z");
        let en = Lang::English;
        let none = card(en, None, now);
        assert_eq!((none.line.as_str(), none.folder_label, none.failed), ("Saves not backed up yet", None, false));
        let ok = record(&Run::Backup { title: "P".into(), answer: BackupAnswer::Saved { files: 2, bytes: 5_242_980 } }, t("2026-11-14T07:00:00Z"), None, Some("/b/P".into()));
        let c = card(en, Some(&ok), now);
        assert_eq!((c.line.as_str(), c.sub.as_deref(), c.folder_label.as_deref()), ("Saves backed up 3 h ago", Some("5.0 MB"), Some("Open backup folder")));
        let failed = record(&Run::NotStarted, t("2026-11-14T09:59:30Z"), Some(&ok), None);
        let c = card(en, Some(&failed), now);
        assert!(c.failed);
        assert_eq!(c.line, "Save backup failed just now");
        assert_eq!(c.sub.as_deref(), Some("Ludusavi couldn't be started. Last backed up 3 h ago."));
        let unknown = record(&Run::Lookup(Lookup::Unknown), t("2026-11-12T10:00:00Z"), None, None);
        assert_eq!(card(en, Some(&unknown), now).sub.as_deref(), Some("Backup ran 2 days ago"));
        let off = record(&Run::Backup { title: "X".into(), answer: BackupAnswer::Ignored }, now, None, None);
        assert_eq!(failure_text(en, &off), "This game is turned off in Ludusavi. Turn it on there to back it up.");
        let stopped = record(&Run::Backup { title: "X".into(), answer: BackupAnswer::Cancelled }, now, None, None);
        assert_eq!(failure_text(en, &stopped), "Ludusavi stopped before backing up this game. Try again.");
        let older: BackupRecord = serde_json::from_str(&serde_json::to_string(&off).unwrap().replace("\"ignored\"", "\"skipped\"")).unwrap();
        assert_eq!(older.failure, Some(Failure::Ignored), "a record from before the split still reads");
        let newer: BackupRecord = serde_json::from_str(&serde_json::to_string(&off).unwrap().replace("\"ignored\"", "\"some_new_kind\"")).unwrap();
        assert_eq!(newer.failure, Some(Failure::Other), "a record from a newer version still reads");
        assert_eq!(failure_text(en, &newer), "Ludusavi gave no answer Moth could read.");
        assert_eq!(toast(en, &ok), "Saves backed up.");
        assert_eq!(toast(en, &record(&Run::Backup { title: "foo".into(), answer: BackupAnswer::Partial { files: 1, bytes: 1, failed: 3 } }, now, None, None)), "Ludusavi couldn't copy some saves (3).");
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(size_text(Lang::English, 10), "1 KB");
        assert_eq!(size_text(Lang::English, 300 * 1024), "300 KB");
        assert_eq!(size_text(Lang::English, 3 << 30), "3.0 GB");
    }

    #[test]
    fn settings_link_to_ludusavi_only_while_it_is_missing() {
        let en = Lang::English;
        let missing = settings(en, &SettingsIn::default());
        assert!(!missing.found && missing.page_label.is_some());
        assert!(missing.status.starts_with("Ludusavi isn't found"));
        let found = settings(en, &SettingsIn { found: Some(("/usr/bin/ludusavi", FoundBy::Path)), chosen: None, on: true });
        assert_eq!((found.status.as_str(), found.page_label, found.on), ("Uses Ludusavi at /usr/bin/ludusavi.", None, true));
        assert_eq!(settings(en, &SettingsIn { found: Some(("", FoundBy::Flatpak)), ..Default::default() }).status, "Uses Ludusavi from Flathub.");
        assert_eq!(settings(en, &SettingsIn { chosen: Some("/x/ludusavi"), ..Default::default() }).status, "The Ludusavi you picked can't be started.");
        assert_eq!(switch_toast(en, true), "Back up saves after playing turned on.");
    }
}
