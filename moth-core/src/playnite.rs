//! Reads a Playnite library export (JSON) into import rows. Pure: text in, rows out.

use crate::data_io::{name_key, CoverHint, ImportRow, ImportStatus, ParsedImport, SkippedRow, MAX_NAME_CHARS};
use crate::json_read::clean_text;
use serde_json::Value;

/// Games read from one file; a library past this is refused rather than half imported.
pub const MAX_GAMES: usize = 50_000;

/// Playnite's completion statuses, reduced to the ones Moth keeps. Played, Plan to Play and
/// Not Played are what a game is anyway.
pub fn status_of(name: &str) -> Option<ImportStatus> {
    match name.trim().to_lowercase().as_str() {
        "completed" | "beaten" => Some(ImportStatus::Finished),
        "abandoned" => Some(ImportStatus::Dropped),
        "on hold" => Some(ImportStatus::Aside),
        _ => None,
    }
}

fn games_of(doc: &Value) -> Option<&Vec<Value>> {
    match doc {
        Value::Array(list) => Some(list),
        Value::Object(map) => ["Games", "games", "Items", "items"].iter().find_map(|k| map.get(*k)?.as_array()),
        _ => None,
    }
}

fn field<'a>(game: &'a Value, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|n| game.get(*n))
}

fn status_text(game: &Value) -> Option<String> {
    let v = field(game, &["CompletionStatus", "completionStatus", "completion_status"])?;
    match v {
        Value::String(_) => clean_text(Some(v), 60),
        Value::Object(o) => clean_text(o.get("Name").or_else(|| o.get("name")), 60),
        _ => None,
    }
}

/// Playnite stores play time as whole seconds.
fn hours_of(game: &Value) -> Option<f64> {
    let secs = field(game, &["Playtime", "playtime", "PlayTime"])?.as_f64()?;
    let hours = secs / 3600.0;
    (hours.is_finite() && hours > 0.0 && hours <= 100_000.0).then_some(hours)
}

/// A cover path from the file, kept only when it is relative and stays inside its folder: no drive,
/// no leading slash, no `..`, no web address.
pub fn safe_cover_path(raw: &str) -> Option<String> {
    let path = raw.trim().replace('\\', "/");
    let ok = !path.is_empty()
        && path.chars().count() <= 260
        && !path.contains("://")
        && !path.contains(':')
        && !path.contains('\0')
        && !path.starts_with('/')
        && path.split('/').all(|part| part != ".." && part != ".");
    ok.then_some(path)
}

fn cover_of(game: &Value) -> Option<String> {
    match field(game, &["CoverImage", "coverImage", "cover_image"])? {
        Value::String(s) => safe_cover_path(s),
        _ => None,
    }
}

pub fn parse(text: &str) -> Result<ParsedImport, String> {
    parse_in(crate::i18n::Lang::English, text)
}

/// `parse` with its report and errors worded in `lang`.
pub fn parse_in(lang: crate::i18n::Lang, text: &str) -> Result<ParsedImport, String> {
    use crate::i18n::{tr, tr_with};
    let doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| tr(lang, "That file is not valid JSON."))?;
    let games = games_of(&doc).ok_or_else(|| tr(lang, "This does not look like a Playnite library export: no list of games found."))?;
    if games.len() > MAX_GAMES {
        return Err(tr_with(lang, "This export lists {} games, more than Moth reads in one import ({}).", &[&games.len().to_string(), &MAX_GAMES.to_string()]));
    }
    let mut out = ParsedImport::default();
    for (i, game) in games.iter().enumerate() {
        let line = i + 1;
        if game.get("Hidden").and_then(Value::as_bool) == Some(true) && field(game, &["Name", "name"]).is_none() {
            continue;
        }
        let name = clean_text(field(game, &["Name", "name"]), MAX_NAME_CHARS).unwrap_or_default();
        if name_key(&name).is_empty() {
            out.skipped.push(SkippedRow { line: line as u32, name, reason: tr(lang, "No game name") });
            continue;
        }
        let status = status_text(game).and_then(|s| status_of(&s));
        if let Some(path) = cover_of(game) {
            out.covers.push(CoverHint { name: name.clone(), path });
        }
        out.rows.push(ImportRow { line, name, hours: hours_of(game), status });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_hours_and_mapped_statuses() {
        let text = r#"[
          {"Name":"Hades","Playtime":7200,"CompletionStatus":{"Name":"Completed"}},
          {"Name":"Celeste","Playtime":0,"CompletionStatus":"Abandoned"},
          {"Name":"Tunic","Playtime":3600,"CompletionStatus":"On Hold"},
          {"Name":"Pentiment","CompletionStatus":"Plan to Play"},
          {"Playtime":5}
        ]"#;
        let p = parse(text).unwrap();
        assert_eq!(p.rows.len(), 4);
        assert_eq!((p.rows[0].hours, p.rows[0].status), (Some(2.0), Some(ImportStatus::Finished)));
        assert_eq!((p.rows[1].hours, p.rows[1].status), (None, Some(ImportStatus::Dropped)));
        assert_eq!(p.rows[2].status, Some(ImportStatus::Aside));
        assert_eq!(p.rows[3].status, None);
        assert_eq!(p.skipped.len(), 1);
    }

    #[test]
    fn reads_a_relative_cover_path_and_refuses_ones_that_leave_the_folder() {
        let text = r#"[
          {"Name":"A","CoverImage":"abc\\cover.jpg"},
          {"Name":"B","CoverImage":"../secret.png"},
          {"Name":"C","CoverImage":"/etc/passwd"},
          {"Name":"D","CoverImage":"C:\\x.png"},
          {"Name":"E","CoverImage":"https://example.com/x.png"},
          {"Name":"F","CoverImage":"a/./b.png"},
          {"Name":"G"}
        ]"#;
        let p = parse(text).unwrap();
        assert_eq!(p.covers, vec![CoverHint { name: "A".into(), path: "abc/cover.jpg".into() }]);
        assert_eq!(p.rows.len(), 7);
    }

    #[test]
    fn accepts_a_games_wrapper_and_a_bom() {
        let p = parse("\u{feff}{\"Games\":[{\"Name\":\"A\"}]}").unwrap();
        assert_eq!(p.rows.len(), 1);
    }

    #[test]
    fn refuses_other_shapes_and_oversized_libraries() {
        assert!(parse("{}").is_err());
        assert!(parse("nope").is_err());
        let big = format!("[{}]", vec!["{\"Name\":\"x\"}"; MAX_GAMES + 1].join(","));
        assert!(parse(&big).is_err());
    }

    #[test]
    fn reads_the_playnite_json_extension_shape() {
        let text = r#"[{"Name":"Hades","Platform":"PC (Windows)","Playtime":5400,"LastPlayed":"2025-01-02T10:00:00","Genres":["Action"],"Sources":"Steam"}]"#;
        let p = parse(text).unwrap();
        assert_eq!((p.rows[0].name.as_str(), p.rows[0].hours, p.rows[0].status), ("Hades", Some(1.5), None));
    }

    #[test]
    fn a_name_with_no_letter_or_digit_is_skipped_and_other_scripts_import() {
        let p = parse(r#"[{"Name":"???","Playtime":3600,"CoverImage":"a.jpg"},{"Name":"-"},{"Name":"ドラゴンクエスト"},{"Name":"Ведьмак"},{"Name":"Pokémon"}]"#).unwrap();
        let names: Vec<_> = p.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["ドラゴンクエスト", "Ведьмак", "Pokémon"]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.line, s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [(1, "???", "No game name"), (2, "-", "No game name")]);
        assert!(p.covers.is_empty(), "a skipped row gives no cover");
    }

    #[test]
    fn silly_play_time_is_ignored() {
        let p = parse(r#"[{"Name":"A","Playtime":-5},{"Name":"B","Playtime":1e12}]"#).unwrap();
        assert!(p.rows.iter().all(|r| r.hours.is_none()));
    }
}
