//! Xbox Live with a Microsoft account (G5), the second Xbox route beside OpenXBL: the browser sign-in,
//! the token chain, the title history with last-played times, the lifetime minutes, and sessions that
//! log themselves by PlayStation's rule (`psn::plan`, folded from the console log). It is an
//! experimental connector (`Connector::XboxLive`), so it shares their switch, off switch, failure kinds,
//! backoff and "Can't read the game list". Unofficial and UNVERIFIED against a live account; see
//! src-tauri/README.md "Xbox with a Microsoft account". The pure half is `moth_core::xbox_live`.
//!
//! The Microsoft client id is built in from `xbox_client_id.txt` (empty by default): without one the
//! route doesn't show and nothing here is called.

use std::collections::HashMap;
use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use moth_core::events::console::{psn_facts, psn_fold};
use moth_core::events::derive::{xbox_account, xbox_basis};
use moth_core::i18n::{tr, Lang};
use moth_core::psn;
use moth_core::unofficial::{Connector, ParseError};
use moth_core::xbox::{self as core_xbox, XboxTitle};
use moth_core::xbox_live::{self as live, MsTokens, Xsts};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION};
use rusqlite::{params, Connection};
use serde_json::Value;

use crate::commands::AppState;
use crate::repo;
use crate::unofficial_connectors::{bucket, client, json_text, load_row, parse_time, read, read_secret, save_row, save_secret, text, text_capped, Ctx, Failure, Row, Secret};
use crate::wiping::Wiping;

const CLIENT_ID_FILE: &str = include_str!("../xbox_client_id.txt");
/// How long the browser sign-in may take.
const SIGN_IN_WAIT: Duration = Duration::from_secs(180);

/// The Microsoft client id this build signs in with; `None` hides the route.
pub fn client_id() -> Option<String> {
    live::client_id(CLIENT_ID_FILE)
}

pub fn available() -> bool {
    client_id().is_some()
}

/// Where the Microsoft and Xbox Live services are; tests point them at a local stub.
#[derive(Debug, Clone)]
pub struct XboxNet {
    pub token: String,
    pub user_auth: String,
    pub xsts: String,
    pub titlehub: String,
    pub userstats: String,
    pub achievements: String,
}

impl XboxNet {
    pub fn live() -> XboxNet {
        XboxNet { token: live::TOKEN_URL.into(), user_auth: live::USER_AUTH_URL.into(), xsts: live::XSTS_URL.into(), titlehub: live::TITLEHUB.into(), userstats: live::USERSTATS.into(), achievements: live::ACHIEVEMENTS.into() }
    }

    /// Every service under one stub address: `/token`, `/user`, `/xsts`, `/titlehub`, `/userstats`, `/achievements`.
    #[cfg(test)]
    pub fn at(base: &str) -> XboxNet {
        XboxNet { token: format!("{base}/token"), user_auth: format!("{base}/user"), xsts: format!("{base}/xsts"), titlehub: format!("{base}/titlehub"), userstats: format!("{base}/userstats"), achievements: format!("{base}/achievements") }
    }
}

// ---------------------------------------------------------------------------------------------
// Signing in
// ---------------------------------------------------------------------------------------------

/// Opens Microsoft's sign-in in the browser, waits for it to come back to the loopback address and
/// redeems the code; answers the refresh token `connect` starts from. Runs before any connector lock.
pub fn browser_sign_in(net: &XboxNet, state: &AppState, wiping: &Wiping) -> Result<String, String> {
    let lang = repo::language(&state.open()?);
    let client_id = client_id().ok_or_else(|| tr(lang, "Sign in with Microsoft isn't part of this build."))?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
        log::warn!("xbox: could not listen for the sign-in reason={}", moth_core::diag_log::value(&e.to_string()));
        tr(lang, "Moth could not listen for the sign-in.")
    })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://localhost:{port}/");
    let (verifier, challenge) = crate::loopback::pkce();
    let st = crate::loopback::state();
    crate::outer_env::open_url(&live::authorize_url(&client_id, &redirect, &st, &challenge))?;
    let (ok, not_ours) = (tr(lang, "Moth is signed in to Xbox. You can close this tab."), tr(lang, "Moth did not get a sign-in here."));
    let pages = crate::loopback::Pages { ok: &ok, not_ours: &not_ours };
    let code = crate::loopback::wait_for_code(&listener, &st, "Microsoft", &pages, SIGN_IN_WAIT, &|| wiping.active()).map_err(|e| {
        let e = e.to_string();
        if e.contains("refused") {
            tr(lang, "Microsoft refused the sign-in.")
        } else if wiping.active() {
            tr(lang, "Moth is deleting its data, so this was stopped.")
        } else {
            tr(lang, "The Microsoft sign-in wasn't finished in time. Try again.")
        }
    })?;
    let tokens = ms_token(net, &live::code_form(&client_id, &code, &redirect, &verifier)).map_err(|f| f.connect_sentence(lang, Connector::XboxLive))?;
    tokens.refresh.ok_or_else(|| tr(lang, "Microsoft gave no lasting sign-in. Try again."))
}

/// A call to Microsoft's token endpoint. A refused grant is a sign-in problem; anything else that
/// isn't a 200 is the network's (tried again later).
fn ms_token(net: &XboxNet, form: &[(&'static str, String)]) -> Result<MsTokens, Failure> {
    let resp = client(false)?.post(&net.token).form(form).send().map_err(|_| Failure::Unreachable)?;
    let status = resp.status().as_u16();
    let body = crate::bounded::text(resp, crate::bounded::SIGN_IN).map_err(|_| Failure::Unreachable)?;
    if (200..300).contains(&status) {
        return live::parse_ms_tokens(&json_text(body)?).ok_or_else(|| Failure::Changed("Microsoft's token answer had no access token".into()));
    }
    match (status, live::ms_error(&body)) {
        (400 | 401, Some(e)) if live::needs_sign_in(&e) => Err(Failure::SignIn(crate::unofficial_connectors::SIGN_IN_WHY[3].into())),
        (400 | 401, Some(e)) => {
            log::info!("xbox: the sign-in was refused reason={}", moth_core::diag_log::value(&e));
            Err(Failure::SignIn(crate::unofficial_connectors::SIGN_IN_WHY[4].into()))
        }
        (400 | 401, None) => Err(Failure::SignIn(crate::unofficial_connectors::SIGN_IN_WHY[4].into())),
        _ => Err(Failure::Unreachable),
    }
}

fn xbl_headers(contract: &'static str, auth: Option<&str>) -> Result<HeaderMap, Failure> {
    let mut h = HeaderMap::new();
    h.insert("x-xbl-contract-version", HeaderValue::from_static(contract));
    h.insert(ACCEPT, HeaderValue::from_static("application/json"));
    h.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US"));
    if let Some(auth) = auth {
        let mut v = HeaderValue::from_str(auth).map_err(|_| Failure::Changed("Xbox gave a sign-in Moth can't send".into()))?;
        v.set_sensitive(true);
        h.insert(AUTHORIZATION, v);
    }
    Ok(h)
}

/// The Microsoft access token → Xbox user token → XSTS token, which names the account (xuid).
fn xsts(net: &XboxNet, lang: Lang, ms_access: &str) -> Result<Xsts, Failure> {
    let http = client(false)?;
    let user = http.post(&net.user_auth).headers(xbl_headers("1", None)?).json(&live::user_token_body(ms_access)).send();
    let user_token = live::parse_user_token(&json_text(text(user, "the Xbox user token")?)?).ok_or_else(|| Failure::Changed("the Xbox user token answer had no token".into()))?;
    let resp = http.post(&net.xsts).headers(xbl_headers("1", None)?).json(&live::xsts_body(&user_token)).send().map_err(|_| Failure::Unreachable)?;
    if resp.status().as_u16() == 401 {
        let body = crate::bounded::text(resp, crate::bounded::SIGN_IN).unwrap_or_default();
        return Err(Failure::SignIn(live::xsts_refusal(lang, &body)));
    }
    live::parse_xsts(&json_text(text(Ok(resp), "the Xbox XSTS token")?)?).ok_or_else(|| Failure::Changed("the XSTS answer had no account".into()))
}

// ---------------------------------------------------------------------------------------------
// Reading the library
// ---------------------------------------------------------------------------------------------

/// What one read of the account gave.
#[derive(Debug, Clone, Default)]
pub struct XboxRead {
    /// The games (apps and other stores' games left out).
    pub titles: Vec<XboxTitle>,
    /// The games with a lifetime total, as the lifetime-minutes rule reads them.
    pub lifetime: Vec<psn::Title>,
    /// Games listed without a readable total: kept, never credited.
    pub unreadable: Vec<String>,
    /// No row of the history was skipped, so a game missing from it was removed.
    pub complete: bool,
    /// Each title's picture, for the cover cache (`connector_art`).
    pub images: Vec<(String, String)>,
}

fn titles(net: &XboxNet, xsts: &Xsts) -> Result<core_xbox::XboxList, Failure> {
    let resp = client(true)?.get(live::titlehub_url(&net.titlehub, &xsts.xuid)).headers(xbl_headers("2", Some(&xsts.header()))?).send();
    let body: Value = serde_json::from_str(&json_text(text_capped(resp, "the Xbox title history", crate::bounded::LIBRARY)?)?).map_err(|_| Failure::Unreachable)?;
    core_xbox::parse_titles(&body).ok_or_else(|| Failure::Changed("the Xbox title history had no titles list".into()))
}

fn minutes(net: &XboxNet, xsts: &Xsts, ids: &[String]) -> Result<HashMap<String, i64>, Failure> {
    let http = client(false)?;
    let mut out = HashMap::new();
    for batch in ids.chunks(core_xbox::MINUTES_BATCH) {
        let resp = http.post(live::minutes_url(&net.userstats)).headers(xbl_headers("2", Some(&xsts.header()))?).json(&core_xbox::minutes_batch_body(&xsts.xuid, batch)).send();
        let body: Value = serde_json::from_str(&json_text(text(resp, "the Xbox play time")?)?).map_err(|_| Failure::Unreachable)?;
        out.extend(read(core_xbox::parse_minutes_batch(&body).ok_or_else(|| ParseError::Shape("the Xbox play time had no stats list".into())))?);
    }
    Ok(out)
}

pub fn read_library(net: &XboxNet, xsts: &Xsts) -> Result<XboxRead, Failure> {
    let list = titles(net, xsts)?;
    let games: Vec<XboxTitle> = list.titles.into_iter().filter(core_xbox::is_library_game).collect();
    let ids: Vec<String> = games.iter().map(|t| t.title_id.clone()).collect();
    let played = if ids.is_empty() { HashMap::new() } else { minutes(net, xsts, &ids)? };
    let (lifetime, mut unreadable) = core_xbox::lifetime_titles(&games, &played);
    unreadable.extend(list.unreadable);
    Ok(XboxRead { titles: games, lifetime, unreadable, complete: list.skipped == 0, images: list.images })
}

// ---------------------------------------------------------------------------------------------
// What a read records
// ---------------------------------------------------------------------------------------------

/// Applies one read of account `xuid`: the gains since the account's last poll become sessions (source
/// `xbox`, device Xbox), the games and totals go to its `xboxlive:<xuid>` bucket, and the poll is
/// recorded on the console log (`console:xbox:<xuid>`), so another device folds the same baselines and
/// never counts a gain twice. Games missing from a whole, non-empty history are removed from the
/// bucket. Answers the number of new sessions.
pub fn apply(conn: &Connection, xuid: &str, read: &XboxRead, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    crate::db::write(conn, |tx| apply_in(tx, xuid, read, since, now))
}

fn apply_in(tx: &Connection, xuid: &str, read: &XboxRead, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<u32> {
    let account = xbox_account(xuid);
    let state = psn_fold(&crate::session_events::load_target(tx, &format!("console:{account}"))?, &account);
    let plan = psn::plan(&state.previous, &state.lower, &read.lifetime, &read.unreadable, since, now);
    let mut added = 0u32;
    for g in &plan.gains {
        let (start, end) = (g.start.to_rfc3339(), g.end.to_rfc3339());
        let basis = xbox_basis(&account, &g.appid, now.timestamp());
        repo::append_session_based(tx, &repo::NewSession { appid: &g.appid, start: &start, end: &end, minutes: g.minutes, source: Some("xbox"), edited: false, kind: repo::KIND_AUTO, device: Some(g.device) }, Some(&basis))?;
        added += 1;
    }
    let b = bucket(Connector::XboxLive, xuid);
    let before = repo::owned_appids(tx, &b)?;
    let stored: HashMap<&str, i64> = plan.stored.iter().filter(|s| s.minutes >= 0).map(|s| (s.appid.as_str(), s.minutes)).collect();
    for t in &read.titles {
        let appid = core_xbox::appid(t);
        let known = stored.get(appid.as_str()).copied().or_else(|| state.previous.get(&appid).copied().filter(|m| *m >= 0));
        tx.execute(
            "INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT(store_account, appid) DO UPDATE SET name = excluded.name, playtime_minutes = CASE WHEN ?5 THEN excluded.playtime_minutes ELSE owned_games.playtime_minutes END",
            params![b, appid, t.name, known.unwrap_or(0), known.is_some()],
        )?;
    }
    let listed: std::collections::HashSet<String> = read.titles.iter().map(core_xbox::appid).chain(read.unreadable.iter().cloned()).collect();
    let remove_missing = read.complete && !listed.is_empty();
    for fact in psn_facts(&state, &account, &read.lifetime, &read.unreadable, remove_missing, now.timestamp()) {
        crate::session_events::emit(tx, fact, Some("xbox"))?;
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
        "xbox live: {} games{}, {} without a total, {} sessions, {} capped, {} lower waiting, {removed} removed",
        read.titles.len(),
        if remove_missing { "" } else { " (partial list, nothing removed)" },
        read.unreadable.len(),
        plan.gains.len(),
        plan.capped,
        plan.lower
    );
    Ok(added)
}

/// The account's per-title achievement lists (G4) and counts, straight from Xbox Live; best effort.
fn achievements(net: &XboxNet, xsts: &Xsts, data_dir: &Path, titles: &[XboxTitle], wiping: &Wiping) {
    use crate::console_achievements::{miss_of, Miss, Pace};
    if wiping.active() {
        return;
    }
    let today = chrono::Local::now().date_naive().to_string();
    if let Err(e) = crate::xbox::save_achievements(data_dir, titles, &today) {
        log::warn!("xbox live: achievement counts not saved: {e:#}");
    }
    let Ok(http) = client(false) else { return };
    let page = |title_id: &str, next: Option<&str>| -> Result<Value, Miss> {
        let mut query = vec![("titleId", title_id.to_string()), ("maxItems", "1000".to_string())];
        if let Some(token) = next {
            query.push(("continuationToken", token.to_string()));
        }
        let resp = http.get(live::achievements_url(&net.achievements, &xsts.xuid)).headers(xbl_headers("2", Some(&xsts.header())).map_err(|_| Miss::Failed)?).query(&query).send().map_err(|_| Miss::Failed)?;
        if !resp.status().is_success() {
            return Err(miss_of(resp.status().as_u16()));
        }
        crate::bounded::json(resp, crate::bounded::PAGE).map_err(|_| Miss::Failed)
    };
    match crate::console_achievements::xbox(&page, data_dir, titles, &today, Pace::CONSOLE, &|| wiping.active()) {
        Ok(out) => log::info!("xbox live achievements: {} lists, {} failed{}", out.written, out.failed, out.stopped.map(|s| format!(", stopped: {s}")).unwrap_or_default()),
        Err(e) => log::warn!("xbox live achievements not saved: {e:#}"),
    }
}

fn no_client(lang: Lang) -> Failure {
    Failure::Waiting(tr(lang, "Sign in with Microsoft isn't part of this build."))
}

/// One background or manual sync: renew the sign-in (keeping the rotated refresh token), read the
/// account, record what it gained since the last good sync. A different account than before starts
/// from its hours before Moth.
pub(crate) fn sync(conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
    let client_id = client_id().ok_or_else(|| no_client(repo::language(conn)))?;
    sync_with(conn, data_dir, ctx, &client_id)
}

fn sync_with(conn: &mut Connection, data_dir: &Path, ctx: &Ctx, client_id: &str) -> Result<u32, Failure> {
    ctx.go()?;
    let lang = repo::language(conn);
    let secret = read_secret(data_dir, Connector::XboxLive)?;
    let ms = ms_token(&ctx.net.xbox, &live::refresh_form(client_id, &secret.token))?;
    ctx.go()?;
    if let Some(refresh) = &ms.refresh {
        save_secret(data_dir, Connector::XboxLive, &Secret { token: refresh.clone(), user_id: secret.user_id.clone() }).map_err(|e| Failure::Local(e.to_string()))?;
    }
    let xsts = xsts(&ctx.net.xbox, lang, &ms.access)?;
    ctx.go()?;
    let read = read_library(&ctx.net.xbox, &xsts)?;
    ctx.go()?;
    crate::connector_art::remember(data_dir, &read.images);
    let row = load_row(conn, Connector::XboxLive).map_err(|e| Failure::Local(e.to_string()))?;
    let same = row.identity.as_deref().is_none_or(|i| i == xsts.xuid);
    let since = if same { row.last_sync.as_deref().and_then(parse_time) } else { None };
    let added = apply(conn, &xsts.xuid, &read, since, ctx.now).map_err(|e| Failure::Local(e.to_string()))?;
    if row.account.as_deref() != Some(xsts.xuid.as_str()) || !same {
        save_row(conn, Connector::XboxLive, &Row { account: Some(xsts.xuid.clone()), identity: Some(xsts.xuid.clone()), ..row }).map_err(|e| Failure::Local(e.to_string()))?;
    }
    achievements(&ctx.net.xbox, &xsts, data_dir, &read.titles, ctx.wiping);
    Ok(added)
}

/// The first sign-in (or a reconnect): renew from the refresh token the browser sign-in gave, read the
/// account and keep the sign-in. A reconnect to the same account keeps its baselines, so what was played
/// while it was disconnected is still recorded; another account starts from its hours before Moth.
pub(crate) fn connect(conn: &mut Connection, data_dir: &Path, wiping: &Wiping, net: &XboxNet, refresh: &str) -> Result<u32, String> {
    let lang = repo::language(conn);
    let client_id = client_id().ok_or_else(|| tr(lang, "Sign in with Microsoft isn't part of this build."))?;
    connect_with(conn, data_dir, wiping, net, &client_id, refresh, Utc::now())
}

fn connect_with(conn: &mut Connection, data_dir: &Path, wiping: &Wiping, net: &XboxNet, client_id: &str, refresh: &str, now: DateTime<Utc>) -> Result<u32, String> {
    let lang = repo::language(conn);
    let fail = |f: Failure| f.connect_sentence(lang, Connector::XboxLive);
    let ms = ms_token(net, &live::refresh_form(client_id, refresh)).map_err(fail)?;
    let xsts = xsts(net, lang, &ms.access).map_err(fail)?;
    let read = read_library(net, &xsts).map_err(fail)?;
    wiping.check()?;
    crate::connector_art::remember(data_dir, &read.images);
    save_secret(data_dir, Connector::XboxLive, &Secret { token: ms.refresh.clone().unwrap_or_else(|| refresh.to_string()), user_id: xsts.xuid.clone() }).map_err(|e| e.to_string())?;
    let old = load_row(conn, Connector::XboxLive).map_err(|e| e.to_string())?;
    let same = old.identity.as_deref().is_none_or(|i| i == xsts.xuid);
    let since = if same { old.last_sync.as_deref().and_then(parse_time) } else { None };
    crate::db::write_msg(conn, |tx| {
        apply_in(tx, &xsts.xuid, &read, since, now).map_err(|e| e.to_string())?;
        save_row(tx, Connector::XboxLive, &Row { account: Some(xsts.xuid.clone()), connected: true, last_sync: Some(now.to_rfc3339()), identity: Some(xsts.xuid.clone()), ..Default::default() }).map_err(|e| e.to_string())
    })?;
    achievements(net, &xsts, data_dir, &read.titles, wiping);
    Ok(read.titles.len() as u32)
}

#[cfg(test)]
mod tests;
