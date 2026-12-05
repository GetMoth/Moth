//! Remembered answers to "which side is right?" questions (Nenad's rule, 2026-10-30).
//! Pure: the rules the person saved and the scopes a conflict falls under in, the
//! saved answer that applies out. See src-tauri/README.md "Remembered choices".

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_with, Lang};

pub const ANY: &str = "*";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceKind {
    SeveralRunning,
    RestoreConflict,
    PsnAccount,
    PlacedVsRecorded,
    StreamVsPsn,
    GapCounts,
    FolderName,
    PsnCap,
    CsvMatch,
    LogOverlap,
    LauncherOverwrite,
    ExitBlock,
    SyncConflict,
    ProtonKeep,
    LostPlayCopy,
}

impl ChoiceKind {
    pub const ALL: [ChoiceKind; 15] = [
        Self::SeveralRunning,
        Self::RestoreConflict,
        Self::PsnAccount,
        Self::PlacedVsRecorded,
        Self::StreamVsPsn,
        Self::GapCounts,
        Self::FolderName,
        Self::PsnCap,
        Self::CsvMatch,
        Self::LogOverlap,
        Self::LauncherOverwrite,
        Self::ExitBlock,
        Self::SyncConflict,
        Self::ProtonKeep,
        Self::LostPlayCopy,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::SeveralRunning => "several_running",
            Self::RestoreConflict => "restore_conflict",
            Self::PsnAccount => "psn_account",
            Self::PlacedVsRecorded => "placed_vs_recorded",
            Self::StreamVsPsn => "stream_vs_psn",
            Self::GapCounts => "gap_counts",
            Self::FolderName => "folder_name",
            Self::PsnCap => "psn_cap",
            Self::CsvMatch => "csv_match",
            Self::LogOverlap => "log_overlap",
            Self::LauncherOverwrite => "launcher_overwrite",
            Self::ExitBlock => "exit_block",
            Self::SyncConflict => "sync_conflict",
            Self::ProtonKeep => "proton_keep",
            Self::LostPlayCopy => "lost_play_copy",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    /// Questions about this computer only (what runs here, what its folders are called); the saved answer is not shared with the person's other devices.
    pub fn this_device_only(self) -> bool {
        matches!(self, Self::SeveralRunning | Self::GapCounts | Self::FolderName | Self::LauncherOverwrite | Self::ExitBlock | Self::ProtonKeep | Self::LostPlayCopy)
    }
}

impl ChoiceKind {
    /// The question in plain words, for the Settings list.
    pub fn title(self) -> &'static str {
        match self {
            Self::SeveralRunning => "Which game is being played when several are open",
            Self::RestoreConflict => "A restored session that differs from the one here",
            Self::PsnAccount => "A PlayStation sign-in that looks like another account",
            Self::PlacedVsRecorded => "Store hours placed on a day Moth later recorded play on",
            Self::StreamVsPsn => "Remote Play minutes that PlayStation also counted",
            Self::GapCounts => "Time while Moth was off, asleep or the person was idle",
            Self::FolderName => "A folder whose name fits more than one game",
            Self::PsnCap => "More new PlayStation play than time since the last refresh",
            Self::CsvMatch => "An imported name that fits more than one game",
            Self::LogOverlap => "Time added over play Moth already recorded",
            Self::LauncherOverwrite => "A launcher rescan that would change a folder or program you set",
            Self::ExitBlock => "A game still running after you stopped recording it",
            Self::SyncConflict => "Two devices changed the same thing",
            Self::ProtonKeep => "A Proton that made a game start after its launch setup changed meanwhile",
            Self::LostPlayCopy => "Which copy of a game supplies the hours of play Moth lost track of",
        }
    }
}

/// The answers a PlayStation cap question offers (`choice_cap` in src-tauri reads them back).
pub const PSN_CAP_COUNT: &str = "count";
pub const PSN_CAP_SKIP: &str = "skip";

/// The PlayStation question "add the rest of this gain?", worded in `lang` each time it is shown. `first_seen` is a
/// title seen for the first time, whose whole listed play was more than the time since the last refresh.
pub fn psn_cap_question(lang: crate::i18n::Lang, id: &str, appid: &str, name: &str, extra_minutes: i64, first_seen: bool) -> ChoiceQuestion {
    use crate::i18n::{tr, tr_with};
    let what = if first_seen {
        tr(lang, "PlayStation lists more play for it than has passed since the last refresh, so only the recent part was counted. Adding the rest records it as play; leaving it out keeps the totals as they are.")
    } else {
        tr(lang, "PlayStation reports more new play than has passed since the last refresh, so only part of it was counted. Adding the rest records it as play; leaving it out keeps the totals as they are.")
    };
    ChoiceQuestion {
        id: id.to_string(),
        kind: ChoiceKind::PsnCap.key().to_string(),
        title: tr_with(lang, "{}: add {} more of PlayStation play?", &[name, &crate::format::fhm_l(lang, extra_minutes as f64 / 60.0)]),
        sub: what,
        options: vec![ChoiceOption { id: PSN_CAP_COUNT.into(), label: tr(lang, "Add it") }, ChoiceOption { id: PSN_CAP_SKIP.into(), label: tr(lang, "Leave it out") }],
        offers: vec![
            RememberOffer { scope: game_scope(appid), label: tr_with(lang, "Every time for {}", &[name]) },
            RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time, for every game") },
        ],
    }
}

pub fn game_scope(appid: &str) -> String {
    format!("game:{appid}")
}

pub fn pair_scope(a: &str, b: &str) -> String {
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    format!("pair:{first}|{second}")
}

pub fn process_scope(key: &str) -> String {
    format!("process:{key}")
}

pub fn on_device(scope: &str, device: &str) -> String {
    format!("device:{device}|{scope}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rekey {
    Same,
    To(String),
    Drop,
}

pub fn rekey_scope(scope: &str, alias: &str, canonical: &str) -> Rekey {
    let (device, rest) = match scope.split_once('|').filter(|_| scope.starts_with("device:")) {
        Some((d, rest)) => (Some(d), rest),
        None => (None, scope),
    };
    let rebuilt = match rest.split_once(':') {
        Some(("game", id)) if id == alias => game_scope(canonical),
        Some(("pair", pair)) => match pair.split_once('|') {
            Some((a, b)) if a == alias || b == alias => {
                let (a, b) = (if a == alias { canonical } else { a }, if b == alias { canonical } else { b });
                if a == b {
                    return Rekey::Drop;
                }
                pair_scope(a, b)
            }
            _ => return Rekey::Same,
        },
        _ => return Rekey::Same,
    };
    Rekey::To(device.map_or(rebuilt.clone(), |d| format!("{d}|{rebuilt}")))
}

/// What a scope string says about its reach, for the Settings sentence, in `lang`; `game_name` names an appid.
pub fn scope_label(lang: Lang, scope: &str, game_name: impl Fn(&str) -> Option<String>) -> String {
    let rest = scope.split_once('|').filter(|_| scope.starts_with("device:")).map_or(scope, |(_, rest)| rest);
    let named = |appid: &str| game_name(appid).unwrap_or_else(|| appid.to_string());
    match rest.split_once(':') {
        _ if rest == ANY => tr(lang, "everywhere"),
        Some(("game", appid)) => tr_with(lang, "for {}", &[&named(appid)]),
        Some(("pair", pair)) => match pair.split_once('|') {
            Some((a, b)) => tr_with(lang, "for {} and {}", &[&named(a), &named(b)]),
            None => tr_with(lang, "for {}", &[pair]),
        },
        Some(("account", id)) => tr_with(lang, "for account {}", &[id]),
        Some(("process", key)) => tr_with(lang, "for {}", &[key.strip_prefix("csv:").unwrap_or(key)]),
        _ => rest.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChoiceOption {
    pub id: String,
    pub label: String,
}

/// One way to keep an answer: `scope` is what gets saved, `label` is the button ("For Hades", "Always").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RememberOffer {
    pub scope: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChoiceQuestion {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub sub: String,
    pub options: Vec<ChoiceOption>,
    pub offers: Vec<RememberOffer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChoiceQuestions {
    pub items: Vec<ChoiceQuestion>,
}

/// A saved answer as one plain sentence for Settings, with what "Ask me again" needs to forget or hide it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RuleRow {
    pub kind: String,
    pub scope: String,
    pub text: String,
    /// True for a rule that belongs to another device: the button only hides it on this device ("Hide here").
    pub hide_only: bool,
}

/// Something Moth did for the person because of a saved answer, kept for 90 days so it can be undone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DecidedRow {
    pub id: String,
    pub text: String,
    pub when: String,
    pub undoable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RememberedChoices {
    pub rules: Vec<RuleRow>,
    pub decided: Vec<DecidedRow>,
}

/// The device a `device:<id>|...` scope belongs to; `None` for a scope shared by every device.
pub fn scope_device(scope: &str) -> Option<&str> {
    scope.strip_prefix("device:").and_then(|rest| rest.split_once('|')).map(|(device, _)| device)
}

/// `own` is this device's id; `paired_name` names a device by id and is `None` for one that is not paired (any more);
/// `game_name` names an appid. Worded in `lang`.
pub fn rule_row(lang: Lang, rule: &Rule, own: &str, paired_name: impl Fn(&str) -> Option<String>, game_name: impl Fn(&str) -> Option<String>) -> RuleRow {
    let choice = crate::choice_words::answer_label(lang, rule.kind, &rule.choice, &game_name);
    let reach = scope_label(lang, &rule.scope, &game_name);
    let reach = match scope_device(&rule.scope) {
        None => reach,
        Some(d) if d == own => tr_with(lang, "{}, on this computer", &[&reach]),
        Some(d) => match paired_name(d) {
            Some(name) => tr_with(lang, "{}, on {}", &[&reach, &name]),
            None => tr_with(lang, "{}, on a device that is no longer paired", &[&reach]),
        },
    };
    let text = tr_with(lang, "{}: {} ({})", &[&tr(lang, rule.kind.title()), &choice, &reach]);
    RuleRow { kind: rule.kind.key().to_string(), scope: rule.scope.clone(), text, hide_only: scope_device(&rule.scope).is_some_and(|d| d != own) }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub kind: ChoiceKind,
    pub scope: String,
    pub choice: String,
}

/// The saved answer for a conflict, looking through `scopes` most specific first and ending at `*`.
pub fn resolve<'a>(kind: ChoiceKind, scopes: &[String], rules: &'a [Rule]) -> Option<&'a Rule> {
    scopes.iter().chain(std::iter::once(&ANY.to_string())).find_map(|scope| rules.iter().find(|r| r.kind == kind && &r.scope == scope))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: ChoiceKind, scope: &str, choice: &str) -> Rule {
        Rule { kind, scope: scope.to_string(), choice: choice.to_string() }
    }

    #[test]
    fn every_kind_round_trips_through_its_key() {
        for kind in ChoiceKind::ALL {
            assert_eq!(ChoiceKind::from_key(kind.key()), Some(kind));
        }
        assert_eq!(ChoiceKind::from_key("nope"), None);
        let mut keys: Vec<_> = ChoiceKind::ALL.iter().map(|k| k.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ChoiceKind::ALL.len());
    }

    #[test]
    fn the_most_specific_saved_answer_wins_and_everywhere_is_the_last_resort() {
        let rules = [rule(ChoiceKind::SeveralRunning, ANY, "ask_never"), rule(ChoiceKind::SeveralRunning, "game:7", "this"), rule(ChoiceKind::PsnAccount, "game:7", "other")];
        let scopes = [game_scope("7"), game_scope("8")];
        assert_eq!(resolve(ChoiceKind::SeveralRunning, &scopes, &rules).map(|r| r.choice.as_str()), Some("this"));
        assert_eq!(resolve(ChoiceKind::SeveralRunning, &[game_scope("8")], &rules).map(|r| r.choice.as_str()), Some("ask_never"));
        assert_eq!(resolve(ChoiceKind::PsnAccount, &[game_scope("8")], &rules), None);
        assert_eq!(resolve(ChoiceKind::RestoreConflict, &scopes, &rules), None);
    }

    #[test]
    fn a_pair_is_the_same_scope_in_either_order() {
        assert_eq!(pair_scope("b", "a"), pair_scope("a", "b"));
        assert_eq!(pair_scope("a", "b"), "pair:a|b");
    }

    #[test]
    fn a_saved_rule_reads_as_one_sentence_with_its_reach() {
        let row = rule_row(Lang::English, &rule(ChoiceKind::PsnAccount, &game_scope("7"), "keep_both"), "d1", |_| None, |_| None);
        assert_eq!(row.text, "A PlayStation sign-in that looks like another account: keep both (for 7)");
        let named = rule_row(Lang::English, &rule(ChoiceKind::GapCounts, &game_scope("7"), "skip"), "d1", |_| None, |a| (a == "7").then(|| "Hades".to_string()));
        assert_eq!(named.text, "Time while Moth was off, asleep or the person was idle: Don't count it (for Hades)");
        let de = rule_row(Lang::German, &rule(ChoiceKind::GapCounts, &game_scope("7"), "skip"), "d1", |_| None, |a| (a == "7").then(|| "Hades".to_string()));
        assert!(de.text.contains("Hades") && !de.text.contains("count it") && !de.text.contains("for Hades"), "{}", de.text);
        let here = rule_row(Lang::English, &rule(ChoiceKind::SeveralRunning, &on_device(ANY, "d1"), "alphabetical"), "d1", |_| None, |_| None);
        assert!(here.text.ends_with("(everywhere, on this computer)"), "{}", here.text);
        assert!(!here.hide_only && !row.hide_only);
    }

    #[test]
    fn a_rule_from_another_device_says_which_device_or_that_it_is_no_longer_paired() {
        let theirs = rule(ChoiceKind::LostPlayCopy, &on_device(&game_scope("7"), "d2"), "acct|7");
        let named = rule_row(Lang::English, &theirs, "d1", |d| (d == "d2").then(|| "Steam Deck".to_string()), |_| None);
        assert!(named.text.ends_with("(for 7, on Steam Deck)"), "{}", named.text);
        assert!(named.hide_only);
        let unknown = rule_row(Lang::English, &theirs, "d1", |_| None, |_| None);
        assert!(unknown.text.ends_with("(for 7, on a device that is no longer paired)"), "{}", unknown.text);
    }

    #[test]
    fn scopes_read_as_plain_words() {
        let none = |_: &str| None;
        assert_eq!(scope_label(Lang::English, ANY, none), "everywhere");
        assert_eq!(scope_label(Lang::English, &game_scope("7"), none), "for 7");
        assert_eq!(scope_label(Lang::English, &on_device(&game_scope("7"), "d1"), none), "for 7");
        assert_eq!(scope_label(Lang::English, &pair_scope("a", "b"), none), "for a and b");
        assert_eq!(scope_label(Lang::English, &process_scope("Hades"), none), "for Hades");
    }

    #[test]
    fn a_merge_moves_game_and_pair_scopes_to_the_canonical_game_and_drops_a_pair_with_itself() {
        assert_eq!(rekey_scope("game:a", "a", "c"), Rekey::To("game:c".into()));
        assert_eq!(rekey_scope("device:d|game:a", "a", "c"), Rekey::To("device:d|game:c".into()));
        assert_eq!(rekey_scope("pair:a|z", "a", "c"), Rekey::To("pair:c|z".into()));
        assert_eq!(rekey_scope("pair:a|c", "a", "c"), Rekey::Drop);
        assert_eq!(rekey_scope("game:b", "a", "c"), Rekey::Same);
        assert_eq!(rekey_scope("*", "a", "c"), Rekey::Same);
        assert_eq!(rekey_scope("process:a", "a", "c"), Rekey::Same);
    }
}
