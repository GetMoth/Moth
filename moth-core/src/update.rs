//! The update path's pure half: the manifest a release publishes, version order, which file fits
//! which install, the release-notes format, and the words the Settings row and the changelog use.
//! No network, no files and no clock: callers pass the bytes, the paths and the times.
//! Rationale in src-tauri/README.md, "Updates".

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_with, Lang};

/// The one place the app asks whether a newer version exists.
pub const MANIFEST_URL: &str = "https://updates.getmoth.app/v1/manifest.json";
/// Asked only when `MANIFEST_URL` fails: the manifest attached to the newest GitHub release.
pub const MANIFEST_FALLBACK_URL: &str = "https://github.com/GetMoth/Moth/releases/latest/download/update-manifest.json";
/// Automatic checks run at most this often; the manual button waits `MANUAL_GAP_SECS`.
pub const AUTO_CHECK_EVERY_SECS: i64 = 24 * 3600;
pub const MANUAL_GAP_SECS: i64 = 60;
/// A manifest or installer larger than this is refused.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const MAX_INSTALLER_BYTES: u64 = 400 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    WindowsExe,
    AppImage,
    Deb,
    Apk,
}

/// The AppImage file this process really runs from. `$APPIMAGE` is inherited by children, so it counts only
/// when the executable sits inside the mount (`$APPDIR`, or `/tmp/.mount_*`) and the file is a regular file.
pub fn running_appimage(exe: &str, appdir: Option<&str>, appimage_env: Option<&str>, appimage_is_file: bool) -> Option<String> {
    let file = appimage_env.filter(|p| !p.is_empty() && appimage_is_file)?;
    let exe = std::path::Path::new(exe);
    let in_appdir = appdir.filter(|d| !d.is_empty()).is_some_and(|d| std::path::Path::new(d).is_absolute() && exe.starts_with(d));
    let in_mount = exe.strip_prefix("/tmp").ok().and_then(|r| r.components().next()).is_some_and(|c| c.as_os_str().to_string_lossy().starts_with(".mount_"));
    (in_appdir || in_mount).then(|| file.to_string())
}

/// How this copy of Moth was installed, which decides whether it may replace itself. `appimage` is the
/// vetted result of `running_appimage`.
pub fn classify(os: &str, exe: &str, appimage: Option<&str>, dpkg_present: bool) -> Option<InstallKind> {
    match os {
        "windows" => Some(InstallKind::WindowsExe),
        "android" => Some(InstallKind::Apk),
        "linux" if exe.starts_with("/nix/store/") => None,
        "linux" if dpkg_present && exe.starts_with("/usr/") => Some(InstallKind::Deb),
        "linux" if appimage.is_some_and(|p| !p.is_empty()) => Some(InstallKind::AppImage),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub kind: InstallKind,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseNotes {
    pub version: String,
    /// `YYYY-MM-DD`
    pub date: String,
    pub summary: String,
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub assets: Vec<Asset>,
    pub notes: ReleaseNotes,
    /// Connector ids (`nintendo`, `epic`, ...) Moth turns off for everyone until a later manifest drops them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_connectors: Vec<String>,
    /// The oldest sync version that may still exchange events with devices on this release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_sync_version: Option<u32>,
}

/// The sync version this build speaks: the event schema it writes and reads.
pub const SYNC_VERSION: u32 = crate::events::CURRENT_SCHEMA;
/// A manifest names at most this many switched-off connectors.
pub const MAX_DISABLED_CONNECTORS: usize = 16;
/// "Later" on the update inbox item hides it for one automatic-check interval.
pub const LATER_FOR_SECS: i64 = AUTO_CHECK_EVERY_SECS;

/// `major.minor.patch` with an optional `-pre` tail; a pre-release sorts below its release.
fn parse_version(v: &str) -> Option<(u64, u64, u64, bool)> {
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') && !p.contains("..") => (c, true),
        Some(_) => return None,
        None => (v, false),
    };
    let mut parts = core.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let (a, b, c) = (next()?, next()?, next()?);
    parts.next().is_none().then_some((a, b, c, pre))
}

pub fn is_version(v: &str) -> bool {
    parse_version(v).is_some()
}

/// Whether `candidate` is strictly newer than `current`; text that is no version is never newer.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_version(current), parse_version(candidate)) {
        (Some((a, b, c, pre)), Some((x, y, z, cpre))) => (x, y, z, !cpre) > (a, b, c, !pre),
        _ => false,
    }
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_date(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) && matches!(d[5..7].parse::<u32>(), Ok(1..=12)) && matches!(d[8..10].parse::<u32>(), Ok(1..=31))
}

/// The checks a release-notes file passes before it ships: a real version and date, a one-line
/// summary and one to twelve short, non-empty changes.
pub fn validate_notes(n: &ReleaseNotes) -> Result<(), String> {
    if !is_version(&n.version) {
        return Err("the release notes name no valid version".into());
    }
    if !is_date(&n.date) {
        return Err(format!("\"{}\" is not a date (YYYY-MM-DD)", n.date));
    }
    if n.summary.trim().is_empty() || n.summary.chars().count() > 140 || n.summary.contains('\n') {
        return Err("the summary must be one line of 1 to 140 characters".into());
    }
    if n.changes.is_empty() || n.changes.len() > 12 {
        return Err("a release lists 1 to 12 changes".into());
    }
    if let Some(bad) = n.changes.iter().find(|c| c.trim().is_empty() || c.chars().count() > 200 || c.contains('\n')) {
        return Err(format!("a change must be one line of 1 to 200 characters: \"{bad}\""));
    }
    Ok(())
}

pub fn parse_notes(text: &str) -> Result<ReleaseNotes, String> {
    let notes: ReleaseNotes = serde_json::from_str(text).map_err(|e| format!("release notes are not valid: {e}"))?;
    validate_notes(&notes)?;
    Ok(notes)
}

/// Reads a manifest: every address must be https, every checksum 64 hex digits, no installer empty
/// or beyond the size cap, and the notes must match the manifest's version.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    if text.len() > MAX_MANIFEST_BYTES {
        return Err("the update list is too large".into());
    }
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("the update list is not valid: {e}"))?;
    if !is_version(&m.version) {
        return Err("the update list names no valid version".into());
    }
    validate_notes(&m.notes)?;
    if m.notes.version != m.version {
        return Err("the release notes belong to another version".into());
    }
    if m.disabled_connectors.len() > MAX_DISABLED_CONNECTORS || m.disabled_connectors.iter().any(|c| c.is_empty() || c.len() > 24 || !c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')) {
        return Err("the list of switched-off connectors is not valid".into());
    }
    for a in &m.assets {
        if !a.url.starts_with("https://") {
            return Err("an installer address is not https".into());
        }
        if !is_sha256(&a.sha256) {
            return Err("an installer checksum is not a sha256".into());
        }
        if a.size == 0 || a.size > MAX_INSTALLER_BYTES {
            return Err("an installer has an impossible size".into());
        }
    }
    Ok(m)
}

/// Which address a manifest came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Primary,
    Fallback,
    /// The fallback named the version already known: the known manifest stays, with the flag it was stored under.
    Known,
}

/// Picks the manifest of a check from two sources. `primary` is what the main address gave, already read with
/// `parse_manifest`; `fallback` runs only when it failed and must read the second address the same way. A
/// fallback older than `known` (the last good manifest) is refused, so an old release cannot replace a newer
/// list; one of the same version leaves the known manifest as it is (`Source::Known`). The fallback is a release-time snapshot while the primary is edited live, so a fallback manifest
/// never lifts a pause or lowers the sync floor the last good manifest set: its `disabled_connectors` are
/// joined with the known ones and its `min_sync_version` is the higher of the two. When both fail the
/// primary's plain sentence is the one error.
pub fn manifest_from_sources(primary: Result<Manifest, String>, fallback: impl FnOnce() -> Result<Manifest, String>, known: Option<&Manifest>) -> Result<(Manifest, Source), String> {
    let why = match primary {
        Ok(m) => return Ok((m, Source::Primary)),
        Err(why) => why,
    };
    match (fallback(), known) {
        (Ok(m), Some(k)) if !is_newer(&k.version, &m.version) => {
            if is_newer(&m.version, &k.version) {
                Err(why)
            } else {
                Ok((k.clone(), Source::Known))
            }
        }
        (Ok(mut m), Some(k)) => {
            for c in &k.disabled_connectors {
                if !m.disabled_connectors.contains(c) {
                    m.disabled_connectors.push(c.clone());
                }
            }
            m.disabled_connectors.truncate(MAX_DISABLED_CONNECTORS);
            m.min_sync_version = m.min_sync_version.max(k.min_sync_version);
            Ok((m, Source::Fallback))
        }
        (Ok(m), None) => Ok((m, Source::Fallback)),
        (Err(_), _) => Err(why),
    }
}

/// The file for this install, if the release has one.
pub fn pick(m: &Manifest, kind: InstallKind) -> Option<&Asset> {
    m.assets.iter().find(|a| a.kind == kind)
}

/// Whether the downloaded bytes are the ones the manifest named (case does not matter).
pub fn sha256_matches(actual_hex: &str, expected_hex: &str) -> bool {
    is_sha256(actual_hex) && actual_hex.eq_ignore_ascii_case(expected_hex)
}

/// Whether a check may run now: never asked, or the gap has passed. A clock that went backwards is due, so a stored future stamp cannot block checks.
pub fn check_due(last_checked_secs: Option<i64>, now_secs: i64, gap_secs: i64) -> bool {
    last_checked_secs.is_none_or(|t| now_secs < t || now_secs.saturating_sub(t) >= gap_secs)
}

/// Whether "Later" was pressed recently enough that the update item stays hidden.
pub fn still_later(later_at: Option<i64>, now_secs: i64) -> bool {
    later_at.is_some_and(|t| now_secs >= t && now_secs - t < LATER_FOR_SECS)
}

/// The strip no one can dismiss: this build is older than the sync version the newest release asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncStrip {
    pub text: String,
    pub action: String,
}

/// The compatibility strip for a build speaking `this_build`, given the manifest's floor and the newest sync
/// version a paired device has been seen using (`peers_newest`, when the caller knows it).
pub fn sync_strip(lang: Lang, min_sync_version: Option<u32>, this_build: u32, peers_newest: Option<u32>) -> Option<SyncStrip> {
    let too_old = min_sync_version.is_some_and(|min| this_build < min) || peers_newest.is_some_and(|p| p > this_build);
    too_old.then(|| SyncStrip { text: tr(lang, "This version of Moth can't sync with your other devices any more. Update it to keep them in step."), action: tr(lang, "Update Moth") })
}

/// The inbox item for a newer version that can be installed from here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpdateInbox {
    pub title: String,
    /// The one line the manifest's notes carry.
    pub sub: String,
    pub download: String,
    pub later: String,
}

/// Release notes compiled into the app, one per shipped version. A test keeps this list equal to the `release-notes/` folder.
pub const EMBEDDED_NOTES: [(&str, &str); 1] = [("0.1.0", include_str!("../../release-notes/0.1.0.json"))];

pub fn embedded_notes(version: &str) -> Option<ReleaseNotes> {
    EMBEDDED_NOTES.iter().find(|(v, _)| *v == version).and_then(|(_, text)| parse_notes(text).ok())
}

/// The changelog to show once after an update: only when the version changed since the last launch
/// that recorded one. A first launch records silently.
pub fn whats_new(current: &str, last_seen: Option<&str>) -> Option<ReleaseNotes> {
    let seen = last_seen?;
    (seen != current && is_newer(seen, current)).then(|| embedded_notes(current)).flatten()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    Unchecked,
    UpToDate,
    /// A newer version exists and this install can fetch it.
    Available,
    /// A newer version exists but a package manager owns this install.
    NoticeOnly,
    Failed,
    /// A newer version is already installed and only waits for Moth to be restarted.
    RestartPending,
}

/// What the caller knows.
#[derive(Debug, Clone, Default)]
pub struct UpdateIn {
    pub current: String,
    /// How this copy was installed; none when a package manager owns it.
    pub kind: Option<InstallKind>,
    /// "today", "3 hours ago"; none when never checked.
    pub checked: Option<String>,
    /// The newest manifest the last check saw.
    pub latest: Option<Manifest>,
    /// The short reason the last check failed.
    pub failed: Option<String>,
    pub auto_check: bool,
    /// "Later" was pressed on the inbox item within the last day.
    pub later: bool,
    /// The sync version this build speaks.
    pub sync_version: u32,
    /// A newer sync version seen from a paired device, when known.
    pub peers_newest_sync: Option<u32>,
    /// The manifest came from the GitHub fallback: the notice shows, but Moth does not install from it.
    pub from_fallback: bool,
    /// The version the last Update put on disk, if it is newer than the running one.
    pub installed: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpdateView {
    pub status: UpdatePhase,
    pub current: String,
    pub latest: Option<String>,
    pub title: String,
    pub sub: String,
    pub check_label: String,
    /// None unless the update can be installed from here.
    pub install_label: Option<String>,
    pub notes: Option<ReleaseNotes>,
    pub notes_heading: String,
    pub auto_check: bool,
    pub auto_check_label: String,
    pub auto_check_sub: String,
    /// What Settings > About shows: "Last checked today, 09:12" style line.
    pub checked_line: String,
    pub inbox: Option<UpdateInbox>,
    pub sync_strip: Option<SyncStrip>,
}

/// What the notice says when the manifest came from the fallback and Moth will not install from it.
pub fn fallback_notice(lang: Lang) -> String {
    tr(lang, "Open getmoth.app or the GitHub release page to download this update.")
}

pub fn view(lang: Lang, i: &UpdateIn) -> UpdateView {
    let newer = i.latest.as_ref().filter(|m| is_newer(&i.current, &m.version));
    let has_file = newer.is_some_and(|m| i.kind.is_some_and(|k| pick(m, k).is_some()));
    let pending = i.installed.as_deref().filter(|v| is_newer(&i.current, v));
    let (status, title, sub) = match (newer, &i.failed) {
        _ if pending.is_some() => (UpdatePhase::RestartPending, tr_with(lang, "Moth {} is installed", &[pending.unwrap_or_default()]), tr(lang, "Restart Moth to start using it.")),
        (Some(m), _) if has_file && i.from_fallback => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), fallback_notice(lang)),
        (Some(m), _) if has_file => (UpdatePhase::Available, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "Read what changed, then update. Your games and data stay as they are.")),
        (Some(m), _) if i.kind.is_none() => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "This copy of Moth is managed by a package manager. Update it there; Moth won't replace itself.")),
        (Some(m), _) => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "There is no installer for this device yet.")),
        (None, Some(why)) => (UpdatePhase::Failed, tr(lang, "Couldn't check for updates"), why.clone()),
        (None, None) if i.checked.is_some() => (UpdatePhase::UpToDate, tr_with(lang, "Moth {} is up to date", &[&i.current]), tr_with(lang, "Checked {}.", &[i.checked.as_deref().unwrap_or_default()])),
        (None, None) => (UpdatePhase::Unchecked, tr_with(lang, "Moth {}", &[&i.current]), tr(lang, "Not checked yet.")),
    };
    UpdateView {
        status,
        current: i.current.clone(),
        latest: newer.map(|m| m.version.clone()),
        title,
        sub,
        check_label: tr(lang, "Check for updates"),
        install_label: (status == UpdatePhase::Available).then(|| tr(lang, "Update")),
        notes: newer.map(|m| m.notes.clone()),
        notes_heading: tr(lang, "What's new"),
        auto_check: i.auto_check,
        auto_check_label: tr(lang, "Check for updates by itself"),
        checked_line: i.checked.as_deref().map_or_else(|| tr(lang, "Not checked yet."), |c| tr_with(lang, "Last checked {}.", &[c])),
        inbox: newer.filter(|_| status == UpdatePhase::Available && !i.later).map(|m| UpdateInbox { title: tr_with(lang, "Moth {} is ready", &[&m.version]), sub: m.notes.summary.clone(), download: tr(lang, "Download"), later: tr(lang, "Later") }),
        sync_strip: sync_strip(lang, i.latest.as_ref().and_then(|m| m.min_sync_version), if i.sync_version == 0 { SYNC_VERSION } else { i.sync_version }, i.peers_newest_sync),
        auto_check_sub: auto_check_sub(lang, i.from_fallback),
    }
}

/// The privacy line under the check switch; the GitHub sentence only appears once the fallback has answered.
fn auto_check_sub(lang: Lang, from_fallback: bool) -> String {
    if from_fallback {
        tr(lang, "Once a day Moth asks getmoth.app for a newer version. It sends nothing about you, and only installs when you press Update. When getmoth.app can't be reached, Moth asks the GitHub release page instead, and GitHub sees the request like any visit.")
    } else {
        tr(lang, "Once a day Moth asks getmoth.app for a newer version. It sends nothing about you, and only installs when you press Update.")
    }
}

/// The toast after Update ran.
pub fn installed_toast(lang: Lang, kind: InstallKind) -> String {
    tr(lang, match kind {
        InstallKind::WindowsExe => "The installer is opening. Moth closes so it can finish.",
        InstallKind::AppImage => "Updated. Restart Moth to use the new version.",
        InstallKind::Deb => "The installer is opening. Finish it, then start Moth again.",
        InstallKind::Apk => "Android is asking to install the update. Allow it to finish.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn notes(v: &str) -> ReleaseNotes {
        ReleaseNotes { version: v.into(), date: "2026-11-01".into(), summary: "Fixes.".into(), changes: vec!["One thing.".into()] }
    }

    fn manifest(v: &str, kinds: &[InstallKind]) -> Manifest {
        Manifest { version: v.into(), notes: notes(v), disabled_connectors: vec![], min_sync_version: None, assets: kinds.iter().map(|k| Asset { kind: *k, url: format!("https://updates.getmoth.app/{v}/{k:?}"), sha256: SHA.into(), size: 10 }).collect() }
    }

    #[test]
    fn versions_order_numerically_and_a_prerelease_sorts_below_its_release() {
        assert!(is_newer("0.9.0", "0.10.0") && is_newer("0.1.0", "0.1.1") && is_newer("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0") && !is_newer("0.2.0", "0.1.9") && !is_newer("1.0.0", "1.0.0-rc1"));
        assert!(parse_version("9.0.0-x/../../a").is_none() && parse_version("9.0.0-x\ny").is_none() && parse_version("1.0.0-rc.1").is_some() && parse_version("1.0.0-rc-1").is_some() && parse_version("1.0.0-a..b").is_none());
        assert!(!is_newer("0.1.0", "latest") && !is_newer("x", "0.2.0") && !is_newer("0.1.0", "0.2") && !is_newer("0.1.0", "0.2.0.1") && !is_newer("0.1.0", "0.2.0-"));
    }

    #[test]
    fn the_fallback_is_asked_only_when_the_primary_failed_and_never_goes_back_in_version() {
        let ok = |v: &str| Ok(manifest(v, &[InstallKind::AppImage]));
        let boom = || -> Result<Manifest, String> { panic!("primary worked: no second call") };
        let known = |v: &str| manifest(v, &[InstallKind::AppImage]);
        let (m, src) = manifest_from_sources(ok("0.2.0"), boom, Some(&known("0.3.0"))).unwrap();
        assert_eq!((m.version.as_str(), src), ("0.2.0", Source::Primary));
        let (m, src) = manifest_from_sources(Err("down".into()), || ok("0.3.0"), None).unwrap();
        assert_eq!((m.version.as_str(), src), ("0.3.0", Source::Fallback));
        let (m, src) = manifest_from_sources(Err("down".into()), || ok("0.3.0"), Some(&known("0.3.0"))).unwrap();
        assert_eq!((m.version.as_str(), src), ("0.3.0", Source::Known));
        let (m, src) = manifest_from_sources(Err("down".into()), || ok("0.4.0"), Some(&known("0.3.0"))).unwrap();
        assert_eq!((m.version.as_str(), src), ("0.4.0", Source::Fallback));
        assert_eq!(manifest_from_sources(Err("down".into()), || ok("0.2.0"), Some(&known("0.3.0"))).unwrap_err(), "down");
        assert_eq!(manifest_from_sources(Err("down".into()), || Err("also down".into()), None).unwrap_err(), "down");
        assert!(MANIFEST_FALLBACK_URL.starts_with("https://") && MANIFEST_FALLBACK_URL != MANIFEST_URL);
    }

    #[test]
    fn a_fallback_manifest_never_lifts_a_pause_or_lowers_the_sync_floor_the_known_one_set() {
        let mut known = manifest("0.2.0", &[InstallKind::AppImage]);
        known.disabled_connectors = vec!["epic".into(), "gog".into()];
        known.min_sync_version = Some(3);
        let mut snapshot = manifest("0.3.0", &[InstallKind::AppImage]);
        snapshot.disabled_connectors = vec!["gog".into(), "xbox".into()];
        snapshot.min_sync_version = Some(2);
        let (m, _) = manifest_from_sources(Err("down".into()), || Ok(snapshot.clone()), Some(&known)).unwrap();
        assert_eq!(m.disabled_connectors, vec!["gog", "xbox", "epic"]);
        assert_eq!(m.min_sync_version, Some(3));
        snapshot.min_sync_version = Some(5);
        let (m, _) = manifest_from_sources(Err("down".into()), || Ok(snapshot.clone()), Some(&known)).unwrap();
        assert_eq!(m.min_sync_version, Some(5));
        known.min_sync_version = None;
        snapshot.min_sync_version = None;
        let (m, _) = manifest_from_sources(Err("down".into()), || Ok(snapshot.clone()), Some(&known)).unwrap();
        assert_eq!(m.min_sync_version, None);
        let (m, src) = manifest_from_sources(Ok(snapshot.clone()), || panic!("no second call"), Some(&known)).unwrap();
        assert_eq!((m.disabled_connectors, src), (vec!["gog".to_string(), "xbox".to_string()], Source::Primary));
    }

    #[test]
    fn a_fallback_of_the_known_version_keeps_the_known_manifest_untouched() {
        let mut known = manifest("0.2.0", &[InstallKind::AppImage]);
        known.disabled_connectors = vec!["epic".into()];
        let mut same = manifest("0.2.0", &[InstallKind::AppImage]);
        same.disabled_connectors = vec!["xbox".into()];
        let (m, src) = manifest_from_sources(Err("down".into()), || Ok(same.clone()), Some(&known)).unwrap();
        assert_eq!((m, src), (known, Source::Known));
    }

    #[test]
    fn a_fallback_manifest_is_a_notice_with_no_update_button() {
        let base = UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(manifest("0.2.0", &[InstallKind::AppImage])), ..Default::default() };
        assert_eq!(view(Lang::English, &base).status, UpdatePhase::Available);
        let v = view(Lang::English, &UpdateIn { from_fallback: true, ..base });
        assert_eq!((v.status, v.install_label.is_none(), v.inbox.is_none(), v.sub.as_str()), (UpdatePhase::NoticeOnly, true, true, fallback_notice(Lang::English).as_str()));
        assert_eq!(v.latest.as_deref(), Some("0.2.0"));
    }

    #[test]
    fn an_inherited_appimage_variable_is_trusted_only_when_this_executable_runs_inside_that_mount() {
        let f = "/home/a/Moth.AppImage";
        assert_eq!(running_appimage("/tmp/.mount_MothAb1/usr/bin/moth", None, Some(f), true).as_deref(), Some(f));
        assert_eq!(running_appimage("/opt/x/usr/bin/moth", Some("/opt/x"), Some(f), true).as_deref(), Some(f));
        assert_eq!(running_appimage("/usr/bin/moth", Some("/tmp/.mount_Other"), Some(f), true), None);
        assert_eq!(running_appimage("/usr/bin/moth", None, Some(f), true), None);
        assert_eq!(running_appimage("/nix/store/abc-moth/bin/moth", None, Some(f), true), None);
        assert_eq!(running_appimage("/tmp/moth", None, Some(f), true), None);
        assert_eq!(running_appimage("/tmp/.mountx/moth", None, Some(f), true), None);
        assert_eq!(running_appimage("/opt/xy/moth", Some("/opt/x"), Some(f), true), None);
        assert_eq!(running_appimage("/tmp/.mount_M/moth", None, Some(f), false), None);
        assert_eq!(running_appimage("/tmp/.mount_M/moth", None, Some(""), true), None);
        assert_eq!(running_appimage("/tmp/.mount_M/moth", None, None, true), None);
    }

    #[test]
    fn an_install_is_classified_by_where_it_lives_and_package_managed_ones_never_replace_themselves() {
        assert_eq!(classify("windows", r"C:\Program Files\Moth\moth.exe", None, false), Some(InstallKind::WindowsExe));
        assert_eq!(classify("android", "/data/app/x", None, false), Some(InstallKind::Apk));
        assert_eq!(classify("linux", "/tmp/.mount_Moth/usr/bin/moth", Some("/home/a/Moth.AppImage"), true), Some(InstallKind::AppImage));
        assert_eq!(classify("linux", "/usr/bin/moth", None, true), Some(InstallKind::Deb));
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", None, true), None);
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", Some(""), true), None);
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", Some("/home/a/Other.AppImage"), true), None);
        assert_eq!(classify("linux", "/usr/bin/moth", Some("/home/a/Other.AppImage"), true), Some(InstallKind::Deb));
        assert_eq!(classify("linux", "/usr/bin/moth", None, false), None);
        assert_eq!(classify("macos", "/Applications/Moth", None, false), None);
    }

    #[test]
    fn a_manifest_is_refused_unless_every_address_checksum_and_size_is_sound() {
        let good = serde_json::to_string(&manifest("0.2.0", &[InstallKind::AppImage])).unwrap();
        assert!(parse_manifest(&good).is_ok());
        let http = good.replace("https://", "http://");
        assert!(parse_manifest(&http).unwrap_err().contains("https"));
        assert!(parse_manifest(&good.replace(SHA, "zz")).unwrap_err().contains("sha256"));
        assert!(parse_manifest(&good.replace("\"size\":10", "\"size\":0")).unwrap_err().contains("size"));
        let mut other = manifest("0.2.0", &[]);
        other.notes.version = "0.3.0".into();
        assert!(parse_manifest(&serde_json::to_string(&other).unwrap()).unwrap_err().contains("another version"));
        assert!(parse_manifest("<html>captive portal</html>").is_err());
        assert!(parse_manifest(&"x".repeat(MAX_MANIFEST_BYTES + 1)).unwrap_err().contains("too large"));
    }

    #[test]
    fn the_manifest_can_switch_connectors_off_and_name_a_sync_floor_and_older_manifests_still_read() {
        let mut m = manifest("0.2.0", &[InstallKind::AppImage]);
        let plain = serde_json::to_string(&m).unwrap();
        assert!(!plain.contains("disabled_connectors") && !plain.contains("min_sync_version"));
        assert_eq!(parse_manifest(&plain).unwrap().disabled_connectors, Vec::<String>::new());
        m.disabled_connectors = vec!["nintendo".into()];
        m.min_sync_version = Some(2);
        let parsed = parse_manifest(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!((parsed.disabled_connectors, parsed.min_sync_version), (vec!["nintendo".to_string()], Some(2)));
        m.disabled_connectors = vec!["Nin tendo".into()];
        assert!(parse_manifest(&serde_json::to_string(&m).unwrap()).unwrap_err().contains("switched-off"));
        m.disabled_connectors = vec!["epic".into(); MAX_DISABLED_CONNECTORS + 1];
        assert!(parse_manifest(&serde_json::to_string(&m).unwrap()).is_err());
    }

    #[test]
    fn the_privacy_line_names_github_only_after_the_fallback_answered() {
        assert!(!auto_check_sub(Lang::English, false).contains("GitHub"));
        assert!(auto_check_sub(Lang::English, true).contains("GitHub"));
    }

    #[test]
    fn the_sync_strip_shows_only_when_this_build_is_behind_and_has_no_dismiss() {
        assert!(sync_strip(Lang::English, None, 1, None).is_none());
        assert!(sync_strip(Lang::English, Some(1), 1, None).is_none());
        assert!(sync_strip(Lang::English, Some(2), 1, None).is_some());
        assert!(sync_strip(Lang::English, None, 1, Some(2)).is_some(), "a peer on a newer version");
        assert!(sync_strip(Lang::English, None, 2, Some(1)).is_none());
    }

    #[test]
    fn later_hides_the_update_item_for_a_day_and_the_item_carries_the_manifests_one_line() {
        assert!(!still_later(None, 100));
        assert!(still_later(Some(100), 100 + LATER_FOR_SECS - 1));
        assert!(!still_later(Some(100), 100 + LATER_FOR_SECS));
        assert!(!still_later(Some(500), 100), "a clock that went backwards shows it again");
        let base = UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(manifest("0.2.0", &[InstallKind::AppImage])), ..Default::default() };
        let item = view(Lang::English, &base).inbox.expect("item");
        assert_eq!((item.title.as_str(), item.sub.as_str(), item.download.as_str(), item.later.as_str()), ("Moth 0.2.0 is ready", "Fixes.", "Download", "Later"));
        assert!(view(Lang::English, &UpdateIn { later: true, ..base.clone() }).inbox.is_none());
        assert!(view(Lang::English, &UpdateIn { kind: None, ..base }).inbox.is_none(), "a package-managed install has nothing to download");
    }

    #[test]
    fn an_installed_newer_version_waits_for_a_restart_with_no_button_and_no_inbox_item() {
        let base = UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(manifest("0.2.0", &[InstallKind::AppImage])), ..Default::default() };
        let v = view(Lang::English, &UpdateIn { installed: Some("0.2.0".into()), ..base.clone() });
        assert_eq!((v.status, v.install_label.is_none(), v.inbox.is_none(), v.title.as_str()), (UpdatePhase::RestartPending, true, true, "Moth 0.2.0 is installed"));
        let restarted = view(Lang::English, &UpdateIn { current: "0.2.0".into(), installed: Some("0.2.0".into()), ..base });
        assert_eq!(restarted.status, UpdatePhase::UpToDate, "once the new version runs, the marker is stale");
    }

    #[test]
    fn only_a_matching_sha256_passes_and_case_does_not_matter() {
        assert!(sha256_matches(SHA, &SHA.to_uppercase()));
        assert!(!sha256_matches(SHA, &SHA.replace('0', "1")) && !sha256_matches("short", "short"));
    }

    #[test]
    fn checks_are_rate_limited_and_a_clock_that_went_backwards_is_due() {
        assert!(check_due(None, 100, AUTO_CHECK_EVERY_SECS));
        assert!(!check_due(Some(100), 100 + AUTO_CHECK_EVERY_SECS - 1, AUTO_CHECK_EVERY_SECS));
        assert!(check_due(Some(100), 100 + AUTO_CHECK_EVERY_SECS, AUTO_CHECK_EVERY_SECS));
        assert!(check_due(Some(500), 100, MANUAL_GAP_SECS), "clock behind the last check");
        assert!(check_due(Some(100), 161, MANUAL_GAP_SECS) && !check_due(Some(100), 159, MANUAL_GAP_SECS));
    }

    #[test]
    fn the_row_says_what_this_install_can_do_about_a_newer_version() {
        let base = UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(manifest("0.2.0", &[InstallKind::AppImage])), ..Default::default() };
        let v = view(Lang::English, &base);
        assert_eq!((v.status, v.install_label.as_deref(), v.latest.as_deref()), (UpdatePhase::Available, Some("Update"), Some("0.2.0")));
        assert_eq!(v.notes.as_ref().map(|n| n.version.as_str()), Some("0.2.0"));
        let nix = view(Lang::English, &UpdateIn { kind: None, ..base.clone() });
        assert_eq!((nix.status, nix.install_label.is_none()), (UpdatePhase::NoticeOnly, true));
        assert!(nix.sub.contains("package manager"));
        let nofile = view(Lang::English, &UpdateIn { kind: Some(InstallKind::Deb), ..base.clone() });
        assert_eq!(nofile.status, UpdatePhase::NoticeOnly);
        let same = view(Lang::English, &UpdateIn { latest: Some(manifest("0.1.0", &[InstallKind::AppImage])), ..base.clone() });
        assert_eq!((same.status, same.title.as_str()), (UpdatePhase::UpToDate, "Moth 0.1.0 is up to date"));
        let failed = view(Lang::English, &UpdateIn { latest: None, failed: Some("no connection".into()), ..base.clone() });
        assert_eq!((failed.status, failed.sub.as_str()), (UpdatePhase::Failed, "no connection"));
        assert_eq!(view(Lang::English, &UpdateIn { current: "0.1.0".into(), ..Default::default() }).status, UpdatePhase::Unchecked);
    }

    #[test]
    fn the_changelog_shows_once_after_an_update_and_never_on_a_first_launch_or_a_downgrade() {
        assert!(whats_new("0.1.0", None).is_none());
        assert!(whats_new("0.1.0", Some("0.1.0")).is_none());
        assert!(whats_new("0.1.0", Some("0.2.0")).is_none(), "a downgrade says nothing");
        assert!(whats_new("0.2.0", Some("0.1.0")).is_none(), "no notes compiled in for 0.2.0 yet");
    }

    #[test]
    fn release_notes_files_are_valid_one_per_version_and_the_embedded_list_matches_the_folder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../release-notes");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        on_disk.sort();
        let mut listed: Vec<String> = EMBEDDED_NOTES.iter().map(|(v, _)| format!("{v}.json")).collect();
        listed.sort();
        assert_eq!(on_disk, listed, "every file in release-notes/ is listed in EMBEDDED_NOTES");
        for (version, text) in EMBEDDED_NOTES {
            let n = parse_notes(text).unwrap_or_else(|e| panic!("release-notes/{version}.json: {e}"));
            assert_eq!(n.version, version, "the file name is its version");
        }
        let crate_version = env!("CARGO_PKG_VERSION");
        assert!(embedded_notes(crate_version).is_some(), "release-notes/{crate_version}.json is missing");
    }

    #[test]
    fn notes_with_a_bad_date_summary_or_change_are_refused() {
        assert!(validate_notes(&notes("0.2.0")).is_ok());
        assert!(validate_notes(&ReleaseNotes { date: "2026-13-01".into(), ..notes("0.2.0") }).is_err());
        assert!(validate_notes(&ReleaseNotes { date: "yesterday".into(), ..notes("0.2.0") }).is_err());
        assert!(validate_notes(&ReleaseNotes { summary: " ".into(), ..notes("0.2.0") }).is_err());
        assert!(validate_notes(&ReleaseNotes { changes: vec![], ..notes("0.2.0") }).is_err());
        assert!(validate_notes(&ReleaseNotes { changes: vec!["a".repeat(201)], ..notes("0.2.0") }).is_err());
        assert!(validate_notes(&notes("v2")).is_err());
        assert!(!installed_toast(Lang::English, InstallKind::Apk).is_empty());
    }
}
