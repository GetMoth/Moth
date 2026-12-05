//! "When a game won't start" (Phase 14c): which cause a failed start most likely had, in one sentence,
//! and the fixes to offer in order. Pure: the caller passes the exit, the end of the last-run log and
//! what is possible for this game. Tested against sample logs below.

use serde::Serialize;

/// The causes Moth recognises. Anything else is "closed right after starting".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    FileGone,
    NotAllowed,
    NoVulkan,
    AntiCheat,
    NoDiskSpace,
    BrokenPrefix,
    MissingLibrary,
    ClosedRightAway,
}

/// Lower-case pieces of output that name a cause. The first cause with a match wins: real causes
/// first, then named anti-cheats, then the generic phrase, because a log that mentions anti-cheat in passing
/// is usually failing for another reason.
const PATTERNS: [(Cause, &[&str]); 6] = [
    (Cause::NoDiskSpace, &["no space left on device", "enospc", "disk full"]),
    (
        Cause::NoVulkan,
        &["vk_error_incompatible_driver", "vkcreateinstance failed", "failed to create vulkan instance", "no vulkan", "vulkan: no icd", "err:vulkan", "dxvk: failed to initialize", "required vulkan extension"],
    ),
    (
        Cause::BrokenPrefix,
        &["could not load kernel32.dll", "wine: could not load", "is not owned by you", "prefix is broken", "failed to create prefix", "wineserver: failed", "bad exe format", "wine: chdir to"],
    ),
    (Cause::MissingLibrary, &["error while loading shared libraries"]),
    (Cause::AntiCheat, &["easyanticheat", "easy anti-cheat", "eac_launcher", "battleye", "beservice"]),
    (Cause::AntiCheat, &["anti-cheat"]),
];

/// The cause the end of the log names, if any.
pub fn classify(log_tail: &str) -> Cause {
    let tail = log_tail.to_ascii_lowercase();
    PATTERNS.iter().find(|(_, words)| words.iter().any(|w| tail.contains(w))).map_or(Cause::ClosedRightAway, |(c, _)| *c)
}

/// One sentence, in plain words, in `lang`.
pub fn sentence(lang: crate::i18n::Lang, cause: Cause, file: &str) -> String {
    use crate::i18n::{tr, tr_with};
    match cause {
        Cause::FileGone => tr_with(lang, "{} is no longer in its folder.", &[file]),
        Cause::NotAllowed => tr_with(lang, "Your system won't let Moth start {}. Allow the file to run, then try again.", &[file]),
        Cause::NoVulkan => tr(lang, "Your graphics driver has no Vulkan, which Proton needs."),
        Cause::AntiCheat => tr(lang, "This game's anti-cheat blocks Linux."),
        Cause::NoDiskSpace => tr(lang, "Not enough disk space for the game to start."),
        Cause::BrokenPrefix => tr(lang, "Proton couldn't set up this game."),
        Cause::MissingLibrary => tr(lang, "The game is missing a library it needs on this system."),
        Cause::ClosedRightAway => tr(lang, "The game closed right after starting."),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StartFixKind {
    TryAgain,
    StartFresh,
    AnotherProton,
    SeeWhatOthersDid,
    EditHowItStarts,
    UseTimer,
    Report,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StartFix {
    pub kind: StartFixKind,
    pub label: String,
    /// One line under the button, when the label alone doesn't say enough.
    pub sub: Option<String>,
    /// The page "See what others did" opens.
    pub url: Option<String>,
    /// The Proton "Try another Proton" switches to.
    pub proton: Option<String>,
}

/// What is possible for this game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixesIn {
    /// The game runs through Proton (a Windows game on Linux).
    pub proton: bool,
    /// The Proton builds found here other than the one this start used.
    pub other_protons: Vec<(String, String)>,
    /// The game's Steam id, for ProtonDB.
    pub steam_id: Option<String>,
    /// "How it starts" can change this game's program.
    pub editable: bool,
    /// The reader's language, for the labels.
    pub lang: crate::i18n::Lang,
}

fn fix(lang: crate::i18n::Lang, kind: StartFixKind, label: &str, sub: Option<&str>) -> StartFix {
    StartFix { kind, label: crate::i18n::tr(lang, label), sub: sub.map(|s| crate::i18n::tr(lang, s)), url: None, proton: None }
}

/// The fixes in the order the card offers them: the first is the button, the rest "Other fixes".
pub fn fixes(cause: Cause, i: &FixesIn) -> Vec<StartFix> {
    let mut out = Vec::new();
    let fix = |kind, label: &str, sub| fix(i.lang, kind, label, sub);
    let pointless_retry = matches!(cause, Cause::FileGone | Cause::AntiCheat | Cause::NoVulkan);
    if !pointless_retry {
        out.push(fix(StartFixKind::TryAgain, "Try again", None));
    }
    if cause == Cause::FileGone && i.editable {
        out.push(fix(StartFixKind::EditHowItStarts, "Edit how it starts", Some("Choose the game's program again.")));
    }
    if i.proton && !matches!(cause, Cause::AntiCheat | Cause::NoVulkan | Cause::NoDiskSpace) {
        out.push(fix(StartFixKind::StartFresh, "New", Some("Moves this game's Proton files aside (saves stay recoverable) and starts with new ones.")));
        if let Some((name, path)) = i.other_protons.first() {
            out.push(StartFix { proton: Some(path.clone()), ..fix(StartFixKind::AnotherProton, &crate::i18n::tr_with(i.lang, "Try {}", &[name]), Some("Another Proton found on this computer.")) });
        }
    }
    if i.proton {
        if let Some(id) = &i.steam_id {
            out.push(StartFix { url: Some(format!("https://www.protondb.com/app/{id}")), ..fix(StartFixKind::SeeWhatOthersDid, "See what others did", Some("ProtonDB, where people post what made a game run.")) });
        }
    }
    if i.editable && cause != Cause::FileGone {
        out.push(fix(StartFixKind::EditHowItStarts, "Edit how it starts", None));
    }
    out.push(fix(StartFixKind::UseTimer, "Use a timer instead", Some("Always works; play still counts.")));
    out.push(fix(StartFixKind::Report, "Report a problem", Some("Opens a bug report with what went wrong attached, paths removed.")));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_real_cause_outranks_a_log_that_merely_mentions_anti_cheat() {
        assert_eq!(classify("Anti-cheat init...\nERR:vulkan no ICD"), Cause::NoVulkan);
        assert_eq!(classify("anti-cheat starting\nerror while loading shared libraries: libfoo.so"), Cause::MissingLibrary);
        assert_eq!(classify("EasyAntiCheat: launching"), Cause::AntiCheat);
        assert_eq!(classify("anti-cheat refused"), Cause::AntiCheat);
    }

    use super::*;

    const DXVK_NO_VULKAN: &str = "info:  DXVK: v2.4\nerr:   DxvkInstance: Failed to create Vulkan instance\nerr:   VK_ERROR_INCOMPATIBLE_DRIVER\n";
    const EAC: &str = "Starting EasyAntiCheat_EOS service\nEasy Anti-Cheat: Untrusted system files\n";
    const PREFIX: &str = "wine: could not load kernel32.dll, status c0000135\n";
    const DISK: &str = "OSError: [Errno 28] No space left on device: '/home/m/.local/share/umu/steamrt3'\n";
    const LIBS: &str = "./game.x86_64: error while loading shared libraries: libSDL2-2.0.so.0: cannot open shared object file\n";

    #[test]
    fn sample_logs_name_their_cause() {
        assert_eq!(classify(DXVK_NO_VULKAN), Cause::NoVulkan);
        assert_eq!(classify(EAC), Cause::AntiCheat);
        assert_eq!(classify(PREFIX), Cause::BrokenPrefix);
        assert_eq!(classify(DISK), Cause::NoDiskSpace);
        assert_eq!(classify(LIBS), Cause::MissingLibrary);
        assert_eq!(classify("fixme:ntdll:whatever\n"), Cause::ClosedRightAway);
        assert_eq!(classify(""), Cause::ClosedRightAway);
        assert_eq!(sentence(crate::i18n::Lang::English, Cause::NoVulkan, "x"), "Your graphics driver has no Vulkan, which Proton needs.");
        assert_eq!(sentence(crate::i18n::Lang::English, Cause::NotAllowed, "game.exe"), "Your system won't let Moth start game.exe. Allow the file to run, then try again.");
        let de = sentence(crate::i18n::Lang::German, Cause::NotAllowed, "game.exe");
        assert!(de.contains("game.exe") && !de.contains("Allow"), "{de}");
    }

    #[test]
    fn a_broken_prefix_offers_try_again_then_start_fresh_then_another_proton() {
        let i = FixesIn { proton: true, other_protons: vec![("GE-Proton9-20".into(), "/c/GE-Proton9-20".into())], steam_id: Some("1145360".into()), editable: true, ..Default::default() };
        let kinds: Vec<StartFixKind> = fixes(Cause::BrokenPrefix, &i).iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [StartFixKind::TryAgain, StartFixKind::StartFresh, StartFixKind::AnotherProton, StartFixKind::SeeWhatOthersDid, StartFixKind::EditHowItStarts, StartFixKind::UseTimer, StartFixKind::Report]);
        let list = fixes(Cause::BrokenPrefix, &i);
        assert_eq!(list[2].label, "Try GE-Proton9-20");
        assert_eq!(list[3].url.as_deref(), Some("https://www.protondb.com/app/1145360"));
    }

    #[test]
    fn the_fixes_leave_in_the_readers_language() {
        let i = FixesIn { proton: true, other_protons: vec![("GE-Proton9-20".into(), "/c/GE-Proton9-20".into())], steam_id: Some("1145360".into()), editable: true, lang: crate::i18n::Lang::German };
        let list = fixes(Cause::BrokenPrefix, &i);
        assert_eq!(list[0].label, "Erneut versuchen");
        assert_eq!(list[2].label, "GE-Proton9-20 versuchen");
        assert!(list.iter().any(|f| f.label == "Sieh nach, was andere gemacht haben"));
        assert!(list.iter().all(|f| f.sub.as_deref().is_none_or(|s| !s.is_empty() && s != "Always works; play still counts.")));
    }

    #[test]
    fn hopeless_retries_are_not_offered_and_native_games_get_no_proton_fixes() {
        let anticheat = fixes(Cause::AntiCheat, &FixesIn { proton: true, ..Default::default() });
        assert_eq!(anticheat.iter().map(|f| f.kind).collect::<Vec<_>>(), [StartFixKind::UseTimer, StartFixKind::Report]);
        let gone = fixes(Cause::FileGone, &FixesIn { editable: true, ..Default::default() });
        assert_eq!(gone[0].kind, StartFixKind::EditHowItStarts);
        let native = fixes(Cause::ClosedRightAway, &FixesIn::default());
        assert_eq!(native.iter().map(|f| f.kind).collect::<Vec<_>>(), [StartFixKind::TryAgain, StartFixKind::UseTimer, StartFixKind::Report]);
    }
}
