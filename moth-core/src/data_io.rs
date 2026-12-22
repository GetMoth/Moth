//! The rules behind import: what counts as a game's hours from before Moth, how a spreadsheet
//! export is read, which rows match games you already have, and how a Moth backup's sessions
//! merge. Plain data in, plain data out; the files and the database are src-tauri's job.

use std::collections::{HashMap, HashSet};

use crate::csv_text;
use crate::playnite::MAX_GAMES;
use crate::numeric::round;
use chrono::Datelike;

use crate::i18n::{tr, tr_with, Lang};

/// A file's text: UTF-8 (with or without a byte-order mark), UTF-16 with a byte-order mark, or
/// else Windows-1252 as Excel writes "CSV" on some systems.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16(rest, u16::from_be_bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text).to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units)
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
        '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
    ];
    if (0x80..0xa0).contains(&b) { HIGH[(b - 0x80) as usize] } else { b as char }
}

/// What a game's total is; the rule is in `src-tauri/README.md` ("Phone play and totals").
pub fn played_hours(store_minutes: i64, session_hours: f64, imported_hours: f64, phone_hours: f64) -> f64 {
    if store_minutes > 0 {
        round(store_minutes as f64 / 60.0 + phone_hours.max(0.0), 1)
    } else {
        round(session_hours + imported_hours.max(0.0), 1)
    }
}

/// A game's hours across its copies, each `(store_minutes, played_hours, imported_hours)`. A copy's
/// played hours already follow `played_hours`; when any copy has a store total, the other copies'
/// imported hours are taken back out so store and imported hours are never added together.
pub fn group_played_hours(copies: &[(i64, f64, f64)]) -> f64 {
    let any_store = copies.iter().any(|(store, _, _)| *store > 0);
    copies.iter().map(|&(store, played, imported)| if any_store && store <= 0 { (played - imported.max(0.0)).max(0.0) } else { played }).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    /// A spreadsheet with a Name, Title or Game column.
    Csv,
    /// A Moth full backup.
    MothJson,
    /// A Playnite library export.
    Playnite,
    /// A RAWG library: the JSON of its user games page, or a CSV with RAWG's status words.
    Rawg,
    /// Infinite Backlog's collection CSV.
    InfiniteBacklog,
    /// Bottles (Linux): its Library and the programs in each bottle, read from its folder.
    Bottles,
    /// Faugus Launcher (Linux): its `games.json`.
    Faugus,
}

impl ImportKind {
    /// A launcher whose own files sit in a known place on Linux: Moth reads them there, and only
    /// asks for a file when they are not found.
    pub fn reads_default_place(self) -> bool {
        matches!(self, ImportKind::Bottles | ImportKind::Faugus)
    }

    /// Imports that only make sense on a Linux computer.
    pub fn linux_only(self) -> bool {
        self.reads_default_place()
    }
}

/// A status a spreadsheet can carry that Moth keeps. Playing and Backlog are what a game is anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    Finished,
    Dropped,
    Aside,
    Wishlist,
    Endless,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    pub line: usize,
    pub name: String,
    pub hours: Option<f64>,
    pub status: Option<ImportStatus>,
}

/// A row (or part of one) that did not make it, and why.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SkippedRow {
    pub line: u32,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct ParsedImport {
    pub rows: Vec<ImportRow>,
    pub skipped: Vec<SkippedRow>,
    /// An older Moth Library CSV: its `hours` already include what Moth recorded.
    pub hours_are_totals: bool,
    /// A picture path named next to a game in the file (Playnite only), relative and checked.
    pub covers: Vec<CoverHint>,
    /// Something about the whole file the report should say (a RAWG page that is not the last one).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverHint {
    pub name: String,
    pub path: String,
}

/// What an import did to one game, for the report's lists.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameChange {
    /// A new game, with the file's hours (0 when it had none).
    Added { hours: f64 },
    /// A game already in Moth got the file's hours; `before` is hours an earlier import gave it.
    Hours { hours: f64, before: Option<f64> },
    /// A game already in Moth whose store counts time: the file's hours were not used.
    StoreKept,
    /// A game already in Moth; the file had no hours for it.
    Matched,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ImportedGame {
    pub appid: String,
    pub name: String,
    pub change: GameChange,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeldMatchCandidate {
    pub appid: String,
    pub name: String,
    pub store: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeldMatch {
    pub key: String,
    pub line: u32,
    pub name: String,
    pub hours: Option<f64>,
    pub candidates: Vec<HeldMatchCandidate>,
}

/// Everything an import reports back.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ImportSummary {
    pub kind: Option<ImportKind>,
    pub file_name: String,
    pub rows_read: u32,
    pub added_games: u32,
    pub matched_existing: u32,
    pub duplicates: u32,
    pub hours_imported: f64,
    /// Matched games whose store already reports lifetime hours, so the file's hours were not used.
    pub hours_kept_from_store: u32,
    /// Matched games whose hours from an earlier import were replaced by different ones from this file.
    pub hours_replaced: u32,
    pub sessions_added: u32,
    pub sessions_duplicate: u32,
    pub settings_restored: u32,
    pub library_items_restored: u32,
    pub conflicts: Vec<String>,
    pub skipped: Vec<SkippedRow>,
    pub maybe_same: Vec<crate::same_guess::SameGuess>,
    /// Each game the import added or matched, in file order.
    pub games: Vec<ImportedGame>,
    /// Rows held back because their name fits more than one owned game, ready to resolve inline.
    #[serde(default)]
    pub held: Vec<HeldMatch>,
}

const NAME_COLUMNS: [&str; 7] = ["name", "title", "game", "game name", "game title", "game_title", "gametitle"];
const HOURS_COLUMNS: [&str; 12] = ["hours before moth", "hours", "hours played", "hours_played", "playtime", "play time", "time played", "total time", "total hours", "playtime hours", "time", "my time"];
const STATUS_COLUMNS: [&str; 5] = ["status", "play status", "playing status", "list", "state"];
const MAX_HOURS: f64 = 100_000.0;

fn header_key(cell: &str) -> String {
    let spaced: String = cell.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn find_column(header: &[String], aliases: &[&str]) -> Option<usize> {
    let keys: Vec<String> = header.iter().map(|h| header_key(h)).collect();
    aliases.iter().find_map(|a| keys.iter().position(|k| k == &header_key(a)))
}

/// Which way a file writes numbers, read from its delimiter and its other hours cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberStyle {
    /// Nothing in the file says.
    Unknown,
    /// `3,5` and `1.234,5`: the comma is the decimal mark.
    CommaDecimal,
    /// `3.5` and `1,234.5`: the dot is the decimal mark.
    DotDecimal,
}

/// An hours cell read, and whether the text could just as well have meant something else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub hours: Option<f64>,
    /// `1,500` could be one and a half or fifteen hundred and nothing else in the file says which.
    pub ambiguous: bool,
}

/// Hours from a cell: `12`, `12.5`, `12,5`, `1,234.5`, `1.234,5`, `12h 30m`, `45m`, `12:30`,
/// `12 hours`, with no knowledge of the file it came from. `Ok(None)` for an empty cell,
/// `Err(BadHours)` when the text is not a duration.
pub fn parse_hours(cell: &str) -> Result<Option<f64>, BadHours> {
    parse_hours_in(cell, NumberStyle::Unknown).map(|r| r.hours)
}

/// `parse_hours` knowing the file's number style.
pub fn parse_hours_in(cell: &str, style: NumberStyle) -> Result<Reading, BadHours> {
    hours_inner(cell, style).map_err(|()| BadHours)
}

/// The text was not a duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadHours;

fn hours_inner(cell: &str, style: NumberStyle) -> Result<Reading, ()> {
    let text = cell.trim().to_lowercase();
    if text.is_empty() || text == "-" || text == "n/a" {
        return Ok(Reading { hours: None, ambiguous: false });
    }
    let mut ambiguous = false;
    let hours = if text.contains(':') {
        clock_hours(&text)?
    } else if text.chars().any(|c| matches!(c, 'h' | 'm')) {
        unit_hours(&text)?
    } else {
        let (value, unsure) = decimal(&text, style)?;
        ambiguous = unsure;
        value
    };
    if !hours.is_finite() || !(0.0..=MAX_HOURS).contains(&hours) {
        return Err(());
    }
    Ok(Reading { hours: Some(round(hours, 2)), ambiguous })
}

/// Digits grouped by threes after a first group of one to three: `1,500`, `12.345`, `1,234,567`.
fn grouped(parts: &[&str]) -> bool {
    let all = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    parts.iter().all(all) && parts[0].len() <= 3 && parts[0] != "0" && parts[1..].iter().all(|p| p.len() == 3)
}

/// A plain number cell. When both marks appear, the last one is the decimal mark. A lone mark is
/// a decimal mark unless the digits group by threes (`1,500`), where the file's style decides and
/// a file that says nothing makes the cell ambiguous (read as thousands unless that is beyond
/// `MAX_HOURS`).
fn decimal(text: &str, style: NumberStyle) -> Result<(f64, bool), ()> {
    let t = text.trim();
    if !t.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') {
        return t.parse::<f64>().map(|v| (v, false)).map_err(|_| ());
    }
    let last = t.rfind(['.', ',']);
    let (commas, dots) = (t.matches(',').count(), t.matches('.').count());
    let (cleaned, ambiguous) = match (commas > 0, dots > 0) {
        (true, true) => {
            let decimal_mark = t.as_bytes()[last.ok_or(())?] as char;
            let thousands = if decimal_mark == ',' { '.' } else { ',' };
            (t.replace(thousands, "").replace(decimal_mark, "."), false)
        }
        (true, false) => {
            let parts: Vec<&str> = t.split(',').collect();
            if parts.len() > 2 && grouped(&parts) {
                (t.replace(',', ""), false)
            } else if parts.len() == 2 && grouped(&parts) {
                match style {
                    NumberStyle::CommaDecimal => (t.replace(',', "."), false),
                    NumberStyle::DotDecimal => (t.replace(',', ""), false),
                    NumberStyle::Unknown => {
                        let as_thousands = t.replace(',', "");
                        if as_thousands.parse::<f64>().is_ok_and(|v| v <= MAX_HOURS) { (as_thousands, true) } else { (t.replace(',', "."), false) }
                    }
                }
            } else {
                (t.replace(',', "."), false)
            }
        }
        (false, true) => {
            let parts: Vec<&str> = t.split('.').collect();
            if parts.len() > 2 && grouped(&parts) || (parts.len() == 2 && grouped(&parts) && style == NumberStyle::CommaDecimal) {
                (t.replace('.', ""), false)
            } else {
                (t.to_string(), false)
            }
        }
        _ => (t.to_string(), false),
    };
    cleaned.parse::<f64>().map(|v| (v, ambiguous)).map_err(|_| ())
}

/// How a file writes decimals, from its delimiter (a comma is the decimal mark in a `;` file) and
/// the first of its hours cells that settles it.
pub fn number_style<'a>(delimiter: char, cells: impl IntoIterator<Item = &'a str>) -> NumberStyle {
    if delimiter == ';' {
        return NumberStyle::CommaDecimal;
    }
    for cell in cells {
        let t = cell.trim();
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') {
            continue;
        }
        let (commas, dots) = (t.matches(',').count(), t.matches('.').count());
        let after = |mark: char| t.rsplit(mark).next().map_or(0, str::len);
        match (commas, dots) {
            (1.., 1..) => return if t.rfind(',') > t.rfind('.') { NumberStyle::CommaDecimal } else { NumberStyle::DotDecimal },
            (1, 0) if after(',') != 3 => return NumberStyle::CommaDecimal,
            (2.., 0) => return NumberStyle::DotDecimal,
            (0, 1) if after('.') != 3 => return NumberStyle::DotDecimal,
            (0, 2..) => return NumberStyle::CommaDecimal,
            _ => {}
        }
    }
    NumberStyle::Unknown
}

fn clock_hours(text: &str) -> Result<f64, ()> {
    let parts: Vec<f64> = text.split(':').map(|p| p.trim().parse::<f64>().map_err(|_| ())).collect::<Result<_, _>>()?;
    match parts.as_slice() {
        [h, m] if *m < 60.0 => Ok(h + m / 60.0),
        [h, m, s] if *m < 60.0 && *s < 60.0 => Ok(h + m / 60.0 + s / 3600.0),
        _ => Err(()),
    }
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn take_while(chars: &mut Chars, keep: impl Fn(char) -> bool) -> String {
    let mut out = String::new();
    while let Some(&c) = chars.peek().filter(|c| keep(**c)) {
        out.push(c);
        chars.next();
    }
    out
}

fn unit_hours(text: &str) -> Result<f64, ()> {
    let mut total = 0.0;
    let mut chars = text.chars().peekable();
    let mut seen = false;
    loop {
        take_while(&mut chars, |c| c.is_whitespace() || c == ',');
        if chars.peek().is_none() {
            break;
        }
        let number = take_while(&mut chars, |d| d.is_ascii_digit() || d == '.');
        take_while(&mut chars, char::is_whitespace);
        let unit = take_while(&mut chars, char::is_alphabetic);
        let n: f64 = number.parse().map_err(|_| ())?;
        total += n * unit_in_hours(&unit).ok_or(())?;
        seen = true;
    }
    if seen { Ok(total) } else { Err(()) }
}

/// How many hours one of a unit is, for the unit spellings a spreadsheet uses.
fn unit_in_hours(unit: &str) -> Option<f64> {
    match unit {
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(1.0),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(1.0 / 60.0),
        _ => None,
    }
}

const FINISH_WORDS: [&str; 9] = ["complete", "completed", "completes", "finish", "finished", "finishes", "beat", "beaten", "mastered"];
const NEGATED_FINISH_WORDS: [&str; 8] = ["unfinished", "incomplete", "incompleted", "uncompleted", "unbeaten", "unmastered", "unbeatable", "unfinishable"];
const NEGATORS: [&str; 15] = ["not", "never", "no", "didnt", "dont", "wasnt", "isnt", "hasnt", "havent", "hadnt", "cant", "couldnt", "wont", "without", "yet"];

/// A status cell as lower-case words: apostrophes vanish ("didn't" is "didnt"), everything else that is not a letter or digit separates.
fn status_words(cell: &str) -> Vec<String> {
    let plain: String = cell.chars().filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{02bc}')).collect();
    plain.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// Backloggd and HowLongToBeat style statuses, reduced to the ones Moth keeps. Finish words count
/// only as whole words and only when nothing negates them ("Unfinished", "Not completed" and
/// "Incomplete" are not finishes); "DNF" is a drop.
pub fn parse_status(cell: &str) -> Option<ImportStatus> {
    let words = status_words(cell);
    let has_word = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let contains = |needles: &[&str]| words.iter().any(|w| needles.iter().any(|n| w.contains(n)));
    let dropped = contains(&["drop", "abandon", "retire"]);
    let did_not_finish = has_word(&["dnf"]);
    let first_finish = words.iter().position(|w| FINISH_WORDS.contains(&w.as_str()));
    let negated = has_word(&NEGATED_FINISH_WORDS) || first_finish.is_some_and(|at| words[..at].iter().any(|w| NEGATORS.contains(&w.as_str())));
    if did_not_finish || (negated && dropped) {
        Some(ImportStatus::Dropped)
    } else if negated {
        None
    } else if first_finish.is_some() {
        Some(ImportStatus::Finished)
    } else if dropped {
        Some(ImportStatus::Dropped)
    } else if contains(&["wish"]) {
        Some(ImportStatus::Wishlist)
    } else {
        None
    }
}

/// How a spreadsheet's header and rows become import rows. The first row is the header; the
/// name column is required, hours and status are optional. A Moth Sessions CSV is refused: its
/// hours are single sittings, not a game's total. Report lines are the file's own line numbers.
pub fn read_import_table(text: &str) -> Result<ParsedImport, String> {
    read_import_table_in(Lang::English, text)
}

/// `read_import_table` with its report and errors worded in `lang`.
pub fn read_import_table_in(lang: Lang, text: &str) -> Result<ParsedImport, String> {
    read_import_table_with(lang, text, parse_status)
}

/// `read_import_table_in` with another program's status words.
pub fn read_import_table_with(lang: Lang, text: &str, status_of: fn(&str) -> Option<ImportStatus>) -> Result<ParsedImport, String> {
    let table = csv_text::parse_numbered(text).map_err(|e| e.message(lang))?;
    let Some(header) = table.rows.first() else { return Err(tr(lang, "The file is empty.")) };
    if is_sessions_header(header) {
        return Err(tr(lang, "This is a Moth Sessions file: its hours are single sittings, not a game's total, so it can't be imported as a library. Use a Full backup to bring sessions back, or a Library file for hours."));
    }
    let Some(name_at) = find_column(header, &NAME_COLUMNS) else {
        let seen: Vec<&str> = header.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).take(8).collect();
        return Err(tr_with(lang, "No Name, Title or Game column found. The first row has: {}.", &[&seen.join(", ")]));
    };
    let (hours_at, status_at) = (find_column(header, &HOURS_COLUMNS), find_column(header, &STATUS_COLUMNS));
    let style = number_style(table.delimiter, hours_at.into_iter().flat_map(|at| table.rows.iter().skip(1).filter_map(move |r| r.get(at).map(String::as_str))));
    let mut out = ParsedImport { hours_are_totals: is_legacy_library_header(header), ..ParsedImport::default() };
    for (cells, &line) in table.rows.iter().zip(&table.lines).skip(1) {
        let skipped_before = out.skipped.len();
        read_one_row(lang, &mut out, line, cells, (name_at, hours_at, status_at), style, status_of);
        if out.rows.len() > MAX_GAMES {
            out.rows.pop();
            out.skipped.truncate(skipped_before);
            out.notes.push(tr_with(lang, "Moth imported the first {} games; this file lists {}.", &[&MAX_GAMES.to_string(), &(table.rows.len() - 1).to_string()]));
            break;
        }
    }
    Ok(out)
}

fn header_keys(header: &[String]) -> Vec<String> {
    header.iter().map(|h| header_key(h)).collect()
}

fn is_sessions_header(header: &[String]) -> bool {
    let keys = header_keys(header);
    keys.iter().any(|k| k == "start") && keys.iter().any(|k| k == "date")
}

/// The Library CSV before it had a before-Moth column: its one `hours` column is the total.
fn is_legacy_library_header(header: &[String]) -> bool {
    header_keys(header) == ["name", "status", "hours", "store", "estimate hours"]
}

fn read_one_row(lang: Lang, out: &mut ParsedImport, line: usize, cells: &[String], (name_at, hours_at, status_at): (usize, Option<usize>, Option<usize>), style: NumberStyle, status_of: fn(&str) -> Option<ImportStatus>) {
    let cell = |at: Option<usize>| at.and_then(|i| cells.get(i)).map(|c| c.trim()).unwrap_or("");
    let name = csv_text::unguard(cell(Some(name_at))).to_string();
    if name_key(&name).is_empty() {
        out.skipped.push(SkippedRow { line: line as u32, name, reason: tr(lang, "No game name in this row.") });
        return;
    }
    if too_long(&name, MAX_NAME_CHARS) {
        out.skipped.push(SkippedRow { line: line as u32, name: name.chars().take(40).chain("…".chars()).collect(), reason: tr(lang, "A name far longer than any game's was skipped.") });
        return;
    }
    let hours = match parse_hours_in(cell(hours_at), style) {
        Ok(reading) => {
            if reading.ambiguous {
                let text = cell(hours_at);
                out.skipped.push(SkippedRow { line: line as u32, name: name.clone(), reason: tr_with(lang, "Hours \"{}\" could be {} or {}; read as {} because nothing else in the file says. Fix the file if that is wrong.", &[text, &text.replace(',', "."), &text.replace(',', ""), &text.replace(',', "")]) });
            }
            reading.hours
        }
        Err(BadHours) => {
            out.skipped.push(SkippedRow { line: line as u32, name: name.clone(), reason: tr_with(lang, "Hours \"{}\" not understood; the game was kept without hours.", &[cell(hours_at)]) });
            None
        }
    };
    out.rows.push(ImportRow { line, name, hours, status: status_of(cell(status_at)) });
}

/// A name compared loosely: letters and digits only, lower case.
pub fn name_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A game Moth already has.
#[derive(Debug, Clone)]
pub struct KnownGame {
    pub appid: String,
    pub name: String,
    /// A connected store reports lifetime hours for it.
    pub store_reports: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Existing { appid: String, store_reports: bool },
    New,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedRow {
    pub name: String,
    pub hours: Option<f64>,
    pub status: Option<ImportStatus>,
    pub target: Target,
}

/// A file row whose name fits more than one game you have, held back until you say which.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldRow {
    pub key: String,
    pub line: usize,
    pub row: PlannedRow,
    pub candidates: Vec<String>,
}

/// What a person chose for a held name that means "none of them".
pub const SKIP_ROW: &str = "skip";

#[derive(Debug, Default, PartialEq)]
pub struct ImportPlan {
    pub items: Vec<PlannedRow>,
    pub held: Vec<HeldRow>,
    /// Rows naming a game an earlier row already named; the larger hours are kept.
    pub duplicates: u32,
}

/// Which rows are new games and which are games you already have. A name seen twice in the file
/// counts once (a game listed per platform), keeping the larger hours.
pub fn plan_import(rows: &[ImportRow], known: &[KnownGame], settled: &HashMap<String, String>) -> ImportPlan {
    let mut by_key: HashMap<String, Vec<&KnownGame>> = HashMap::new();
    let mut sorted: Vec<&KnownGame> = known.iter().collect();
    sorted.sort_by(|a, b| b.store_reports.cmp(&a.store_reports).then_with(|| a.appid.cmp(&b.appid)));
    for g in sorted {
        let games = by_key.entry(name_key(&g.name)).or_default();
        if !games.iter().any(|x| x.appid == g.appid) {
            games.push(g);
        }
    }
    let mut plan = ImportPlan::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut held_at: HashMap<String, usize> = HashMap::new();
    let mut skipped: HashSet<String> = HashSet::new();
    for row in rows {
        let key = name_key(&row.name);
        if skipped.contains(&key) {
            plan.duplicates += 1;
            continue;
        }
        if let Some(&at) = index.get(&key) {
            plan.duplicates += 1;
            merge_duplicate(&mut plan.items[at], row);
            continue;
        }
        if let Some(&at) = held_at.get(&key) {
            plan.duplicates += 1;
            merge_duplicate(&mut plan.held[at].row, row);
            continue;
        }
        let games = by_key.get(&key).map(Vec::as_slice).unwrap_or_default();
        let planned = |target| PlannedRow { name: row.name.clone(), hours: row.hours, status: row.status, target };
        if games.len() > 1 {
            match settled.get(&key).map(String::as_str) {
                Some(SKIP_ROW) => {
                    skipped.insert(key);
                }
                Some(chosen) if games.iter().any(|g| g.appid == chosen) => {
                    let g = games.iter().find(|g| g.appid == chosen).expect("checked above");
                    index.insert(key, plan.items.len());
                    plan.items.push(planned(Target::Existing { appid: g.appid.clone(), store_reports: g.store_reports }));
                }
                _ => {
                    held_at.insert(key.clone(), plan.held.len());
                    plan.held.push(HeldRow { key, line: row.line, row: planned(Target::New), candidates: games.iter().map(|g| g.appid.clone()).collect() });
                }
            }
            continue;
        }
        let target = games.first().map_or(Target::New, |g| Target::Existing { appid: g.appid.clone(), store_reports: g.store_reports });
        index.insert(key, plan.items.len());
        plan.items.push(planned(target));
    }
    plan
}

fn merge_duplicate(item: &mut PlannedRow, row: &ImportRow) {
    item.hours = match (item.hours, row.hours) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    item.status = item.status.or(row.status);
}

/// A session as a Moth backup carries it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BackupSession {
    pub id: i64,
    pub appid: String,
    pub start: String,
    pub end: Option<String>,
    pub minutes: Option<f64>,
    pub source: Option<String>,
    pub flagged: bool,
    pub note: Option<String>,
    pub edited: bool,
    pub kind: String,
    pub device: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
}

impl Default for BackupSession {
    fn default() -> Self {
        BackupSession { id: 0, appid: String::new(), start: String::new(), end: None, minutes: None, source: None, flagged: false, note: None, edited: false, kind: "auto".to_string(), device: None, recovered: false }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct SessionPlan {
    /// Indexes into the incoming list.
    pub add: Vec<usize>,
    pub duplicates: u32,
    pub invalid: Vec<String>,
}

/// A backup's timestamps must be exact RFC 3339: the rest of Moth reads stored starts and ends as such.
fn is_timestamp(text: &str) -> bool {
    crate::dateutil::try_parse_dt(text).is_some()
}

/// A backup's minutes are kept only when they are a plausible length of play.
pub fn session_minutes_ok(minutes: Option<f64>) -> bool {
    minutes.is_none_or(|m| m.is_finite() && (0.0..=MAX_HOURS * 60.0).contains(&m))
}

/// Imported or backed-up hours: finite and within `0..=MAX_HOURS`.
pub fn hours_ok(hours: f64) -> bool {
    hours.is_finite() && (0.0..=MAX_HOURS).contains(&hours)
}

/// A backup session already in the database is the same game at the same start; it is a duplicate and is
/// left alone. The same start on a different game is a different session and is added.
pub fn plan_sessions(existing: &[(String, String)], incoming: &[BackupSession]) -> SessionPlan {
    plan_sessions_in(Lang::English, existing, incoming)
}

/// `plan_sessions` with the reasons for invalid sessions worded in `lang`.
pub fn plan_sessions_in(lang: Lang, existing: &[(String, String)], incoming: &[BackupSession]) -> SessionPlan {
    let mut taken: std::collections::HashSet<(&str, &str)> = existing.iter().map(|(start, appid)| (start.as_str(), appid.as_str())).collect();
    let mut plan = SessionPlan::default();
    for (i, s) in incoming.iter().enumerate() {
        if let Some(problem) = session_problem(lang, s) {
            plan.invalid.push(problem);
            continue;
        }
        if taken.insert((s.start.as_str(), s.appid.as_str())) {
            plan.add.push(i);
        } else {
            plan.duplicates += 1;
        }
    }
    plan
}

/// Backup sessions that are the same game at the same start as one already here but with a different length (more than a minute apart): `(index into incoming, id of the session here)`.
pub fn differing_duplicates(existing: &[(i64, String, String, Option<f64>)], incoming: &[BackupSession]) -> Vec<(usize, i64)> {
    let here: std::collections::HashMap<(&str, &str), (i64, Option<f64>)> = existing.iter().map(|(id, start, appid, minutes)| ((start.as_str(), appid.as_str()), (*id, *minutes))).collect();
    incoming
        .iter()
        .enumerate()
        .filter(|(_, s)| session_problem(Lang::English, s).is_none() && s.end.is_some())
        .filter_map(|(i, s)| {
            let (id, mine) = here.get(&(s.start.as_str(), s.appid.as_str()))?;
            let (a, b) = (mine.as_ref()?, s.minutes.as_ref()?);
            ((a - b).abs() > 1.0).then_some((i, *id))
        })
        .collect()
}

pub const MAX_APPID_CHARS: usize = 200;
pub const MAX_NAME_CHARS: usize = 200;
const MAX_NOTE_CHARS: usize = 2000;
const MAX_LABEL_CHARS: usize = 64;

pub fn too_long(text: &str, limit: usize) -> bool {
    text.chars().nth(limit).is_some()
}

/// Why a backup session cannot be imported, in the words the summary shows.
fn session_problem(lang: Lang, s: &BackupSession) -> Option<String> {
    if too_long(&s.appid, MAX_APPID_CHARS) || [Some(&s.kind), s.source.as_ref(), s.device.as_ref()].into_iter().flatten().any(|t| too_long(t, MAX_LABEL_CHARS)) || s.note.as_deref().is_some_and(|n| too_long(n, MAX_NOTE_CHARS)) {
        return Some(tr(lang, "A session with text far longer than Moth writes was skipped."));
    }
    let appid = if s.appid.is_empty() { "?" } else { &s.appid };
    let at = [appid, s.start.as_str()];
    if s.appid.is_empty() || !is_timestamp(&s.start) {
        return Some(tr_with(lang, "A session with a missing game or start was skipped ({} at \"{}\").", &at));
    }
    if s.end.as_deref().is_some_and(|e| !is_timestamp(e)) {
        return Some(tr_with(lang, "A session with an unreadable end was skipped ({} at \"{}\").", &at));
    }
    if crate::dateutil::try_parse_dt(&s.start).is_some_and(|t| t.year() < crate::dateutil::FIRST_YEAR) {
        return Some(tr_with(lang, "A session that starts before 1970 was skipped ({} at \"{}\").", &at));
    }
    if let (Some(start), Some(end)) = (crate::dateutil::try_parse_dt(&s.start), s.end.as_deref().and_then(crate::dateutil::try_parse_dt)) {
        if end < start {
            return Some(tr_with(lang, "A session that ends before it starts was skipped ({} at \"{}\").", &at));
        }
    }
    if !session_minutes_ok(s.minutes) {
        return Some(tr_with(lang, "A session with an impossible length was skipped ({} at \"{}\").", &at));
    }
    None
}

/// The phrase the person types before everything is erased.
pub const DELETE_PHRASE: &str = "DELETE";

pub fn delete_confirmed(typed: &str) -> bool {
    typed == DELETE_PHRASE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv_of(rows: usize) -> String {
        let mut text = String::from("Name,Hours\n");
        for i in 0..rows {
            text.push_str(&format!("Game {i},1\n"));
        }
        text
    }

    #[test]
    fn a_csv_of_exactly_the_cap_reads_every_row_with_no_note() {
        let parsed = read_import_table(&csv_of(MAX_GAMES)).unwrap();
        assert_eq!(parsed.rows.len(), MAX_GAMES);
        assert!(parsed.notes.is_empty() && parsed.skipped.is_empty());
    }

    #[test]
    fn a_csv_past_the_cap_stops_at_it_and_says_so() {
        let parsed = read_import_table(&csv_of(MAX_GAMES + 1)).unwrap();
        assert_eq!(parsed.rows.len(), MAX_GAMES);
        assert_eq!(parsed.rows.last().unwrap().name, format!("Game {}", MAX_GAMES - 1));
        assert_eq!(parsed.notes, [format!("Moth imported the first {MAX_GAMES} games; this file lists {}.", MAX_GAMES + 1)]);
        assert!(parsed.skipped.is_empty(), "rows after the cap are not read");
        let nameless_after = read_import_table(&format!("{},3\n", csv_of(MAX_GAMES))).unwrap();
        assert_eq!((nameless_after.rows.len(), nameless_after.notes.len(), nameless_after.skipped.len()), (MAX_GAMES, 0, 1), "a nameless row past the cap is no game");
    }

    #[test]
    fn a_backup_session_that_is_here_with_another_length_is_reported() {
        let mut same = session("5", "2026-08-02T20:00:00+02:00");
        same.end = Some("2026-08-02T21:00:00+02:00".into());
        same.minutes = Some(60.0);
        let mut longer = same.clone();
        longer.start = "2026-08-03T20:00:00+02:00".into();
        longer.end = Some("2026-08-03T21:30:00+02:00".into());
        longer.minutes = Some(90.0);
        let existing = vec![(1, same.start.clone(), "5".to_string(), Some(60.5)), (2, longer.start.clone(), "5".to_string(), Some(60.0)), (3, "2026-08-09T20:00:00+02:00".to_string(), "5".to_string(), None)];
        assert_eq!(differing_duplicates(&existing, &[same, longer, session("6", "2026-08-09T20:00:00+02:00")]), vec![(1, 2)]);
    }

    #[test]
    fn a_row_with_a_name_far_longer_than_a_game_is_skipped_with_a_note() {
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        let parsed = read_import_table(&format!("Name,Hours\nHades,10\n{long},5\n")).unwrap();
        assert_eq!(parsed.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Hades"]);
        assert_eq!(parsed.skipped.len(), 1);
        assert_eq!((parsed.skipped[0].line, parsed.skipped[0].reason.as_str()), (3, "A name far longer than any game's was skipped."));
    }

    #[test]
    fn a_session_starting_before_1970_is_skipped() {
        let early = BackupSession { appid: "730".into(), start: "0026-01-01T10:00:00+00:00".into(), ..BackupSession::default() };
        assert!(session_problem(Lang::English, &early).is_some_and(|p| p.contains("before 1970")));
    }

    #[test]
    fn a_session_with_oversized_text_is_skipped() {
        let ok = BackupSession { appid: "730".into(), start: "2026-01-01T10:00:00+00:00".into(), ..BackupSession::default() };
        assert!(session_problem(Lang::English, &ok).is_none());
        for bad in [BackupSession { note: Some("x".repeat(MAX_NOTE_CHARS + 1)), ..ok.clone() }, BackupSession { source: Some("x".repeat(MAX_LABEL_CHARS + 1)), ..ok.clone() }, BackupSession { appid: "9".repeat(MAX_APPID_CHARS + 1), ..ok.clone() }] {
            assert!(session_problem(Lang::English, &bad).is_some());
        }
        assert!(session_problem(Lang::English, &BackupSession { note: Some("x".repeat(MAX_NOTE_CHARS)), ..ok }).is_none());
    }

    #[test]
    fn the_store_total_wins_and_imported_hours_only_fill_unreported_games() {
        assert_eq!(played_hours(7200, 3.0, 50.0, 0.0), 120.0);
        assert_eq!(played_hours(0, 3.0, 50.0, 0.0), 53.0);
        assert_eq!(played_hours(0, 0.0, 12.26, 0.0), 12.3);
        assert_eq!(played_hours(0, 2.0, 0.0, 0.0), 2.0);
        assert_eq!(played_hours(0, 0.0, -4.0, 0.0), 0.0);
        assert_eq!(played_hours(6120, 3.0, 50.0, 0.5), 102.5, "phone play is added to a store total");
        assert_eq!(played_hours(0, 3.0, 50.0, 2.0), 53.0, "without a store total the sessions already hold the phone play");
        assert_eq!(played_hours(60, 0.0, 0.0, -1.0), 1.0);
    }

    #[test]
    fn a_games_copies_never_add_imported_hours_to_a_store_total() {
        assert_eq!(group_played_hours(&[(7200, 120.0, 0.0), (0, 50.0, 50.0)]), 120.0);
        assert_eq!(group_played_hours(&[(0, 10.0, 4.0), (0, 5.0, 5.0)]), 15.0);
        assert_eq!(group_played_hours(&[(600, 10.0, 0.0), (0, 3.0, 0.0)]), 13.0);
    }

    #[test]
    fn text_decodes_from_utf8_utf16_and_windows_1252() {
        assert_eq!(decode_text("\u{feff}Caf\u{e9}".as_bytes()), "Caf\u{e9}");
        assert_eq!(decode_text(&[0xff, 0xfe, b'H', 0, b'i', 0]), "Hi");
        assert_eq!(decode_text(&[0xfe, 0xff, 0, b'H', 0, b'i']), "Hi");
        assert_eq!(decode_text(&[b'C', b'a', b'f', 0xe9, 0x92]), "Caf\u{e9}\u{2019}");
    }

    #[test]
    fn hours_formats() {
        let ok = |s: &str| parse_hours(s).unwrap();
        assert_eq!(ok("12"), Some(12.0));
        assert_eq!(ok("12.5"), Some(12.5));
        assert_eq!(ok("12,5"), Some(12.5));
        assert_eq!(ok("1,234.5"), Some(1234.5));
        assert_eq!(ok("1,234"), Some(1234.0));
        assert_eq!(ok("0,5"), Some(0.5));
        assert_eq!(ok("12h 30m"), Some(12.5));
        assert_eq!(ok("45m"), Some(0.75));
        assert_eq!(ok("12 hours"), Some(12.0));
        assert_eq!(ok("12:30"), Some(12.5));
        assert_eq!(ok(""), None);
        assert_eq!(ok(" n/a "), None);
        for bad in ["abc", "-3", "1e99", "12x", "99999999", "12:75"] {
            assert!(parse_hours(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn statuses_reduce_to_the_ones_moth_keeps() {
        assert_eq!(parse_status("Completed"), Some(ImportStatus::Finished));
        assert_eq!(parse_status("Beaten"), Some(ImportStatus::Finished));
        assert_eq!(parse_status("Retired"), Some(ImportStatus::Dropped));
        assert_eq!(parse_status("Wishlist"), Some(ImportStatus::Wishlist));
        assert_eq!(parse_status("Playing"), None);
        assert_eq!(parse_status("Backlog"), None);
    }

    #[test]
    fn statuses_read_whole_words_and_negations_first() {
        use ImportStatus::{Dropped, Finished, Wishlist};
        let table: [(&str, Option<ImportStatus>); 36] = [
            ("Finished", Some(Finished)),
            ("FINISHED!", Some(Finished)),
            ("  completed  ", Some(Finished)),
            ("Complete", Some(Finished)),
            ("100% Completed", Some(Finished)),
            ("100%-completed", Some(Finished)),
            ("Beat", Some(Finished)),
            ("Mastered", Some(Finished)),
            ("Finished, not 100%", Some(Finished)),
            ("Completed (didn't like it)", Some(Finished)),
            ("Unfinished", None),
            ("UNFINISHED", None),
            ("Not completed", None),
            ("not finished", None),
            ("Incomplete", None),
            ("Uncompleted", None),
            ("Never finished", None),
            ("Didn't finish", None),
            ("didn\u{2019}t finish", None),
            ("Haven't beaten", None),
            ("Not yet beaten", None),
            ("Completionist run", None),
            ("Completionist", None),
            ("DNF", Some(Dropped)),
            ("dnf (unfinished)", Some(Dropped)),
            ("Dropped, unfinished", Some(Dropped)),
            ("Abandoned", Some(Dropped)),
            ("Retired", Some(Dropped)),
            ("Wish list", Some(Wishlist)),
            ("Wishlist", Some(Wishlist)),
            ("Playing", None),
            ("", None),
            ("   ", None),
            ("\u{00c9}t\u{00e9} fini\u{00ef}", None),
            ("\u{0417}\u{0430}\u{043a}\u{043e}\u{043d}\u{0447}\u{0435}\u{043d}\u{0430}", None),
            ("\u{1f3c6} Completed \u{1f3c6}", Some(Finished)),
        ];
        for (cell, want) in table {
            assert_eq!(parse_status(cell), want, "{cell:?}");
        }
    }

    #[test]
    fn a_backloggd_style_export_is_read_case_insensitively() {
        let csv = "\u{feff}TITLE,Platform,STATUS,Playtime\n\"Hades, II\",PC,Completed,\"12h 30m\"\nCeleste,Switch,Playing,\n,PC,,3\nCeleste,PC,,oops\n";
        let parsed = read_import_table(csv).unwrap();
        assert_eq!(parsed.rows.len(), 3);
        assert_eq!(parsed.rows[0], ImportRow { line: 2, name: "Hades, II".into(), hours: Some(12.5), status: Some(ImportStatus::Finished) });
        assert_eq!(parsed.rows[1].hours, None);
        assert_eq!(parsed.skipped.len(), 2);
        assert_eq!(parsed.skipped[0].line, 4);
        assert!(parsed.skipped[1].reason.contains("not understood"));
    }

    #[test]
    fn semicolon_files_and_alternative_headers() {
        let parsed = read_import_table("Game;Hours Played\nCeleste;3,5\n").unwrap();
        assert_eq!(parsed.rows[0].hours, Some(3.5));
    }

    #[test]
    fn a_file_without_a_name_column_says_what_it_found() {
        let e = read_import_table("Foo,Bar\n1,2\n").unwrap_err();
        assert!(e.contains("Name, Title or Game") && e.contains("Foo, Bar"), "{e}");
        assert!(read_import_table("").unwrap_err().contains("empty"));
        assert!(read_import_table("Name\n\"open\n").is_err());
    }

    fn known(appid: &str, name: &str, reports: bool) -> KnownGame {
        KnownGame { appid: appid.into(), name: name.into(), store_reports: reports }
    }

    #[test]
    fn rows_match_games_you_have_loosely() {
        let rows = vec![
            ImportRow { line: 2, name: "HADES".into(), hours: Some(5.0), status: None },
            ImportRow { line: 3, name: "New Game!".into(), hours: Some(2.0), status: None },
            ImportRow { line: 4, name: "new game".into(), hours: Some(9.0), status: Some(ImportStatus::Dropped) },
        ];
        let plan = plan_import(&rows, &[known("5", "Hades", true)], &HashMap::new());
        assert_eq!(plan.items[0].target, Target::Existing { appid: "5".into(), store_reports: true });
        assert_eq!(plan.items[1].target, Target::New);
        assert_eq!((plan.items[1].hours, plan.items[1].status, plan.duplicates), (Some(9.0), Some(ImportStatus::Dropped), 1));
        assert_eq!(plan.items.len(), 2);
        assert!(plan.held.is_empty());
    }

    #[test]
    fn a_name_that_fits_two_games_is_held_until_chosen_or_skipped() {
        let rows = vec![ImportRow { line: 2, name: "HADES".into(), hours: Some(5.0), status: None }, ImportRow { line: 3, name: "hades".into(), hours: Some(7.0), status: None }];
        let both = [known("gog:1", "Hades", false), known("5", "Hades", true)];
        let held = plan_import(&rows, &both, &HashMap::new());
        assert!(held.items.is_empty());
        assert_eq!((held.held.len(), held.duplicates, held.held[0].row.hours), (1, 1, Some(7.0)));
        assert_eq!(held.held[0].candidates, ["5", "gog:1"]);
        let chosen = plan_import(&rows, &both, &HashMap::from([(held.held[0].key.clone(), "gog:1".to_string())]));
        assert_eq!(chosen.items[0].target, Target::Existing { appid: "gog:1".into(), store_reports: false });
        assert!(chosen.held.is_empty());
        let skipped = plan_import(&rows, &both, &HashMap::from([(held.held[0].key.clone(), SKIP_ROW.to_string())]));
        assert!(skipped.items.is_empty() && skipped.held.is_empty());
        let stale = plan_import(&rows, &both, &HashMap::from([(held.held[0].key.clone(), "9".to_string())]));
        assert_eq!(stale.held.len(), 1, "an answer for a game that is gone asks again");
    }

    fn session(appid: &str, start: &str) -> BackupSession {
        BackupSession { appid: appid.into(), start: start.into(), minutes: Some(30.0), ..Default::default() }
    }

    #[test]
    fn sessions_merge_by_game_and_start_without_duplicating_or_overwriting() {
        let existing = vec![("2026-08-01T20:00:00+02:00".to_string(), "5".to_string())];
        let incoming = vec![
            session("5", "2026-08-01T20:00:00+02:00"),
            session("9", "2026-08-01T20:00:00+02:00"),
            session("5", "2026-08-02T20:00:00+02:00"),
            session("5", "2026-08-02T20:00:00+02:00"),
            session("", "2026-08-03T20:00:00+02:00"),
            session("5", "garbage"),
        ];
        let plan = plan_sessions(&existing, &incoming);
        assert_eq!(plan.add, vec![1, 2]);
        assert_eq!(plan.duplicates, 2);
        assert_eq!(plan.invalid.len(), 2);
    }

    #[test]
    fn sessions_with_unreadable_times_or_lengths_are_skipped_and_listed() {
        let mut bad_end = session("5", "2026-08-04T20:00:00+02:00");
        bad_end.end = Some("later".into());
        let mut good_end = session("5", "2026-08-05T20:00:00+02:00");
        good_end.end = Some("2026-08-05T21:00:00+02:00".into());
        let mut nan = session("5", "2026-08-06T20:00:00+02:00");
        nan.minutes = Some(f64::NAN);
        let mut huge = session("5", "2026-08-07T20:00:00+02:00");
        huge.minutes = Some(1e12);
        let incoming = vec![session("local:x", "2026-08-01 20:00"), session("local:x", "2026-08-01"), bad_end, good_end, nan, huge];
        let plan = plan_sessions(&[], &incoming);
        assert_eq!(plan.add, vec![3]);
        assert_eq!(plan.invalid.len(), 5, "{:?}", plan.invalid);
    }

    #[test]
    fn the_last_separator_is_the_decimal_mark_and_a_lone_grouped_one_follows_the_file() {
        use NumberStyle::{CommaDecimal, DotDecimal, Unknown};
        let table: [(&str, NumberStyle, f64, bool); 14] = [
            ("1.234,5", Unknown, 1234.5, false),
            ("1,234.5", Unknown, 1234.5, false),
            ("12.345,67", CommaDecimal, 12345.67, false),
            ("3,5", Unknown, 3.5, false),
            ("1,500", CommaDecimal, 1.5, false),
            ("1,500", DotDecimal, 1500.0, false),
            ("1,500", Unknown, 1500.0, true),
            ("1.500", CommaDecimal, 1500.0, false),
            ("1.500", DotDecimal, 1.5, false),
            ("1.500", Unknown, 1.5, false),
            ("0,500", Unknown, 0.5, false),
            ("999,999", Unknown, 1000.0, false),
            ("12", Unknown, 12.0, false),
            ("12.25", CommaDecimal, 12.25, false),
        ];
        for (cell, style, want, ambiguous) in table {
            let r = parse_hours_in(cell, style).unwrap();
            assert_eq!((r.hours, r.ambiguous), (Some(want), ambiguous), "{cell:?} in {style:?}");
        }
    }

    #[test]
    fn a_files_own_cells_and_delimiter_settle_the_number_style() {
        assert_eq!(number_style(';', ["1,500"]), NumberStyle::CommaDecimal);
        assert_eq!(number_style(',', ["1,500", "3,5"]), NumberStyle::CommaDecimal);
        assert_eq!(number_style(',', ["1,500", "12.5"]), NumberStyle::DotDecimal);
        assert_eq!(number_style(',', ["1,500", "1,234.5"]), NumberStyle::DotDecimal);
        assert_eq!(number_style(',', ["1.234,5"]), NumberStyle::CommaDecimal);
        assert_eq!(number_style(',', ["1,500", "30"]), NumberStyle::Unknown);
    }

    #[test]
    fn european_and_english_files_read_the_same_hours() {
        let eu = read_import_table("Game;Hours
Celeste;1,500
Hades;1.234,5
Tiny;0,25
").unwrap();
        let hours: Vec<_> = eu.rows.iter().map(|r| r.hours).collect();
        assert_eq!(hours, [Some(1.5), Some(1234.5), Some(0.25)]);
        assert!(eu.skipped.is_empty());
        let en = read_import_table("Game,Hours
Celeste,\"1,500\"
Hades,\"1,234.5\"
Tiny,0.25
").unwrap();
        assert_eq!(en.rows[0].hours, Some(1500.0));
        assert_eq!(en.rows[1].hours, Some(1234.5));
        let mixed = read_import_table("Game,Hours
Celeste,\"1,500\"
Hades,3\n").unwrap();
        assert_eq!(mixed.rows[0].hours, Some(1500.0));
        assert_eq!(mixed.skipped.len(), 1);
        assert!(mixed.skipped[0].reason.contains("could be 1.500 or 1500"), "{:?}", mixed.skipped);
        let styled = read_import_table("Game,Hours\nCeleste,\"1,500\"\nHades,\"3,5\"\n").unwrap();
        assert_eq!(styled.rows[0].hours, Some(1.5), "another cell shows a decimal comma, so 1,500 is one and a half");
        assert!(styled.skipped.is_empty());
    }

    #[test]
    fn report_lines_are_the_files_own_line_numbers() {
        let parsed = read_import_table("Game,Hours\n\nCeleste,oops\n\"Multi\nline\",2\n,5\n").unwrap();
        let lines: Vec<u32> = parsed.skipped.iter().map(|s| s.line).collect();
        assert_eq!(lines, [3, 6]);
        assert_eq!(parsed.rows[1].line, 4);
    }

    #[test]
    fn barely_and_hardly_finished_are_finished() {
        assert_eq!(parse_status("Barely finished"), Some(ImportStatus::Finished));
        assert_eq!(parse_status("Hardly completed"), Some(ImportStatus::Finished));
        assert_eq!(parse_status("Not yet beaten"), None);
    }

    #[test]
    fn a_sessions_csv_is_refused_with_a_clear_message() {
        let e = read_import_table("date,start,game,store,device,hours\n2026-08-03,21:14:05,Hades,Steam,PC,1.50\n").unwrap_err();
        assert!(e.contains("Sessions"), "{e}");
    }

    #[test]
    fn the_before_moth_column_is_the_one_imported_and_an_old_library_file_is_marked() {
        let parsed = read_import_table("name,status,hours,hours_recorded,hours_before_moth,store,estimate_hours\nCeleste,Playing,12.00,10.00,2.00,Steam,\n").unwrap();
        assert_eq!((parsed.rows[0].hours, parsed.hours_are_totals), (Some(2.0), false));
        let old = read_import_table("name,status,hours,store,estimate_hours\nCeleste,Playing,12.00,Steam,\n").unwrap();
        assert_eq!((old.rows[0].hours, old.hours_are_totals), (Some(12.0), true));
    }

    #[test]
    fn a_guarded_name_loses_its_apostrophe_on_import() {
        let parsed = read_import_table("name,hours\n'-Odd,1\n'Tis,2\n").unwrap();
        assert_eq!((parsed.rows[0].name.as_str(), parsed.rows[1].name.as_str()), ("-Odd", "'Tis"));
    }

    #[test]
    fn a_session_that_ends_before_it_starts_is_skipped_and_a_shared_start_on_two_games_is_two_sessions() {
        let mut backwards = session("5", "2026-08-01T20:00:00+02:00");
        backwards.end = Some("2026-08-01T19:00:00+02:00".into());
        let plan = plan_sessions(&[], &[backwards, session("5", "2026-08-02T20:00:00+02:00"), session("9", "2026-08-02T20:00:00+02:00"), session("5", "2026-08-02T20:00:00+02:00")]);
        assert_eq!((plan.add.clone(), plan.invalid.len(), plan.duplicates), (vec![1, 2], 1, 1));
    }

    #[test]
    fn only_the_exact_phrase_confirms() {
        assert!(delete_confirmed("DELETE"));
        for no in ["delete", "DELETE ", "", "Delete", "DELET"] {
            assert!(!delete_confirmed(no));
        }
    }

    #[test]
    fn a_german_reader_gets_the_import_report_and_errors_in_german() {
        let e = read_import_table_in(Lang::German, "Foo,Bar\n1,2\n").unwrap_err();
        assert!(e.contains("Foo, Bar") && !e.contains("column found"), "{e}");
        let parsed = read_import_table_in(Lang::German, "Game,Hours\nCeleste,oops\n").unwrap();
        assert!(parsed.skipped[0].reason.contains("oops") && !parsed.skipped[0].reason.contains("not understood"), "{}", parsed.skipped[0].reason);
        let plan = plan_sessions_in(Lang::German, &[], &[BackupSession { appid: "7".into(), start: "nope".into(), ..BackupSession::default() }]);
        assert!(!plan.invalid[0].contains("was skipped"), "{}", plan.invalid[0]);
    }
}
