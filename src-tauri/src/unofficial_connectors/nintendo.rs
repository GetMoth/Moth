use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use base64::Engine;
use chrono::{NaiveDate, Utc};
use moth_core::nintendo::{self, DayChange};
use moth_core::unofficial::Connector;
use rusqlite::{params, Connection, OptionalExtension};

use super::{bucket, client, json_text, load_row, read, read_secret, record, save_row, save_secret, text, Ctx, Failure, Net, Row, Secret, SIGN_IN_WHY};
use crate::console_events;
use crate::repo;
use crate::wiping::Wiping;

/// The sign-in in progress: its state and verifier, until the link is pasted back.
#[derive(Default)]
pub struct NintendoLogin(pub(super) Mutex<Option<(String, String)>>);

pub(super) fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub(super) fn random(n_bytes: usize) -> String {
    let mut bytes = vec![0u8; n_bytes];
    getrandom::fill(&mut bytes).expect("the operating system has no random numbers to give");
    b64url(&bytes)
}

fn nintendo_access(net: &Net, session_token: &str) -> Result<String, Failure> {
    let body = serde_json::json!({ "client_id": nintendo::CLIENT_ID, "session_token": session_token, "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer-session-token" });
    let resp = client(false)?.post(format!("{}/api/token", net.nintendo_accounts)).header("Accept", "application/json").json(&body).send();
    nintendo::parse_access_token(&json_text(text(resp, "the token exchange")?)?).ok_or_else(|| Failure::SignIn(SIGN_IN_WHY[2].into()))
}

fn moon_get(net: &Net, access: &str, path: &str) -> Result<String, Failure> {
    let ua = format!("moon_ANDROID/{} (com.nintendo.znma; build:{}; ANDROID 26)", nintendo::APP_VERSION, nintendo::APP_BUILD);
    let resp = client(true)?
        .get(format!("{}{path}", net.nintendo_moon))
        .bearer_auth(access)
        .header("X-Moon-App-Id", "com.nintendo.znma")
        .header("X-Moon-Os", "ANDROID")
        .header("X-Moon-Os-Version", "26")
        .header("X-Moon-Model", "")
        .header("X-Moon-TimeZone", "UTC")
        .header("X-Moon-Os-Language", "en-GB")
        .header("X-Moon-App-Language", "en-GB")
        .header("X-Moon-App-Display-Version", nintendo::APP_VERSION)
        .header("X-Moon-App-Internal-Version", nintendo::APP_BUILD)
        .header("User-Agent", ua)
        .send();
    text(resp, "Parental Controls")
}

fn recorded_days(conn: &Connection) -> rusqlite::Result<HashMap<nintendo::DayKey, i64>> {
    let mut stmt = conn.prepare("SELECT device, date, application_id, minutes FROM switch_play")?;
    let rows: Vec<(String, String, String, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(dev, d, a, m)| Some(((dev, NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()?, a), m))).collect())
}

/// Days recorded before consoles were told apart belong to the first console that shows them again.
fn adopt_unknown_days(conn: &Connection, days: &[nintendo::DayPlay]) -> rusqlite::Result<()> {
    for d in days {
        let exists: bool = conn.query_row("SELECT count(*) > 0 FROM switch_play WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![d.device, date_text(d), d.application_id], |r| r.get(0))?;
        if !exists {
            conn.execute(
                "UPDATE switch_play SET device = ?1 WHERE device = ?4 AND date = ?2 AND application_id = ?3",
                params![d.device, date_text(d), d.application_id, nintendo::UNKNOWN_CONSOLE],
            )?;
        }
    }
    Ok(())
}

fn date_text(d: &nintendo::DayPlay) -> String {
    d.date.format("%Y-%m-%d").to_string()
}

fn remove_sessions(conn: &Connection, window: &str, args: impl rusqlite::Params) -> rusqlite::Result<()> {
    let ids: Vec<i64> = conn.prepare(&format!("SELECT id FROM sessions WHERE {window}"))?.query_map(args, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in ids {
        crate::session_events::remove(conn, id).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    }
    Ok(())
}

/// The span a day is written at: the same game on two consoles on one day would start at the same noon, and
/// the day is found again by game and start, so the later one moves back whole seconds until the start is free.
fn free_span(conn: &Connection, appid: &str, start: chrono::DateTime<Utc>, end: chrono::DateTime<Utc>) -> rusqlite::Result<(String, String)> {
    for back in 0..=repo::MAX_START_NUDGE_SECONDS {
        let shift = chrono::Duration::seconds(back);
        let taken: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE appid = ?1 AND start = ?2)", params![appid, (start - shift).to_rfc3339()], |r| r.get(0))?;
        if !taken {
            return Ok(((start - shift).to_rfc3339(), (end - shift).to_rfc3339()));
        }
    }
    Ok((start.to_rfc3339(), end.to_rfc3339()))
}

/// Removes the session a grown day wrote last time: exactly the start stored for it, or, for a day
/// recorded before starts were stored, the unedited Nintendo sessions of that game in its noon window
/// that no other recorded day owns. Answers true when the person has taken the day over (edited,
/// moved, split or deleted that session in Year): nothing is removed then, and the day is not written
/// again.
fn replace_old_session(conn: &Connection, d: &nintendo::DayPlay, noon: chrono::DateTime<Utc>) -> rusqlite::Result<bool> {
    let stored: Option<String> = conn
        .query_row("SELECT start FROM switch_play WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![d.device, date_text(d), d.application_id], |r| r.get(0))
        .optional()?
        .flatten();
    match stored {
        Some(start) => {
            let ours: Option<bool> = conn.query_row("SELECT edited FROM sessions WHERE appid = ?1 AND start = ?2 AND source = 'nintendo'", params![d.appid(), start], |r| r.get(0)).optional()?;
            match ours {
                Some(false) => {
                    remove_sessions(conn, "appid = ?1 AND start = ?2 AND source = 'nintendo'", params![d.appid(), start])?;
                    Ok(false)
                }
                _ => Ok(true),
            }
        }
        None => {
            let low = (noon - chrono::Duration::seconds(repo::MAX_START_NUDGE_SECONDS)).to_rfc3339();
            let window = "appid = ?1 AND source = 'nintendo' AND start >= ?2 AND start <= ?3 AND start NOT IN (SELECT start FROM switch_play WHERE start IS NOT NULL)";
            let edited: i64 = conn.query_row(&format!("SELECT count(*) FROM sessions WHERE {window} AND edited = 1"), params![d.appid(), low, noon.to_rfc3339()], |r| r.get(0))?;
            if edited > 0 {
                return Ok(true);
            }
            remove_sessions(conn, window, params![d.appid(), low, noon.to_rfc3339()])?;
            Ok(false)
        }
    }
}

/// Applies daily summaries: one session per game per day per console on the Switch device. Answers
/// the number of sessions added or replaced; a day the person edited is only noted as seen.
pub fn apply_days(conn: &Connection, account: &str, days: &[nintendo::DayPlay]) -> anyhow::Result<u32> {
    crate::db::write(conn, |tx| {
    adopt_unknown_days(tx, days)?;
    let changes = nintendo::changes(&recorded_days(tx)?, days);
    let mut written_days = 0;
    for change in &changes {
        let (DayChange::Add(d) | DayChange::Replace(d)) = change;
        let (noon, end) = d.span();
        if matches!(change, DayChange::Replace(_)) && replace_old_session(tx, d, noon)? {
            tx.execute("UPDATE switch_play SET minutes = ?4 WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![d.device, date_text(d), d.application_id, d.minutes])?;
            continue;
        }
        written_days += 1;
        let (start, end) = free_span(tx, &d.appid(), noon, end)?;
        let basis = moth_core::events::derive::switch_basis(account, &d.device, d.date, &d.application_id);
        let written = repo::append_session_based(tx, &repo::NewSession { appid: &d.appid(), start: &start, end: &end, minutes: d.minutes as f64, source: Some("nintendo"), edited: false, kind: repo::KIND_AUTO, device: Some("Switch") }, Some(&basis))?;
        tx.execute(
            "INSERT INTO switch_play (device, date, application_id, minutes, start) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(device, date, application_id) DO UPDATE SET minutes = excluded.minutes, start = excluded.start",
            params![d.device, date_text(d), d.application_id, d.minutes, written],
        )?;
    }
    console_events::record_switch(tx, account, days, Utc::now().timestamp())?;
    let b = bucket(Connector::Nintendo, account);
    let mut games = repo::load_owned_games(tx, &b)?;
    for d in days {
        games.entry(d.appid()).or_insert_with(|| repo::OwnedGame { name: d.title.clone(), playtime_minutes: 0, installed: None });
    }
    repo::replace_owned_games(tx, &b, &games)?;
    Ok(written_days)
    })
}

pub(crate) fn sync_nintendo(conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Result<u32, Failure> {
    ctx.go()?;
    let secret = read_secret(data_dir, Connector::Nintendo)?;
    let access = nintendo_access(ctx.net, &secret.token)?;
    ctx.go()?;
    let devices = read(nintendo::parse_devices(&moon_get(ctx.net, &access, &format!("/v1/users/{}/devices", secret.user_id))?))?;
    let mut days = vec![];
    let mut images = vec![];
    for (id, _) in &devices {
        ctx.go()?;
        let body = moon_get(ctx.net, &access, &format!("/v1/devices/{id}/daily_summaries"))?;
        days.extend(read(nintendo::parse_daily(id, &body))?);
        images.extend(moth_core::connector_art::nintendo_images(&body));
    }
    ctx.go()?;
    crate::connector_art::remember(data_dir, &images);
    apply_days(conn, &secret.user_id, &days).map_err(|e| Failure::Local(e.to_string()))
}

pub(crate) fn connect_nintendo(conn: &mut Connection, data_dir: &Path, wiping: &Wiping, login: &NintendoLogin, pasted: &str) -> Result<u32, String> {
    connect_nintendo_via(&Net::live(), conn, data_dir, wiping, login, pasted)
}

pub(super) fn connect_nintendo_via(net: &Net, conn: &mut Connection, data_dir: &Path, wiping: &Wiping, login: &NintendoLogin, pasted: &str) -> Result<u32, String> {
    let lang = repo::language(conn);
    let (state, verifier) = login.0.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| moth_core::i18n::tr(lang, "Open the Nintendo sign-in first."))?;
    let code = nintendo::code_from_link(lang, pasted, &state)?;
    let fail = |f: Failure| f.connect_sentence(lang, Connector::Nintendo);
    let form = [("client_id", nintendo::CLIENT_ID), ("session_token_code", code.as_str()), ("session_token_code_verifier", verifier.as_str())];
    let resp = client(false).map_err(fail)?.post(format!("{}/api/session_token", net.nintendo_accounts)).header("Accept", "application/json").form(&form).send();
    let session = nintendo::parse_session_token(&text(resp, "the session token").map_err(fail)?).ok_or_else(|| moth_core::i18n::tr(lang, "Nintendo didn't accept that link. Open the sign-in again."))?;
    let access = nintendo_access(net, &session).map_err(fail)?;
    let resp = client(true).map_err(fail)?.get(&net.nintendo_user).bearer_auth(&access).header("Accept", "application/json").send();
    let user_id = nintendo::parse_user_id(&text(resp, "the account").map_err(fail)?).ok_or_else(|| moth_core::i18n::tr(lang, "Nintendo didn't say whose account it is."))?;
    wiping.check()?;
    save_secret(data_dir, Connector::Nintendo, &Secret { token: session, user_id: user_id.clone() }).map_err(|e| e.to_string())?;
    *login.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    save_row(conn, Connector::Nintendo, &Row { account: Some(user_id), connected: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let ctx = Ctx { net, wiping, now: Utc::now() };
    let added = match sync_nintendo(conn, data_dir, &ctx) {
        Ok(added) => added,
        Err(f) => {
            let sentence = f.sentence(lang, Connector::Nintendo);
            record(conn, Connector::Nintendo, Err(f));
            return Err(sentence);
        }
    };
    record(conn, Connector::Nintendo, Ok(added));
    let games = repo::load_owned_games(conn, &bucket(Connector::Nintendo, &load_row(conn, Connector::Nintendo).map_err(|e| e.to_string())?.account.unwrap_or_default())).map(|g| g.len()).unwrap_or(0);
    Ok(games as u32)
}
