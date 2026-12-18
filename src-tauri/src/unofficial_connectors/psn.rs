use std::collections::{HashMap, HashSet};
use std::path::Path;

use base64::Engine;
use chrono::{DateTime, Utc};
use moth_core::psn;
use moth_core::unofficial::{Connector};
use rusqlite::Connection;

use super::{apply_lifetime_store_in, bucket, client, json_text, load_row, read, read_secret, save_row, save_secret, text, unreachable, Ctx, Failure, LifetimeRead, Net, Row, Secret, SIGN_IN_WHY};
use crate::console_events;
use crate::repo;
use crate::wiping::Wiping;

fn psn_code(npsso: &str) -> Result<String, Failure> {
    let resp = client(false)?.get(psn::authorize_url()).header("Cookie", format!("npsso={npsso}")).send().map_err(unreachable)?;
    let location = resp.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or_default().to_string();
    psn::code_from_location(&location).ok_or_else(|| Failure::SignIn(SIGN_IN_WHY[0].into()))
}

fn psn_token(net: &Net, form: &[(&str, &str)]) -> Result<psn::Tokens, Failure> {
    let resp = client(false)?.post(format!("{}/token", net.psn_auth)).header("Authorization", psn::BASIC_AUTH).form(form).send();
    let body = json_text(text(resp, "the token exchange")?)?;
    psn::parse_tokens(&body).ok_or_else(|| Failure::SignIn(SIGN_IN_WHY[1].into()))
}

/// What Sony's list gave: the titles with a readable total, the ones without, and whether the list
/// was read to its end (a list that ran past the page limit or whose next page never came is partial).
#[derive(Debug, Clone, Default)]
pub struct PsnList {
    pub titles: Vec<psn::Title>,
    pub unreadable: Vec<String>,
    /// Rows Sony sent with no usable title id: with any, the list can't say what was removed.
    pub skipped: usize,
    pub complete: bool,
    /// The picture each title's row named, for the cover cache (`connector_art`).
    pub images: Vec<(String, String)>,
}

fn psn_titles(net: &Net, access: &str) -> Result<PsnList, Failure> {
    let http = client(true)?;
    let mut list = PsnList::default();
    let mut offset = 0u32;
    for _ in 0..psn::MAX_PAGES {
        let resp = http.get(&net.psn_titles).bearer_auth(access).query(&[("categories", "ps4_game,ps5_native_game"), ("limit", &psn::PAGE.to_string()), ("offset", &offset.to_string())]).send();
        let page = read(psn::parse_titles(&text(resp, "the play history")?))?;
        list.titles.extend(page.titles);
        list.unreadable.extend(page.unreadable);
        list.skipped += page.skipped;
        list.images.extend(page.images);
        match page.next {
            Some(n) if n > offset => offset = n,
            Some(_) => return Ok(list),
            None => {
                list.complete = true;
                return Ok(list);
            }
        }
    }
    Ok(list)
}

pub(super) fn psn_previous(conn: &Connection) -> rusqlite::Result<HashMap<String, i64>> {
    let mut stmt = conn.prepare("SELECT appid, minutes FROM psn_minutes")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect();
    rows
}

pub(crate) fn parse_time(at: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(at).ok().map(|d| d.with_timezone(&Utc))
}

/// Whose account an access token is for: its claims are read, not checked (Sony checks them).
pub(super) fn psn_identity(access: &str) -> Option<String> {
    let payload = access.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    psn::account_from_claims(&serde_json::from_slice(&bytes).ok()?)
}

/// Applies a title list: the gains since `since` (the last good sync) as sessions, the totals as the
/// games' play time. The games Sony listed are added or updated; games it didn't list are removed
/// only after a complete, non-empty list, so a cut-off or empty answer never empties the Library.
/// Answers the number of new sessions.
pub fn apply_psn(conn: &Connection, account: &str, list: &PsnList, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    crate::db::write(conn, |tx| apply_psn_in(tx, account, list, since, now))
}

fn apply_psn_in(tx: &Connection, account: &str, list: &PsnList, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    let (previous, lower) = console_events::shared_psn(tx)?;
    let mut games: Vec<(String, &str)> = vec![];
    for t in &list.titles {
        let appid = t.appid();
        if !games.iter().any(|(a, _)| *a == appid) {
            games.push((appid, t.name.as_str()));
        }
    }
    let listed: HashSet<String> = list.titles.iter().map(psn::Title::appid).chain(list.unreadable.iter().cloned()).collect();
    let remove_missing = list.complete && list.skipped == 0 && !listed.is_empty();
    let basis = |appid: &str| moth_core::events::derive::psn_basis(console_events::PSN_ACCOUNT, appid, now.timestamp());
    let record = |tx: &Connection| console_events::record_psn(tx, &list.titles, &list.unreadable, remove_missing, now.timestamp());
    let done = apply_lifetime_store_in(
        tx,
        &LifetimeRead { connector: Connector::PlayStation, account, replaced: None, source: "playstation", previous: &previous, lower: &lower, lifetime: &list.titles, unreadable: &list.unreadable, games, keep_listed: false, listed: &listed, remove_missing, basis: &basis, record: &record },
        since,
        now,
    )?;
    if remove_missing {
        for a in psn_previous(tx)?.keys().filter(|a| !listed.contains(*a)) {
            tx.execute("DELETE FROM psn_minutes WHERE appid = ?1", [a])?;
        }
    }
    log::info!(
        "playstation: {} titles{}, {} unreadable or skipped, {} sessions ({} merged with Remote Play), {} capped, {} lower waiting, {} removed",
        list.titles.len(),
        if list.complete && list.skipped == 0 { "" } else { " (partial list, nothing removed)" },
        list.unreadable.len() + list.skipped,
        done.gains,
        done.merged_away,
        done.capped,
        done.lower,
        done.removed
    );
    Ok(done.added)
}

pub(crate) fn sync_psn(conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
    ctx.go()?;
    if crate::choice::psn::is_pending(conn).map_err(|e| Failure::Local(e.to_string()))? {
        return Err(Failure::Waiting(crate::choice::psn::ASKED.to_string()));
    }
    let secret = read_secret(data_dir, Connector::PlayStation)?;
    let tokens = psn_token(ctx.net, &[("refresh_token", &secret.token), ("grant_type", "refresh_token"), ("token_format", "jwt"), ("scope", psn::SCOPE)])?;
    ctx.go()?;
    save_secret(data_dir, Connector::PlayStation, &Secret { token: tokens.refresh.clone(), user_id: secret.user_id }).map_err(|e| Failure::Local(e.to_string()))?;
    let list = psn_titles(ctx.net, &tokens.access)?;
    ctx.go()?;
    crate::connector_art::remember(data_dir, &list.images);
    let since = load_row(conn, Connector::PlayStation).ok().and_then(|r| r.last_sync).and_then(|at| parse_time(&at));
    let saved = apply_psn(conn, "me", &list, since, ctx.now).map_err(|e| Failure::Local(e.to_string()))?;
    classify_after_psn(conn, data_dir);
    psn_trophies(ctx, &tokens.access, data_dir, &list);
    Ok(saved)
}

/// PlayStation trophies (G4) with the access token this sync already holds; best effort, never fails it.
fn psn_trophies(ctx: &Ctx, access: &str, data_dir: &Path, list: &PsnList) {
    let Some(base) = ctx.net.psn_trophy.as_deref() else { return };
    let Ok(http) = client(true) else { return };
    let get = |url: &str, query: &[(&str, &str)]| -> Result<String, crate::console_achievements::Miss> {
        let resp = http.get(url).bearer_auth(access).query(query).send().map_err(|_| crate::console_achievements::Miss::Failed)?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            return Err(crate::console_achievements::miss_of(status));
        }
        crate::bounded::text(resp, crate::bounded::PAGE).map_err(|_| crate::console_achievements::Miss::Failed)
    };
    let ids: Vec<String> = list.titles.iter().map(|t| t.title_id.clone()).collect();
    let today = chrono::Local::now().date_naive().to_string();
    match crate::console_achievements::psn(&get, base, data_dir, &ids, &today, crate::console_achievements::Pace::CONSOLE, &|| ctx.wiping.active()) {
        Ok(out) => log::info!("playstation trophies: {} linked, {} lists, {} failed{}", out.linked, out.written, out.failed, out.stopped.map(|s| format!(", stopped: {s}")).unwrap_or_default()),
        Err(e) => log::warn!("playstation trophies not saved: {e:#}"),
    }
}

fn classify_after_psn(conn: &Connection, data_dir: &Path) {
    if let Err(e) = crate::game_kinds::ensure(conn, data_dir) {
        log::warn!("psn: could not classify the library: {e:#}");
    }
}

pub(crate) fn connect_psn(conn: &mut Connection, data_dir: &Path, wiping: &Wiping, pasted: &str) -> Result<u32, String> {
    let npsso = psn::clean_npsso(pasted)?;
    let net = Net::live();
    let lang = repo::language(conn);
    let fail = |f: Failure| f.connect_sentence(lang, Connector::PlayStation);
    let code = psn_code(&npsso).map_err(fail)?;
    let tokens = psn_token(&net, &[("code", &code), ("redirect_uri", psn::REDIRECT_URI), ("grant_type", "authorization_code"), ("token_format", "jwt")]).map_err(fail)?;
    let list = psn_titles(&net, &tokens.access).map_err(fail)?;
    wiping.check()?;
    crate::connector_art::remember(data_dir, &list.images);
    let identity = psn_identity(&tokens.access);
    save_secret(data_dir, Connector::PlayStation, &Secret { token: tokens.refresh, user_id: "me".into() }).map_err(|e| e.to_string())?;
    let saved = finish_psn_connect(conn, &list, identity, Utc::now())?;
    classify_after_psn(conn, data_dir);
    Ok(saved)
}

/// When the account can't be told apart by an id (a connection from before ids were kept), the same
/// person's list still holds at least 80% of the titles Moth has baselines for.
fn same_titles(conn: &Connection, list: &PsnList) -> rusqlite::Result<bool> {
    let known = psn_previous(conn)?;
    if known.is_empty() {
        return Ok(true);
    }
    let listed: std::collections::HashSet<String> = list.titles.iter().map(psn::Title::appid).chain(list.unreadable.iter().cloned()).collect();
    let found = known.keys().filter(|a| listed.contains(*a)).count();
    Ok(found * 5 >= known.len() * 4)
}

/// A reconnect to the same account keeps the totals it had, so what was played while the sign-in was
/// dead is still recorded; only another account (or a first connection) starts fresh, with every
/// total its hours from before Moth. When no id can tell and the titles do not match, Moth asks.
pub(super) fn finish_psn_connect(conn: &Connection, list: &PsnList, identity: Option<String>, now: DateTime<Utc>) -> Result<u32, String> {
    let old = load_row(conn, Connector::PlayStation).map_err(|e| e.to_string())?;
    let other_account = match (&old.identity, &identity) {
        (Some(a), Some(b)) => a != b,
        _ if same_titles(conn, list).map_err(|e| e.to_string())? => false,
        _ => match crate::choice::psn::saved_answer(conn).map_err(|e| e.to_string())? {
            Some(other) => {
                crate::choice::psn::journal_rule(conn, other).map_err(|e| e.to_string())?;
                other
            }
            None => {
                crate::choice::psn::ask(conn, list, identity.as_deref(), now).map_err(|e| e.to_string())?;
                return Err(crate::choice::psn::ASKED.to_string());
            }
        },
    };
    finish_psn_connect_as(conn, list, identity, other_account, now)
}

pub(crate) fn finish_psn_connect_as(conn: &Connection, list: &PsnList, identity: Option<String>, other_account: bool, now: DateTime<Utc>) -> Result<u32, String> {
    let old = load_row(conn, Connector::PlayStation).map_err(|e| e.to_string())?;
    let since = if other_account { None } else { old.last_sync.as_deref().and_then(parse_time) };
    crate::db::write_msg(conn, |tx| {
        crate::choice::psn::withdraw(tx).map_err(|e| e.to_string())?;
        if other_account {
            tx.execute_batch("DELETE FROM psn_minutes").map_err(|e| e.to_string())?;
            console_events::forget_psn(tx, now.timestamp()).map_err(|e| e.to_string())?;
            let b = bucket(Connector::PlayStation, "me");
            let before = repo::owned_appids(tx, &b).map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM owned_games WHERE store_account = ?1", [&b]).map_err(|e| e.to_string())?;
            repo::mirror_shared_games(tx, &b, &before).map_err(|e| e.to_string())?;
        }
        apply_psn_in(tx, "me", list, since, now).map_err(|e| e.to_string())?;
        save_row(tx, Connector::PlayStation, &Row { account: Some("me".into()), connected: true, last_sync: Some(now.to_rfc3339()), identity: identity.or(old.identity), ..Default::default() }).map_err(|e| e.to_string())
    })?;
    Ok(list.titles.len() as u32)
}

/// A PlayStation gain kept while no answer about Remote Play existed, then "take streams off" saved:
/// the next reconcile (any connector's) merges it away. Answers how many PlayStation sessions there are.
#[cfg(test)]
pub(crate) fn psn_gain_the_next_reconcile_merges(conn: &Connection) -> usize {
    use chrono::TimeZone;
    let played = Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 10, 16, 9, 0, 0).unwrap();
    let title = |minutes| psn::Title { title_id: "PPSA1".into(), name: "Game PPSA1".into(), category: "ps5_native_game".into(), minutes, last_played: Some(played) };
    let list = |minutes| PsnList { titles: vec![title(minutes)], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    apply_psn(conn, "me", &list(600), None, now).unwrap();
    let (s, e) = ((played - chrono::Duration::minutes(72)).to_rfc3339(), played.to_rfc3339());
    repo::append_session(conn, &repo::NewSession { appid: "ps:ppsa1", start: &s, end: &e, minutes: 72.0, source: Some("remote_play"), edited: false, kind: repo::KIND_AUTO, device: Some("PS5") }).unwrap();
    assert_eq!(apply_psn(conn, "me", &list(672), None, now + chrono::Duration::hours(1)).unwrap(), 1, "no answer yet: the gain stays");
    crate::choice::rules::remember(conn, moth_core::choices::ChoiceKind::StreamVsPsn, moth_core::choices::ANY, crate::choice::stream::DEDUCT).unwrap();
    psn_session_count(conn)
}

#[cfg(test)]
pub(crate) fn psn_session_count(conn: &Connection) -> usize {
    repo::load_sessions(conn).unwrap().into_iter().filter(|s| s.source.as_deref() == Some("playstation")).count()
}
