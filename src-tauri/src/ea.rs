//! The EA app connector (G9): an experimental, unofficial connector for the games an EA account owns
//! and their play time. The person pastes the token EA's own token page shows (the route Game Radar
//! takes; EA gives outside apps no lasting sign-in), Moth reads the account, the owned games and each
//! game's lifetime play time from EA's GraphQL service, and records sessions by PlayStation's rule
//! (`psn::plan`, folded from the console log under `console:ea:<user id>`). It shares the other
//! experimental connectors' switch, off switch, failure kinds, backoff and "Can't read the game list".
//! UNVERIFIED against a live account; see src-tauri/README.md "EA app". The pure half is `moth_core::ea`.
//!
//! The token lasts about four hours. Moth keeps it (with its end time) in the keychain, refreshes while
//! it lasts, and after that asks for a new one without calling EA.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use moth_core::ea::{self, EaGame, GraphQlError, Played, Player};
use moth_core::events::console::{psn_facts, psn_fold};
use moth_core::events::derive::{ea_account, ea_basis};
use moth_core::i18n::tr;
use moth_core::psn;
use moth_core::unofficial::Connector;
use reqwest::header::{HeaderValue, ACCEPT, AUTHORIZATION};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::repo;
use crate::unofficial_connectors::{auth_path, bucket, client, load_row, parse_time, read, save_row, text, Ctx, Failure, Row};
use crate::wiping::Wiping;

/// The kept sign-in: EA's access token, whose account it is and when it runs out. Same keychain entry
/// (`ea_auth.json`) and shape as the other connectors' `Secret`, with the end time beside it.
#[derive(Clone, Serialize, Deserialize, Default)]
struct EaSecret {
    token: String,
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    expires_at: Option<i64>,
}

impl std::fmt::Debug for EaSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EaSecret").field("token", &"<hidden>").field("user_id", &self.user_id).field("expires_at", &self.expires_at).finish()
    }
}

fn read_secret(data_dir: &Path) -> Result<EaSecret, Failure> {
    let gone = || Failure::SignIn("the token is gone".into());
    let bytes = crate::secrets::load(&auth_path(data_dir, Connector::Ea)).map_err(|e| Failure::Local(e.to_string()))?.ok_or_else(gone)?;
    serde_json::from_slice::<EaSecret>(&bytes).ok().filter(|s| !s.token.is_empty()).ok_or_else(gone)
}

fn save_secret(data_dir: &Path, secret: &EaSecret) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    crate::secrets::save(&auth_path(data_dir, Connector::Ea), &serde_json::to_vec(secret)?)
}

// ---------------------------------------------------------------------------------------------
// Reading the account
// ---------------------------------------------------------------------------------------------

/// One GraphQL call: the answer's text, or the kind of failure. A 401/403, or an answer whose errors
/// say the token was refused, is a sign-in problem; other errors without data are counted (three in a
/// row mean EA changed something); a 200 that isn't JSON is the network's fault.
fn post(url: &str, token: &str, body: &Value, what: &str) -> Result<String, Failure> {
    let mut auth = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Failure::SignIn("the kept token can't be sent".into()))?;
    auth.set_sensitive(true);
    let resp = client(false)?.post(url).header(AUTHORIZATION, auth).header(ACCEPT, "application/json").json(body).send();
    let answer = text(resp, what)?;
    match ea::graphql_error(&answer) {
        Some(GraphQlError::SignIn) => Err(Failure::SignIn(crate::unofficial_connectors::SIGN_IN_WHY[5].into())),
        Some(GraphQlError::Other(why)) => {
            log::info!("answer unexpected call={what} graphql error");
            Err(Failure::Gone(why))
        }
        None => Ok(answer),
    }
}

/// What one read of the account gave.
#[derive(Debug, Clone)]
pub struct EaRead {
    pub player: Player,
    /// The owned base games, one per game slug.
    pub games: Vec<EaGame>,
    /// Each game's play time as EA reported it, by slug.
    pub played: HashMap<String, Played>,
    /// Slugs whose play-time answer may have been cut: their totals are not read this time.
    pub unasked: HashSet<String>,
    /// Every library page was read and every row could be: a game missing from it was removed.
    pub complete: bool,
}

/// The account, every library page, then the play time of the owned games in batches. `go` stops the
/// read between calls (Delete all).
pub fn read_account(url: &str, token: &str, go: &dyn Fn() -> Result<(), Failure>) -> Result<EaRead, Failure> {
    let player = read(ea::parse_identity(&post(url, token, &ea::identity_body(), "the EA account")?))?;
    let mut games: Vec<EaGame> = vec![];
    let mut skipped = 0usize;
    let mut next: Option<String> = None;
    let mut whole = false;
    for _ in 0..ea::MAX_PAGES {
        go()?;
        let page = read(ea::parse_owned(&post(url, token, &ea::owned_body(next.as_deref()), "the EA library")?))?;
        skipped += page.skipped;
        for g in page.games {
            if !games.iter().any(|x| x.slug == g.slug) {
                games.push(g);
            }
        }
        match page.next {
            Some(n) if next.as_deref() != Some(n.as_str()) => next = Some(n),
            Some(_) => break,
            None => {
                whole = true;
                break;
            }
        }
    }
    let slugs: Vec<String> = games.iter().map(|g| g.slug.clone()).collect();
    let mut played = HashMap::new();
    let mut unasked = HashSet::new();
    for batch in slugs.chunks(ea::PLAYTIME_BATCH) {
        go()?;
        let page = read(ea::parse_playtimes(&post(url, token, &ea::playtime_body(batch), "the EA play time")?))?;
        if page.full {
            unasked.extend(batch.iter().cloned());
            continue;
        }
        for p in page.played.into_iter().filter(|p| batch.contains(&p.slug)) {
            played.insert(p.slug.clone(), p);
        }
    }
    Ok(EaRead { player, games, played, unasked, complete: whole && skipped == 0 })
}

// ---------------------------------------------------------------------------------------------
// What a read records
// ---------------------------------------------------------------------------------------------

/// Applies one read of account `user_id`: the gains since the account's last poll become sessions
/// (source `ea`, device PC), the games and totals go to its `ea:<user id>` bucket, and the poll is
/// recorded on the console log (`console:ea:<user id>`), so another device folds the same baselines and
/// never counts a gain twice. Games missing from a whole, non-empty library are removed from the
/// bucket. Answers the number of new sessions.
pub fn apply(conn: &Connection, user_id: &str, read: &EaRead, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    crate::db::write(conn, |tx| apply_in(tx, user_id, read, since, now))
}

fn apply_in(tx: &Connection, user_id: &str, read: &EaRead, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    let account = ea_account(user_id);
    let state = psn_fold(&crate::session_events::load_target(tx, &format!("console:{account}"))?, &account);
    let (lifetime, unreadable) = ea::lifetime_titles(&read.games, &read.played, &read.unasked, &state.previous);
    let plan = psn::plan(&state.previous, &state.lower, &lifetime, &unreadable, since, now);
    let mut added = 0u32;
    for g in &plan.gains {
        let (start, end) = (g.start.to_rfc3339(), g.end.to_rfc3339());
        let basis = ea_basis(&account, &g.appid, now.timestamp());
        repo::append_session_based(tx, &repo::NewSession { appid: &g.appid, start: &start, end: &end, minutes: g.minutes, source: Some("ea"), edited: false, kind: repo::KIND_AUTO, device: Some(g.device) }, Some(&basis))?;
        added += 1;
    }
    let b = bucket(Connector::Ea, user_id);
    let before = repo::owned_appids(tx, &b)?;
    let stored: HashMap<&str, i64> = plan.stored.iter().filter(|s| s.minutes >= 0).map(|s| (s.appid.as_str(), s.minutes)).collect();
    for g in &read.games {
        let appid = g.appid();
        let known = stored.get(appid.as_str()).copied().or_else(|| state.previous.get(&appid).copied().filter(|m| *m >= 0));
        tx.execute(
            "INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT(store_account, appid) DO UPDATE SET name = excluded.name, playtime_minutes = CASE WHEN ?5 THEN excluded.playtime_minutes ELSE owned_games.playtime_minutes END",
            params![b, appid, g.name, known.unwrap_or(0), known.is_some()],
        )?;
    }
    let listed: HashSet<String> = read.games.iter().map(EaGame::appid).collect();
    let remove_missing = read.complete && !listed.is_empty();
    for fact in psn_facts(&state, &account, &lifetime, &unreadable, remove_missing, now.timestamp()) {
        crate::session_events::emit(tx, fact, Some("ea"))?;
    }
    let mut removed = 0;
    if remove_missing {
        for a in before.iter().filter(|a| !listed.contains(*a)) {
            tx.execute("DELETE FROM owned_games WHERE store_account = ?1 AND appid = ?2", params![b, a])?;
            removed += 1;
        }
    }
    crate::console_events::reconcile(tx)?;
    repo::mirror_shared_games(tx, &b, &before)?;
    log::info!(
        "ea: {} games{}, {} with play time, {} without a total, {} sessions, {} capped, {} lower waiting, {removed} removed",
        read.games.len(),
        if remove_missing { "" } else { " (partial list, nothing removed)" },
        read.played.len(),
        unreadable.len(),
        plan.gains.len(),
        plan.capped,
        plan.lower
    );
    Ok(added)
}

/// One background or manual sync while the kept token lasts. A token past its end is not sent: the
/// person is asked for a new one (a refused sign-in, so automatic tries back off).
pub(crate) fn sync(conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
    ctx.go()?;
    let secret = read_secret(data_dir)?;
    if !ea::token_usable(secret.expires_at, ctx.now.timestamp()) {
        return Err(Failure::SignIn(crate::unofficial_connectors::SIGN_IN_WHY[6].into()));
    }
    let read = read_account(&ctx.net.ea, &secret.token, &|| ctx.go())?;
    ctx.go()?;
    let local = |e: rusqlite::Error| Failure::Local(e.to_string());
    let row = load_row(conn, Connector::Ea).map_err(local)?;
    let id = read.player.id.clone();
    let same = row.identity.as_deref().is_none_or(|i| i == id);
    let since = if same { row.last_sync.as_deref().and_then(parse_time) } else { None };
    let added = apply(conn, &id, &read, since, ctx.now).map_err(|e| Failure::Local(e.to_string()))?;
    if row.account.as_deref() != Some(id.as_str()) || !same {
        save_row(conn, Connector::Ea, &Row { account: Some(id.clone()), identity: Some(id), ..row }).map_err(local)?;
    }
    Ok(added)
}

/// Connects with what the person pasted from EA's token page: reads the account and keeps the token.
/// A reconnect to the same account keeps its baselines, so what was played while the token was dead is
/// still recorded; another account starts from its hours before Moth.
pub(crate) fn connect(conn: &mut Connection, data_dir: &Path, wiping: &Wiping, url: &str, pasted: &str, now: DateTime<Utc>) -> Result<u32, String> {
    let lang = repo::language(conn);
    let token = ea::clean_token(lang, pasted)?;
    let go = || if wiping.active() { Err(Failure::Wiping) } else { Ok(()) };
    let read = read_account(url, &token.access, &go).map_err(|f| match f {
        Failure::SignIn(_) => tr(lang, "EA didn't accept that token. Open EA's token page again and copy a fresh one."),
        other => other.connect_sentence(lang, Connector::Ea),
    })?;
    wiping.check()?;
    let id = read.player.id.clone();
    save_secret(data_dir, &EaSecret { token: token.access, user_id: id.clone(), expires_at: ea::expires_at(now.timestamp(), token.expires_in) }).map_err(|e| e.to_string())?;
    let old = load_row(conn, Connector::Ea).map_err(|e| e.to_string())?;
    let same = old.identity.as_deref().is_none_or(|i| i == id);
    let since = if same { old.last_sync.as_deref().and_then(parse_time) } else { None };
    crate::db::write_msg(conn, |tx| {
        apply_in(tx, &id, &read, since, now).map_err(|e| e.to_string())?;
        save_row(tx, Connector::Ea, &Row { account: Some(id.clone()), connected: true, last_sync: Some(now.to_rfc3339()), identity: Some(id.clone()), ..Default::default() }).map_err(|e| e.to_string())
    })?;
    Ok(read.games.len() as u32)
}

#[cfg(test)]
mod tests;
