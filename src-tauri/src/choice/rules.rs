//! The answers the person chose to remember (`choice_rules`, one synced row per kind and scope).
//! `moth_core::choices` decides which saved answer applies; this reads and writes them through the
//! set log. See src-tauri/README.md "Remembered choices".

use anyhow::Result;
use moth_core::choices::{self, ChoiceKind, Rule, ANY};
use rusqlite::Connection;
use serde_json::Value;

fn stored_scope(conn: &Connection, kind: ChoiceKind, scope: &str) -> Result<String> {
    if kind.this_device_only() {
        Ok(choices::on_device(scope, crate::session_events::device_id(conn)?.as_str()))
    } else {
        Ok(scope.to_string())
    }
}

pub fn list(conn: &Connection) -> Result<Vec<Rule>> {
    let mut stmt = conn.prepare("SELECT kind, scope, choice FROM choice_rules ORDER BY kind, scope")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
    let mut rules = Vec::new();
    for row in rows {
        let (kind, scope, choice) = row?;
        if let Some(kind) = ChoiceKind::from_key(&kind) {
            rules.push(Rule { kind, scope, choice });
        }
    }
    Ok(rules)
}

pub fn remember(conn: &Connection, kind: ChoiceKind, scope: &str, choice: &str) -> Result<()> {
    let scope = stored_scope(conn, kind, scope)?;
    crate::set_events::put(conn, "", "choice_rules", &[kind.key(), scope.as_str()], Some(Value::from(choice)))?;
    Ok(())
}

pub fn forget(conn: &Connection, kind: ChoiceKind, stored: &str) -> Result<()> {
    crate::set_events::put(conn, "", "choice_rules", &[kind.key(), stored], None)?;
    Ok(())
}

/// "Ask me again" from Settings: this device's own rule and a shared one are forgotten; another device's is only hidden here, so no delete event can reach a device that is still using it.
pub fn forget_here(conn: &Connection, kind: ChoiceKind, stored: &str) -> Result<()> {
    match choices::scope_device(stored) {
        Some(device) if device != crate::session_events::device_id(conn)?.as_str() => hide(conn, kind, stored),
        _ => forget(conn, kind, stored),
    }
}

fn hide(conn: &Connection, kind: ChoiceKind, stored: &str) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO hidden_rules (kind, scope, choice) SELECT kind, scope, choice FROM choice_rules WHERE kind = ?1 AND scope = ?2",
        rusqlite::params![kind.key(), stored],
    )?;
    Ok(())
}

pub fn visible(conn: &Connection) -> Result<Vec<Rule>> {
    let mut hidden = conn.prepare("SELECT kind, scope, choice FROM hidden_rules")?;
    let hidden: std::collections::HashSet<(String, String, String)> = hidden.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(list(conn)?.into_iter().filter(|r| !hidden.contains(&(r.kind.key().to_string(), r.scope.clone(), r.choice.clone()))).collect())
}

pub fn resolve(conn: &Connection, kind: ChoiceKind, scopes: &[String]) -> Result<Option<Rule>> {
    let rules = list(conn)?;
    let mut wanted = Vec::with_capacity(scopes.len() + 1);
    for scope in scopes.iter().map(String::as_str).chain(std::iter::once(ANY)) {
        wanted.push(stored_scope(conn, kind, scope)?);
    }
    Ok(choices::resolve(kind, &wanted, &rules).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::game_scope;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_remembered_choice_is_found_by_its_game_then_everywhere_and_can_be_forgotten() {
        let conn = conn();
        remember(&conn, ChoiceKind::PsnAccount, ANY, "keep_both").unwrap();
        remember(&conn, ChoiceKind::PsnAccount, &game_scope("7"), "replace").unwrap();
        let pick = |appid: &str| resolve(&conn, ChoiceKind::PsnAccount, &[game_scope(appid)]).unwrap().map(|r| r.choice);
        assert_eq!((pick("7").as_deref(), pick("8").as_deref()), (Some("replace"), Some("keep_both")));
        forget(&conn, ChoiceKind::PsnAccount, &game_scope("7")).unwrap();
        assert_eq!(pick("7").as_deref(), Some("keep_both"));
        assert_eq!(resolve(&conn, ChoiceKind::RestoreConflict, &[]).unwrap(), None);
    }

    #[test]
    fn an_answer_about_this_computer_is_kept_for_this_device_and_is_still_found() {
        let conn = conn();
        remember(&conn, ChoiceKind::SeveralRunning, &game_scope("7"), "this").unwrap();
        let rules = list(&conn).unwrap();
        assert!(rules[0].scope.starts_with("device:") && rules[0].scope.ends_with("|game:7"));
        assert_eq!(resolve(&conn, ChoiceKind::SeveralRunning, &[game_scope("7")]).unwrap().map(|r| r.choice).as_deref(), Some("this"));
    }

    #[test]
    fn a_lost_play_copy_rule_stays_on_this_device_and_one_from_another_device_is_ignored() {
        let conn = conn();
        remember(&conn, ChoiceKind::LostPlayCopy, &game_scope("7"), "acct|7").unwrap();
        let rules = list(&conn).unwrap();
        assert!(rules[0].scope.starts_with("device:") && rules[0].scope.ends_with("|game:7"));
        let theirs = choices::on_device(&game_scope("8"), "another-device");
        crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), theirs.as_str()], Some(Value::from("acct|8"))).unwrap();
        crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), "game:9"], Some(Value::from("acct|9"))).unwrap();
        let pick = |appid: &str| resolve(&conn, ChoiceKind::LostPlayCopy, &[game_scope(appid)]).unwrap().map(|r| r.choice);
        assert_eq!((pick("7").as_deref(), pick("8"), pick("9")), (Some("acct|7"), None, None));
    }

    #[test]
    fn settings_names_the_device_of_a_rule_and_ask_me_again_on_another_devices_rule_only_hides_it_here() {
        let conn = conn();
        let put = |scope: &str, choice: &str| crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), scope], Some(Value::from(choice))).unwrap();
        let texts = || crate::choice::questions::view(&conn, chrono::Utc::now()).unwrap().rules.into_iter().map(|r| r.text).collect::<Vec<_>>();
        remember(&conn, ChoiceKind::LostPlayCopy, &game_scope("7"), "acct|7").unwrap();
        crate::sync_peers::tests::theirs(&conn, "dpeer", 1, 1_000);
        let paired = choices::on_device(&game_scope("8"), "dpeer");
        let gone = choices::on_device(&game_scope("9"), "dgone");
        put(&paired, "acct|8");
        put(&gone, "acct|9");
        let mine = list(&conn).unwrap().into_iter().find(|r| r.scope.ends_with("|game:7")).unwrap().scope;
        let all = texts();
        assert!(all.iter().any(|t| t.ends_with("(for 7, on this computer)")) && all.iter().any(|t| t.ends_with("(for 9, on a device that is no longer paired)")));
        forget_here(&conn, ChoiceKind::LostPlayCopy, &paired).unwrap();
        forget_here(&conn, ChoiceKind::LostPlayCopy, &gone).unwrap();
        assert_eq!(texts().len(), 1);
        assert_eq!(list(&conn).unwrap().len(), 3, "another device's rule stays in the synced table");
        forget_here(&conn, ChoiceKind::LostPlayCopy, &mine).unwrap();
        assert_eq!(list(&conn).unwrap().len(), 2);
        assert!(texts().is_empty());
    }

    #[test]
    fn a_hidden_rule_stays_hidden_until_its_choice_changes_and_the_other_device_keeps_using_it() {
        let conn = conn();
        let theirs = choices::on_device(&game_scope("8"), "dpeer");
        let put = |choice: &str| crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), theirs.as_str()], Some(Value::from(choice))).unwrap();
        put("acct|8");
        forget_here(&conn, ChoiceKind::LostPlayCopy, &theirs).unwrap();
        assert!(visible(&conn).unwrap().is_empty());
        put("acct|8");
        assert!(visible(&conn).unwrap().is_empty());
        put("other|8");
        assert_eq!(visible(&conn).unwrap().len(), 1);
    }

    #[test]
    fn hiding_a_rule_changes_nothing_for_resolve_on_the_device_that_owns_it() {
        let conn = conn();
        remember(&conn, ChoiceKind::LostPlayCopy, &game_scope("7"), "acct|7").unwrap();
        let theirs = choices::on_device(&game_scope("7"), "dpeer");
        crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), theirs.as_str()], Some(Value::from("acct|8"))).unwrap();
        forget_here(&conn, ChoiceKind::LostPlayCopy, &theirs).unwrap();
        let pick = resolve(&conn, ChoiceKind::LostPlayCopy, &[game_scope("7")]).unwrap().map(|r| r.choice);
        assert_eq!(pick.as_deref(), Some("acct|7"));
        assert!(list(&conn).unwrap().iter().any(|r| r.scope == theirs && r.choice == "acct|8"));
    }

    #[test]
    fn a_rule_under_an_id_this_install_once_used_is_labelled_as_a_copy_that_kept_the_old_id() {
        let conn = conn();
        let stream = crate::session_events::prelog_stream(&conn).unwrap();
        let old = choices::on_device(&game_scope("9"), moth_core::events::sessions::owner_of(stream.as_str()));
        conn.execute("UPDATE install SET value = 'dswitched' WHERE key = 'device_id'", []).unwrap();
        crate::set_events::put(&conn, "", "choice_rules", &[ChoiceKind::LostPlayCopy.key(), old.as_str()], Some(Value::from("acct|9"))).unwrap();
        let rows = crate::choice::questions::view(&conn, chrono::Utc::now()).unwrap().rules;
        assert!(rows[0].text.ends_with("(for 9, on a copy that kept this install's old id)"), "{rows:?}");
    }
}
