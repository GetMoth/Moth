//! Infinite Backlog's collection CSV (`InfiniteBacklog_GameCollection_<date>.csv`): one row per
//! game and platform, with the play time in minutes.

use super::MAX_GAMES;
use crate::csv_text;
use crate::data_io::{find_column, name_key, parse_hours, parse_status, too_long, ImportRow, ImportStatus, ParsedImport, SkippedRow, MAX_NAME_CHARS};
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};

const NAME: [&str; 4] = ["game name", "name", "title", "game"];
const PLAYTIME: [&str; 3] = ["playtime", "play time", "playtime minutes"];
const COMPLETION: [&str; 3] = ["completion", "completion status", "status"];
const TIMES_COMPLETED: [&str; 1] = ["times completed"];
const OWNERSHIP: [&str; 2] = ["ownership", "state"];

/// Infinite Backlog's completion, reduced to the ones Moth keeps. Unfinished is what a game is
/// anyway; Continuous (a game with no end) is Moth's Endless.
pub fn completion_of(cell: &str) -> Option<ImportStatus> {
    match cell.trim().to_lowercase().as_str() {
        "completed" | "beaten" => Some(ImportStatus::Finished),
        "dropped" => Some(ImportStatus::Dropped),
        "continuous" => Some(ImportStatus::Endless),
        "unfinished" | "" => None,
        other => parse_status(other),
    }
}

/// Minutes when the cell is a plain number (Infinite Backlog's own form), otherwise a written
/// duration such as `12h 30m`.
fn hours_of(cell: &str) -> Result<Option<f64>, ()> {
    let text = cell.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        let minutes: f64 = text.parse().map_err(|_| ())?;
        let hours = minutes / 60.0;
        return if hours.is_finite() && hours <= 100_000.0 { Ok((hours > 0.0).then_some(crate::numeric::round(hours, 2))) } else { Err(()) };
    }
    parse_hours(text).map_err(|_| ())
}

/// The completion first; a game completed at least once counts as Finished, and one marked as
/// wished for (in Ownership or State) as Wishlist.
fn row_status(completion: &str, times_completed: &str, ownership: &str) -> Option<ImportStatus> {
    let times: u32 = times_completed.trim().parse().unwrap_or(0);
    let wished = ownership.to_lowercase().contains("wish");
    completion_of(completion).or((times > 0).then_some(ImportStatus::Finished)).or(wished.then_some(ImportStatus::Wishlist))
}

pub fn parse(lang: Lang, text: &str) -> Result<ParsedImport, String> {
    let table = csv_text::parse_numbered(text).map_err(|e| e.message(lang))?;
    let Some(header) = table.rows.first() else { return Err(tr(lang, "The file is empty.")) };
    let Some(name_at) = find_column(header, &NAME) else {
        return Err(tr(lang, "This does not look like an Infinite Backlog collection: no Game name column found."));
    };
    if table.rows.len() > MAX_GAMES + 1 {
        return Err(tr_plural_with(lang, (table.rows.len() - 1) as i64, "This file lists {} game, more than Moth reads in one import ({}).", "This file lists {} games, more than Moth reads in one import ({}).", &[&MAX_GAMES.to_string()]));
    }
    let columns = |aliases: &[&str]| aliases.iter().filter_map(|a| find_column(header, &[a])).collect::<Vec<_>>();
    let (playtime_at, completion, times, ownership) = (find_column(header, &PLAYTIME), columns(&COMPLETION), columns(&TIMES_COMPLETED), columns(&OWNERSHIP));
    let mut out = ParsedImport::default();
    for (cells, &line) in table.rows.iter().zip(&table.lines).skip(1) {
        let at = |i: Option<usize>| i.and_then(|i| cells.get(i)).map_or("", |c| c.trim());
        let name = csv_text::unguard(at(Some(name_at))).to_string();
        if name_key(&name).is_empty() {
            out.skipped.push(SkippedRow { line: line as u32, name, reason: tr(lang, "No game name in this row.") });
            continue;
        }
        if too_long(&name, MAX_NAME_CHARS) {
            out.skipped.push(SkippedRow { line: line as u32, name: name.chars().take(40).chain("…".chars()).collect(), reason: tr(lang, "A name far longer than any game's was skipped.") });
            continue;
        }
        let hours = hours_of(at(playtime_at)).unwrap_or_else(|()| {
            out.skipped.push(SkippedRow { line: line as u32, name: name.clone(), reason: tr_with(lang, "Play time \"{}\" not understood; the game was kept without hours.", &[at(playtime_at)]) });
            None
        });
        let first = |cols: &[usize]| cols.iter().map(|&c| at(Some(c))).find(|v| !v.is_empty()).unwrap_or("");
        out.rows.push(ImportRow { line, name, hours, status: row_status(first(&completion), first(&times), first(&ownership)) });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Lang = Lang::English;

    /// The columns of a real export, as a migration script that reads one names them
    /// (DanteCampos/Backloggd-Import, `importing.ipynb`); the rows are made up.
    const EXPORT: &str = "\
Game name,IGDB ID,IGDB Edition ID,Platform,Type,Ownership,State,Format,Digital service,Playtime,Completion,Times completed,Completion date type,Rating (Score),Last updated,Tags,Game Edition name
Hades,113112,,Windows PC,Main game,Owned,Active,Digital,Steam,2730,Completed,1,Exact,9,2025-11-02T18:10:00Z,,
Hades,113112,,Nintendo Switch,Main game,Owned,Active,Digital,Nintendo eShop,600,Completed,1,Exact,9,2025-11-02T18:10:00Z,,
Celeste,26226,,Windows PC,Main game,Owned,Active,Digital,itch.io,95,Dropped,0,,,2025-03-01T10:00:00Z,,
Destiny 2,25657,,Windows PC,Main game,Owned,Active,Digital,Steam,12000,Continuous,0,,,2025-04-01T10:00:00Z,,
Tunic,23733,,Windows PC,Main game,Owned,Active,Digital,Steam,,Unfinished,0,,,2025-05-01T10:00:00Z,,
Outer Wilds,11737,,Windows PC,Main game,Owned,Active,Digital,Steam,900,,2,,,2025-06-01T10:00:00Z,,
Hollow Knight: Silksong,115289,,Windows PC,Main game,Wishlisted,,,,,,0,,,2025-07-01T10:00:00Z,,
,1,,Windows PC,Main game,Owned,,,,,,,,,,,
Pentiment,190379,,Xbox Series X|S,Main game,Owned,Active,Digital,Game Pass,lots,Beaten,1,,,2025-08-01T10:00:00Z,,
";

    #[test]
    fn reads_names_minutes_and_completion_from_a_collection_export() {
        let p = parse(EN, EXPORT).unwrap();
        let got: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.hours, r.status)).collect();
        assert_eq!(
            got,
            [
                ("Hades", Some(45.5), Some(ImportStatus::Finished)),
                ("Hades", Some(10.0), Some(ImportStatus::Finished)),
                ("Celeste", Some(1.58), Some(ImportStatus::Dropped)),
                ("Destiny 2", Some(200.0), Some(ImportStatus::Endless)),
                ("Tunic", None, None),
                ("Outer Wilds", Some(15.0), Some(ImportStatus::Finished)),
                ("Hollow Knight: Silksong", None, Some(ImportStatus::Wishlist)),
                ("Pentiment", None, Some(ImportStatus::Finished)),
            ]
        );
        let reasons: Vec<_> = p.skipped.iter().map(|s| (s.line, s.reason.as_str())).collect();
        assert_eq!(reasons, [(9, "No game name in this row."), (10, "Play time \"lots\" not understood; the game was kept without hours.")]);
    }

    #[test]
    fn a_written_duration_is_read_as_such_and_a_bom_or_semicolons_are_fine() {
        let p = parse(EN, "\u{feff}Game name;Playtime;Completion\nA;12h 30m;Beaten\nB;1:30;\n").unwrap();
        assert_eq!((p.rows[0].hours, p.rows[0].status, p.rows[1].hours), (Some(12.5), Some(ImportStatus::Finished), Some(1.5)));
    }

    #[test]
    fn refuses_a_file_with_no_name_column_or_nothing_in_it() {
        assert!(parse(EN, "IGDB ID,Platform\n1,PC\n").unwrap_err().contains("Infinite Backlog"));
        assert!(parse(EN, "").unwrap_err().contains("empty"));
        assert_eq!(completion_of("Mastered"), Some(ImportStatus::Finished));
    }
}
