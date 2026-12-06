//! The words of the Notifications questions and of the Remembered choices list, built from stored facts in the
//! reader's language. See src-tauri/README.md "Remembered choices".

use serde::{Deserialize, Serialize};

use crate::choices::{game_scope, ChoiceKind, ChoiceOption, ChoiceQuestion, RememberOffer, ANY};
use crate::format::fhm_l;
use crate::i18n::{i18n_key, tr, tr_plural_with, tr_with, Lang};

fn hm(lang: Lang, minutes: f64) -> String {
    fhm_l(lang, minutes / 60.0)
}

fn option(id: &str, label: String) -> ChoiceOption {
    ChoiceOption { id: id.to_string(), label }
}

fn per_game(lang: Lang, appid: &str, name: &str) -> Vec<RememberOffer> {
    vec![RememberOffer { scope: game_scope(appid), label: tr_with(lang, "Every time for {}", &[name]) }, RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time, for every game") }]
}

fn question(id: &str, kind: ChoiceKind, title: String, sub: String, options: Vec<ChoiceOption>, offers: Vec<RememberOffer>) -> ChoiceQuestion {
    ChoiceQuestion { id: id.to_string(), kind: kind.key().to_string(), title, sub, options, offers }
}

/// The gap after a session that ended because the computer slept (`slept`) or the person sat idle.
pub fn gap(lang: Lang, id: &str, appid: &str, name: &str, gap_minutes: f64, slept: bool) -> ChoiceQuestion {
    let title = if slept { tr_with(lang, "{}: count the {} the computer was asleep?", &[name, &hm(lang, gap_minutes)]) } else { tr_with(lang, "{}: count the {} the computer was idle?", &[name, &hm(lang, gap_minutes)]) };
    question(
        id,
        ChoiceKind::GapCounts,
        title,
        tr(lang, "The game stayed open while you were away. Moth ended the session where the play stopped and counted none of the gap."),
        vec![option("count", tr(lang, "Count it as play")), option("skip", tr(lang, "Don't count it"))],
        per_game(lang, appid, name),
    )
}

pub fn exit_block(lang: Lang, id: &str, appid: &str, name: &str) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::ExitBlock,
        tr_with(lang, "{}: record it again now that Detect games automatically is on?", &[name]),
        tr(lang, "You stopped or removed this game's session and it may still be running. Moth leaves it unrecorded until it exits, or until you say."),
        vec![option("record", tr(lang, "Record it")), option("keep", tr(lang, "Keep it stopped"))],
        per_game(lang, appid, name),
    )
}

/// A launcher's program (`exe`) or folder that differs from the one the person set (`mine`).
pub fn launcher(lang: Lang, id: &str, appid: &str, name: &str, exe: bool, path: &str, mine: &str) -> ChoiceQuestion {
    let title = if exe { tr_with(lang, "{}: use the launcher's program instead of yours?", &[name]) } else { tr_with(lang, "{}: use the launcher's folder instead of yours?", &[name]) };
    question(
        id,
        ChoiceKind::LauncherOverwrite,
        title,
        tr_with(lang, "The launcher lists {}, but you set {}. Moth keeps yours until you choose.", &[path, mine]),
        vec![option("follow", tr(lang, "Use the launcher's")), option("keep", tr(lang, "Keep mine"))],
        per_game(lang, appid, name),
    )
}

pub fn overlap(lang: Lang, id: &str, appid: &str, name: &str, covered_minutes: f64) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::LogOverlap,
        tr_with(lang, "{}: {} of the time you added is already recorded. What should Moth add?", &[name, &hm(lang, covered_minutes)]),
        tr(lang, "Adding all of it counts those hours twice; adding only the part nothing covers keeps the total honest if the recording was right."),
        vec![option("gaps", tr(lang, "Only the part not already recorded")), option("whole", tr(lang, "All of it")), option("none", tr(lang, "Nothing"))],
        per_game(lang, appid, name),
    )
}

pub fn placed(lang: Lang, id: &str, appid: &str, name: &str, minutes: f64) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::PlacedVsRecorded,
        tr_with(lang, "{}: take {} off the store time you placed?", &[name, &hm(lang, minutes)]),
        tr(lang, "Moth recorded play on days where you placed this game's store hours, so the same time may be counted twice. Keeping both leaves your totals as they are."),
        vec![option("reduce", tr(lang, "Take it off the placed store time")), option("keep", tr(lang, "Keep both"))],
        per_game(lang, appid, name),
    )
}

pub fn proton(lang: Lang, id: &str, appid: &str, name: &str, proton: &str) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::ProtonKeep,
        tr_with(lang, "{}: keep the Proton that made it start?", &[name]),
        tr_with(lang, "{} made it start, but its launch setup changed meanwhile, so Moth did not save it.", &[proton]),
        vec![option("keep", tr(lang, "Keep it")), option("leave", tr(lang, "Leave the setup as it is"))],
        per_game(lang, appid, name),
    )
}

pub fn psn_account(lang: Lang, id: &str) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::PsnAccount,
        tr(lang, "Is this the same PlayStation account as before?"),
        tr(lang, "Few of the games Moth already knows are on this sign-in. Another account starts over and removes the PlayStation games and totals kept here."),
        vec![option("same", tr(lang, "Same account, keep my history")), option("other", tr(lang, "A different account, start over"))],
        vec![RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time Moth cannot tell") }],
    )
}

pub fn restore(lang: Lang, id: &str, sessions: usize) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::RestoreConflict,
        tr_plural_with(lang, sessions as i64, "1 session in the backup has a different length than the same session here. Which is right?", "{} sessions in the backup have a different length than the same sessions here. Which is right?", &[]),
        tr(lang, "The restore kept what is here. Choosing the backup's replaces those lengths."),
        vec![option("keep", tr(lang, "Keep what is here")), option("backup", tr(lang, "Use the backup's"))],
        vec![RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time a restored session differs") }],
    )
}

pub fn stream(lang: Lang, id: &str, appid: &str, name: &str, streamed_minutes: f64) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::StreamVsPsn,
        tr_with(lang, "{}: take {} of Remote Play off the PlayStation hours?", &[name, &hm(lang, streamed_minutes)]),
        tr(lang, "PlayStation also counted this time, so it may be in your totals twice. Keeping both leaves PlayStation's figure as it reported it."),
        vec![option("deduct", tr(lang, "Take it off the PlayStation hours")), option("keep", tr(lang, "Keep both"))],
        per_game(lang, appid, name),
    )
}

/// An imported row whose name fits several owned games. `candidates` are (appid, label) pairs; `skip` is the
/// answer that leaves the row out; `scope` is where "every time for this name" is saved.
pub fn csv_match(lang: Lang, id: &str, scope: &str, file_name: &str, candidates: &[(String, String)], skip: &str) -> ChoiceQuestion {
    let mut options: Vec<ChoiceOption> = candidates.iter().map(|(id, label)| option(id, label.clone())).collect();
    options.push(option(skip, tr(lang, "Leave this row out")));
    question(
        id,
        ChoiceKind::CsvMatch,
        tr_with(lang, "Which game is \"{}\" in your file?", &[file_name]),
        tr(lang, "The name fits more than one game you own, so its hours were not added. Choose one and import the file again to add them."),
        options,
        vec![RememberOffer { scope: scope.to_string(), label: tr(lang, "Every time for this name") }, RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time, for every name like this") }],
    )
}

/// A folder whose name fits several owned games; `all` is the answer that links it to every one.
pub fn folder(lang: Lang, id: &str, scope: &str, folder_name: &str, candidates: &[(String, String)], all: &str) -> ChoiceQuestion {
    let mut options = vec![option(all, tr(lang, "All of them"))];
    options.extend(candidates.iter().map(|(id, label)| option(id, label.clone())));
    question(
        id,
        ChoiceKind::FolderName,
        tr_with(lang, "Which game is the folder \"{}\"?", &[folder_name]),
        tr(lang, "The name fits more than one game you own. Until you choose, Moth links the folder to none of them, so no play is recorded for it."),
        options,
        vec![RememberOffer { scope: scope.to_string(), label: tr(lang, "Every time for this folder") }, RememberOffer { scope: ANY.to_string(), label: tr(lang, "Every time, for every folder like this") }],
    )
}

/// One store copy that could supply lost play: the answer id, the store's name and its unseen minutes.
pub struct Copy<'a> {
    pub id: &'a str,
    pub store: &'a str,
    pub minutes: f64,
}

/// `when` is the session's start in the reader's words; `scope` is the game's remember scope.
pub fn lost_copy(lang: Lang, id: &str, scope: &str, name: &str, when: &str, copies: &[Copy]) -> ChoiceQuestion {
    question(
        id,
        ChoiceKind::LostPlayCopy,
        tr_with(lang, "{}: which copy's hours are the session Moth lost?", &[name]),
        tr_with(lang, "Moth lost track of a {} session that began {}. More than one copy of the game has store hours Moth did not see around then; pick the one you played.", &[name, when]),
        copies.iter().map(|c| option(c.id, format!("{} ({})", c.store, hm(lang, c.minutes)))).collect(),
        vec![RememberOffer { scope: scope.to_string(), label: tr_with(lang, "Every time for {}", &[name]) }],
    )
}

/// Something Moth did because of a saved answer, kept as facts so the Remembered choices list can word it in the
/// reader's language. Stored as JSON in `auto_choices.text`; a row from before is plain English text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decided", rename_all = "snake_case")]
pub enum Decided {
    GapCounted { name: String, minutes: f64, slept: bool },
    ExitRecorded { name: String },
    LauncherFollowed { name: String, exe: bool },
    PlacedReduced { name: String, minutes: f64 },
    ProtonKept { name: String },
    PsnAccount { other: bool },
    PsnCapAdded { name: String, minutes: f64 },
    RestoreKept { sessions: usize },
    RestoreUsed { sessions: usize },
    SeveralPicked { name: String },
    StreamDeducted { name: String, minutes: f64 },
    /// `setting` is `weekly_hours` or a toggle's name; the values are as stored (hours, or 0/1 for a toggle).
    SettingChanged { setting: String, toggle: bool, from: serde_json::Value, to: serde_json::Value },
    /// A game link found both games with their own row of one kind (`what`); the shown values are as stored.
    LinkClash { alias: String, canonical: String, what: String, kept: String, dropped: String },
    RuleClash { alias: String, canonical: String, kind: String, kept: String, dropped: String },
    LinkDropped { appid: String, canonical: String },
}

impl Decided {
    pub fn stored(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A stored journal text worded in `lang`: a record from this version, or a plain row from before as it is.
    pub fn text_of(lang: Lang, stored: &str) -> String {
        serde_json::from_str::<Decided>(stored).map_or_else(|_| stored.to_string(), |d| d.text(lang))
    }

    pub fn text(&self, lang: Lang) -> String {
        match self {
            Decided::GapCounted { name, minutes, slept: true } => tr_with(lang, "Counted the {} asleep after {} as play, as you chose.", &[&hm(lang, *minutes), name]),
            Decided::GapCounted { name, minutes, slept: false } => tr_with(lang, "Counted the {} idle after {} as play, as you chose.", &[&hm(lang, *minutes), name]),
            Decided::ExitRecorded { name } => tr_with(lang, "Recording {} again, as you chose.", &[name]),
            Decided::LauncherFollowed { name, exe: true } => tr_with(lang, "Followed the launcher's program for {}, as you chose.", &[name]),
            Decided::LauncherFollowed { name, exe: false } => tr_with(lang, "Followed the launcher's folder for {}, as you chose.", &[name]),
            Decided::PlacedReduced { name, minutes } => tr_with(lang, "Took {} off the store time placed for {}, as you chose.", &[&hm(lang, *minutes), name]),
            Decided::ProtonKept { name } => tr_with(lang, "Kept the Proton that made {} start, as you chose.", &[name]),
            Decided::PsnAccount { other: true } => tr(lang, "Started over as a different PlayStation account, as you chose."),
            Decided::PsnAccount { other: false } => tr(lang, "Kept your PlayStation history for the new sign-in, as you chose."),
            Decided::PsnCapAdded { name, minutes } => tr_with(lang, "Added {} of PlayStation play for {}, as you chose.", &[&hm(lang, *minutes), name]),
            Decided::RestoreKept { sessions } => tr_plural_with(lang, *sessions as i64, "Kept 1 session as it was here; the backup had another length.", "Kept {} sessions as they were here; the backup had other lengths.", &[]),
            Decided::RestoreUsed { sessions } => tr_plural_with(lang, *sessions as i64, "Used the backup's length for 1 session.", "Used the backup's lengths for {} sessions.", &[]),
            Decided::SeveralPicked { name } => tr_with(lang, "Counted the time for {} because you chose it when several games were open.", &[name]),
            Decided::StreamDeducted { name, minutes } => tr_with(lang, "Took {} of Remote Play off the PlayStation hours for {}, as you chose.", &[&hm(lang, *minutes), name]),
            Decided::SettingChanged { setting, toggle, from, to } => {
                let label = if *toggle { toggle_label(lang, setting) } else { tr(lang, "weekly hours") };
                tr_with(lang, "Another device changed {} from {} to {}.", &[&label, &shown(lang, *toggle, from), &shown(lang, *toggle, to)])
            }
            Decided::LinkClash { alias, canonical, what, kept, dropped } => tr_with(lang, "A game link joined {} to {}. Both had {}: kept {}'s ({}), dropped {}'s ({}).", &[alias, canonical, &tr(lang, clash_kind(what)), canonical, kept, alias, dropped]),
            Decided::RuleClash { alias, canonical, kind, kept, dropped } => {
                let kind = ChoiceKind::from_key(kind).map_or_else(|| kind.clone(), |k| tr(lang, k.title()));
                tr_with(lang, "A game link joined {} to {}. Both had a saved answer for {}: kept {}'s ({}), dropped {}'s ({}).", &[alias, canonical, &kind, canonical, kept, alias, dropped])
            }
            Decided::LinkDropped { appid, canonical } => tr_with(lang, "Two devices linked the same games from opposite sides. Kept the newer link and dropped the link of {} to {}.", &[appid, canonical]),
        }
    }
}

fn shown(lang: Lang, toggle: bool, value: &serde_json::Value) -> String {
    if toggle {
        return if value.as_i64().unwrap_or(0) == 0 && value.as_bool() != Some(true) { tr(lang, "off") } else { tr(lang, "on") };
    }
    value.as_f64().map_or_else(|| value.to_string(), |h| fhm_l(lang, h))
}

/// A saved answer in words: the option's label for the kinds with fixed answers, a game's name for the kinds whose
/// answer is a game, the stored text otherwise.
pub fn answer_label(lang: Lang, kind: ChoiceKind, choice: &str, game_name: impl Fn(&str) -> Option<String>) -> String {
    let fixed = match (kind, choice) {
        (ChoiceKind::RestoreConflict, "keep") => Some("Keep what is here"),
        (ChoiceKind::RestoreConflict, "backup") => Some("Use the backup's"),
        (ChoiceKind::PsnAccount, "same") => Some("Same account, keep my history"),
        (ChoiceKind::PsnAccount, "other") => Some("A different account, start over"),
        (ChoiceKind::PlacedVsRecorded, "reduce") => Some("Take it off the placed store time"),
        (ChoiceKind::StreamVsPsn, "deduct") => Some("Take it off the PlayStation hours"),
        (ChoiceKind::PlacedVsRecorded | ChoiceKind::StreamVsPsn, "keep") => Some("Keep both"),
        (ChoiceKind::GapCounts, "count") => Some("Count it as play"),
        (ChoiceKind::GapCounts, "skip") => Some("Don't count it"),
        (ChoiceKind::PsnCap, "count") => Some("Add it"),
        (ChoiceKind::PsnCap, "skip") => Some("Leave it out"),
        (ChoiceKind::FolderName, "all") => Some("All of them"),
        (ChoiceKind::LogOverlap, "gaps") => Some("Only the part not already recorded"),
        (ChoiceKind::LogOverlap, "whole") => Some("All of it"),
        (ChoiceKind::LogOverlap, "none") => Some("Nothing"),
        (ChoiceKind::LauncherOverwrite, "follow") => Some("Use the launcher's"),
        (ChoiceKind::LauncherOverwrite, "keep") => Some("Keep mine"),
        (ChoiceKind::ExitBlock, "record") => Some("Record it"),
        (ChoiceKind::ExitBlock, "keep") => Some("Keep it stopped"),
        (ChoiceKind::ProtonKeep, "keep") => Some("Keep it"),
        (ChoiceKind::ProtonKeep, "leave") => Some("Leave the setup as it is"),
        (ChoiceKind::CsvMatch, crate::data_io::SKIP_ROW) => Some("Leave this row out"),
        _ => None,
    };
    if let Some(english) = fixed {
        return tr(lang, english);
    }
    match kind {
        ChoiceKind::SeveralRunning | ChoiceKind::FolderName | ChoiceKind::CsvMatch => game_name(choice).unwrap_or_else(|| choice.to_string()),
        ChoiceKind::LostPlayCopy => choice.split_once('|').map_or_else(|| choice.to_string(), |(_, appid)| tr_with(lang, "The {} copy", &[crate::stores::store_of(appid)])),
        _ => choice.replace('_', " "),
    }
}

fn toggle_label(lang: Lang, key: &str) -> String {
    match key {
        "goals_and_streaks" => tr(lang, "Progress and streaks"),
        "public_rewind_link" => tr(lang, "Public recap link"),
        "share_hours" => tr(lang, "Hours played"),
        "share_top" => tr(lang, "Top games"),
        "share_type" => tr(lang, "Play type"),
        "share_genres" => tr(lang, "Genres"),
        "share_achievements" => tr(lang, "Achievements"),
        "share_dropped" => tr(lang, "Games set aside"),
        "device_android" => tr(lang, "Android"),
        "device_ios" => "iOS".to_string(),
        _ => key.replace('_', " "),
    }
}

/// The setting a game link clashed on (merge.rs keeps it in the journal by its label) as it reads after "Both had".
fn clash_kind(what: &str) -> &str {
    match what {
        "program path" => i18n_key("a program path"),
        "launch setup" => i18n_key("a launch setup"),
        "game folder" => i18n_key("a game folder"),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_clash_names_the_setting_in_its_sentence_form() {
        let clash = |what: &str| Decided::LinkClash { alias: "Doom".into(), canonical: "DOOM".into(), what: what.into(), kept: "a".into(), dropped: "b".into() };
        assert_eq!(clash("game folder").text(Lang::English), "A game link joined Doom to DOOM. Both had a game folder: kept DOOM's (a), dropped Doom's (b).");
        assert!(clash("game folder").text(Lang::German).contains("Beide hatten einen Spielordner: behalten wurde der Wert von DOOM (a)"), "{}", clash("game folder").text(Lang::German));
        assert!(clash("launch setup").text(Lang::German).contains("Beide hatten eine Starteinrichtung:"), "{}", clash("launch setup").text(Lang::German));
        assert!(clash("program path").text(Lang::Dutch).contains("Beide hadden een programmapad:"), "{}", clash("program path").text(Lang::Dutch));
        assert!(clash("game folder").text(Lang::Swedish).contains("B\u{e5}da hade en spelmapp:"), "{}", clash("game folder").text(Lang::Swedish));
        assert!(clash("game folder").text(Lang::Czech).contains("Ob\u{11b} m\u{11b}ly slo\u{17e}ku hry:"), "{}", clash("game folder").text(Lang::Czech));
    }

    #[test]
    fn a_question_is_worded_in_the_language_asked_for() {
        let en = gap(Lang::English, "gap_counts:7#t", "7", "Hades", 90.0, true);
        assert_eq!(en.title, "Hades: count the 1h 30m the computer was asleep?");
        let de = gap(Lang::German, "gap_counts:7#t", "7", "Hades", 90.0, true);
        assert_eq!(de.id, en.id);
        assert!(de.title.contains("Hades") && !de.title.contains("asleep"), "{}", de.title);
        assert_eq!(de.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["count", "skip"]);
        assert_ne!(de.options[0].label, "Count it as play");
        assert_ne!(restore(Lang::German, "r", 3).title, restore(Lang::English, "r", 3).title);
    }

    #[test]
    fn a_journal_record_is_worded_when_read_and_an_older_plain_row_stays_as_it_was() {
        let record = Decided::PlacedReduced { name: "Hades".into(), minutes: 45.0 }.stored();
        assert_eq!(Decided::text_of(Lang::English, &record), "Took 45m off the store time placed for Hades, as you chose.");
        let de = Decided::text_of(Lang::German, &record);
        assert!(de.contains("Hades") && !de.contains("as you chose"), "{de}");
        assert_eq!(Decided::text_of(Lang::German, "Took 45m off the store time placed for Hades, as you chose."), "Took 45m off the store time placed for Hades, as you chose.");
        assert_eq!(Decided::RestoreUsed { sessions: 1 }.text(Lang::English), "Used the backup's length for 1 session.");
    }

    #[test]
    fn a_synced_toggle_is_named_as_its_settings_row_in_the_reader_language() {
        let changed = |key: &str| Decided::SettingChanged { setting: key.into(), toggle: true, from: serde_json::json!(1), to: serde_json::json!(0) };
        let de = changed("share_hours").text(Lang::German);
        assert!(!de.contains("share") && !de.contains('_'), "{de}");
        assert!(de.contains(&tr(Lang::German, "Hours played")), "{de}");
        assert!(changed("goals_and_streaks").text(Lang::German).contains("Fortschritt und Serien"));
        assert_eq!(changed("goals_and_streaks").text(Lang::English), "Another device changed Progress and streaks from on to off.");
    }

    #[test]
    fn a_saved_answer_reads_as_its_option_or_its_game() {
        assert_eq!(answer_label(Lang::English, ChoiceKind::GapCounts, "skip", |_| None), "Don't count it");
        assert_eq!(answer_label(Lang::English, ChoiceKind::SeveralRunning, "7", |a| (a == "7").then(|| "Hades".to_string())), "Hades");
        assert_eq!(answer_label(Lang::English, ChoiceKind::LostPlayCopy, "acct|7", |_| None), "The Steam copy");
        assert_eq!(answer_label(Lang::English, ChoiceKind::LostPlayCopy, "acct|gog:7", |_| None), "The GOG copy");
    }
}
