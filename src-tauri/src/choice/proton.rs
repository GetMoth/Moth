//! "Try another Proton" found one that made the game start, but the game's saved launch setup changed while it was trying. The working Proton is not dropped: a saved answer keeps it, otherwise Moth asks.

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words::{self, Decided};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use rusqlite::Connection;
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::launch_setup::{restore, StoredConfig};
use crate::{repo, launch_setup};

pub const KEEP: &str = "keep";
pub const LEAVE: &str = "leave";

fn name(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

fn keep(conn: &Connection, appid: &str, proton: &str) -> Result<()> {
    let base = launch_setup::stored_now(conn, appid).unwrap_or_else(|| StoredConfig::new(String::new(), "[]".into()));
    restore(conn, appid, Some(&StoredConfig { proton: Some(proton.to_string()), remembered: true, ..base }))
}

pub fn settle(conn: &Connection, appid: &str, proton: &str) -> Result<()> {
    let name = name(conn, appid);
    match crate::choice::rules::resolve(conn, ChoiceKind::ProtonKeep, &[game_scope(appid)])?.map(|r| r.choice).as_deref() {
        Some(KEEP) => {
            keep(conn, appid, proton)?;
            choice_questions::journal(conn, ChoiceKind::ProtonKeep, &Decided::ProtonKept { name }.stored(), None, Utc::now())
        }
        Some(LEAVE) => Ok(()),
        _ => {
            let question = choice_words::proton(repo::language(conn), &format!("{}:{appid}", ChoiceKind::ProtonKeep.key()), appid, &name, proton);
            choice_questions::withdraw(conn, &question.id)?;
            choice_questions::raise(conn, &question, &json!({"appid": appid, "proton": proton}), Utc::now())
        }
    }
}

/// The stored question worded again in `lang`.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    Some(choice_words::proton(lang, id, appid, &name(conn, appid), context["proton"].as_str()?))
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let found: Vec<String> = crate::proton_run::protons().into_iter().map(|p| p.path).collect();
    apply_with(conn, answered, &found)
}

fn apply_with(conn: &Connection, answered: &Answered, found: &[String]) -> Result<String> {
    let lang = repo::language(conn);
    if answered.option != KEEP {
        return Ok(tr(lang, "Leaving the setup as it is."));
    }
    let text = |k: &str| answered.context[k].as_str().unwrap_or_default().to_string();
    if !found.contains(&text("proton")) {
        return Ok(tr(lang, "That Proton is no longer on this computer, so nothing was saved."));
    }
    keep(conn, &text("appid"), &text("proton"))?;
    Ok(tr(lang, "Kept the Proton that worked."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn with_no_rule_it_asks_and_keep_saves_the_proton_over_the_changed_setup() {
        let c = conn();
        restore(&c, "local:a", Some(&StoredConfig { args: "-x".into(), ..StoredConfig::new("/g/a".into(), "[]".into()) })).unwrap();
        settle(&c, "local:a", "/p/GE-9").unwrap();
        assert_eq!(launch_setup::stored_now(&c, "local:a").unwrap().proton, None);
        let answered = choice_questions::answer(&c, "proton_keep:local:a", KEEP, None).unwrap();
        let gone = apply_with(&c, &answered, &[]).unwrap();
        assert!(gone.contains("no longer") && launch_setup::stored_now(&c, "local:a").unwrap().proton.is_none());
        apply_with(&c, &answered, &["/p/GE-9".to_string()]).unwrap();
        let after = launch_setup::stored_now(&c, "local:a").unwrap();
        assert_eq!((after.proton.as_deref(), after.remembered, after.args.as_str()), (Some("/p/GE-9"), true, "-x"));
    }

    #[test]
    fn a_saved_rule_decides_without_asking_and_leave_changes_nothing() {
        let c = conn();
        restore(&c, "local:a", Some(&StoredConfig::new("/g/a".into(), "[]".into()))).unwrap();
        settle(&c, "local:a", "/p/GE-9").unwrap();
        let answered = choice_questions::answer(&c, "proton_keep:local:a", LEAVE, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(launch_setup::stored_now(&c, "local:a").unwrap().proton, None);
        crate::choice::rules::remember(&c, ChoiceKind::ProtonKeep, ANY, KEEP).unwrap();
        settle(&c, "local:a", "/p/GE-9").unwrap();
        assert_eq!(launch_setup::stored_now(&c, "local:a").unwrap().proton.as_deref(), Some("/p/GE-9"));
    }

    #[test]
    fn changing_the_proton_withdraws_the_question_but_a_program_save_keeps_it() {
        let c = conn();
        restore(&c, "local:a", Some(&StoredConfig::new("/g/a".into(), "[]".into()))).unwrap();
        settle(&c, "local:a", "/p/GE-9").unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        restore(&c, "local:a", Some(&StoredConfig { args: "-y".into(), ..StoredConfig::new("/g/a".into(), "[]".into()) })).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        restore(&c, "local:a", Some(&StoredConfig { proton: Some("/p/other".into()), ..StoredConfig::new("/g/a".into(), "[]".into()) })).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
