//! Which variant of first run applies, the stores step, the lighting-up
//! screen and the nothing-came-in screen.

use serde::Serialize;

use crate::i18n::{tr, tr_plural, tr_plural_grouped_with, tr_with, Lang};
use crate::sync::SyncPhase;

use super::reveal::{hours_source, total_store_hours, HOURS_MIN};
use super::{join_and, plural, thousands, CardIn, FirstRunInput, StoreIn, StoreState, HUGE_MIN, SAMPLE_COVERS, TINY_MAX};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCase"))]
#[serde(rename_all = "snake_case")]
pub enum Case {
    Usual,
    Huge,
    Tiny,
    NoHours,
    NoStores,
    /// Nothing is in the library yet, but a store is still importing or waiting for its login.
    Importing,
    StoreFailed,
    EstimatesLoading,
}

pub(crate) fn has_hours(stores: &[StoreIn]) -> bool {
    stores.iter().any(|s| s.has_data() && s.reports_hours)
}

pub(crate) fn contributing(stores: &[StoreIn]) -> Vec<&StoreIn> {
    stores.iter().filter(|s| s.has_data() && s.count > 0).collect()
}

/// One case per run, most specific first. The library decides before the store states: any game
/// in it means first run has something to show, whatever the stores last said. A failed store's note and a pick's
/// "Estimating…" show up in any case; they only name the case when nothing
/// more specific applies.
pub fn classify(input: &FirstRunInput) -> Case {
    let n = input.cards.len();
    if n == 0 && input.stores.iter().any(|s| matches!(s.state, StoreState::Importing | StoreState::Waiting)) {
        Case::Importing
    } else if n == 0 {
        Case::NoStores
    } else if n <= TINY_MAX {
        Case::Tiny
    } else if n >= HUGE_MIN {
        Case::Huge
    } else if !has_hours(&input.stores) {
        Case::NoHours
    } else if input.stores.iter().any(|s| s.state == StoreState::Failed) {
        Case::StoreFailed
    } else if input.lengths_pending && input.cards.iter().any(|c| c.length().is_none()) {
        Case::EstimatesLoading
    } else {
        Case::Usual
    }
}

pub fn retry_text(lang: Lang, minutes: u32) -> String {
    match minutes {
        0 | 1 => tr(lang, "about a minute from now"),
        2..=59 => tr_plural(lang, i64::from(minutes), "about {} minute from now", "about {} minutes from now"),
        60..=89 => tr(lang, "about an hour from now"),
        _ => tr_plural(lang, i64::from((minutes + 30) / 60), "about {} hour from now", "about {} hours from now"),
    }
}

pub(crate) fn failed_note(lang: Lang, stores: &[StoreIn]) -> Option<String> {
    let failed: Vec<&StoreIn> = stores.iter().filter(|s| s.state == StoreState::Failed).collect();
    if failed.is_empty() {
        return None;
    }
    let names: Vec<String> = failed.iter().map(|s| s.name.clone()).collect();
    let when = failed.iter().filter_map(|s| s.retry_minutes).min().map(|m| retry_text(lang, m));
    let note = match (names.len(), when) {
        (1, None) => tr_with(lang, "{1} didn't answer. {1}'s games are added when it's back.", &[&names[0]]),
        (1, Some(w)) => tr_with(lang, "{1} didn't answer. {1}'s games are added when it's back, {2}.", &[&names[0], &w]),
        (_, None) => tr_with(lang, "{} didn't answer. Their games are added when they're back.", &[&join_and(lang, &names)]),
        (_, Some(w)) => tr_with(lang, "{1} didn't answer. Their games are added when they're back, {2}.", &[&join_and(lang, &names), &w]),
    };
    Some(note)
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCoverLight"))]
pub struct CoverLight {
    pub appid: String,
    /// The game's name, so a cover with no art can show a placeholder tile named after it.
    pub name: String,
    pub hours: f64,
    pub lit: bool,
    pub brightness: f64,
    /// "96h", or "Not started" under a cover that was never played.
    pub hours_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStoreProgress"))]
pub struct StoreProgress {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub state: StoreState,
    /// "Steam 812", "Epic 179 so far" or "Epic didn't answer".
    pub label: String,
}

pub fn store_progress(lang: Lang, s: &StoreIn) -> StoreProgress {
    let label = match s.state {
        StoreState::Failed => tr_with(lang, "{} didn't answer", &[&s.name]),
        StoreState::Importing => tr_with(lang, "{} {} so far", &[&s.name, &thousands(lang, i64::from(s.count))]),
        _ => tr_with(lang, "{} {}", &[&s.name, &thousands(lang, i64::from(s.count))]),
    };
    StoreProgress { id: s.id.clone(), name: s.name.clone(), count: s.count, state: s.state, label }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunImportState"))]
#[serde(rename_all = "snake_case")]
pub enum ImportState {
    /// A store is still sending its games, so there is no total yet.
    Reading,
    /// Every game is in and the cover cache is storing their covers.
    Covers,
    /// Nothing is left to read or store.
    Done,
}

/// The bar under the lighting title: real counts only, never an estimate.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunImportBar"))]
pub struct ImportBar {
    pub state: ImportState,
    /// Games whose cover is on this device; 0 while reading.
    pub stored: u32,
    /// Games in the library; 0 while reading.
    pub total: u32,
    /// The whole line: "Reading your games from Steam, GOG and Epic", "Storing covers · 22 of 60", "All 60 games and covers are in".
    pub label: String,
    /// `label` split around the stored count, which the bar sets apart: ["Storing covers · ", "22", " of 60"]. Empty outside `Covers`.
    pub label_parts: Vec<String>,
    /// "37%", once there is a total and the bar shows a share of it.
    pub percent_label: Option<String>,
    /// The bar's accessible name.
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunLighting"))]
pub struct LightingView {
    pub title: String,
    pub counters: Vec<Counter>,
    pub stores: Vec<StoreProgress>,
    pub covers: Vec<CoverLight>,
    pub progress: ImportBar,
    /// "Showing 600 of 5,012 covers"
    pub shown_note: Option<String>,
    pub see_label: String,
    /// One store has finished.
    pub can_see: bool,
}

pub const BRIGHTNESS_FLOOR: f64 = 0.62;

/// A deterministic sample for the cover field: the most played always make
/// it, the rest are spread evenly through the hours order. Fewer cards than
/// `max` come back whole.
pub fn sample_covers(cards: &[CardIn], max: usize) -> Vec<&CardIn> {
    let mut by: Vec<&CardIn> = cards.iter().collect();
    by.sort_by(|a, b| b.store_hours.total_cmp(&a.store_hours).then_with(|| a.id.cmp(&b.id)));
    if by.len() <= max {
        return by;
    }
    let keep = max / 6;
    let rest = by.split_off(keep);
    let need = max - keep;
    by.extend((0..need).map(|k| rest[k * rest.len() / need]));
    by
}

fn brightness(hours: f64, top: f64) -> f64 {
    if hours <= 0.0 || top <= 0.0 {
        return BRIGHTNESS_FLOOR;
    }
    let b = BRIGHTNESS_FLOOR + (1.0 - BRIGHTNESS_FLOOR) * (hours / top).min(1.0);
    (b * 100.0).round() / 100.0
}

/// One counter under the Lighting wall: `count` and `unit` are the number the line starts with, set apart so it can count up, and
/// `label` the words after it. A line that does not start with its number keeps `count: None` and shows whole as `label`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCounter"))]
pub struct Counter {
    /// The whole line, for the accessible name.
    pub text: String,
    pub count: Option<u32>,
    /// `count` as the line writes it, grouped the language's way ("1 250" in Hungarian); empty without a count.
    pub number: String,
    /// The language's thousands separator, so a number counting up to `count` is grouped like `number` on the way.
    pub separator: String,
    /// What stays glued to the number while it counts ("h", " Std."); empty for a plain count.
    pub unit: String,
    pub label: String,
}

#[cfg(test)]
impl PartialEq<&str> for Counter {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

/// The hours unit after the number: the language's own "{} h" suffix when the line uses it, else one short word after a single space
/// (Polish "h" where its "{} h" is "godz.", Hungarian "óra" where it is "ó"), else letters glued to the number. Japanese writes the
/// suffix straight before the next word, so a kana or kanji after it also ends it.
fn hours_unit(lang: Lang, rest: &str) -> &str {
    let template = tr(lang, "{} h");
    let suffix = template.strip_prefix("{}").unwrap_or("");
    let ends = |at: usize| rest[at..].chars().next().is_none_or(|c| c.is_whitespace() || c.is_ascii_punctuation() || matches!(c, '\u{60C}' | '\u{3001}' | '\u{3040}'..='\u{9fff}'));
    if !suffix.trim().is_empty() && rest.starts_with(suffix) && ends(suffix.len()) {
        return &rest[..suffix.len()];
    }
    if let Some(word) = rest.strip_prefix(' ') {
        let len = word.find(char::is_whitespace).unwrap_or(word.len());
        let token = &word[..len];
        if (1..=4).contains(&token.chars().count()) && token.chars().all(|c| c.is_alphabetic() || matches!(c, '.' | '\'')) {
            return &rest[..1 + len];
        }
    }
    &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())]
}

fn plain(text: String) -> Counter {
    Counter { label: text.clone(), text, count: None, number: String::new(), separator: String::new(), unit: String::new() }
}

fn counter(lang: Lang, text: String, n: u32, hours: bool) -> Counter {
    let shown = thousands(lang, i64::from(n));
    let Some(rest) = text.strip_prefix(shown.as_str()) else { return plain(text) };
    let unit = if hours { hours_unit(lang, rest) } else { "" };
    let label = rest[unit.len()..].trim_start().to_string();
    Counter { count: Some(n), unit: unit.to_string(), label, separator: crate::i18n::group_separator(lang).to_string(), number: shown, text }
}

fn counters(lang: Lang, input: &FirstRunInput, case: Case) -> Vec<Counter> {
    let cards = &input.cards;
    let n = cards.len() as u32;
    let line = |text: String, k: u32| counter(lang, text, k, false);
    if case == Case::Importing {
        let so_far: u32 = input.stores.iter().map(|s| s.count).sum();
        let mut out = vec![plain(tr(lang, "Your games are still loading"))];
        if so_far > 0 {
            out.push(line(tr_with(lang, "{} so far", &[&plural(lang, so_far, "{} game", "{} games")]), so_far));
        }
        return out;
    }
    let hours = has_hours(&input.stores);
    let total = total_store_hours(cards);
    let whole = total.round().clamp(0.0, f64::from(u32::MAX)) as u32;
    let hours_h = thousands(lang, i64::from(whole));
    let hours_line = |text: String| counter(lang, text, whole, true);
    if case == Case::Tiny {
        let names: Vec<String> = contributing(&input.stores).iter().map(|s| s.name.clone()).collect();
        let games = plural(lang, n, "{} game", "{} games");
        let mut out = vec![line(if names.is_empty() { games } else { tr_with(lang, "{}, from {}", &[&games, &join_and(lang, &names)]) }, n)];
        if hours && total >= HOURS_MIN {
            out.push(hours_line(tr_with(lang, "{}h played, before Moth", &[&hours_h])));
        }
        return out;
    }
    if !hours {
        let ready = cards.iter().filter(|c| c.installed && !c.started).count() as u32;
        let mut out = vec![line(plural(lang, n, "{} game", "{} games"), n)];
        if ready > 0 {
            out.push(line(plural(lang, ready, "{} installed", "{} installed"), ready));
        }
        if input.lengths_pending {
            out.push(plain(tr(lang, "Loading lengths from HowLongToBeat")));
        }
        return out;
    }
    let mut out = vec![line(plural(lang, n, "{} game, each counted once", "{} games, each counted once"), n)];
    if total >= HOURS_MIN {
        out.push(hours_line(match hours_source(lang, &input.stores) {
            Some(names) => tr_with(lang, "{}h played, from {}, before Moth", &[&hours_h, &names]),
            None => tr_with(lang, "{}h played, from your stores, before Moth", &[&hours_h]),
        }));
    }
    let dark = cards.iter().filter(|c| !c.started).count() as u32;
    if dark > 0 {
        out.push(line(plural(lang, dark, "{} never started", "{} never started"), dark));
    }
    out
}

const COUNT_MARK: &str = "\u{0}";

/// Reading while a store still sends games (no total yet), then covers while the cache stores them, then done. A fill that
/// stopped short (offline, or no cover exists for some games) ends in done with "All 60 games are in" and no percent.
pub fn import_bar(lang: Lang, input: &FirstRunInput, case: Case) -> ImportBar {
    let name = tr(lang, "Import progress");
    let reading = case == Case::Importing || input.stores.iter().any(|s| s.state == StoreState::Importing);
    if reading {
        let names: Vec<String> = input.stores.iter().filter(|s| matches!(s.state, StoreState::Importing | StoreState::Waiting | StoreState::Done)).map(|s| s.name.clone()).collect();
        let label = if names.is_empty() { tr(lang, "Reading your games") } else { tr_with(lang, "Reading your games from {}", &[&join_and(lang, &names)]) };
        return ImportBar { state: ImportState::Reading, stored: 0, total: 0, label, label_parts: vec![], percent_label: None, name };
    }
    let total = input.cards.len() as u32;
    let stored = input.cards.iter().filter(|c| c.cover_stored).count() as u32;
    let percent = |n: u32| format!("{}%", (f64::from(n) * 100.0 / f64::from(total.max(1))).floor() as u32);
    if stored < total && input.covers_filling {
        let marked = tr_with(lang, "Storing covers · {1} of {2}", &[COUNT_MARK, &thousands(lang, i64::from(total))]);
        let (before, after) = marked.split_once(COUNT_MARK).unwrap_or((marked.as_str(), ""));
        let count = thousands(lang, i64::from(stored));
        return ImportBar { state: ImportState::Covers, stored, total, label: format!("{before}{count}{after}"), label_parts: vec![before.into(), count, after.into()], percent_label: Some(percent(stored)), name };
    }
    let all = stored >= total;
    let label = if all { plural(lang, total, "{} game and its cover are in", "All {} games and covers are in") } else { plural(lang, total, "{} game is in", "All {} games are in") };
    ImportBar { state: ImportState::Done, stored, total, label, label_parts: vec![], percent_label: all.then(|| percent(total)), name }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunLampState"))]
#[serde(rename_all = "snake_case")]
pub enum LampState {
    Reading,
    Covers,
    Done,
    /// A store stopped answering; the lamp offers to try its import again.
    Failed,
}

/// The small lamp beside the dots on the steps around Lighting: the import's real counts, never an estimate.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunLamp"))]
pub struct Lamp {
    pub state: LampState,
    /// How much of the mark is lit, 0 to 1: covers stored of all games. `None` while there is no total yet.
    pub share: Option<f64>,
    /// The headline cut around its numbers: text at even places, numbers at odd ones.
    /// ["", "180", " / ", "412", " covers stored"], ["", "412", " games read from Steam"], ["Epic import stopped"].
    pub head: Vec<String>,
    /// The line under it: "Still reading. Covers come next.", "412 games read from Steam".
    pub line: String,
    /// The line is a finished step and gets a tick.
    pub line_done: bool,
    /// "Try again" when `Failed`.
    pub retry_label: Option<String>,
    /// The sync scope that retries: the failed store's id, or `all` for several.
    pub retry_scope: Option<String>,
    /// The mark's accessible name.
    pub name: String,
}

const SLOT_MARK: [&str; 2] = ["\u{1}", "\u{2}"];

/// `text` cut at the filled-in numbers (`marks` stand in for them): text, number, text, ...
fn cut(text: &str, numbers: &[String]) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text.to_string();
    for (mark, n) in SLOT_MARK.iter().zip(numbers) {
        match rest.split_once(mark) {
            Some((before, after)) => {
                out.push(before.to_string());
                out.push(n.clone());
                rest = after.to_string();
            }
            None => return vec![SLOT_MARK.iter().zip(numbers).fold(text.to_string(), |t, (m, n)| t.replace(m, n))],
        }
    }
    out.push(rest);
    out
}

fn games_read(lang: Lang, n: u32, names: &[String]) -> String {
    tr_plural_grouped_with(lang, i64::from(n), "{} game read from {}", "{} games read from {}", &[&join_and(lang, names)])
}

/// The running import in one line, cut at its numbers (text at even places, numbers at odd ones): covers stored while the art
/// phase has a total, else the games read so far (`read`: each answering store's name and count), else "Reading your games".
/// The lamp and the loading pages both say it.
pub fn progress_line(lang: Lang, phase: SyncPhase, done: u32, total: u32, read: &[(String, u32)]) -> Vec<String> {
    if phase == SyncPhase::Art && total > 0 {
        let numbers = [thousands(lang, i64::from(done)), thousands(lang, i64::from(total))];
        return cut(&tr_with(lang, "{1} / {2} covers stored", &SLOT_MARK), &numbers);
    }
    let n: u32 = read.iter().map(|(_, k)| k).sum();
    if n == 0 {
        return vec![tr(lang, "Reading your games")];
    }
    let names: Vec<String> = read.iter().map(|(name, _)| name.clone()).collect();
    let shown = thousands(lang, i64::from(n));
    cut(&games_read(lang, n, &names).replacen(&shown, SLOT_MARK[0], 1), &[shown])
}

/// Failed first (it is the one that asks for something), then reading, covers, done. `None` before any store answered.
pub fn lamp(lang: Lang, input: &FirstRunInput, case: Case) -> Option<Lamp> {
    let name = tr(lang, "Import progress");
    let failed: Vec<&StoreIn> = input.stores.iter().filter(|s| s.state == StoreState::Failed).collect();
    if !failed.is_empty() {
        let names: Vec<String> = failed.iter().map(|s| s.name.clone()).collect();
        let head = if names.len() == 1 { tr_with(lang, "{} import stopped", &[&names[0]]) } else { tr_with(lang, "{} imports stopped", &[&join_and(lang, &names)]) };
        let scope = if failed.len() == 1 { failed[0].id.clone() } else { "all".into() };
        return Some(Lamp { state: LampState::Failed, share: None, head: vec![head], line: failed_note(lang, &input.stores).unwrap_or_default(), line_done: false, retry_label: Some(tr(lang, "Try again")), retry_scope: Some(scope), name });
    }
    let sending: Vec<&StoreIn> = input.stores.iter().filter(|s| matches!(s.state, StoreState::Importing | StoreState::Done)).collect();
    let names: Vec<String> = sending.iter().map(|s| s.name.clone()).collect();
    let bar = import_bar(lang, input, case);
    match bar.state {
        ImportState::Reading => {
            let read: Vec<(String, u32)> = sending.iter().map(|s| (s.name.clone(), s.count)).collect();
            let head = if read.iter().all(|(_, n)| *n == 0) { vec![bar.label] } else { progress_line(lang, SyncPhase::Library, 0, 0, &read) };
            Some(Lamp { state: LampState::Reading, share: None, head, line: tr(lang, "Still reading. Covers come next."), line_done: false, retry_label: None, retry_scope: None, name })
        }
        ImportState::Covers => {
            let share = f64::from(bar.stored) / f64::from(bar.total.max(1));
            Some(Lamp { state: LampState::Covers, share: Some(share), head: progress_line(lang, SyncPhase::Art, bar.stored, bar.total, &[]), line: games_read(lang, bar.total, &names), line_done: true, retry_label: None, retry_scope: None, name })
        }
        ImportState::Done if !names.is_empty() && bar.total > 0 => {
            let shown = thousands(lang, i64::from(bar.total));
            let text = tr_plural_grouped_with(lang, i64::from(bar.total), "{} game ready", "{} games ready", &[]).replacen(&shown, SLOT_MARK[0], 1);
            let line = if bar.stored >= bar.total { tr_with(lang, "Covers stored. From {}", &[&join_and(lang, &names)]) } else { tr_with(lang, "From {}", &[&join_and(lang, &names)]) };
            Some(Lamp { state: LampState::Done, share: Some(1.0), head: cut(&text, &[shown]), line, line_done: false, retry_label: None, retry_scope: None, name })
        }
        ImportState::Done => None,
    }
}

/// The full-bleed "Your library is loading" screen, "Your library is ready" once nothing is left to read or store; `None` when nothing came in.
pub fn lighting_view(lang: Lang, input: &FirstRunInput, case: Case) -> Option<LightingView> {
    if case == Case::NoStores {
        return None;
    }
    let sample = sample_covers(&input.cards, if case == Case::Huge { SAMPLE_COVERS } else { usize::MAX });
    let top = sample.first().map_or(0.0, |c| c.store_hours);
    let covers = sample.iter().map(|c| CoverLight { appid: c.id.clone(), name: c.name.clone(), hours: c.store_hours, lit: c.store_hours > 0.0, brightness: brightness(c.store_hours, top), hours_label: if c.store_hours > 0.0 { crate::format::fh(c.store_hours) } else { tr(lang, "Not started") } }).collect();
    let total = input.cards.len();
    let progress = import_bar(lang, input, case);
    Some(LightingView {
        title: if progress.state == ImportState::Done { tr(lang, "Your library is ready") } else { tr(lang, "Your library is loading") },
        counters: counters(lang, input, case),
        stores: input.stores.iter().filter(|s| s.state != StoreState::Idle).map(|s| store_progress(lang, s)).collect(),
        covers,
        progress,
        shown_note: (case == Case::Huge && total > SAMPLE_COVERS).then(|| tr_with(lang, "Showing {} of {} covers", &[&thousands(lang, SAMPLE_COVERS as i64), &thousands(lang, total as i64)])),
        see_label: tr(lang, "See what's in it"),
        can_see: case != Case::Importing
            && (input.stores.iter().any(|s| s.state == StoreState::Done || (s.state == StoreState::Failed && s.count > 0)) || (!input.cards.is_empty() && !input.stores.iter().any(|s| s.state == StoreState::Importing))),
    })
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunNoStores"))]
pub struct NoStoresView {
    pub title: String,
    pub body: String,
    pub things: Vec<String>,
    pub action: String,
    pub look_label: String,
    /// Goes back to the stores step.
    pub connect_label: String,
    /// Inside the empty slot where the first game will go.
    pub slot_label: String,
}

pub fn no_stores_view(lang: Lang, input: &FirstRunInput) -> NoStoresView {
    let tried: Vec<String> = input.stores.iter().filter(|s| s.has_data()).map(|s| s.name.clone()).collect();
    let body = if tried.is_empty() {
        tr(lang, "No stores connected, so no history to import.")
    } else {
        tr_with(lang, "Nothing came in from {} yet, so no history to import.", &[&join_and(lang, &tried)])
    };
    NoStoresView {
        title: tr(lang, "Moth starts from today"),
        body,
        things: vec![
            tr(lang, "It records any game that starts on this computer."),
            tr(lang, "After a few sessions, Moth knows how long games take you."),
            tr(lang, "Add a game to the queue to plan your week around it."),
        ],
        action: tr(lang, "Add a game you're playing"),
        look_label: tr(lang, "Look around first"),
        connect_label: tr(lang, "Connect a store"),
        slot_label: tr(lang, "Your first game goes here"),
    }
}


#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    fn case_of(cards: Vec<CardIn>, stores: Vec<StoreIn>) -> Case {
        classify(&input(cards, stores))
    }

    #[test]
    fn each_case_is_picked_by_its_own_rule() {
        let s = vec![steam(10)];
        assert_eq!(case_of(lib(40), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(5), s.clone()), Case::Tiny);
        assert_eq!(case_of(lib(6), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(1999), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(2000), s.clone()), Case::Huge);
        assert_eq!(case_of(lib(40), vec![store("itch.io", StoreState::Done, 40, false)]), Case::NoHours);
        assert_eq!(case_of(lib(40), vec![steam(30), store("Epic", StoreState::Failed, 0, true)]), Case::StoreFailed);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Idle, 0, true)]), Case::NoStores);
        assert_eq!(case_of(vec![], vec![steam(0)]), Case::NoStores);
        assert_eq!(case_of(lib(40), vec![store("Steam", StoreState::Waiting, 0, true)]), Case::NoHours, "games in the library are never 'no stores'");
        assert_eq!(case_of(lib(40), vec![store("Steam", StoreState::Failed, 40, true)]), Case::StoreFailed, "a store that failed after importing still counts");
        assert_eq!(case_of(lib(2500), vec![store("Steam", StoreState::Failed, 2500, true)]), Case::Huge);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Importing, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Waiting, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Importing, 0, true), store("GOG", StoreState::Failed, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Failed, 0, true)]), Case::NoStores);
        let mut pending = input(lib(40), s);
        pending.lengths_pending = true;
        assert_eq!(classify(&pending), Case::EstimatesLoading);
        pending.cards.iter_mut().for_each(|c| c.target_hours = Some(10.0));
        assert_eq!(classify(&pending), Case::Usual);
    }

    #[test]
    fn the_store_note_names_the_store_and_when_it_retries() {
        let mut epic = store("Epic", StoreState::Failed, 0, true);
        assert_eq!(failed_note(Lang::English, &[steam(1), epic.clone()]).as_deref(), Some("Epic didn't answer. Epic's games are added when it's back."));
        epic.retry_minutes = Some(1);
        assert!(failed_note(Lang::English, &[epic.clone()]).unwrap().ends_with("when it's back, about a minute from now."));
        let gog = store("GOG", StoreState::Failed, 0, true);
        assert_eq!(failed_note(Lang::English, &[epic, gog]).as_deref(), Some("Epic and GOG didn't answer. Their games are added when they're back, about a minute from now."));
        assert!(failed_note(Lang::English, &[steam(1)]).is_none());
        assert_eq!((retry_text(Lang::English, 2), retry_text(Lang::English, 75), retry_text(Lang::English, 180)), ("about 2 minutes from now".to_string(), "about an hour from now".to_string(), "about 3 hours from now".to_string()));
    }

    #[test]
    fn the_progress_line_says_so_far_while_importing_and_names_a_store_that_failed() {
        let mut epic = store("Epic", StoreState::Importing, 1179, true);
        assert_eq!(store_progress(Lang::English, &epic).label, "Epic 1,179 so far");
        assert_eq!(store_progress(Lang::English, &steam(812)).label, "Steam 812");
        epic.state = StoreState::Failed;
        assert_eq!(store_progress(Lang::English, &epic).label, "Epic didn't answer");
    }

    #[test]
    fn the_cover_sample_is_deterministic_sized_and_keeps_the_most_played() {
        let cards: Vec<CardIn> = (0..5012).map(|i| card(&format!("g{i:05}"), if i % 7 == 0 { f64::from(i % 90) + 1.0 } else { 0.0 })).collect();
        let a: Vec<&str> = sample_covers(&cards, 600).iter().map(|c| c.id.as_str()).collect();
        let mut shuffled = cards.clone();
        shuffled.reverse();
        let b: Vec<&str> = sample_covers(&shuffled, 600).iter().map(|c| c.id.as_str()).collect();
        assert_eq!(a.len(), 600);
        assert_eq!(a, b);
        let unique: std::collections::HashSet<&&str> = a.iter().collect();
        assert_eq!(unique.len(), 600);
        let top = cards.iter().map(|c| c.store_hours).fold(0.0, f64::max);
        assert!(sample_covers(&cards, 600)[0].store_hours == top);
        assert_eq!(sample_covers(&cards[..40], 600).len(), 40);
    }

    #[test]
    fn lighting_counters_name_their_source() {
        let mut cards = lib(1250);
        for c in cards.iter_mut().take(312) {
            c.started = false;
            c.store_hours = 0.0;
            c.played_hours = 0.0;
        }
        let i = input(cards, vec![steam(1250)]);
        let v = lighting_view(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!(v.counters, ["1,250 games, each counted once", "938h played, from Steam, before Moth", "312 never started"]);
        assert!(v.shown_note.is_none() && v.can_see && v.covers.len() == 1250);
        assert!(v.covers.iter().all(|c| c.brightness >= BRIGHTNESS_FLOOR && c.brightness <= 1.0));
        assert!(v.covers.iter().any(|c| !c.lit && c.brightness == BRIGHTNESS_FLOOR));
        let mut three = input(lib(60), vec![steam(20), store("GOG", StoreState::Done, 20, true), store("Epic", StoreState::Done, 20, true)]);
        three.cards[0].store_hours = 50.0;
        let line = |lang| lighting_view(lang, &three, Case::Usual).unwrap().counters[1].text.clone();
        assert!(line(Lang::English).ends_with("h played, from your stores, before Moth"));
        assert!(line(Lang::German).ends_with(" Std. gespielt, aus deinen Stores, vor Moth"), "{}", line(Lang::German));
        assert!(line(Lang::Russian).ends_with(" ч сыграно, из твоих магазинов, до Moth"), "{}", line(Lang::Russian));
        assert!(line(Lang::Polish).ends_with(" h gry z twoich sklepów, sprzed Motha"), "{}", line(Lang::Polish));
    }

    #[test]
    fn a_counter_sets_its_number_and_unit_apart_in_every_grouping() {
        let mut cards = lib(1250);
        for c in cards.iter_mut().take(312) {
            c.started = false;
            c.store_hours = 0.0;
        }
        let i = input(cards, vec![steam(1250)]);
        let parts = |lang| lighting_view(lang, &i, Case::Usual).unwrap().counters.into_iter().map(|c| (c.count, c.unit, c.label)).collect::<Vec<_>>();
        let en = parts(Lang::English);
        assert_eq!(en[0], (Some(1250), String::new(), "games, each counted once".to_string()));
        assert_eq!(en[1], (Some(938), "h".to_string(), "played, from Steam, before Moth".to_string()));
        assert_eq!(en[2], (Some(312), String::new(), "never started".to_string()));
        for lang in [Lang::Hungarian, Lang::German, Lang::Arabic] {
            let all = lighting_view(lang, &i, Case::Usual).unwrap().counters;
            assert_eq!(all[0].count, Some(1250), "{lang:?}: {}", all[0].text);
            assert_eq!(all[1].count, Some(938), "{lang:?}: {}", all[1].text);
            assert!(!all[0].label.starts_with(|c: char| c.is_ascii_digit()), "{lang:?}: {}", all[0].label);
        }
        assert_eq!(parts(Lang::German)[1].1, " Std.");
        assert_eq!(parts(Lang::Arabic)[1].1, " س");
        let ko = lighting_view(Lang::Korean, &i, Case::Usual).unwrap().counters;
        assert_eq!((ko[1].count, ko[1].label.as_str()), (None, ko[1].text.as_str()), "a line that does not start with its number shows whole");
    }

    #[test]
    fn every_language_splits_its_counters_into_number_unit_and_words() {
        let mut cards = lib(1250);
        for c in cards.iter_mut() {
            c.store_hours *= 20.0;
        }
        for c in cards.iter_mut().take(312) {
            c.started = false;
            c.store_hours = 0.0;
        }
        let i = input(cards, vec![steam(1250)]);
        let hours = total_store_hours(&i.cards).round() as u32;
        assert!(hours >= 10_000, "the hours need a separator: {hours}");
        for &lang in Lang::ALL {
            let all = lighting_view(lang, &i, Case::Usual).unwrap().counters;
            assert_eq!(all.len(), 3, "{lang:?}");
            for (c, n) in all.iter().zip([1250, hours, 312]) {
                let Some(count) = c.count else {
                    assert!(!c.text.starts_with(|ch: char| ch.is_ascii_digit()), "{lang:?}: a line that starts with its number must split: {}", c.text);
                    assert_eq!(c.label, c.text);
                    continue;
                };
                assert_eq!(count, n, "{lang:?}: {}", c.text);
                assert_eq!(c.number, crate::i18n::group(lang, i64::from(n)), "{lang:?}");
                assert_eq!(c.separator, crate::i18n::group_separator(lang), "{lang:?}");
                assert!(c.text.starts_with(&format!("{}{}", c.number, c.unit)), "{lang:?}: {}", c.text);
                assert!(!c.label.is_empty() && !c.label.starts_with(|ch: char| ch.is_ascii_digit() || ch.is_whitespace()), "{lang:?}: label {:?}", c.label);
            }
            let h = &all[1];
            if h.count.is_some() {
                let unit = h.unit.trim();
                assert!((1..=5).contains(&unit.chars().count()), "{lang:?}: hours unit {:?} in {}", h.unit, h.text);
                let first = h.label.split_whitespace().next().unwrap_or("");
                let own = crate::i18n::tr(lang, "{} h").replace("{}", "");
                assert!(first != own.trim() && !(first.chars().count() <= 2 && first.chars().all(|c| c.is_ascii_alphabetic())), "{lang:?}: the label starts with a stray unit: {:?}", h.label);
            }
        }
        let pl = &lighting_view(Lang::Polish, &i, Case::Usual).unwrap().counters[1];
        assert_eq!((pl.unit.as_str(), pl.label.starts_with("gry")), (" h", true), "{}", pl.text);
        let hu = &lighting_view(Lang::Hungarian, &i, Case::Usual).unwrap().counters[1];
        assert_eq!((hu.unit.as_str(), hu.label.starts_with("játszva")), (" óra", true), "{}", hu.text);
        assert!(hu.number.contains('\u{202f}'), "{}", hu.number);
        let ko = &lighting_view(Lang::Korean, &i, Case::Usual).unwrap().counters[1];
        assert!(ko.text.contains("Steam에서") && ko.text.contains(&format!("{}시간", crate::i18n::group(Lang::Korean, i64::from(hours)))), "{}", ko.text);
    }

    #[test]
    fn a_huge_library_says_how_many_covers_it_shows() {
        let i = input(lib(5012), vec![steam(5012)]);
        let v = lighting_view(Lang::English, &i, Case::Huge).unwrap();
        assert_eq!((v.covers.len(), v.shown_note.as_deref()), (600, Some("Showing 600 of 5,012 covers")));
    }

    #[test]
    fn lighting_for_tiny_and_no_hours_libraries_reads_differently() {
        let tiny = input(lib(5), vec![steam(5)]);
        assert_eq!(lighting_view(Lang::English, &tiny, Case::Tiny).unwrap().counters, ["5 games, from Steam", "5h played, before Moth"]);
        let mut cards = lib(84);
        for (i, c) in cards.iter_mut().enumerate() {
            c.started = false;
            c.store_hours = 0.0;
            c.installed = i < 12;
        }
        let mut itch = input(cards, vec![store("itch.io", StoreState::Done, 84, false)]);
        itch.lengths_pending = true;
        assert_eq!(lighting_view(Lang::English, &itch, Case::NoHours).unwrap().counters, ["84 games", "12 installed", "Loading lengths from HowLongToBeat"]);
        assert!(lighting_view(Lang::English, &input(vec![], vec![]), Case::NoStores).is_none());
    }

    #[test]
    fn see_whats_in_it_waits_for_one_finished_store() {
        let mut i = input(lib(10), vec![store("Steam", StoreState::Importing, 10, true)]);
        assert!(!lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
        i.stores[0].state = StoreState::Done;
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
        i.stores[0].state = StoreState::Failed;
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see, "a failed sync leaves the imported games to look at");
    }

    #[test]
    fn see_whats_in_it_lights_for_games_that_came_from_no_listed_store() {
        let mut i = input(lib(3), vec![store("Steam", StoreState::Idle, 0, true)]);
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see, "phone games alone are something to look at");
        i.stores[0].state = StoreState::Importing;
        assert!(!lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
    }

    #[test]
    fn the_import_bar_reads_then_counts_stored_covers_then_says_all_is_in() {
        let mut i = input(lib(60), vec![steam(40), store("GOG", StoreState::Importing, 12, true), store("Epic", StoreState::Waiting, 0, true), store("itch.io", StoreState::Idle, 0, false)]);
        let bar = import_bar(Lang::English, &i, Case::Usual);
        assert_eq!((bar.state, bar.stored, bar.total, bar.label.as_str(), bar.percent_label), (ImportState::Reading, 0, 0, "Reading your games from Steam, GOG and Epic", None));
        assert!(bar.label_parts.is_empty());
        assert_eq!(import_bar(Lang::English, &input(vec![], vec![]), Case::Importing).label, "Reading your games");

        i.stores[1].state = StoreState::Done;
        i.covers_filling = true;
        for c in i.cards.iter_mut().take(22) {
            c.cover_stored = true;
        }
        let bar = import_bar(Lang::English, &i, Case::Usual);
        assert_eq!((bar.state, bar.stored, bar.total, bar.percent_label.as_deref()), (ImportState::Covers, 22, 60, Some("36%")));
        assert_eq!((bar.label.as_str(), bar.label_parts.as_slice()), ("Storing covers · 22 of 60", ["Storing covers · ", "22", " of 60"].map(String::from).as_slice()));
        assert_eq!(lighting_view(Lang::English, &i, Case::Usual).unwrap().title, "Your library is loading");

        i.cards.iter_mut().for_each(|c| c.cover_stored = true);
        let bar = import_bar(Lang::English, &i, Case::Usual);
        assert_eq!((bar.state, bar.label.as_str(), bar.percent_label.as_deref()), (ImportState::Done, "All 60 games and covers are in", Some("100%")), "every cover stored ends it even while the fill runs on");
        assert_eq!(lighting_view(Lang::English, &i, Case::Usual).unwrap().title, "Your library is ready");

        i.cards[0].cover_stored = false;
        i.covers_filling = false;
        let bar = import_bar(Lang::English, &i, Case::Usual);
        assert_eq!((bar.state, bar.stored, bar.label.as_str(), bar.percent_label), (ImportState::Done, 59, "All 60 games are in", None), "a fill that stopped short never claims every cover");
    }

    #[test]
    fn the_lamp_reads_then_counts_covers_then_says_ready_and_asks_again_after_a_failure() {
        let mut i = input(lib(60), vec![store("Steam", StoreState::Importing, 412, true), store("GOG", StoreState::Idle, 0, true)]);
        let l = lamp(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!((l.state, l.share, l.head.concat().as_str(), l.line.as_str(), l.line_done), (LampState::Reading, None, "412 games read from Steam", "Still reading. Covers come next.", false));
        assert_eq!(l.head, ["", "412", " games read from Steam"]);
        i.stores[0].count = 0;
        assert_eq!(lamp(Lang::English, &i, Case::Usual).unwrap().head, ["Reading your games from Steam"], "no number before the first game arrives");

        i.stores[0] = steam(60);
        i.covers_filling = true;
        for c in i.cards.iter_mut().take(18) {
            c.cover_stored = true;
        }
        let l = lamp(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!((l.state, l.share, l.line.as_str(), l.line_done), (LampState::Covers, Some(0.3), "60 games read from Steam", true));
        assert_eq!(l.head, ["", "18", " / ", "60", " covers stored"]);

        i.cards.iter_mut().for_each(|c| c.cover_stored = true);
        let l = lamp(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!((l.state, l.head.concat().as_str(), l.line.as_str(), l.retry_label), (LampState::Done, "60 games ready", "Covers stored. From Steam", None));
        i.covers_filling = false;
        i.cards[0].cover_stored = false;
        assert_eq!(lamp(Lang::English, &i, Case::Usual).unwrap().line, "From Steam", "a fill that stopped short never says every cover is stored");

        i.stores.push(store("Epic", StoreState::Failed, 0, true));
        let l = lamp(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!((l.state, l.head.as_slice(), l.retry_label.as_deref(), l.retry_scope.as_deref()), (LampState::Failed, ["Epic import stopped".to_string()].as_slice(), Some("Try again"), Some("epic")));
        assert_eq!(l.line, "Epic didn't answer. Epic's games are added when it's back.");
        i.stores[0].state = StoreState::Failed;
        let l = lamp(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!((l.head[0].as_str(), l.retry_scope.as_deref()), ("Steam and Epic imports stopped", Some("all")));

        assert!(lamp(Lang::English, &input(vec![], vec![store("Steam", StoreState::Idle, 0, true)]), Case::NoStores).is_none(), "nothing connected, no lamp");
    }

    #[test]
    fn the_lamp_sets_its_numbers_apart_in_every_language() {
        let mut i = input(lib(1250), vec![steam(1250)]);
        i.covers_filling = true;
        for c in i.cards.iter_mut().take(1200) {
            c.cover_stored = true;
        }
        let reading = input(lib(10), vec![store("Steam", StoreState::Importing, 1250, true)]);
        for lang in Lang::ALL {
            let l = lamp(*lang, &i, Case::Usual).unwrap();
            assert_eq!(l.head.len(), 5, "{lang:?} {:?}", l.head);
            assert_eq!((l.head[1].as_str(), l.head[3].as_str()), (thousands(*lang, 1200).as_str(), thousands(*lang, 1250).as_str()), "{lang:?}");
            let r = lamp(*lang, &reading, Case::Usual).unwrap();
            assert_eq!(r.head.len(), 3, "{lang:?} {:?}", r.head);
            assert_eq!(r.head[1], thousands(*lang, 1250), "{lang:?}");
            assert!(r.head.iter().chain(&l.head).all(|p| !p.contains('\u{1}') && !p.contains('\u{2}')), "{lang:?}");
        }
    }

    #[test]
    fn the_stored_count_is_set_apart_in_every_language() {
        let mut i = input(lib(1250), vec![steam(1250)]);
        i.covers_filling = true;
        for c in i.cards.iter_mut().take(1200) {
            c.cover_stored = true;
        }
        for lang in Lang::ALL {
            let bar = import_bar(*lang, &i, Case::Usual);
            assert_eq!(bar.label_parts.len(), 3, "{lang:?}");
            assert_eq!(bar.label_parts.concat(), bar.label, "{lang:?}");
            assert_eq!(bar.label_parts[1], thousands(*lang, 1200), "{lang:?}");
            assert!(!bar.label.contains('\u{0}'), "{lang:?}");
        }
    }

    #[test]
    fn nothing_came_in_says_what_moth_does_from_tonight() {
        let v = no_stores_view(Lang::English, &input(vec![], vec![]));
        assert_eq!((v.title.as_str(), v.action.as_str(), v.things.len()), ("Moth starts from today", "Add a game you're playing", 3));
        assert!(v.body.starts_with("No stores connected, so no history to import."));
        let v = no_stores_view(Lang::English, &input(vec![], vec![steam(0)]));
        assert!(v.body.starts_with("Nothing came in from Steam yet"));
    }
}
