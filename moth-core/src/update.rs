//! The update path's pure half: the manifest a release publishes, version order, which file fits
//! which install, the release-notes format, and the words the Settings row and the changelog use.
//! No network, no files and no clock: callers pass the bytes, the paths and the times.
//! Rationale in src-tauri/README.md, "Updates".

use serde::{Deserialize, Serialize};

use crate::i18n::{i18n_key, tr, tr_with, Lang};

/// The one place the app asks whether a newer version exists.
pub const MANIFEST_URL: &str = "https://updates.getmoth.app/v1/manifest.json";
pub const COUNT_URL: &str = "https://updates.getmoth.app/v1/count";
/// Asked only when `MANIFEST_URL` fails: the manifest attached to the newest GitHub release.
pub const MANIFEST_FALLBACK_URL: &str = concat!("https://github.com/", crate::public_repo!(), "/releases/latest/download/update-manifest.json");
/// Automatic checks run at most this often; the manual button waits `MANUAL_GAP_SECS`.
pub const AUTO_CHECK_EVERY_SECS: i64 = 24 * 3600;
pub const MANUAL_GAP_SECS: i64 = 60;
/// A manifest or installer larger than this is refused.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// The most changes a release, or one of its sections, lists.
pub const MAX_CHANGES: usize = 30;
pub const MAX_INSTALLER_BYTES: u64 = 400 * 1024 * 1024;
/// The Windows installer runs passive (`/P`, its progress window only), in update mode (`/UPDATE`, no uninstall
/// first) and starts Moth again when it succeeds (`/R`).
pub const WINDOWS_UPDATE_ARGS: [&str; 3] = ["/P", "/UPDATE", "/R"];
/// How long Moth stays open after starting the Windows installer, so an installer that stops at once is shown here.
pub const INSTALLER_GRACE_MS: u64 = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    WindowsExe,
    AppImage,
    Deb,
    Rpm,
    Apk,
}

pub fn platform_name(kind: Option<InstallKind>, flatpak: bool) -> &'static str {
    match kind {
        Some(InstallKind::WindowsExe) => "windows",
        Some(InstallKind::Apk) => "android",
        _ if flatpak => "flatpak",
        Some(InstallKind::AppImage) => "appimage",
        Some(InstallKind::Deb) => "deb",
        Some(InstallKind::Rpm) => "rpm",
        None => "linux",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountStored {
    #[serde(default)]
    pub last_day: Option<String>,
    #[serde(default)]
    pub last_week: Option<String>,
    #[serde(default)]
    pub last_month: Option<String>,
    #[serde(default)]
    pub sent_ever: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountFlags {
    pub d: bool,
    pub w: bool,
    pub m: bool,
    pub n: bool,
    pub g: u8,
}

pub const MAX_GROUP: u8 = 5;

pub fn count_flags(now: chrono::DateTime<chrono::Utc>, stored: &CountStored, devices: usize) -> Option<(CountFlags, CountStored)> {
    use chrono::Datelike;
    let today = now.date_naive();
    let last = stored.last_day.as_deref().and_then(|d| d.parse::<chrono::NaiveDate>().ok());
    if last.is_some_and(|last| today <= last) {
        return None;
    }
    let (week, month) = (format!("{}-W{:02}", today.iso_week().year(), today.iso_week().week()), format!("{:04}-{:02}", today.year(), today.month()));
    let w = stored.last_week.as_deref() != Some(week.as_str());
    let flags = CountFlags { d: true, w, m: stored.last_month.as_deref() != Some(month.as_str()), n: !stored.sent_ever, g: if w { devices.clamp(1, usize::from(MAX_GROUP)) as u8 } else { 0 } };
    Some((flags, CountStored { last_day: Some(today.to_string()), last_week: Some(week), last_month: Some(month), sent_ever: true }))
}

pub fn count_query(platform: &str, f: &CountFlags) -> String {
    let b = |v: bool| u8::from(v);
    format!("p={platform}&d={}&w={}&m={}&n={}&g={}", b(f.d), b(f.w), b(f.m), b(f.n), f.g)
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
pub fn classify(os: &str, exe: &str, appimage: Option<&str>, dpkg_present: bool, rpm_present: bool) -> Option<InstallKind> {
    match os {
        "windows" => Some(InstallKind::WindowsExe),
        "android" => Some(InstallKind::Apk),
        "linux" if exe.starts_with("/nix/store/") => None,
        "linux" if dpkg_present && exe.starts_with("/usr/") => Some(InstallKind::Deb),
        "linux" if rpm_present && exe.starts_with("/usr/") => Some(InstallKind::Rpm),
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
    /// Every change in one flat list: what an app without sections and the GitHub release show.
    pub changes: Vec<String>,
    /// The same changes grouped under short headings, when the release has them; the app shows these first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(any(test, feature = "ts"), ts(as = "Option<Vec<ReleaseSection>>", optional))]
    pub sections: Vec<ReleaseSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseSection {
    pub title: String,
    pub changes: Vec<String>,
    /// A theme id (`THEME_IDS`): the What's new dialog shows that theme's card beside the section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub theme: Option<String>,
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

pub use crate::sync_compat::{SyncStrip, SYNC_VERSION};
use crate::sync_compat::{PeerSync, SyncLevel};
/// A manifest names at most this many switched-off connectors.
pub const MAX_DISABLED_CONNECTORS: usize = 16;
/// "Later" on the update inbox item hides it for one automatic-check interval.
pub const LATER_FOR_SECS: i64 = AUTO_CHECK_EVERY_SECS;

/// A version longer than this is no version (the release tool holds to the same cap).
pub const MAX_VERSION_LEN: usize = 32;

/// A version's three numbers and its pre-release tail, if any.
type Parsed<'a> = ((u64, u64, u64), Option<&'a str>);

/// `major.minor.patch` of ASCII digits with an optional `-pre` tail of dot-separated, non-empty identifiers.
fn parse_version(v: &str) -> Option<Parsed<'_>> {
    if v.len() > MAX_VERSION_LEN {
        return None;
    }
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) if p.split('.').all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) => (c, Some(p)),
        Some(_) => return None,
        None => (v, None),
    };
    let mut parts = core.split('.');
    let mut next = || parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?.parse::<u64>().ok();
    let (a, b, c) = (next()?, next()?, next()?);
    parts.next().is_none().then_some(((a, b, c), pre))
}

/// Semver pre-release precedence: identifier by identifier, numbers by value and below words, words in ASCII order,
/// and a tail that runs out first sorts below; a release sorts above its pre-releases.
fn pre_order(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let (a, b) = match (a, b) {
        (None, None) => return Equal,
        (None, Some(_)) => return Greater,
        (Some(_), None) => return Less,
        (Some(a), Some(b)) => (a, b),
    };
    let numeric = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let (mut x, mut y) = (a.split('.'), b.split('.'));
    loop {
        let order = match (x.next(), y.next()) {
            (None, None) => return Equal,
            (None, Some(_)) => return Less,
            (Some(_), None) => return Greater,
            (Some(p), Some(q)) => match (numeric(p), numeric(q)) {
                (true, true) => {
                    let (p, q) = (p.trim_start_matches('0'), q.trim_start_matches('0'));
                    p.len().cmp(&q.len()).then_with(|| p.cmp(q))
                }
                (true, false) => Less,
                (false, true) => Greater,
                (false, false) => p.cmp(q),
            },
        };
        if order != Equal {
            return order;
        }
    }
}

pub fn is_version(v: &str) -> bool {
    parse_version(v).is_some()
}

/// Whether `candidate` is strictly newer than `current`; text that is no version is never newer.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_version(current), parse_version(candidate)) {
        (Some((core, pre)), Some((ccore, cpre))) => ccore.cmp(&core).then_with(|| pre_order(cpre, pre)).is_gt(),
        _ => false,
    }
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_theme(id: &str) -> bool {
    crate::settings_view::THEME_IDS.contains(&id)
}

fn is_date(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) && matches!(d[5..7].parse::<u32>(), Ok(1..=12)) && matches!(d[8..10].parse::<u32>(), Ok(1..=31))
}

/// Whether `s` is one line of 1 to `max` characters with no space at either end: what a release-notes file may say, so the
/// Markdown the release tool writes from it (`markdownText`) shows exactly that text.
fn is_one_line(s: &str, max: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= max && !s.contains(['\n', '\r'])
}

/// The checks a release-notes file passes before it ships: a real version and date, a one-line
/// summary and one to `MAX_CHANGES` short, non-empty changes; sections, when present, are at most eight, each a
/// one-line title of up to 40 characters over one to `MAX_CHANGES` changes held to the same rule, and together they hold
/// exactly the flat list's changes (each as often as it appears there), so the app and the GitHub release say the same.
pub fn validate_notes(n: &ReleaseNotes) -> Result<(), String> {
    if !is_version(&n.version) {
        return Err("the release notes name no valid version".into());
    }
    if !is_date(&n.date) {
        return Err(format!("\"{}\" is not a date (YYYY-MM-DD)", n.date));
    }
    if !is_one_line(&n.summary, 140) {
        return Err("the summary must be one line of 1 to 140 characters, with no space at either end".into());
    }
    if n.changes.is_empty() || n.changes.len() > MAX_CHANGES {
        return Err(format!("a release lists 1 to {MAX_CHANGES} changes"));
    }
    if let Some(bad) = n.changes.iter().find(|c| !is_one_line(c, 200)) {
        return Err(format!("a change must be one line of 1 to 200 characters, with no space at either end: \"{bad}\""));
    }
    if n.sections.len() > 8 {
        return Err("a release has at most 8 sections".into());
    }
    for s in &n.sections {
        if !is_one_line(&s.title, 40) {
            return Err("a section title must be one line of 1 to 40 characters, with no space at either end".into());
        }
        if s.changes.is_empty() || s.changes.len() > MAX_CHANGES {
            return Err(format!("the section \"{}\" lists 1 to {MAX_CHANGES} changes", s.title));
        }
        if let Some(bad) = s.changes.iter().find(|c| !is_one_line(c, 200)) {
            return Err(format!("a change must be one line of 1 to 200 characters, with no space at either end: \"{bad}\""));
        }
        if let Some(theme) = s.theme.as_deref().filter(|t| !is_theme(t)) {
            return Err(format!("the section \"{}\" names \"{theme}\", which is not a theme Moth ships", s.title));
        }
    }
    if !n.sections.is_empty() {
        let mut flat: Vec<&str> = n.changes.iter().map(String::as_str).collect();
        let mut grouped: Vec<&str> = n.sections.iter().flat_map(|s| s.changes.iter().map(String::as_str)).collect();
        flat.sort_unstable();
        grouped.sort_unstable();
        if flat != grouped {
            return Err("the sections must hold exactly the release's changes, each once".into());
        }
    }
    Ok(())
}

pub fn parse_notes(text: &str) -> Result<ReleaseNotes, String> {
    let notes: ReleaseNotes = serde_json::from_str(text).map_err(|e| format!("release notes are not valid: {e}"))?;
    validate_notes(&notes)?;
    Ok(notes)
}

/// The public half of the update signing key, as 64 hex digits (key ceremony 2026-11-26; the seed stays with Nenad
/// and in the release environment's `MOTH_UPDATE_SEED`). A build verifies the manifest's signature against it.
/// Separate from the licence key.
pub const UPDATE_PUBLIC_KEY: &str = "7706af5e48239826d7dba524ecb9455307950aaf623c7631f5d5e78635029800";
/// What the manifest signature covers: this line, then the manifest's exact bytes, so a signature made for a
/// manifest means nothing anywhere else.
pub const MANIFEST_SIG_CONTEXT: &[u8] = b"moth-update-manifest-1\n";
/// The detached signature sits next to the manifest under the same address plus this suffix.
pub const SIG_SUFFIX: &str = ".sig";
/// A signature file larger than this is refused unread (one is 86 characters).
pub const MAX_SIG_BYTES: usize = 1024;

pub const NO_KEY: &str = i18n_key("This copy of Moth has no update key, so it doesn't trust any update.");
pub const BAD_SIG: &str = i18n_key("The update list isn't signed by Moth, so Moth ignored it.");
/// A signed list that could not be read as a manifest; the detail goes to the log only.
pub const UNREADABLE: &str = i18n_key("The update list couldn't be read, so Moth ignored it.");
pub const CANT_START: &str = i18n_key("Couldn't start looking for updates.");
pub const UNREACHABLE: &str = i18n_key("Couldn't reach the update server. Moth tries again later.");
/// `{}` is the HTTP status.
pub const ANSWERED: &str = i18n_key("The update server answered {}.");

/// The English sentence for a status the update server answered; `failure_in` translates it.
pub fn answered(status: u16) -> String {
    ANSWERED.replace("{}", &status.to_string())
}

/// A stored check failure in `lang`. `update_state.failed` keeps the English sentence, so a state written by an
/// older build translates too; a status in `ANSWERED` is read back out of the sentence.
pub fn failure_in(lang: Lang, english: &str) -> String {
    let (head, tail) = ANSWERED.split_once("{}").unwrap_or((ANSWERED, ""));
    let status = english.strip_prefix(head).and_then(|r| r.strip_suffix(tail)).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    match status {
        Some(n) => tr_with(lang, ANSWERED, &[n]),
        None => tr(lang, english),
    }
}

/// A 32-byte public key from 64 hex digits; anything else (the placeholder included) is `None`.
pub fn key_from_hex(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The compiled-in update key, or `None` while it is the placeholder.
pub fn update_key() -> Option<[u8; 32]> {
    key_from_hex(UPDATE_PUBLIC_KEY)
}

fn signed_manifest_bytes(manifest: &[u8]) -> Vec<u8> {
    let mut out = MANIFEST_SIG_CONTEXT.to_vec();
    out.extend_from_slice(manifest);
    out
}

/// The detached signature of `manifest` (its exact bytes) under the 32-byte seed: base64url without padding.
/// The release tool is `scripts/sign_update_manifest.mjs`; this is the same scheme, for tests.
pub fn sign_manifest(manifest: &[u8], seed: &[u8; 32]) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ed25519_dalek::{Signer, SigningKey};
    URL_SAFE_NO_PAD.encode(SigningKey::from_bytes(seed).sign(&signed_manifest_bytes(manifest)).to_bytes())
}

/// Whether `sig_text` is a signature of exactly these manifest bytes by `public`. Fails closed: no key, a
/// malformed or oversized signature, a weak key or a wrong signature all refuse, with one short sentence.
pub fn verify_manifest(manifest: &[u8], sig_text: &[u8], public: Option<&[u8; 32]>) -> Result<(), String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ed25519_dalek::{Signature, VerifyingKey};
    let public = public.ok_or(NO_KEY)?;
    let key = VerifyingKey::from_bytes(public).map_err(|_| NO_KEY)?;
    if key.is_weak() {
        return Err(NO_KEY.into());
    }
    if sig_text.len() > MAX_SIG_BYTES {
        return Err(BAD_SIG.into());
    }
    let text = std::str::from_utf8(sig_text).map_err(|_| BAD_SIG)?.trim();
    let raw = URL_SAFE_NO_PAD.decode(text).map_err(|_| BAD_SIG)?;
    let sig = Signature::from_slice(&raw).map_err(|_| BAD_SIG)?;
    key.verify_strict(&signed_manifest_bytes(manifest), &sig).map_err(|_| BAD_SIG.to_string())
}

/// A manifest as fetched: the signature is checked over the exact bytes first, and only then are they read.
pub fn read_signed_manifest(manifest: &[u8], sig_text: &[u8], public: Option<&[u8; 32]>) -> Result<Manifest, String> {
    if manifest.len() > MAX_MANIFEST_BYTES {
        return Err("the update list is too large".into());
    }
    verify_manifest(manifest, sig_text, public)?;
    parse_manifest(std::str::from_utf8(manifest).map_err(|_| "the update list is not valid text".to_string())?)
}

/// One line of at most `max` characters: line breaks become spaces, the ends are trimmed.
fn one_line(text: &str, max: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect::<String>().trim_end().to_string()
}

/// The one place that decides what a signed manifest's notes may carry. They are held to what the app can show rather
/// than to the release rules: a bad date becomes empty, the summary and each change are cut to one line of 140 and 200
/// characters, empty changes go and only the first `MAX_CHANGES` stay; section titles and changes are cut the same way (to
/// 40 and 200), so they still match the flat list they group; a section's `theme` that is not a string naming a theme
/// this build ships is dropped, and sections that still break the rules (or cannot be read) are dropped whole.
fn lenient_notes(n: &mut ReleaseNotes, sections: Option<serde_json::Value>) {
    if !is_date(&n.date) {
        n.date.clear();
    }
    n.summary = one_line(&n.summary, 140);
    n.changes = n.changes.iter().map(|c| one_line(c, 200)).filter(|c| !c.is_empty()).take(MAX_CHANGES).collect();
    let mut sections = sections.unwrap_or_default();
    for s in sections.as_array_mut().into_iter().flatten().filter_map(serde_json::Value::as_object_mut) {
        if !s.get("theme").and_then(serde_json::Value::as_str).is_some_and(is_theme) {
            s.remove("theme");
        }
    }
    n.sections = serde_json::from_value::<Vec<ReleaseSection>>(sections)
        .ok()
        .map(|list| {
            list.into_iter()
                .map(|s| ReleaseSection { title: one_line(&s.title, 40), changes: s.changes.iter().map(|c| one_line(c, 200)).filter(|c| !c.is_empty()).collect(), theme: s.theme })
                .collect::<Vec<_>>()
        })
        .filter(|s| validate_notes(&ReleaseNotes { sections: s.clone(), date: "2000-01-01".into(), summary: "-".into(), ..n.clone() }).is_ok())
        .unwrap_or_default();
}

/// Brings a manifest's raw notes to the shape `ReleaseNotes` reads: a date or summary that is missing or not text
/// becomes empty, changes that are not text go (missing changes become none), and the sections are taken out for
/// `lenient_notes` to read on their own. The notes' `version` is checked by the caller.
fn loose_notes_shape(n: &mut serde_json::Map<String, serde_json::Value>) -> Option<serde_json::Value> {
    for key in ["date", "summary"] {
        if !n.get(key).is_some_and(serde_json::Value::is_string) {
            n.insert(key.into(), serde_json::Value::String(String::new()));
        }
    }
    let changes: Vec<serde_json::Value> = n.get("changes").and_then(serde_json::Value::as_array).map(|a| a.iter().filter(|c| c.is_string()).cloned().collect()).unwrap_or_default();
    n.insert("changes".into(), serde_json::Value::Array(changes));
    n.remove("sections")
}

/// The installers a manifest offers: entries this build can read with an https address, a sha256 and a size inside
/// the cap. Anything else (a kind this build does not know, a bad field, an entry that is no object) is dropped.
/// A kind that more than one entry names offers no installer at all, counted before anything is dropped, so a
/// dropped entry can never hand its kind to a sibling built for another device.
fn sound_assets(raw: Option<serde_json::Value>) -> Vec<Asset> {
    let Some(serde_json::Value::Array(list)) = raw else { return Vec::new() };
    let kind_of = |a: &serde_json::Value| a.get("kind").and_then(|k| serde_json::from_value::<InstallKind>(k.clone()).ok());
    let named: Vec<InstallKind> = list.iter().filter_map(kind_of).collect();
    let once = |k: InstallKind| named.iter().filter(|n| **n == k).count() == 1;
    list.into_iter()
        .filter_map(|a| serde_json::from_value::<Asset>(a).ok())
        .filter(|a| once(a.kind) && a.url.starts_with("https://") && is_sha256(&a.sha256) && a.size > 0 && a.size <= MAX_INSTALLER_BYTES)
        .collect()
}

fn is_connector_id(c: &str) -> bool {
    !c.is_empty() && c.len() <= 24 && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The switched-off connectors: the first `MAX_DISABLED_CONNECTORS` distinct well-formed ids; anything else is dropped.
fn sound_connectors(raw: Option<serde_json::Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in raw.as_ref().and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(serde_json::Value::as_str) {
        if out.len() < MAX_DISABLED_CONNECTORS && is_connector_id(c) && !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    }
    out
}

/// Reads a manifest once its signature passed (`read_signed_manifest`). A signed manifest always delivers its switches,
/// so only a list that is no JSON object, names no valid version, or carries no notes for that version is refused.
/// Everything else degrades: installers that break the rules (`sound_assets`) and connector ids that do
/// (`sound_connectors`) are dropped, a `min_sync_version` that is no u32 is none, and the notes are trimmed to what the
/// app can show (`lenient_notes`), down to no change at all. The release-notes rules are enforced where notes are
/// written (`parse_notes`, `notesProblem`), never here, so a later release that loosens any rule can never make this
/// build refuse the whole list (and with it the update and the `disabled_connectors` switch).
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    use serde_json::Value;
    if text.len() > MAX_MANIFEST_BYTES {
        return Err("the update list is too large".into());
    }
    let Value::Object(mut raw) = serde_json::from_str(text).map_err(|e| format!("the update list is not valid: {e}"))? else {
        return Err("the update list is not valid".into());
    };
    let version = raw.get("version").and_then(Value::as_str).filter(|v| is_version(v)).ok_or("the update list names no valid version")?.to_string();
    let Some(Value::Object(mut notes)) = raw.remove("notes") else {
        return Err("the release notes belong to another version".into());
    };
    if notes.get("version").and_then(Value::as_str) != Some(version.as_str()) {
        return Err("the release notes belong to another version".into());
    }
    let sections = loose_notes_shape(&mut notes);
    let mut notes: ReleaseNotes = serde_json::from_value(Value::Object(notes)).map_err(|e| format!("the update list is not valid: {e}"))?;
    lenient_notes(&mut notes, sections);
    Ok(Manifest {
        version,
        assets: sound_assets(raw.remove("assets")),
        notes,
        disabled_connectors: sound_connectors(raw.remove("disabled_connectors")),
        min_sync_version: raw.get("min_sync_version").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()),
    })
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

/// The manifest's sync floor (`min_sync_version`), when the last good manifest named one.
pub fn sync_floor(m: Option<&Manifest>) -> Option<u32> {
    m.and_then(|m| m.min_sync_version)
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

/// The inbox item for a newer version that can be installed from here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpdateInbox {
    /// The last Update didn't install: the primary action goes to Settings and starts the install again.
    pub retry: bool,
    pub title: String,
    /// The one line the manifest's notes carry.
    pub sub: String,
    pub download: String,
    pub later: String,
}

/// Release notes compiled into the app, one per shipped version. A test keeps this list equal to the `release-notes/` folder.
pub const EMBEDDED_NOTES: [(&str, &str); 8] = [("0.1.0", include_str!("../../release-notes/0.1.0.json")), ("0.1.1", include_str!("../../release-notes/0.1.1.json")), ("0.1.2", include_str!("../../release-notes/0.1.2.json")), ("0.1.3", include_str!("../../release-notes/0.1.3.json")), ("0.1.4", include_str!("../../release-notes/0.1.4.json")), ("0.1.5", include_str!("../../release-notes/0.1.5.json")), ("0.1.6", include_str!("../../release-notes/0.1.6.json")), ("0.1.7", include_str!("../../release-notes/0.1.7.json"))];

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
    pub count_me: bool,
    pub count_note_seen: bool,
    /// "Later" was pressed on the inbox item within the last day.
    pub later: bool,
    /// The sync level this build speaks; none means `SyncLevel::THIS_BUILD` (tests pass others).
    pub this_sync: Option<SyncLevel>,
    /// The paired devices with what they advertised (`moth_core::sync_compat`).
    pub peers: Vec<PeerSync>,
    /// The manifest came from the GitHub fallback: the notice shows, but Moth does not install from it.
    pub from_fallback: bool,
    /// The version the last Update put on disk, if it is newer than the running one.
    pub installed: Option<String>,
    /// The version whose Windows install failed after Moth closed (`settle` said `Failed`).
    pub failed_install: Option<String>,
    /// The installer stopped with an error while Moth was still open.
    pub install_error: Option<InstallError>,
}

/// Written before the Windows installer starts, so the next start can tell whether the update went in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingInstall {
    /// The version that pressed Update.
    pub from: String,
    /// The version being installed.
    pub to: String,
    /// The start-up toast for a failed install has shown.
    #[serde(default)]
    pub shown: bool,
}

/// An installer that stopped with an error inside the grace period, for the version it was meant to install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallError {
    pub version: String,
    pub code: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// No marker, or one this version has nothing to say about: the marker is cleared.
    Nothing,
    /// This version is the one the marker waited for, or newer.
    Updated(String),
    /// Moth still runs the version that pressed Update: the install of this version didn't happen.
    Failed(String),
}

/// What the start of this version makes of the pending-install marker.
pub fn settle(running: &str, pending: Option<&PendingInstall>) -> Settled {
    match pending {
        None => Settled::Nothing,
        Some(p) if !is_newer(running, &p.to) => Settled::Updated(running.to_string()),
        Some(p) if running == p.from => Settled::Failed(p.to.clone()),
        Some(_) => Settled::Nothing,
    }
}

/// The one-off toast at start after a Windows update; `retry` carries the Update action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpdateNotice {
    pub text: String,
    pub retry: bool,
}

pub fn updated_notice(lang: Lang, version: &str) -> UpdateNotice {
    UpdateNotice { text: tr_with(lang, "Moth updated to {}.", &[version]), retry: false }
}

pub fn failed_notice(lang: Lang, version: &str) -> UpdateNotice {
    UpdateNotice { text: failed_install_line(lang, version), retry: true }
}

fn failed_install_line(lang: Lang, version: &str) -> String {
    tr_with(lang, "Moth {} didn't install. Press Update to try again.", &[version])
}

/// The installer stopped with this exit code while Moth was still open.
pub fn installer_error(lang: Lang, code: i32) -> String {
    tr_with(lang, "The update didn't install (error {}). Press Update to try again.", &[&code.to_string()])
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
    pub count_me: bool,
    pub count_note_seen: bool,
    /// What Settings > About shows: "Looked for updates today, 09:12" style line.
    pub checked_line: String,
    pub inbox: Option<UpdateInbox>,
    pub sync_strip: Option<SyncStrip>,
}

/// Whether the notes say anything: a summary, a change or a section. A manifest whose notes were trimmed to nothing
/// (`lenient_notes`) offers no notes, so the app neither promises them nor opens an empty dialog.
fn has_notes(n: &ReleaseNotes) -> bool {
    !n.summary.is_empty() || !n.changes.is_empty() || !n.sections.is_empty()
}

/// What the notice says when the manifest came from the fallback and Moth will not install from it.
pub fn fallback_notice(lang: Lang) -> String {
    tr(lang, "Download this update from getmoth.app or GitHub.")
}

pub fn view(lang: Lang, i: &UpdateIn) -> UpdateView {
    let newer = i.latest.as_ref().filter(|m| is_newer(&i.current, &m.version));
    let has_file = newer.is_some_and(|m| i.kind.is_some_and(|k| pick(m, k).is_some()));
    let pending = i.installed.as_deref().filter(|v| is_newer(&i.current, v));
    let install_error = i.install_error.as_ref().filter(|e| newer.is_some_and(|m| m.version == e.version));
    let (status, title, sub) = match (newer, &i.failed) {
        _ if pending.is_some() => (UpdatePhase::RestartPending, tr_with(lang, "Moth {} is installed", &[pending.unwrap_or_default()]), tr(lang, "Restart Moth to start using it.")),
        (Some(m), _) if has_file && i.from_fallback => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), fallback_notice(lang)),
        (Some(m), _) if has_file && install_error.is_some() => (UpdatePhase::Available, tr_with(lang, "Moth {} is available", &[&m.version]), installer_error(lang, install_error.map_or(0, |e| e.code))),
        (Some(m), _) if has_file && has_notes(&m.notes) => (UpdatePhase::Available, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "Read what changed, then update. Your data stays.")),
        (Some(m), _) if has_file => (UpdatePhase::Available, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "This version has no release notes.")),
        (Some(m), _) if i.kind.is_none() => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "Managed by a package manager. Update it there.")),
        (Some(m), _) => (UpdatePhase::NoticeOnly, tr_with(lang, "Moth {} is available", &[&m.version]), tr(lang, "There's no installer for this device yet.")),
        (None, Some(why)) => (UpdatePhase::Failed, tr(lang, "Couldn't look for updates"), failure_in(lang, why)),
        (None, None) if i.checked.is_some() => (UpdatePhase::UpToDate, tr_with(lang, "Moth {} is up to date", &[&i.current]), tr_with(lang, "Looked for updates {}.", &[i.checked.as_deref().unwrap_or_default()])),
        (None, None) => (UpdatePhase::Unchecked, tr_with(lang, "Moth {}", &[&i.current]), tr(lang, "Moth hasn't looked for updates yet.")),
    };
    UpdateView {
        status,
        current: i.current.clone(),
        latest: newer.map(|m| m.version.clone()),
        title,
        sub,
        check_label: tr(lang, "Look for updates"),
        install_label: (status == UpdatePhase::Available).then(|| tr(lang, "Update")),
        notes: newer.filter(|m| has_notes(&m.notes)).map(|m| m.notes.clone()),
        notes_heading: tr(lang, "What's new"),
        auto_check: i.auto_check,
        count_me: i.count_me,
        count_note_seen: i.count_note_seen,
        auto_check_label: tr(lang, "Look for updates automatically"),
        checked_line: i.checked.as_deref().map_or_else(|| tr(lang, "Moth hasn't looked for updates yet."), |c| tr_with(lang, "Looked for updates {}.", &[c])),
        inbox: newer.filter(|_| status == UpdatePhase::Available).and_then(|m| match &i.failed_install {
            Some(v) => Some(UpdateInbox { retry: true, title: failed_install_line(lang, v), sub: m.notes.summary.clone(), download: tr(lang, "Update"), later: tr(lang, "Later") }),
            None => (!i.later).then(|| UpdateInbox { retry: false, title: tr_with(lang, "Moth {} is ready", &[&m.version]), sub: m.notes.summary.clone(), download: tr(lang, "Download"), later: tr(lang, "Later") }),
        }),
        sync_strip: crate::sync_compat::strip(lang, i.this_sync.unwrap_or(SyncLevel::THIS_BUILD), sync_floor(i.latest.as_ref()), &i.peers, status == UpdatePhase::Available),
        auto_check_sub: auto_check_sub(lang, i.from_fallback),
    }
}

/// The privacy line under the check switch; the GitHub sentence only appears once the fallback has answered.
fn auto_check_sub(lang: Lang, from_fallback: bool) -> String {
    if from_fallback {
        tr(lang, "Looks on getmoth.app once a day for a new version, or the GitHub release page if it can't be reached. Installs only when you press Update.")
    } else {
        tr(lang, "Looks on getmoth.app once a day for a new version. Installs only when you press Update.")
    }
}

/// The toast after Update ran.
pub fn installed_toast(lang: Lang, kind: InstallKind) -> String {
    tr(lang, match kind {
        InstallKind::WindowsExe => "Installing the update. Moth closes and starts again when it's done.",
        InstallKind::AppImage => "Updated. Restart Moth to use the new version.",
        InstallKind::Deb | InstallKind::Rpm => "The installer is opening. Finish it, then start Moth.",
        InstallKind::Apk => "Allow Android to install the update.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn notes(v: &str) -> ReleaseNotes {
        ReleaseNotes { version: v.into(), date: "2026-11-01".into(), summary: "Fixes.".into(), changes: vec!["One thing.".into()], sections: vec![] }
    }

    fn manifest(v: &str, kinds: &[InstallKind]) -> Manifest {
        Manifest { version: v.into(), notes: notes(v), disabled_connectors: vec![], min_sync_version: None, assets: kinds.iter().map(|k| Asset { kind: *k, url: format!("https://updates.getmoth.app/{v}/{k:?}"), sha256: SHA.into(), size: 10 }).collect() }
    }

    /// A throwaway key made in the test from its own name: never a release key.
    fn throwaway_seed(tag: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(format!("throwaway update key for a test: {tag}")).into()
    }

    fn public_of(seed: &[u8; 32]) -> [u8; 32] {
        ed25519_dalek::SigningKey::from_bytes(seed).verifying_key().to_bytes()
    }

    #[test]
    fn only_a_manifest_signed_by_the_compiled_key_over_its_exact_bytes_is_read() {
        let seed = throwaway_seed("exact bytes");
        let public = public_of(&seed);
        let bytes = serde_json::to_vec(&manifest("0.2.0", &[InstallKind::AppImage])).unwrap();
        let sig = sign_manifest(&bytes, &seed);
        assert_eq!(read_signed_manifest(&bytes, sig.as_bytes(), Some(&public)).unwrap().version, "0.2.0");
        assert!(read_signed_manifest(&bytes, format!("{sig}\n").as_bytes(), Some(&public)).is_ok(), "a trailing newline is fine");
        let mut changed = bytes.clone();
        changed.push(b' ');
        assert_eq!(read_signed_manifest(&changed, sig.as_bytes(), Some(&public)).unwrap_err(), BAD_SIG, "one added byte breaks it");
        assert_eq!(read_signed_manifest(&bytes, sig.as_bytes(), Some(&public_of(&throwaway_seed("other")))).unwrap_err(), BAD_SIG);
        assert_eq!(read_signed_manifest(&bytes, b"", Some(&public)).unwrap_err(), BAD_SIG, "missing");
        assert_eq!(read_signed_manifest(&bytes, b"not base64 !", Some(&public)).unwrap_err(), BAD_SIG, "malformed");
        assert_eq!(read_signed_manifest(&bytes, &sig.as_bytes()[..40], Some(&public)).unwrap_err(), BAD_SIG, "short");
        assert_eq!(read_signed_manifest(&bytes, &vec![b'A'; MAX_SIG_BYTES + 1], Some(&public)).unwrap_err(), BAD_SIG, "oversized");
        assert_eq!(read_signed_manifest(&bytes, &[0xff, 0xfe], Some(&public)).unwrap_err(), BAD_SIG, "not text");
        assert_eq!(read_signed_manifest(&bytes, sig.as_bytes(), None).unwrap_err(), NO_KEY, "no key: nothing is trusted");
    }

    #[test]
    fn a_signature_made_without_the_context_line_or_for_a_licence_does_not_verify() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        use ed25519_dalek::Signer;
        let seed = throwaway_seed("context");
        let bytes = serde_json::to_vec(&manifest("0.2.0", &[])).unwrap();
        let bare = URL_SAFE_NO_PAD.encode(ed25519_dalek::SigningKey::from_bytes(&seed).sign(&bytes).to_bytes());
        assert_eq!(verify_manifest(&bytes, bare.as_bytes(), Some(&public_of(&seed))).unwrap_err(), BAD_SIG);
    }

    #[test]
    fn a_weak_or_impossible_key_trusts_nothing() {
        let bytes = serde_json::to_vec(&manifest("0.2.0", &[])).unwrap();
        let sig = sign_manifest(&bytes, &throwaway_seed("weak"));
        let identity = {
            let mut k = [0u8; 32];
            k[0] = 1;
            k
        };
        assert_eq!(verify_manifest(&bytes, sig.as_bytes(), Some(&identity)).unwrap_err(), NO_KEY, "a small-order key would accept forgeries");
        assert_eq!(verify_manifest(&bytes, sig.as_bytes(), Some(&[0u8; 32])).unwrap_err(), NO_KEY);
    }

    #[test]
    fn the_compiled_key_is_the_placeholder_or_a_sound_key_and_the_placeholder_fails_closed() {
        match update_key() {
            None => assert!(UPDATE_PUBLIC_KEY.starts_with("PLACEHOLDER"), "a key that does not parse must be the marked placeholder"),
            Some(k) => {
                let key = ed25519_dalek::VerifyingKey::from_bytes(&k).expect("the compiled update key is a curve point");
                assert!(!key.is_weak());
            }
        }
        assert_ne!(Some(public_of(&throwaway_seed("exact bytes"))), update_key());
        assert_eq!(key_from_hex(&"Ab".repeat(32)), Some([0xab; 32]));
        assert!(key_from_hex("PLACEHOLDER").is_none() && key_from_hex(&"g".repeat(64)).is_none() && key_from_hex(&"a".repeat(62)).is_none());
    }

    #[test]
    fn the_signing_tool_and_this_crate_use_the_same_scheme() {
        let seed = [0x11; 32];
        assert_eq!(public_of(&seed).iter().map(|b| format!("{b:02x}")).collect::<String>(), "d04ab232742bb4ab3a1368bd4615e4e6d0224ab71a016baf8520a332c9778737");
        assert_eq!(sign_manifest(br#"{"version":"0.2.0"}"#, &seed), "zVwedqyhjZihTzKMX-g5jKILZdkLeIqXjnVdLddV5LJVMYkMWCQpk4s0qgGVHONYRai5ilVyHBODekrtqdCLDg", "same vector as scripts/sign_update_manifest.test.mjs");
    }

    #[test]
    fn versions_order_numerically_and_a_prerelease_sorts_below_its_release() {
        assert!(is_newer("0.9.0", "0.10.0") && is_newer("0.1.0", "0.1.1") && is_newer("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0") && !is_newer("0.2.0", "0.1.9") && !is_newer("1.0.0", "1.0.0-rc1"));
        assert!(is_newer("1.0.0-rc1", "1.0.0-rc2") && !is_newer("1.0.0-rc2", "1.0.0-rc1"), "pre-releases of one version order among themselves");
        assert!(parse_version("9.0.0-x/../../a").is_none() && parse_version("9.0.0-x\ny").is_none() && parse_version("1.0.0-rc.1").is_some() && parse_version("1.0.0-rc-1").is_some() && parse_version("1.0.0-a..b").is_none());
        assert!(!is_newer("0.1.0", "latest") && !is_newer("x", "0.2.0") && !is_newer("0.1.0", "0.2") && !is_newer("0.1.0", "0.2.0.1") && !is_newer("0.1.0", "0.2.0-"));
        for bad in ["+1.0.0", "1.+0.0", "1.0.+0", "1. 0.0", "１.0.0", "1..0", ".1.0.0"] {
            assert!(parse_version(bad).is_none(), "{bad}: ASCII digits only");
        }
        assert!(is_version(&format!("1.0.0-{}", "a".repeat(MAX_VERSION_LEN - 6))) && !is_version(&format!("1.0.0-{}", "a".repeat(MAX_VERSION_LEN - 5))), "capped at MAX_VERSION_LEN");
        assert!(!is_version(&format!("{}.0.0", "0".repeat(40))));
    }

    #[test]
    fn versions_read_and_order_like_the_release_tool_by_the_shared_table() {
        let t: serde_json::Value = serde_json::from_str(include_str!("../testdata/version_order.json")).unwrap();
        let list = |k: &str| t[k].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
        for v in list("valid") {
            assert!(is_version(&v), "{v:?} is a version");
        }
        for v in list("invalid") {
            assert!(!is_version(&v), "{v:?} is no version");
        }
        let up = list("ascending");
        for (i, a) in up.iter().enumerate() {
            assert!(is_version(a), "{a}");
            for (j, b) in up.iter().enumerate() {
                assert_eq!(is_newer(a, b), j > i, "{b} newer than {a}");
            }
        }
        for pair in t["same"].as_array().unwrap() {
            let (a, b) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
            assert!(is_version(a) && is_version(b) && !is_newer(a, b) && !is_newer(b, a), "{a} = {b}");
        }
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
        assert_eq!(classify("windows", r"C:\Program Files\Moth\moth.exe", None, false, false), Some(InstallKind::WindowsExe));
        assert_eq!(classify("android", "/data/app/x", None, false, false), Some(InstallKind::Apk));
        assert_eq!(classify("linux", "/tmp/.mount_Moth/usr/bin/moth", Some("/home/a/Moth.AppImage"), true, false), Some(InstallKind::AppImage));
        assert_eq!(classify("linux", "/usr/bin/moth", None, true, false), Some(InstallKind::Deb));
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", None, true, false), None);
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", Some(""), true, false), None);
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", Some("/home/a/Other.AppImage"), true, false), None);
        assert_eq!(classify("linux", "/usr/bin/moth", Some("/home/a/Other.AppImage"), true, false), Some(InstallKind::Deb));
        assert_eq!(classify("linux", "/usr/bin/moth", None, false, false), None);
        assert_eq!(classify("linux", "/usr/bin/moth", None, false, true), Some(InstallKind::Rpm));
        assert_eq!(classify("linux", "/usr/bin/moth", None, true, true), Some(InstallKind::Deb));
        assert_eq!(classify("linux", "/nix/store/abc-moth/bin/moth", None, false, true), None);
        assert_eq!(classify("linux", "/home/a/moth", None, false, true), None);
        assert_eq!(classify("macos", "/Applications/Moth", None, false, false), None);
    }

    #[test]
    fn an_installer_whose_address_checksum_size_or_kind_is_unsound_is_dropped_and_the_switches_stay() {
        let mut m = manifest("0.2.0", &[InstallKind::AppImage]);
        m.disabled_connectors = vec!["epic".into()];
        m.min_sync_version = Some(3);
        let good = serde_json::to_string(&m).unwrap();
        assert_eq!(parse_manifest(&good).unwrap().assets.len(), 1);
        for bad in [good.replace("https://", "http://"), good.replace(SHA, "zz"), good.replace("\"size\":10", "\"size\":0"), good.replace("\"app_image\"", "\"flatpak\""), good.replace("\"size\":10", "\"size\":-1")] {
            let read = parse_manifest(&bad).unwrap_or_else(|e| panic!("{bad}: {e}"));
            assert!(read.assets.is_empty(), "{bad}");
            assert_eq!((read.disabled_connectors.as_slice(), read.min_sync_version), (["epic".to_string()].as_slice(), Some(3)), "{bad}");
        }
        let mut raw: serde_json::Value = serde_json::from_str(&good).unwrap();
        let deb = serde_json::json!({"kind": "deb", "url": "https://h/x.deb", "sha256": SHA, "size": 5, "arch": "arm64"});
        raw["assets"] = serde_json::json!([{"kind": "flatpak", "url": "https://h/x.flatpak", "sha256": SHA, "size": 5}, 5, null, "x", deb]);
        let read = parse_manifest(&raw.to_string()).unwrap();
        assert_eq!(read.assets.iter().map(|a| a.kind).collect::<Vec<_>>(), [InstallKind::Deb], "an unknown kind and entries that are no installer go, the rest stays");
        assert_eq!((read.disabled_connectors.as_slice(), read.min_sync_version), (["epic".to_string()].as_slice(), Some(3)));
        for assets in [serde_json::Value::Null, serde_json::json!("x"), serde_json::json!({"deb": 1})] {
            raw["assets"] = assets;
            let read = parse_manifest(&raw.to_string()).unwrap();
            assert!(read.assets.is_empty() && read.disabled_connectors == ["epic"] && read.min_sync_version == Some(3));
        }
        raw.as_object_mut().unwrap().remove("assets");
        assert_eq!(parse_manifest(&raw.to_string()).unwrap().disabled_connectors, ["epic"], "no assets at all: no install, the switches stay");
        let mut other = manifest("0.2.0", &[]);
        other.notes.version = "0.3.0".into();
        assert!(parse_manifest(&serde_json::to_string(&other).unwrap()).unwrap_err().contains("another version"));
        assert!(parse_manifest("<html>captive portal</html>").is_err());
        for not_an_object in ["[]", "5", "null", "\"x\""] {
            assert!(parse_manifest(not_an_object).is_err(), "{not_an_object}");
        }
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
        m.disabled_connectors = vec!["Nin tendo".into(), "epic".into(), "epic".into()];
        assert_eq!(parse_manifest(&serde_json::to_string(&m).unwrap()).unwrap().disabled_connectors, ["epic"], "a malformed id and a repeat go, the rest stays");
        m.disabled_connectors = (0..MAX_DISABLED_CONNECTORS + 4).map(|i| format!("c{i}")).collect();
        assert_eq!(parse_manifest(&serde_json::to_string(&m).unwrap()).unwrap().disabled_connectors, m.disabled_connectors[..MAX_DISABLED_CONNECTORS]);
    }

    #[test]
    fn null_missing_or_garbage_switches_read_as_none_and_never_refuse_the_list() {
        let base = serde_json::to_value(manifest("0.2.0", &[InstallKind::Deb])).unwrap();
        let with = |key: &str, value: Option<serde_json::Value>| {
            let mut raw = base.clone();
            raw["disabled_connectors"] = serde_json::json!(["epic"]);
            raw["min_sync_version"] = serde_json::json!(3);
            match value {
                Some(v) => raw[key] = v,
                None => drop(raw.as_object_mut().unwrap().remove(key)),
            }
            parse_manifest(&raw.to_string()).unwrap_or_else(|e| panic!("{key}: {e}"))
        };
        for v in [None, Some(serde_json::Value::Null), Some(serde_json::json!("epic")), Some(serde_json::json!({"epic": true})), Some(serde_json::json!([5, null, ["epic"]]))] {
            let m = with("disabled_connectors", v.clone());
            assert!(m.disabled_connectors.is_empty(), "{v:?}");
            assert_eq!((m.min_sync_version, m.assets.len()), (Some(3), 1), "{v:?}: the rest of the list stays");
        }
        for v in [None, Some(serde_json::Value::Null), Some(serde_json::json!("3")), Some(serde_json::json!(-1)), Some(serde_json::json!(2.5)), Some(serde_json::json!(u64::from(u32::MAX) + 1)), Some(serde_json::json!([3]))] {
            let m = with("min_sync_version", v.clone());
            assert_eq!(m.min_sync_version, None, "{v:?}");
            assert_eq!(m.disabled_connectors, ["epic"], "{v:?}: the pause still arrives");
        }
        assert_eq!(with("min_sync_version", Some(serde_json::json!(u32::MAX))).min_sync_version, Some(u32::MAX));
    }

    #[test]
    fn the_privacy_line_names_github_only_after_the_fallback_answered() {
        assert!(!auto_check_sub(Lang::English, false).contains("GitHub"));
        assert!(auto_check_sub(Lang::English, true).contains("GitHub"));
    }

    #[test]
    fn the_sync_strip_follows_the_manifest_floor_and_the_peers_and_offers_update_only_when_it_can() {
        let this = SyncLevel { version: 2, min_reader: 2 };
        let with_floor = |floor: Option<u32>, latest: &str| {
            let mut m = manifest(latest, &[InstallKind::AppImage]);
            m.min_sync_version = floor;
            UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(m), this_sync: Some(this), ..Default::default() }
        };
        assert!(view(Lang::English, &with_floor(None, "0.2.0")).sync_strip.is_none());
        assert!(view(Lang::English, &with_floor(Some(2), "0.2.0")).sync_strip.is_none());
        let behind = view(Lang::English, &with_floor(Some(3), "0.2.0")).sync_strip.expect("below the floor");
        assert_eq!((behind.update_here, behind.action.as_deref()), (true, Some("Update Moth")), "an update is installable here");
        let same = view(Lang::English, &with_floor(Some(3), "0.1.0")).sync_strip.expect("below the floor");
        assert_eq!(same.action, None, "no newer version to install yet");
        let nix = view(Lang::English, &UpdateIn { kind: None, ..with_floor(Some(3), "0.2.0") }).sync_strip.unwrap();
        assert_eq!(nix.action, None, "a package manager owns this install");
        let peer = |v: u32, r: u32| PeerSync { name: "Deck".into(), level: Some(SyncLevel { version: v, min_reader: r }), unreadable_format: false };
        let newer_peer = view(Lang::English, &UpdateIn { peers: vec![peer(4, 3)], ..with_floor(None, "0.2.0") }).sync_strip.unwrap();
        assert_eq!(newer_peer.text, "Update Moth to keep syncing with Deck");
        let older_peer = view(Lang::English, &UpdateIn { peers: vec![peer(1, 1)], ..with_floor(None, "0.2.0") }).sync_strip.unwrap();
        assert_eq!((older_peer.text.as_str(), older_peer.action), ("Deck needs an update", None));
        assert!(view(Lang::English, &UpdateIn { current: "0.1.0".into(), ..Default::default() }).sync_strip.is_none(), "this build with no peers and no manifest");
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

    fn utc(s: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)
    }

    fn sent(at: &str, stored: &CountStored, devices: usize) -> (CountFlags, CountStored) {
        count_flags(utc(at), stored, devices).unwrap()
    }

    fn query_of(at: &str, stored: &CountStored, devices: usize) -> String {
        count_query("deb", &sent(at, stored, devices).0)
    }

    #[test]
    fn the_count_sends_each_flag_once_per_day_week_and_month() {
        let first = sent("2026-12-16T09:00:00Z", &CountStored::default(), 3);
        assert_eq!(count_query("deb", &first.0), "p=deb&d=1&w=1&m=1&n=1&g=3", "a new install sends everything once");
        assert!(count_flags(utc("2026-12-16T23:59:59Z"), &first.1, 3).is_none(), "the same UTC day is counted once");
        assert_eq!(query_of("2026-12-17T00:00:00Z", &first.1, 3), "p=deb&d=1&w=0&m=0&n=0&g=0", "next day: the day only, and g waits for a new week");
        assert_eq!(query_of("2026-12-21T10:00:00Z", &first.1, 3), "p=deb&d=1&w=1&m=0&n=0&g=3", "Monday starts an ISO week");
        let new_years_eve_week = sent("2026-12-30T10:00:00Z", &first.1, 1).1;
        assert_eq!(query_of("2027-01-01T10:00:00Z", &new_years_eve_week, 3), "p=deb&d=1&w=0&m=1&n=0&g=0", "the 1st starts a month; 2027-01-01 is still ISO week 53 of 2026");
        assert_eq!(query_of("2026-12-21T10:00:00Z", &first.1, 1), "p=deb&d=1&w=1&m=0&n=0&g=1", "a device that is not paired is a group of one");
        assert_eq!(query_of("2026-12-21T10:00:00Z", &first.1, 9), "p=deb&d=1&w=1&m=0&n=0&g=5", "the group size stops at five");
    }

    #[test]
    fn a_clock_set_back_counts_nothing_until_it_passes_the_last_counted_day() {
        let stored = sent("2026-12-16T09:00:00Z", &CountStored::default(), 1).1;
        assert!(count_flags(utc("2026-12-10T09:00:00Z"), &stored, 1).is_none());
        assert!(count_flags(utc("2026-12-17T00:00:01Z"), &stored, 1).is_some());
    }

    #[test]
    fn the_platform_name_is_how_this_copy_was_installed() {
        assert_eq!(platform_name(Some(InstallKind::WindowsExe), false), "windows");
        assert_eq!(platform_name(Some(InstallKind::Apk), false), "android");
        assert_eq!(platform_name(None, true), "flatpak");
        assert_eq!(platform_name(Some(InstallKind::Deb), true), "flatpak", "the sandbox decides before any package guess");
        assert_eq!([InstallKind::AppImage, InstallKind::Deb, InstallKind::Rpm].map(|k| platform_name(Some(k), false)), ["appimage", "deb", "rpm"]);
        assert_eq!(platform_name(None, false), "linux");
    }

    #[test]
    fn a_kind_listed_twice_offers_no_installer_even_when_one_entry_is_dropped() {
        let deb = |url: &str, arch: &str| serde_json::json!({"kind": "deb", "url": url, "sha256": SHA, "size": 10, "arch": arch});
        let app = serde_json::json!({"kind": "app_image", "url": "https://h/x.AppImage", "sha256": SHA, "size": 10});
        let with = |assets: serde_json::Value| serde_json::json!({"version": "0.2.0", "assets": assets, "notes": {"version": "0.2.0", "changes": ["One."]}}).to_string();
        for assets in [
            serde_json::json!([deb("http://h/amd64.deb", "amd64"), deb("https://h/arm64.deb", "arm64"), app.clone()]),
            serde_json::json!([deb("https://h/amd64.deb", "amd64"), deb("https://h/arm64.deb", "arm64"), app.clone()]),
            serde_json::json!([{"kind": "deb", "url": 5}, deb("https://h/arm64.deb", "arm64"), app.clone()]),
        ] {
            let m = parse_manifest(&with(assets.clone())).unwrap();
            assert_eq!(pick(&m, InstallKind::Deb), None, "{assets}");
            assert_eq!(pick(&m, InstallKind::AppImage).map(|a| a.url.as_str()), Some("https://h/x.AppImage"), "another kind stays: {assets}");
        }
        let one = parse_manifest(&with(serde_json::json!([{"kind": "flatpak", "url": "https://h/a"}, {"kind": "flatpak", "url": "https://h/b"}, deb("https://h/amd64.deb", "amd64")]))).unwrap();
        assert_eq!(pick(&one, InstallKind::Deb).map(|a| a.url.as_str()), Some("https://h/amd64.deb"), "a repeated unknown kind costs nothing");
    }

    #[test]
    fn notes_trimmed_to_nothing_offer_the_update_without_promising_notes() {
        let mut bare = manifest("0.2.0", &[InstallKind::AppImage]);
        bare.notes = ReleaseNotes { version: "0.2.0".into(), date: String::new(), summary: String::new(), changes: vec![], sections: vec![] };
        let read = parse_manifest(&serde_json::json!({"version": "0.2.0", "assets": serde_json::to_value(&bare.assets).unwrap(), "notes": {"version": "0.2.0"}}).to_string()).unwrap();
        assert_eq!(read.notes, bare.notes);
        let base = UpdateIn { current: "0.1.0".into(), kind: Some(InstallKind::AppImage), checked: Some("today".into()), latest: Some(read), ..Default::default() };
        let v = view(Lang::English, &base);
        assert_eq!((v.status, v.install_label.as_deref(), v.notes.as_ref()), (UpdatePhase::Available, Some("Update"), None));
        assert_eq!(v.sub, "This version has no release notes.");
        assert_eq!(v.inbox.as_ref().map(|i| i.sub.as_str()), Some(""), "the inbox item hides an empty line");
        for kept in [ReleaseNotes { summary: "Fixes.".into(), ..bare.notes.clone() }, ReleaseNotes { changes: vec!["One.".into()], ..bare.notes.clone() }] {
            let v = view(Lang::English, &UpdateIn { latest: Some(Manifest { notes: kept.clone(), ..bare.clone() }), ..base.clone() });
            assert_eq!(v.notes.as_ref(), Some(&kept));
            assert!(v.sub.starts_with("Read what changed"), "{kept:?}");
        }
        let notice = view(Lang::English, &UpdateIn { from_fallback: true, latest: Some(bare.clone()), ..base.clone() });
        assert_eq!((notice.status, notice.sub.as_str(), notice.notes.as_ref()), (UpdatePhase::NoticeOnly, fallback_notice(Lang::English).as_str(), None));
    }

    #[test]
    fn the_marker_says_updated_failed_or_nothing_at_the_next_start() {
        let p = |from: &str, to: &str| PendingInstall { from: from.into(), to: to.into(), shown: false };
        assert_eq!(settle("0.1.1", None), Settled::Nothing);
        assert_eq!(settle("0.1.2", Some(&p("0.1.1", "0.1.2"))), Settled::Updated("0.1.2".into()));
        assert_eq!(settle("0.1.3", Some(&p("0.1.1", "0.1.2"))), Settled::Updated("0.1.3".into()), "a newer version clears it too");
        assert_eq!(settle("0.1.1", Some(&p("0.1.1", "0.1.2"))), Settled::Failed("0.1.2".into()), "still the version that pressed Update");
        assert_eq!(settle("0.1.0", Some(&p("0.1.1", "0.1.2"))), Settled::Nothing, "another, older copy says nothing");
        let shown = PendingInstall { shown: true, ..p("0.1.1", "0.1.2") };
        let back: PendingInstall = serde_json::from_str(&serde_json::to_string(&shown).unwrap()).unwrap();
        assert_eq!(back, shown);
        let old: PendingInstall = serde_json::from_str(r#"{"from":"0.1.1","to":"0.1.2"}"#).unwrap();
        assert!(!old.shown, "a marker without the flag has not shown");
    }

    #[test]
    fn the_windows_installer_runs_passive_in_update_mode_and_starts_moth_again() {
        assert_eq!(WINDOWS_UPDATE_ARGS, ["/P", "/UPDATE", "/R"]);
        assert_eq!(installed_toast(Lang::English, InstallKind::WindowsExe), "Installing the update. Moth closes and starts again when it's done.");
        assert_eq!(installer_error(Lang::English, 2), "The update didn't install (error 2). Press Update to try again.");
        assert_eq!(updated_notice(Lang::English, "0.1.2"), UpdateNotice { text: "Moth updated to 0.1.2.".into(), retry: false });
        assert_eq!(failed_notice(Lang::English, "0.1.2"), UpdateNotice { text: "Moth 0.1.2 didn't install. Press Update to try again.".into(), retry: true });
        assert_ne!(installer_error(Lang::German, 2), installer_error(Lang::English, 2), "translated");
    }

    #[test]
    fn a_failed_install_turns_the_inbox_item_into_a_retry_that_later_does_not_hide() {
        let base = UpdateIn { current: "0.1.1".into(), kind: Some(InstallKind::WindowsExe), checked: Some("today".into()), latest: Some(manifest("0.1.2", &[InstallKind::WindowsExe])), ..Default::default() };
        let ready = view(Lang::English, &base).inbox.unwrap();
        assert!(!ready.retry && ready.title == "Moth 0.1.2 is ready" && ready.download == "Download");
        let failed = UpdateIn { failed_install: Some("0.1.2".into()), later: true, ..base.clone() };
        let item = view(Lang::English, &failed).inbox.unwrap();
        assert_eq!((item.retry, item.title.as_str(), item.download.as_str(), item.later.as_str()), (true, "Moth 0.1.2 didn't install. Press Update to try again.", "Update", "Later"));
        assert!(view(Lang::English, &UpdateIn { kind: None, ..failed }).inbox.is_none(), "nothing to retry without an installer");
    }

    #[test]
    fn an_installer_error_replaces_the_row_line_for_that_version_only() {
        let base = UpdateIn { current: "0.1.1".into(), kind: Some(InstallKind::WindowsExe), checked: Some("today".into()), latest: Some(manifest("0.1.2", &[InstallKind::WindowsExe])), ..Default::default() };
        let v = view(Lang::English, &UpdateIn { install_error: Some(InstallError { version: "0.1.2".into(), code: 2 }), ..base.clone() });
        assert_eq!((v.status, v.sub.as_str(), v.install_label.as_deref()), (UpdatePhase::Available, "The update didn't install (error 2). Press Update to try again.", Some("Update")));
        let older = view(Lang::English, &UpdateIn { install_error: Some(InstallError { version: "0.1.1".into(), code: 2 }), ..base });
        assert!(older.sub.starts_with("Read what changed"), "an error for another version is not shown");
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
        let offline = UpdateIn { latest: None, failed: Some(UNREACHABLE.into()), ..base.clone() };
        assert_eq!(view(Lang::Arabic, &offline).sub, tr(Lang::Arabic, UNREACHABLE));
        assert_ne!(view(Lang::Arabic, &offline).sub, UNREACHABLE, "the stored English key is translated when the row is built");
        assert_eq!(view(Lang::English, &UpdateIn { current: "0.1.0".into(), ..Default::default() }).status, UpdatePhase::Unchecked);
    }

    #[test]
    fn a_stored_english_failure_translates_including_the_status_the_server_answered() {
        for key in [NO_KEY, BAD_SIG, UNREADABLE, CANT_START, UNREACHABLE] {
            assert_eq!(failure_in(Lang::English, key), key);
            assert_ne!(failure_in(Lang::Arabic, key), key, "{key}");
        }
        assert_eq!(answered(503), "The update server answered 503.");
        assert_eq!(failure_in(Lang::English, &answered(503)), "The update server answered 503.");
        assert_eq!(failure_in(Lang::Arabic, "The update server answered 503."), tr_with(Lang::Arabic, ANSWERED, &["503"]));
        assert_eq!(failure_in(Lang::Arabic, "The update server answered ."), "The update server answered .", "no status: shown as it was stored");
        assert_eq!(failure_in(Lang::Arabic, "something only an older build wrote"), "something only an older build wrote");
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
        for bad in ["Fix\r# heading", "    four spaces", "\tTab start", "Trailing ", "\u{3000}Ideographic", "Fix\u{85}"] {
            assert!(validate_notes(&ReleaseNotes { summary: bad.into(), ..notes("0.2.0") }).is_err(), "{bad:?}");
            assert!(validate_notes(&ReleaseNotes { changes: vec![bad.into()], ..notes("0.2.0") }).is_err(), "{bad:?}");
            let titled = ReleaseNotes { sections: vec![ReleaseSection { title: bad.into(), changes: vec!["One thing.".into()], theme: None }], ..notes("0.2.0") };
            assert!(validate_notes(&titled).is_err(), "{bad:?}");
        }
        assert!(validate_notes(&ReleaseNotes { summary: "Two  spaces inside, \u{feff}and a tab\there.".into(), ..notes("0.2.0") }).is_ok(), "only the ends and line breaks are held");
        assert!(!installed_toast(Lang::English, InstallKind::Apk).is_empty());
    }

    #[test]
    fn notes_read_with_or_without_sections_and_a_flat_file_writes_back_without_them() {
        let flat = r#"{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":["One thing."]}"#;
        let n = parse_notes(flat).unwrap();
        assert!(n.sections.is_empty());
        assert!(!serde_json::to_string(&n).unwrap().contains("sections"), "an empty list is left out, so older readers see the old shape");
        let grouped = r#"{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":["One thing.","Two."],
            "sections":[{"title":"Steam","changes":["One thing."]},{"title":"Layout","changes":["Two."]}]}"#;
        let n = parse_notes(grouped).unwrap();
        assert_eq!(n.sections.len(), 2);
        assert_eq!(n.sections[0], ReleaseSection { title: "Steam".into(), changes: vec!["One thing.".into()], theme: None });
        assert_eq!(n.changes.len(), 2, "the flat list stays for the fallback and GitHub");
        assert!(parse_notes(r#"{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","sections":[{"title":"Steam","changes":["One thing."]}]}"#).is_err(), "changes stays required");
    }

    #[test]
    fn a_section_needs_a_short_title_and_at_least_one_sound_change() {
        let with = |sections: Vec<ReleaseSection>| ReleaseNotes { sections, ..notes("0.2.0") };
        let sec = |title: &str, changes: &[&str]| ReleaseSection { title: title.into(), changes: changes.iter().map(|c| c.to_string()).collect(), theme: None };
        assert!(validate_notes(&with(vec![sec("Steam", &["One thing."])])).is_ok());
        assert!(validate_notes(&with(vec![sec(" ", &["One thing."])])).is_err());
        assert!(validate_notes(&with(vec![sec(&"a".repeat(41), &["One thing."])])).is_err());
        assert!(validate_notes(&with(vec![sec("Two\nlines", &["One thing."])])).is_err());
        assert!(validate_notes(&with(vec![sec("Steam", &[])])).is_err());
        assert!(validate_notes(&with(vec![sec("Steam", &[""])])).is_err());
        assert!(validate_notes(&with(vec![sec("Steam", &[&"a".repeat(201)])])).is_err());
        assert!(validate_notes(&with((0..9).map(|i| sec(&format!("S{i}"), &["x"])).collect())).is_err());
    }

    #[test]
    fn a_manifest_whose_sections_break_the_rules_still_reads_without_them() {
        let manifest = |sections: &str| {
            format!(
                r#"{{"version":"0.2.0","assets":[],"disabled_connectors":["epic"],"notes":{{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":["One thing.","Two."]{sections}}}}}"#
            )
        };
        let good = parse_manifest(&manifest(r#","sections":[{"title":"Steam","changes":["One thing."]},{"title":"Layout","changes":["Two."]}]"#)).unwrap();
        assert_eq!(good.notes.sections.len(), 2);
        for bad in [
            r#","sections":[{"title":"Steam","changes":["One thing."]}]"#,
            r#","sections":[{"title":"Steam","changes":["One thing.","Two.","Three."]}]"#,
            r#","sections":[{"title":"","changes":["One thing.","Two."]}]"#,
            r#","sections":[{"heading":"Steam","items":[{"text":"One thing."}]}]"#,
            r#","sections":"Steam""#,
        ] {
            let m = parse_manifest(&manifest(bad)).unwrap_or_else(|e| panic!("{bad}: {e}"));
            assert!(m.notes.sections.is_empty(), "{bad}");
            assert_eq!(m.notes.changes.len(), 2);
            assert_eq!(m.disabled_connectors, ["epic"], "the kill switch still arrives");
        }
        assert!(parse_notes(r#"{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":["One thing.","Two."],"sections":[{"title":"Steam","changes":["One thing."]}]}"#).is_err(), "a release-notes file is still held to the rule");
        assert!(parse_manifest(&manifest(r#","summary2":1"#)).is_ok(), "an unknown field is ignored");
        let empty = parse_manifest(r#"{"version":"0.2.0","assets":[],"disabled_connectors":["epic"],"notes":{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":[],"sections":[{"title":"Steam","changes":["One thing."]}]}}"#).unwrap();
        assert!(empty.notes.changes.is_empty() && empty.notes.sections.is_empty(), "notes with no change read as none, sections and all");
        assert_eq!(empty.disabled_connectors, ["epic"]);
    }

    #[test]
    fn a_section_theme_must_be_one_moth_ships_in_a_release_file_and_is_dropped_from_a_manifest() {
        let with = |theme: &str| format!(r#"{{"version":"0.2.0","date":"2026-11-01","summary":"Fixes.","changes":["One thing.","Two."],"sections":[{{"title":"New theme","changes":["One thing."]{theme}}},{{"title":"Steam","changes":["Two."]}}]}}"#);
        let reef = parse_notes(&with(r#","theme":"reef""#)).unwrap();
        assert_eq!(reef.sections[0].theme.as_deref(), Some("reef"));
        assert!(parse_notes(&with(r#","theme":"crt""#)).is_ok(), "a paid theme's card ships in the app too");
        assert!(parse_notes(&with("")).unwrap().sections[0].theme.is_none());
        assert!(parse_notes(&with(r#","theme":"halloween""#)).unwrap_err().contains("halloween"));
        assert!(parse_notes(&with(r#","theme":"Reef""#)).is_err());
        assert!(!serde_json::to_string(&parse_notes(&with("")).unwrap()).unwrap().contains("\"theme\""), "no theme writes the old shape");
        let manifest = |theme: &str| format!(r#"{{"version":"0.2.0","assets":[],"disabled_connectors":["epic"],"notes":{}}}"#, with(theme).replacen('{', r#"{"version":"0.2.0","#, 1).replacen(r#""version":"0.2.0","date""#, r#""date""#, 1));
        let kept = parse_manifest(&manifest(r#","theme":"reef""#)).unwrap();
        assert_eq!(kept.notes.sections[0].theme.as_deref(), Some("reef"));
        for bad in [r#","theme":"halloween""#, r#","theme":5"#, r#","theme":null"#, r#","theme":{"id":"reef"}"#] {
            let m = parse_manifest(&manifest(bad)).unwrap_or_else(|e| panic!("{bad}: {e}"));
            assert_eq!(m.notes.sections.len(), 2, "{bad}: the section stays");
            assert!(m.notes.sections[0].theme.is_none(), "{bad}: only the theme goes");
            assert_eq!(m.disabled_connectors, ["epic"]);
        }
    }

    #[test]
    fn every_theme_has_its_card_in_the_app_and_settings_lists_the_same_themes() {
        let cards = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/themes/cards");
        let mut on_disk: Vec<String> = std::fs::read_dir(&cards).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter_map(|f| f.strip_suffix(".webp").filter(|n| !n.ends_with(".loop")).map(str::to_string)).collect();
        on_disk.sort();
        let mut ids: Vec<String> = crate::settings_view::THEME_IDS.iter().map(|t| t.to_string()).collect();
        ids.sort();
        assert_eq!(on_disk, ids, "app/src/themes/cards holds one still per theme");
        for id in crate::settings_view::THEME_IDS {
            assert!(cards.join(format!("{id}.loop.webp")).is_file(), "{id} has a loop");
        }
    }

    #[test]
    fn a_manifest_whose_notes_break_the_release_rules_still_reads_trimmed() {
        let changes: Vec<String> = (1..=MAX_CHANGES + 1).map(|i| format!("Change {i}.")).collect();
        let long = "b".repeat(250);
        let all = [changes.clone(), vec![" ".into(), format!("Two\nlines {long}")]].concat();
        let raw = serde_json::json!({
            "version": "0.2.0", "assets": [], "disabled_connectors": ["epic"], "min_sync_version": 3,
            "notes": {"version": "0.2.0", "date": "soon", "summary": format!("{}\nsecond line", "a".repeat(200)),
                      "changes": all}
        });
        let text = raw.to_string();
        assert!(parse_notes(&raw["notes"].to_string()).is_err(), "a release-notes file is still held to the rule");
        let m = parse_manifest(&text).unwrap();
        assert_eq!(m.disabled_connectors, ["epic"], "the kill switch still arrives");
        assert_eq!(m.min_sync_version, Some(3));
        assert_eq!(m.notes.date, "");
        assert_eq!(m.notes.summary, "a".repeat(140));
        assert_eq!(m.notes.changes, changes[..MAX_CHANGES]);
        let mut late = raw.clone();
        late["notes"]["changes"] = serde_json::json!([" ", format!("Two\nlines {long}")]);
        let m = parse_manifest(&late.to_string()).unwrap();
        assert_eq!(m.notes.changes.len(), 1);
        assert!(m.notes.changes[0].starts_with("Two lines b") && m.notes.changes[0].chars().count() == 200);
        late["notes"]["changes"] = serde_json::json!([" ", ""]);
        let none = parse_manifest(&late.to_string()).unwrap();
        assert!(none.notes.changes.is_empty(), "no change left is no change, not a refused list");
        assert_eq!((none.disabled_connectors.as_slice(), none.min_sync_version), (["epic".to_string()].as_slice(), Some(3)));
        let spaced = serde_json::json!({
            "version": "0.2.0", "assets": [],
            "notes": {"version": "0.2.0", "date": "2026-11-01", "summary": "Fixes.", "changes": ["One  thing.", "Two. ", "Three"],
                      "sections": [{"title": "Steam  fixes ", "theme": "reef", "changes": ["One  thing.", "Two. "]}, {"title": "Layout", "changes": ["Three"]}]}
        });
        assert!(parse_notes(&spaced["notes"].to_string()).is_err(), "a trailing space is refused where notes are written");
        let m = parse_manifest(&spaced.to_string()).unwrap();
        assert_eq!(m.notes.changes, ["One thing.", "Two.", "Three"]);
        assert_eq!(m.notes.sections.len(), 2, "the sections survive the same trimming as the flat list");
        assert_eq!((m.notes.sections[0].title.as_str(), m.notes.sections[0].theme.as_deref()), ("Steam fixes", Some("reef")));
        assert_eq!(m.notes.sections[0].changes, ["One thing.", "Two."]);
    }

    #[test]
    fn a_manifest_whose_notes_change_shape_still_reads_with_its_switches() {
        let with = |notes: serde_json::Value| {
            serde_json::json!({"version": "0.2.0", "assets": [], "disabled_connectors": ["epic"], "min_sync_version": 3, "notes": notes}).to_string()
        };
        for notes in [
            serde_json::json!({"version": "0.2.0", "summary": "Fixes.", "changes": ["One thing."]}),
            serde_json::json!({"version": "0.2.0", "date": null, "summary": "Fixes.", "changes": ["One thing."]}),
            serde_json::json!({"version": "0.2.0", "date": 20261101, "changes": ["One thing."]}),
            serde_json::json!({"version": "0.2.0", "date": "2026-11-01", "summary": {"en": "Fixes."}, "changes": ["One thing.", 5, null, {"text": "x"}]}),
        ] {
            let m = parse_manifest(&with(notes.clone())).unwrap_or_else(|e| panic!("{notes}: {e}"));
            assert_eq!(m.notes.changes, ["One thing."], "{notes}");
            assert_eq!((m.disabled_connectors.as_slice(), m.min_sync_version), (["epic".to_string()].as_slice(), Some(3)), "{notes}");
            assert!(m.notes.date.is_empty() || m.notes.date == "2026-11-01");
        }
        assert_eq!(parse_manifest(&with(serde_json::json!({"version": "0.2.0", "changes": ["One."]}))).unwrap().notes.summary, "");
        for empty in [serde_json::json!({"version": "0.2.0", "date": "2026-11-01", "summary": "Fixes."}), serde_json::json!({"version": "0.2.0", "changes": [5, null]})] {
            let m = parse_manifest(&with(empty.clone())).unwrap_or_else(|e| panic!("{empty}: {e}"));
            assert!(m.notes.changes.is_empty() && m.disabled_connectors == ["epic"] && m.min_sync_version == Some(3), "{empty}");
        }
        for refused in [
            serde_json::json!({"version": "0.1.0", "changes": ["One."]}),
            serde_json::json!({"changes": ["One."]}),
            serde_json::json!({"version": 2, "changes": ["One."]}),
            serde_json::Value::Null,
            serde_json::json!("0.2.0"),
            serde_json::json!(["0.2.0"]),
        ] {
            assert!(parse_manifest(&with(refused.clone())).is_err(), "{refused}");
        }
    }

    #[test]
    fn the_sections_must_hold_exactly_the_flat_changes() {
        let two = |sections: Vec<ReleaseSection>| ReleaseNotes { changes: vec!["One thing.".into(), "Two.".into()], sections, ..notes("0.2.0") };
        let sec = |title: &str, changes: &[&str]| ReleaseSection { title: title.into(), changes: changes.iter().map(|c| c.to_string()).collect(), theme: None };
        assert!(validate_notes(&two(vec![sec("Layout", &["Two."]), sec("Steam", &["One thing."])])).is_ok(), "order does not matter");
        assert!(validate_notes(&two(vec![sec("Steam", &["One thing."])])).is_err(), "a change left out of the sections");
        assert!(validate_notes(&two(vec![sec("Steam", &["One thing.", "Two.", "Three."])])).is_err(), "a change only the sections have");
        assert!(validate_notes(&two(vec![sec("Steam", &["One thing.", "One thing."])])).is_err(), "a change counted twice");
        assert!(validate_notes(&two(vec![])).is_ok(), "no sections: the flat list alone");
    }
}
