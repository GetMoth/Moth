use chrono::{Datelike, Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};

use crate::events::lan::Fault;
use crate::game_card::Tone;
use crate::i18n::{day_label_dow, tr, tr_plural, tr_with, Lang};
use crate::sync_status::SyncChip;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncStep {
    Reach,
    Send,
    Receive,
    Merge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The other device's files open under another sync code: it was paired again elsewhere, or this one was.
    Unpaired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncVia {
    Folder,
    Drive,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The next step for this problem, when there is one the app can take.
    pub fix: Option<SyncFix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncFixAction {
    PickFolder,
    AskResend,
    PairAgain,
    SyncAgain,
    SignIn,
}

/// The next step for one sync problem: what the button does and what it says ("Choose the folder again",
/// "Ask Mira's phone to send again", "Pair again").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncFix {
    pub action: SyncFixAction,
    pub label: String,
}

/// The last sync's problems as this device keeps them until a sync goes through: when the pass ran (Unix
/// seconds) and each failure.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastSync {
    pub at: i64,
    pub failures: Vec<SyncFailure>,
}

/// The last sync's problems for the screen: "Last sync had 3 problems", when it ran, and each problem with its
/// next step.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncProblems {
    pub title: String,
    pub when: String,
    pub failures: Vec<SyncFailureView>,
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
            SyncReason::Unpaired => "It isn't paired with this device any more.",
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

/// The step that can fix a failure: the folder chosen again, the other device asked to write its file again
/// (only through the shared folder, which is how the ask reaches it), pairing again, signing in again, or
/// another sync for what may pass by itself. `name` is the device's name for the ask's label.
pub fn fix_for(lang: Lang, f: &SyncFailure, name: Option<&str>) -> Option<SyncFix> {
    use SyncReason::*;
    let (action, label) = match f.reason {
        FolderMissing => (SyncFixAction::PickFolder, tr(lang, "Choose the folder again")),
        SignInNeeded => (SyncFixAction::SignIn, tr(lang, "Sign in to Google Drive")),
        WrongCode | Unpaired => (SyncFixAction::PairAgain, tr(lang, "Pair again")),
        FileDamaged if f.via == SyncVia::Folder && f.device.is_some() => {
            let label = name.map_or_else(|| tr(lang, "Ask it to send again"), |n| tr_with(lang, "Ask {} to send again", &[n]));
            (SyncFixAction::AskResend, label)
        }
        CloudUnreachable | NoAnswer | NotWritten | FileDamaged | FileUnreadable | NotApplied => (SyncFixAction::SyncAgain, tr(lang, "Sync again")),
        PeerOlder | PeerNewer | SameDevice | NewerFormat => return None,
    };
    Some(SyncFix { action, label })
}

pub fn describe(lang: Lang, f: &SyncFailure, name: Option<&str>) -> SyncFailureView {
    SyncFailureView {
        step: f.step,
        reason: f.reason,
        via: f.via,
        via_label: via_label(lang, f.via),
        device: f.device.clone(),
        detail: f.detail.clone(),
        chip: SyncChip { label: chip_label(lang, f.step), tone: Tone::Late },
        text: reason_text(lang, f.reason),
        fix: fix_for(lang, f, name),
    }
}

/// What stays after a pass over `ran`: the earlier failures of every other way, then this pass's. A way that
/// ran clean leaves nothing behind, so the problems last until a sync goes through.
pub fn after_pass(before: &LastSync, ran: &[SyncVia], failures: Vec<SyncFailure>, at: i64) -> LastSync {
    let mut kept: Vec<SyncFailure> = before.failures.iter().filter(|f| !ran.contains(&f.via)).cloned().collect();
    for f in failures {
        if !kept.contains(&f) {
            kept.push(f);
        }
    }
    let at = if kept.is_empty() { 0 } else if kept == before.failures { before.at } else { at };
    LastSync { at, failures: kept }
}

/// "Today, 21:04", "Yesterday, 08:15", "Thu 24 Sep, 21:04": when the kept problems were found, in local time.
pub fn when_label(lang: Lang, at: NaiveDateTime, now: NaiveDateTime) -> String {
    let (day, today) = (at.date(), now.date());
    let day_text = if day == today {
        tr(lang, "Today")
    } else if day == today - Duration::days(1) {
        tr(lang, "Yesterday")
    } else {
        day_label_dow(lang, day, today.year())
    };
    tr_with(lang, "{}, {}", &[&day_text, &at.format("%H:%M").to_string()])
}

/// The kept problems as the screen shows them, `None` when the last sync went through. `name` finds a
/// device's name by id; `at` and `now` are local times.
pub fn problems_view(lang: Lang, last: &LastSync, at: NaiveDateTime, now: NaiveDateTime, name: &dyn Fn(&str) -> Option<String>) -> Option<SyncProblems> {
    if last.failures.is_empty() {
        return None;
    }
    let n = last.failures.len() as i64;
    let failures = last
        .failures
        .iter()
        .map(|f| {
            let named = f.device.as_deref().and_then(name);
            describe(lang, f, named.as_deref())
        })
        .collect();
    Some(SyncProblems { title: tr_plural(lang, n, "Last sync had {} problem", "Last sync had {} problems"), when: when_label(lang, at, now), failures })
}

/// Whether an ask to send again written at `asked` (Unix seconds) is newer than the last one answered.
pub fn resend_due(asked: i64, answered: Option<i64>) -> bool {
    answered.is_none_or(|a| asked > a)
}

/// A device whose chunks do not open: its `moth-about` file opening under another code means it is no longer
/// paired with this one; otherwise the file is taken as damaged.
pub fn refusal_reason(about_foreign: bool) -> SyncReason {
    if about_foreign {
        SyncReason::Unpaired
    } else {
        SyncReason::FileDamaged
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
        let words: Vec<_> = [SyncStep::Reach, SyncStep::Send, SyncStep::Receive, SyncStep::Merge].map(|s| describe(Lang::English, &failure(s, SyncReason::FileDamaged), None).chip).into_iter().map(|c| (c.label, c.tone)).collect();
        assert_eq!(
            words,
            [("Couldn't reach".to_string(), Tone::Late), ("Couldn't send".to_string(), Tone::Late), ("Couldn't receive".to_string(), Tone::Late), ("Couldn't merge".to_string(), Tone::Late)]
        );
    }

    #[test]
    fn a_failure_keeps_its_device_and_says_why_in_plain_words() {
        let v = describe(Lang::English, &failure(SyncStep::Receive, SyncReason::FileDamaged), None);
        assert_eq!((v.device.as_deref(), v.text.as_str(), v.via_label.as_str()), (Some("db"), "The other device's file is damaged.", "Folder"));
        assert_eq!(describe(Lang::English, &failure(SyncStep::Reach, SyncReason::FolderMissing), None).text, "The sync folder isn't reachable.");
    }

    #[test]
    fn a_peer_fault_maps_to_a_reason_of_the_same_meaning() {
        let all = [Fault::PeerOlder, Fault::PeerNewer, Fault::SameDevice, Fault::NoAnswer, Fault::Unreachable];
        assert_eq!(all.map(reason_of_fault), [SyncReason::PeerOlder, SyncReason::PeerNewer, SyncReason::SameDevice, SyncReason::WrongCode, SyncReason::NoAnswer]);
    }

    #[test]
    fn every_reason_has_a_sentence_ending_in_a_full_stop() {
        use SyncReason::*;
        for r in [FolderMissing, SignInNeeded, CloudUnreachable, NoAnswer, WrongCode, PeerOlder, PeerNewer, SameDevice, NotWritten, FileDamaged, FileUnreadable, NewerFormat, NotApplied, Unpaired] {
            assert!(reason_text(Lang::English, r).ends_with('.'), "{r:?}");
        }
    }

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn each_reason_gets_the_step_that_can_fix_it() {
        let fix = |reason, via| fix_for(Lang::English, &SyncFailure { step: SyncStep::Reach, reason, via, device: Some("db".into()), detail: None }, Some("Mira's phone")).map(|f| (f.action, f.label));
        assert_eq!(fix(SyncReason::FolderMissing, SyncVia::Folder), Some((SyncFixAction::PickFolder, "Choose the folder again".into())));
        assert_eq!(fix(SyncReason::FileDamaged, SyncVia::Folder), Some((SyncFixAction::AskResend, "Ask Mira's phone to send again".into())));
        assert_eq!(fix(SyncReason::FileDamaged, SyncVia::Drive), Some((SyncFixAction::SyncAgain, "Sync again".into())), "only the folder carries the ask");
        assert_eq!(fix(SyncReason::Unpaired, SyncVia::Folder), Some((SyncFixAction::PairAgain, "Pair again".into())));
        assert_eq!(fix(SyncReason::WrongCode, SyncVia::Network), Some((SyncFixAction::PairAgain, "Pair again".into())));
        assert_eq!(fix(SyncReason::SignInNeeded, SyncVia::Drive), Some((SyncFixAction::SignIn, "Sign in to Google Drive".into())));
        assert_eq!(fix(SyncReason::PeerOlder, SyncVia::Network), None, "an update on the other device is not a button here");
        let unnamed = fix_for(Lang::English, &failure(SyncStep::Receive, SyncReason::FileDamaged), None).unwrap();
        assert_eq!(unnamed.label, "Ask it to send again");
    }

    #[test]
    fn problems_stay_until_the_way_they_came_from_syncs_clean() {
        let folder = SyncFailure { step: SyncStep::Reach, reason: SyncReason::FolderMissing, via: SyncVia::Folder, device: None, detail: None };
        let network = SyncFailure { step: SyncStep::Reach, reason: SyncReason::NoAnswer, via: SyncVia::Network, device: None, detail: Some("kitchen".into()) };
        let first = after_pass(&LastSync::default(), &[SyncVia::Folder, SyncVia::Drive, SyncVia::Network], vec![folder.clone(), network.clone()], 100);
        assert_eq!((first.at, first.failures.len()), (100, 2));
        let folder_only = after_pass(&first, &[SyncVia::Folder], vec![], 200);
        assert_eq!((folder_only.at, folder_only.failures.clone()), (200, vec![network.clone()]), "a clean folder pass keeps the network's problem");
        let same = after_pass(&folder_only, &[SyncVia::Network], vec![network.clone()], 300);
        assert_eq!(same.at, 200, "the same problems again keep their time");
        let clean = after_pass(&same, &[SyncVia::Folder, SyncVia::Drive, SyncVia::Network], vec![], 400);
        assert_eq!(clean, LastSync::default());
    }

    #[test]
    fn the_kept_problems_read_as_one_item_with_a_count_and_a_time() {
        let last = LastSync { at: 1, failures: vec![failure(SyncStep::Receive, SyncReason::FileDamaged), failure(SyncStep::Reach, SyncReason::FolderMissing)] };
        let names = |id: &str| (id == "db").then(|| "Mira's phone".to_string());
        let v = problems_view(Lang::English, &last, at("2026-12-09 21:04"), at("2026-12-09 22:00"), &names).unwrap();
        assert_eq!((v.title.as_str(), v.when.as_str()), ("Last sync had 2 problems", "Today, 21:04"));
        assert_eq!(v.failures[0].fix.as_ref().unwrap().label, "Ask Mira's phone to send again");
        assert_eq!(when_label(Lang::English, at("2026-12-08 08:15"), at("2026-12-09 22:00")), "Yesterday, 08:15");
        assert!(problems_view(Lang::English, &LastSync::default(), at("2026-12-09 21:04"), at("2026-12-09 22:00"), &names).is_none());
        let one = LastSync { at: 1, failures: vec![failure(SyncStep::Reach, SyncReason::FolderMissing)] };
        assert_eq!(problems_view(Lang::English, &one, at("2026-12-09 21:04"), at("2026-12-09 22:00"), &names).unwrap().title, "Last sync had 1 problem");
    }

    #[test]
    fn an_ask_to_send_again_is_answered_once() {
        assert!(resend_due(10, None));
        assert!(!resend_due(10, Some(10)));
        assert!(resend_due(11, Some(10)), "a later ask is answered again");
    }

    #[test]
    fn chunks_from_a_device_with_another_code_mean_it_is_unpaired() {
        assert_eq!(refusal_reason(true), SyncReason::Unpaired);
        assert_eq!(refusal_reason(false), SyncReason::FileDamaged);
    }

    #[test]
    fn the_kept_record_reads_back_the_way_it_was_written() {
        let last = LastSync { at: 7, failures: vec![failure(SyncStep::Merge, SyncReason::NotApplied)] };
        assert_eq!(serde_json::from_str::<LastSync>(&serde_json::to_string(&last).unwrap()).unwrap(), last);
    }

    #[test]
    fn write_sync_failure_fixture() {
        let all = [
            SyncFailure { step: SyncStep::Reach, reason: SyncReason::FolderMissing, via: SyncVia::Folder, device: None, detail: None },
            SyncFailure { step: SyncStep::Send, reason: SyncReason::NotWritten, via: SyncVia::Folder, device: None, detail: None },
            SyncFailure { step: SyncStep::Receive, reason: SyncReason::FileDamaged, via: SyncVia::Folder, device: Some("db".into()), detail: None },
            SyncFailure { step: SyncStep::Merge, reason: SyncReason::NotApplied, via: SyncVia::Folder, device: Some("dc".into()), detail: None },
        ];
        let views: Vec<_> = all.iter().map(|f| describe(Lang::English, f, Some("Mira's phone"))).collect();
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/sync-failures.json");
        std::fs::write(path, serde_json::to_string_pretty(&views).unwrap() + "\n").unwrap();
    }
}
