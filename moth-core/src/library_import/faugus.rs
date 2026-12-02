//! Faugus Launcher (Linux): its `games.json`, a list of games with a `title`, the program's
//! `path` and the `playtime` Faugus counted, in seconds.

use serde_json::Value;

use super::{hours_from_seconds, is_launcher, json, name_of, MAX_GAMES};
use crate::data_io::{name_key, ImportRow, ParsedImport, SkippedRow};
use crate::i18n::{tr, tr_plural_with, Lang};

/// Faugus writes `playtime` as a whole number of seconds; older files may hold it as text.
fn seconds(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Rows from this file have no line of their own: `line` 0, and the report names the game.
pub fn parse(lang: Lang, text: &str) -> Result<ParsedImport, String> {
    let doc = json(text).ok_or_else(|| tr(lang, "That file is not valid JSON."))?;
    let games = doc.as_array().ok_or_else(|| tr(lang, "This does not look like Faugus Launcher's games.json: no list of games found."))?;
    if games.len() > MAX_GAMES {
        return Err(tr_plural_with(lang, games.len() as i64, "This file lists {} game, more than Moth reads in one import ({}).", "This file lists {} games, more than Moth reads in one import ({}).", &[&MAX_GAMES.to_string()]));
    }
    let mut out = ParsedImport::default();
    for game in games {
        let name = name_of(game, &["title", "name"]).unwrap_or_default();
        if name_key(&name).is_empty() {
            out.skipped.push(SkippedRow { line: 0, name, reason: tr(lang, "No game name") });
            continue;
        }
        let path = game.get("path").and_then(Value::as_str).unwrap_or("");
        let program = path.rsplit(['/', '\\']).next().unwrap_or("");
        if is_launcher(&name, program) {
            out.skipped.push(SkippedRow { line: 0, name, reason: tr(lang, "A launcher or installer, not a game.") });
            continue;
        }
        out.rows.push(ImportRow { line: 0, name, hours: seconds(game.get("playtime")).and_then(hours_from_seconds), status: None });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Lang = Lang::English;

    /// games.json as Faugus writes it (`game_to_save_dict`: the `GAME_FIELDS` of `utils.py`),
    /// with made-up games.
    const GAMES: &str = r#"[
      {"gameid": "hades", "title": "Hades", "path": "/home/mira/Games/Hades/x64/Hades.exe", "prefix": "/home/mira/Faugus/hades",
       "launch_arguments": "", "game_arguments": "", "mangohud": "", "gamemode": true, "sdl_enabled": "", "runner": "GE-Proton10-25",
       "addapp_enabled": "", "addapp": "", "addapp_bat": "", "addapp_delay": "", "addapp_first": "", "cover": "",
       "lossless_enabled": "", "lossless_multiplier": "", "lossless_flow": "", "lossless_performance": "", "lossless_hdr": "", "lossless_present": "",
       "playtime": 27000, "hidden": false, "no_sleep": false, "category": false, "icon": "", "steamgriddb_id": "", "pre_launch": "", "post_launch": "",
       "steam_user": "", "disable_umu": "", "runtime": "", "last_played": "2026-11-01T21:14:03.120511", "discord_rpc": ""},
      {"gameid": "battle-net", "title": "Battle.net", "path": "/home/mira/Faugus/battle-net/drive_c/Program Files (x86)/Battle.net/Battle.net.exe", "playtime": 120},
      {"gameid": "diablo-iv", "title": "Diablo IV", "path": "/home/mira/Faugus/battle-net/drive_c/Program Files (x86)/Diablo IV/Diablo IV Launcher.exe", "playtime": "3600", "hidden": true},
      {"gameid": "new", "title": "Hollow Knight", "path": "/home/mira/Games/HK/hollow_knight.exe", "playtime": 0},
      {"gameid": "nameless", "title": "", "path": "/x.exe"},
      "not a game"
    ]"#;

    #[test]
    fn reads_titles_and_seconds_and_leaves_launchers_out() {
        let p = parse(EN, GAMES).unwrap();
        let rows: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.hours)).collect();
        assert_eq!(rows, [("Hades", Some(7.5)), ("Diablo IV", Some(1.0)), ("Hollow Knight", None)]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [("Battle.net", "A launcher or installer, not a game."), ("", "No game name"), ("", "No game name")]);
    }

    #[test]
    fn a_name_with_no_letter_or_digit_is_skipped_and_other_scripts_import() {
        let p = parse(EN, r#"[{"title": "???", "playtime": 3600}, {"title": "-", "playtime": 7200}, {"title": "ゼルダの伝説", "playtime": 3600}, {"title": "Ведьмак"}, {"title": "Pokémon"}]"#).unwrap();
        let rows: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.hours)).collect();
        assert_eq!(rows, [("ゼルダの伝説", Some(1.0)), ("Ведьмак", None), ("Pokémon", None)]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [("???", "No game name"), ("-", "No game name")]);
    }

    #[test]
    fn refuses_what_is_not_a_games_list() {
        assert!(parse(EN, "{\"games\": []}").unwrap_err().contains("Faugus"));
        assert!(parse(EN, "nope").unwrap_err().contains("JSON"));
        assert!(parse(EN, "[]").unwrap().rows.is_empty());
    }
}
