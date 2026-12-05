use serde::Serialize;

use crate::events::lan::Fault;
use crate::game_card::Tone;
use crate::i18n::{tr, Lang};
use crate::sync_status::SyncChip;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncStep {
    Reach,
    Send,
    Receive,
    Merge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncReason {
    FolderMissing,
    SignInNeeded,
    CloudUnreachable,
    NoAnswer,
    WrongCode,
    PeerOlder,
    PeerNewer,
    SameDevice,
    NotWritten,
    FileDamaged,
    FileUnreadable,
    NewerFormat,
    NotApplied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncVia {
    Folder,
    Drive,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFailure {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub via: SyncVia,
    pub device: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncFailureView {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub via: SyncVia,
    pub via_label: String,
    pub device: Option<String>,
    pub detail: Option<String>,
    pub chip: SyncChip,
    pub text: String,
}

/// What a conversation with a peer that failed to start means for the "reach" step.
pub fn reason_of_fault(fault: Fault) -> SyncReason {
    match fault {
        Fault::PeerOlder => SyncReason::PeerOlder,
        Fault::PeerNewer => SyncReason::PeerNewer,
        Fault::SameDevice => SyncReason::SameDevice,
        Fault::NoAnswer => SyncReason::WrongCode,
        Fault::Unreachable => SyncReason::NoAnswer,
    }
}

pub fn chip_label(lang: Lang, step: SyncStep) -> String {
    tr(
        lang,
        match step {
            SyncStep::Reach => "Couldn't reach",
            SyncStep::Send => "Couldn't send",
            SyncStep::Receive => "Couldn't receive",
            SyncStep::Merge => "Couldn't merge",
        },
    )
}

pub fn reason_text(lang: Lang, reason: SyncReason) -> String {
    tr(
        lang,
        match reason {
            SyncReason::FolderMissing => "The sync folder isn't reachable.",
            SyncReason::SignInNeeded => "Google Drive needs you to sign in again.",
            SyncReason::CloudUnreachable => "Google Drive isn't reachable.",
            SyncReason::NoAnswer => "It didn't answer. It may be off, asleep or on another network.",
            SyncReason::WrongCode => "It didn't answer. The devices may use different sync codes.",
            SyncReason::PeerOlder => "It runs an older Moth. Update Moth on that device.",
            SyncReason::PeerNewer => "It runs a newer Moth. Update Moth on this device.",
            SyncReason::SameDevice => "It is this device, or a copy with the same name.",
            SyncReason::NotWritten => "Your changes couldn't be written. Free some space, or allow Moth to write there.",
            SyncReason::FileDamaged => "The other device's file is damaged.",
            SyncReason::FileUnreadable => "The other device's file couldn't be read.",
            SyncReason::NewerFormat => "The other device saves in a newer format. Update Moth here.",
            SyncReason::NotApplied => "Some received changes couldn't be applied.",
        },
    )
}

fn via_label(lang: Lang, via: SyncVia) -> String {
    tr(
        lang,
        match via {
            SyncVia::Folder => "Folder",
            SyncVia::Drive => "Google Drive",
            SyncVia::Network => "Network",
        },
    )
}

pub fn describe(lang: Lang, f: &SyncFailure) -> SyncFailureView {
    SyncFailureView {
        step: f.step,
        reason: f.reason,
        via: f.via,
        via_label: via_label(lang, f.via),
        device: f.device.clone(),
        detail: f.detail.clone(),
        chip: SyncChip { label: chip_label(lang, f.step), tone: Tone::Late },
        text: reason_text(lang, f.reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(step: SyncStep, reason: SyncReason) -> SyncFailure {
        SyncFailure { step, reason, via: SyncVia::Folder, device: Some("db".into()), detail: None }
    }

    #[test]
    fn each_step_names_itself_on_a_chip_in_the_bad_tone() {
        let words: Vec<_> = [SyncStep::Reach, SyncStep::Send, SyncStep::Receive, SyncStep::Merge].map(|s| describe(Lang::English, &failure(s, SyncReason::FileDamaged)).chip).into_iter().map(|c| (c.label, c.tone)).collect();
        assert_eq!(
            words,
            [("Couldn't reach".to_string(), Tone::Late), ("Couldn't send".to_string(), Tone::Late), ("Couldn't receive".to_string(), Tone::Late), ("Couldn't merge".to_string(), Tone::Late)]
        );
    }

    #[test]
    fn a_failure_keeps_its_device_and_says_why_in_plain_words() {
        let v = describe(Lang::English, &failure(SyncStep::Receive, SyncReason::FileDamaged));
        assert_eq!((v.device.as_deref(), v.text.as_str(), v.via_label.as_str()), (Some("db"), "The other device's file is damaged.", "Folder"));
        assert_eq!(describe(Lang::English, &failure(SyncStep::Reach, SyncReason::FolderMissing)).text, "The sync folder isn't reachable.");
    }

    #[test]
    fn a_peer_fault_maps_to_a_reason_of_the_same_meaning() {
        let all = [Fault::PeerOlder, Fault::PeerNewer, Fault::SameDevice, Fault::NoAnswer, Fault::Unreachable];
        assert_eq!(all.map(reason_of_fault), [SyncReason::PeerOlder, SyncReason::PeerNewer, SyncReason::SameDevice, SyncReason::WrongCode, SyncReason::NoAnswer]);
    }

    #[test]
    fn every_reason_has_a_sentence_ending_in_a_full_stop() {
        use SyncReason::*;
        for r in [FolderMissing, SignInNeeded, CloudUnreachable, NoAnswer, WrongCode, PeerOlder, PeerNewer, SameDevice, NotWritten, FileDamaged, FileUnreadable, NewerFormat, NotApplied] {
            assert!(reason_text(Lang::English, r).ends_with('.'), "{r:?}");
        }
    }

    #[test]
    fn write_sync_failure_fixture() {
        let all = [
            SyncFailure { step: SyncStep::Reach, reason: SyncReason::FolderMissing, via: SyncVia::Folder, device: None, detail: None },
            SyncFailure { step: SyncStep::Send, reason: SyncReason::NotWritten, via: SyncVia::Folder, device: None, detail: None },
            SyncFailure { step: SyncStep::Receive, reason: SyncReason::FileDamaged, via: SyncVia::Folder, device: Some("db".into()), detail: None },
            SyncFailure { step: SyncStep::Merge, reason: SyncReason::NotApplied, via: SyncVia::Folder, device: Some("dc".into()), detail: None },
        ];
        let views: Vec<_> = all.iter().map(|f| describe(Lang::English, f)).collect();
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/sync-failures.json");
        std::fs::write(path, serde_json::to_string_pretty(&views).unwrap() + "\n").unwrap();
    }
}
