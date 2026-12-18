//! A launcher rescan (Heroic, Lutris) that would change the program or folder Moth has for a game. The launcher's own value is followed while Moth only ever wrote it from the launcher; a different one is the person's, so Moth keeps it and asks once per game or for every game whether to follow the launcher.

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words::{self, Decided};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::repo;

pub const FOLLOW: &str = "follow";
pub const KEEP: &str = "keep";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Exe,
    Dir,
}

impl Place {
    fn id(self) -> &'static str {
        match self {
            Place::Exe => "exe",
            Place::Dir => "dir",
        }
    }

    fn from_id(id: &str) -> Option<Place> {
        match id {
            "exe" => Some(Place::Exe),
            "dir" => Some(Place::Dir),
            _ => None,
        }
    }

}

fn current(conn: &Connection, appid: &str, place: Place) -> Result<Option<String>> {
    let sql = match place {
        Place::Exe => "SELECT path FROM exe_paths WHERE appid = ?1",
        Place::Dir => "SELECT directory FROM game_dirs WHERE appid = ?1",
    };
    Ok(conn.query_row(sql, [appid], |r| r.get(0)).optional()?)
}

fn write(conn: &Connection, appid: &str, place: Place, path: &str) -> Result<()> {
    match place {
        Place::Exe => repo::set_exe_path(conn, appid, path)?,
        Place::Dir => repo::set_game_dir(conn, appid, path)?,
    }
    conn.execute("INSERT INTO launcher_wrote (appid, place, path) VALUES (?1, ?2, ?3) ON CONFLICT(appid, place) DO UPDATE SET path = excluded.path", params![appid, place.id(), path])?;
    Ok(())
}

fn id(appid: &str, place: Place, mine: &str, path: &str) -> String {
    format!("{}:{appid}:{}:{mine}:{path}", ChoiceKind::LauncherOverwrite.key(), place.id())
}

fn name(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

fn ask(conn: &Connection, appid: &str, place: Place, mine: &str, path: &str) -> Result<String> {
    let id = id(appid, place, mine, path);
    let question = choice_words::launcher(repo::language(conn), &id, appid, &name(conn, appid), place == Place::Exe, path, mine);
    choice_questions::raise(conn, &question, &json!({"appid": appid, "place": place.id(), "path": path, "mine": mine}), Utc::now())?;
    Ok(id)
}

/// The stored question worded again in `lang`.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let (appid, place) = (context["appid"].as_str()?, Place::from_id(context["place"].as_str()?)?);
    Some(choice_words::launcher(lang, id, appid, &name(conn, appid), place == Place::Exe, context["path"].as_str()?, context["mine"].as_str()?))
}

/// Applies what a launcher reports for one place of one game, answering the question id raised (if any) so the pass can withdraw the rest.
pub fn sync(conn: &Connection, appid: &str, place: Place, path: &str, asked: &mut Vec<String>) -> Result<()> {
    let existing = current(conn, appid, place)?;
    let Some(mine) = existing.filter(|e| e != path) else {
        if current(conn, appid, place)?.is_none() {
            write(conn, appid, place, path)?;
        }
        return Ok(());
    };
    let wrote: Option<String> = conn.query_row("SELECT path FROM launcher_wrote WHERE appid = ?1 AND place = ?2", params![appid, place.id()], |r| r.get(0)).optional()?;
    if wrote.as_deref() == Some(mine.as_str()) {
        return write(conn, appid, place, path);
    }
    let kept: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM launcher_kept WHERE appid = ?1 AND place = ?2 AND path = ?3)", params![appid, place.id(), path], |r| r.get(0))?;
    if kept {
        return Ok(());
    }
    match crate::choice::rules::resolve(conn, ChoiceKind::LauncherOverwrite, &[game_scope(appid)])?.map(|r| r.choice).as_deref() {
        Some(FOLLOW) => {
            write(conn, appid, place, path)?;
            choice_questions::journal(conn, ChoiceKind::LauncherOverwrite, &Decided::LauncherFollowed { name: name(conn, appid), exe: place == Place::Exe }.stored(), None, Utc::now())
        }
        Some(KEEP) => Ok(()),
        _ => {
            asked.push(ask(conn, appid, place, &mine, path)?);
            Ok(())
        }
    }
}

pub fn settle(conn: &Connection, asked: &[String]) -> Result<()> {
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::LauncherOverwrite, asked)
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let lang = repo::language(conn);
    let text = |k: &str| answered.context[k].as_str().unwrap_or_default().to_string();
    let (appid, path) = (text("appid"), text("path"));
    let Some(place) = Place::from_id(&text("place")) else { return Ok(tr(lang, "Saved.")) };
    let exe = place == Place::Exe;
    if answered.option == FOLLOW {
        if current(conn, &appid, place)?.as_deref() != Some(text("mine").as_str()) {
            return Ok(if exe { tr(lang, "Your program changed since this was asked, so nothing was replaced.") } else { tr(lang, "Your folder changed since this was asked, so nothing was replaced.") });
        }
        write(conn, &appid, place, &path)?;
        return Ok(if exe { tr(lang, "Now using the launcher's program.") } else { tr(lang, "Now using the launcher's folder.") });
    }
    conn.execute("INSERT OR IGNORE INTO launcher_kept (appid, place, path) VALUES (?1, ?2, ?3)", params![appid, place.id(), path])?;
    Ok(if exe { tr(lang, "Keeping your program.") } else { tr(lang, "Keeping your folder.") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn the_launcher_fills_an_empty_place_and_follows_its_own_value_when_it_moves() {
        let c = conn();
        let mut asked = vec![];
        sync(&c, "local:a", Place::Dir, "/g/a", &mut asked).unwrap();
        sync(&c, "local:a", Place::Dir, "/h/a", &mut asked).unwrap();
        assert_eq!(current(&c, "local:a", Place::Dir).unwrap().as_deref(), Some("/h/a"));
        assert!(asked.is_empty());
    }

    #[test]
    fn a_place_the_person_set_is_kept_and_asked_about_once_then_answered() {
        let c = conn();
        repo::set_exe_path(&c, "local:a", "/mine/a.exe").unwrap();
        let mut asked = vec![];
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut asked).unwrap();
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut asked).unwrap();
        assert_eq!(current(&c, "local:a", Place::Exe).unwrap().as_deref(), Some("/mine/a.exe"));
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, &asked[0], KEEP, None).unwrap();
        apply(&c, &answered).unwrap();
        let mut again = vec![];
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut again).unwrap();
        assert!(again.is_empty());
        settle(&c, &again).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
        assert_eq!(current(&c, "local:a", Place::Exe).unwrap().as_deref(), Some("/mine/a.exe"));
    }

    #[test]
    fn following_the_launcher_replaces_the_value_and_a_rule_decides_the_rest() {
        let c = conn();
        repo::set_exe_path(&c, "local:a", "/mine/a.exe").unwrap();
        let mut asked = vec![];
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut asked).unwrap();
        let answered = choice_questions::answer(&c, &asked[0], FOLLOW, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(current(&c, "local:a", Place::Exe).unwrap().as_deref(), Some("/launcher/a.exe"));
        repo::set_exe_path(&c, "local:b", "/mine/b.exe").unwrap();
        crate::choice::rules::remember(&c, ChoiceKind::LauncherOverwrite, ANY, FOLLOW).unwrap();
        let mut none = vec![];
        sync(&c, "local:b", Place::Exe, "/launcher/b.exe", &mut none).unwrap();
        assert_eq!(current(&c, "local:b", Place::Exe).unwrap().as_deref(), Some("/launcher/b.exe"));
        assert!(none.is_empty());
    }

    #[test]
    fn a_place_changed_after_the_question_is_not_overwritten_and_the_next_scan_asks_afresh() {
        let c = conn();
        repo::set_exe_path(&c, "local:a", "/mine/a.exe").unwrap();
        let mut asked = vec![];
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut asked).unwrap();
        repo::set_exe_path(&c, "local:a", "/newer/a.exe").unwrap();
        let mut next = vec![];
        sync(&c, "local:a", Place::Exe, "/launcher/a.exe", &mut next).unwrap();
        assert_ne!(asked[0], next[0]);
        settle(&c, &next).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let stale = Answered { kind: ChoiceKind::LauncherOverwrite, option: FOLLOW.into(), context: json!({"appid": "local:a", "place": "exe", "path": "/launcher/a.exe", "mine": "/mine/a.exe"}) };
        assert!(apply(&c, &stale).unwrap().contains("changed"));
        assert_eq!(current(&c, "local:a", Place::Exe).unwrap().as_deref(), Some("/newer/a.exe"));
    }
}
