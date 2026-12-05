//! A RAWG library: the JSON of a `users/<name>/games` page, or a CSV with RAWG's status words.
//! RAWG keeps no play time of yours (its `playtime` is the average across players), so a RAWG
//! import brings names and statuses only.

use serde_json::Value;

use super::{json, name_of, MAX_GAMES};
use crate::data_io::{name_key, parse_status, read_import_table_with, ImportRow, ImportStatus, ParsedImport, SkippedRow};
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};

/// RAWG's statuses (and the labels its site shows for them), reduced to the ones Moth keeps.
/// Owned, Playing and Yet ("Not played") are what a game is anyway; Toplay is RAWG's Wishlist.
pub fn status_of(word: &str) -> Option<ImportStatus> {
    match word.trim().to_lowercase().as_str() {
        "beaten" | "completed" => Some(ImportStatus::Finished),
        "dropped" => Some(ImportStatus::Dropped),
        "toplay" | "to play" | "wishlist" => Some(ImportStatus::Wishlist),
        "owned" | "playing" | "currently playing" | "yet" | "not played" | "uncategorized" | "played" => None,
        other => parse_status(other),
    }
}

fn is_status_word(word: &str) -> bool {
    matches!(word.trim().to_lowercase().as_str(), "beaten" | "dropped" | "toplay" | "owned" | "playing" | "yet")
}

fn status_text(game: &Value) -> Option<&str> {
    game.get("user_game").and_then(|u| u.get("status")).or_else(|| game.get("status")).and_then(Value::as_str)
}

/// The one status a page was asked for (`statuses=beaten` in its `next` or `previous` link), or
/// else the file's name when it is a status word (`beaten.json`): the status of every game on the
/// page that carries none of its own.
fn page_status(pages: &[&Value], file_name: &str) -> Option<ImportStatus> {
    let links = pages.iter().flat_map(|p| ["next", "previous"].map(|k| p.get(k).and_then(Value::as_str))).flatten();
    let asked = links.filter_map(|link| link.split(['?', '&']).find_map(|p| p.strip_prefix("statuses=")).map(str::to_string)).find(|w| !w.contains(',') && !w.contains("%2C"));
    let stem = file_name.rsplit(['/', '\\']).next().unwrap_or("").split('.').next().unwrap_or("").to_string();
    asked.into_iter().chain([stem]).find(|w| is_status_word(w)).and_then(|w| status_of(&w))
}

/// The games in a saved page (`{count, next, results}`), a list of pages, or a plain list of games.
fn pages_of(doc: &Value) -> Option<Vec<&Value>> {
    match doc {
        Value::Object(map) => map.get("results")?.is_array().then(|| vec![doc]),
        Value::Array(items) if !items.is_empty() && items.iter().all(|i| i.get("results").is_some_and(Value::is_array)) => Some(items.iter().collect()),
        Value::Array(_) => Some(vec![doc]),
        _ => None,
    }
}

fn games_in(page: &Value) -> &[Value] {
    page.get("results").and_then(Value::as_array).or_else(|| page.as_array()).map_or(&[], Vec::as_slice)
}

/// A page whose `next` link is set means the rest of the library is on later pages.
fn more_pages_note(lang: Lang, pages: &[&Value], read: usize) -> Option<String> {
    let last = pages.last()?;
    let next = last.get("next").and_then(Value::as_str).filter(|n| !n.trim().is_empty())?;
    let total = last.get("count").and_then(Value::as_u64).map_or_else(|| "?".to_string(), |c| c.to_string());
    let page = next.split(['?', '&']).find_map(|p| p.strip_prefix("page=")).unwrap_or("2");
    Some(tr_with(lang, "This file holds {} of the {} games in that RAWG list. Save the next page (page={} in the address) and import it too.", &[&read.to_string(), &total, page]))
}

fn parse_json(lang: Lang, file_name: &str, doc: &Value) -> Result<ParsedImport, String> {
    let pages = pages_of(doc).ok_or_else(|| tr(lang, "This does not look like a RAWG library: no list of games found."))?;
    let count: usize = pages.iter().map(|p| games_in(p).len()).sum();
    if count > MAX_GAMES {
        return Err(tr_plural_with(lang, count as i64, "This file lists {} game, more than Moth reads in one import ({}).", "This file lists {} games, more than Moth reads in one import ({}).", &[&MAX_GAMES.to_string()]));
    }
    let fallback = page_status(&pages, file_name);
    let mut out = ParsedImport::default();
    for (i, game) in pages.iter().flat_map(|p| games_in(p)).enumerate() {
        let line = i + 1;
        let name = name_of(game, &["name", "title"]).unwrap_or_default();
        if name_key(&name).is_empty() {
            out.skipped.push(SkippedRow { line: line as u32, name, reason: tr(lang, "No game name") });
            continue;
        }
        out.rows.push(ImportRow { line, name, hours: None, status: status_text(game).map_or(fallback, status_of) });
    }
    out.notes.extend(more_pages_note(lang, &pages, count));
    Ok(out)
}

/// A RAWG file: JSON when it starts like JSON, otherwise a spreadsheet with a Name or Title column.
/// `file_name` is the picked file's name, read for a status when the games carry none.
pub fn parse(lang: Lang, file_name: &str, text: &str) -> Result<ParsedImport, String> {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let doc = json(trimmed).ok_or_else(|| tr(lang, "That file is not valid JSON."))?;
        return parse_json(lang, file_name, &doc);
    }
    let mut parsed = read_import_table_with(lang, text, status_of)?;
    for row in &mut parsed.rows {
        row.hours = None;
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Lang = Lang::English;

    fn read(text: &str) -> ParsedImport {
        parse(EN, "", text).unwrap()
    }

    /// The shape of `https://rawg.io/api/users/<name>/games` (fields cut to the ones that matter,
    /// plus `playtime` and `added_by_status`, which are everyone's, not yours).
    const PAGE: &str = r#"{
      "count": 7, "next": null, "previous": null,
      "results": [
        {"id": 3328, "slug": "the-witcher-3-wild-hunt", "name": "The Witcher 3: Wild Hunt", "released": "2015-05-18", "playtime": 46,
         "added_by_status": {"yet": 1, "owned": 2, "beaten": 3, "toplay": 4, "dropped": 5, "playing": 6},
         "user_game": {"status": "beaten", "added": "2020-01-02T10:00:00Z"}},
        {"id": 4200, "slug": "portal-2", "name": "Portal 2", "playtime": 11, "user_game": {"status": "dropped"}},
        {"id": 58175, "slug": "god-of-war-2", "name": "God of War", "user_game": {"status": "toplay"}},
        {"id": 1, "name": "Owned Only", "user_game": {"status": "owned"}},
        {"id": 2, "name": "Not Yet", "user_game": {"status": "yet"}},
        {"id": 3, "name": "In Progress", "user_game": {"status": "playing"}},
        {"id": 4, "slug": "nameless"}
      ]
    }"#;

    #[test]
    fn reads_a_saved_user_games_page_with_statuses_and_no_hours() {
        let p = read(PAGE);
        let got: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.status)).collect();
        assert_eq!(
            got,
            [
                ("The Witcher 3: Wild Hunt", Some(ImportStatus::Finished)),
                ("Portal 2", Some(ImportStatus::Dropped)),
                ("God of War", Some(ImportStatus::Wishlist)),
                ("Owned Only", None),
                ("Not Yet", None),
                ("In Progress", None),
            ]
        );
        assert!(p.rows.iter().all(|r| r.hours.is_none()), "RAWG's playtime is an average across players");
        assert_eq!((p.skipped.len(), p.skipped[0].line), (1, 7));
        assert!(p.notes.is_empty());
    }

    #[test]
    fn a_page_with_more_after_it_says_which_page_to_save_next() {
        let p = read(r#"{"count": 85, "next": "https://rawg.io/api/users/mira/games?page=2&page_size=40", "results": [{"name": "A"}]}"#);
        assert_eq!(p.notes, ["This file holds 1 of the 85 games in that RAWG list. Save the next page (page=2 in the address) and import it too."]);
    }

    #[test]
    fn a_page_without_statuses_takes_the_one_it_was_asked_for_or_the_file_name() {
        let asked = read(r#"{"count": 50, "next": "https://rawg.io/api/users/mira/games?page=2&statuses=beaten", "results": [{"name": "A", "user_game": null}, {"name": "B", "user_game": {"status": "dropped"}}]}"#);
        assert_eq!((asked.rows[0].status, asked.rows[1].status), (Some(ImportStatus::Finished), Some(ImportStatus::Dropped)));
        let page = r#"{"count": 1, "next": null, "results": [{"name": "C"}]}"#;
        assert_eq!(parse(EN, "/home/mira/Downloads/toplay.json", page).unwrap().rows[0].status, Some(ImportStatus::Wishlist));
        assert_eq!(parse(EN, r"C:\Users\mira\Dropped.json", page).unwrap().rows[0].status, Some(ImportStatus::Dropped));
        assert_eq!(parse(EN, "games.json", page).unwrap().rows[0].status, None);
        assert_eq!(read(r#"{"next": "x?statuses=beaten,dropped&page=2", "results": [{"name": "D"}]}"#).rows[0].status, None);
    }

    #[test]
    fn reads_a_list_of_pages_and_a_bare_list_and_a_top_level_status() {
        let p = read(r#"[{"results": [{"name": "A", "user_game": {"status": "beaten"}}], "next": "x?page=2"}, {"results": [{"name": "B"}], "next": null}]"#);
        assert_eq!((p.rows.len(), p.notes.len()), (2, 0));
        assert_eq!(read("\u{feff}[{\"name\": \"C\", \"status\": \"toplay\"}]").rows[0].status, Some(ImportStatus::Wishlist));
    }

    #[test]
    fn a_csv_uses_rawg_words_and_never_its_playtime() {
        let p = read("Title,Status,Playtime\nHades,beaten,40\nCeleste,toplay,8\nTunic,yet,\nInscryption,Completed,3\n");
        let got: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.status, r.hours)).collect();
        assert_eq!(got, [("Hades", Some(ImportStatus::Finished), None), ("Celeste", Some(ImportStatus::Wishlist), None), ("Tunic", None, None), ("Inscryption", Some(ImportStatus::Finished), None)]);
    }

    #[test]
    fn a_name_with_no_letter_or_digit_is_skipped_and_other_scripts_import() {
        let p = read(r#"{"count": 5, "next": null, "results": [{"name": "???", "user_game": {"status": "beaten"}}, {"name": "…"}, {"name": "ファイナルファンタジー"}, {"name": "Ведьмак"}, {"name": "Pokémon"}]}"#);
        let names: Vec<_> = p.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["ファイナルファンタジー", "Ведьмак", "Pokémon"]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.line, s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [(1, "???", "No game name"), (2, "…", "No game name")]);
    }

    #[test]
    fn refuses_what_is_not_a_rawg_library() {
        assert!(parse(EN, "", "{\"detail\": \"Not found.\"}").unwrap_err().contains("RAWG"));
        assert!(parse(EN, "", "{nope").unwrap_err().contains("not valid JSON"));
        assert!(parse(EN, "", "Foo,Bar\n1,2\n").is_err());
        let big = format!("{{\"results\": [{}]}}", vec!["{\"name\":\"x\"}"; MAX_GAMES + 1].join(","));
        assert!(parse(EN, "", &big).is_err());
    }
}
