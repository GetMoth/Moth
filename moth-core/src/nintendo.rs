//! The unofficial Nintendo Switch connector (Phase 15d): daily play time per game from the Nintendo
//! Switch Parental Controls service, read the way the open-source `nxapi` project reads it (Nintendo
//! publishes none of this). Pure: the sign-in link, the pasted link, parsing, and what each sync
//! records.
//!
//! - Sign-in: a Nintendo Account authorize link for the Parental Controls app (client
//!   `54789befb391a838`, PKCE S256). The person copies the "Select this person" link
//!   (`npf54789befb391a838://auth#session_token_code=…&state=…`) and pastes it back; Moth trades the
//!   code for a session token, and that for an access token whenever it syncs.
//! - Data: `GET https://api-lp1.pctl.srv.nintendo.net/moon/v1/users/<id>/devices`, then each device's
//!   `/v1/devices/<id>/daily_summaries`: per day, per player, minutes per app.
//! - What a sync records: one session per game per day on the Switch device, marked "from Nintendo".
//!   A day seen again with more minutes (today, while playing) replaces its session. A day is one console's
//!   one game's one date: two consoles playing the same game keep separate days.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use serde_json::Value;

use crate::unofficial::ParseError;

/// A game can't be played longer than a day in a day; a console's longer answer is not believed.
pub const MAX_DAY_SECONDS: i64 = 86_400;
/// The largest offset from UTC a time zone has (a little over 14 hours).
pub const MAX_OFFSET_SECONDS: i64 = 18 * 3600;

pub const CLIENT_ID: &str = "54789befb391a838";
pub const REDIRECT_URI: &str = "npf54789befb391a838://auth";
pub const SCOPE: &str = "openid user user.mii moonUser:administration moonDevice:create moonOwnedDevice:administration moonParentalControlSetting moonParentalControlSetting:update moonParentalControlSettingState moonPairingState moonSmartDevice:administration moonDailySummary moonMonthlySummary";
pub const ACCOUNTS: &str = "https://accounts.nintendo.com/connect/1.0.0";
pub const USER_URL: &str = "https://api.accounts.nintendo.com/2.0.0/users/me";
pub const MOON: &str = "https://api-lp1.pctl.srv.nintendo.net/moon";
/// What the Parental Controls app calls itself, as `nxapi` sends it.
pub const APP_VERSION: &str = "1.17.0";
pub const APP_BUILD: &str = "261";

/// The Nintendo Account sign-in link; `state` and `challenge` (base64url SHA-256 of the verifier) come
/// from the caller.
pub fn authorize_url(state: &str, challenge: &str) -> String {
    let mut u = url::Url::parse(&format!("{ACCOUNTS}/authorize")).expect("constant URL");
    u.query_pairs_mut()
        .append_pair("state", state)
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("client_id", CLIENT_ID)
        .append_pair("scope", SCOPE)
        .append_pair("response_type", "session_token_code")
        .append_pair("session_token_code_challenge", challenge)
        .append_pair("session_token_code_challenge_method", "S256")
        .append_pair("theme", "login_form");
    u.into()
}

/// The code in the pasted link, checked against the sign-in it came from.
pub fn code_from_link(lang: crate::i18n::Lang, pasted: &str, state: &str) -> Result<String, String> {
    let link = pasted.trim();
    let not_it = || crate::i18n::tr(lang, "That isn't the link from \"Select this person\". It starts with npf54789befb391a838://auth.");
    let rest = link.strip_prefix(REDIRECT_URI).ok_or_else(not_it)?;
    let params = rest.trim_start_matches('#').trim_start_matches('?');
    let pairs: HashMap<String, String> = url::form_urlencoded::parse(params.as_bytes()).into_owned().collect();
    if pairs.get("state").map(String::as_str) != Some(state) {
        return Err(crate::i18n::tr(lang, "That link belongs to another sign-in. Open the Nintendo sign-in again and copy the new link."));
    }
    pairs.get("session_token_code").filter(|c| !c.is_empty()).cloned().ok_or_else(not_it)
}

fn string(json: &str, key: &str) -> Option<String> {
    serde_json::from_str::<Value>(json).ok()?.get(key)?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

pub fn parse_session_token(json: &str) -> Option<String> {
    string(json, "session_token")
}

pub fn parse_access_token(json: &str) -> Option<String> {
    string(json, "access_token")
}

pub fn parse_user_id(json: &str) -> Option<String> {
    string(json, "id").filter(|id| id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The consoles on the account: (device id, its label).
pub fn parse_devices(json: &str) -> Result<Vec<(String, String)>, ParseError> {
    let v: Value = serde_json::from_str(json).map_err(|_| ParseError::NotJson)?;
    let items = v.get("items").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("the list of consoles had no items".into()))?;
    Ok(items
        .iter()
        .filter_map(|d| {
            let id = d.get("deviceId")?.as_str()?.to_string();
            let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            ok.then(|| (id, d.get("label").and_then(Value::as_str).unwrap_or("Switch").to_string()))
        })
        .collect())
}

/// One game on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayPlay {
    /// The console (its device id) the play was recorded on.
    pub device: String,
    pub date: NaiveDate,
    pub application_id: String,
    pub title: String,
    pub minutes: i64,
    /// The console's offset from UTC that day.
    pub offset_secs: i32,
}

impl DayPlay {
    pub fn appid(&self) -> String {
        format!("switch:{}", self.application_id.to_ascii_lowercase())
    }

    /// The session's span: the service gives a day's total, not when it was played, so it is placed
    /// from noon that day in the console's time zone, keeping it on the right date everywhere.
    pub fn span(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        let local_noon = self.date.and_hms_opt(12, 0, 0).expect("valid time");
        let offset = Duration::seconds(i64::from(self.offset_secs).clamp(-MAX_OFFSET_SECONDS, MAX_OFFSET_SECONDS));
        let noon = Utc.from_utc_datetime(&local_noon.checked_sub_signed(offset).unwrap_or(local_noon));
        let end = Duration::try_minutes(self.minutes.clamp(0, MAX_DAY_SECONDS / 60)).and_then(|d| noon.checked_add_signed(d));
        (noon, end.unwrap_or(noon))
    }
}

fn app_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Each day's minutes per game on one console (`device`), summed over its players (and play without a player).
pub fn parse_daily(device: &str, json: &str) -> Result<Vec<DayPlay>, ParseError> {
    let v: Value = serde_json::from_str(json).map_err(|_| ParseError::NotJson)?;
    let items = v.get("items").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("the daily summaries had no items".into()))?;
    let mut out = Vec::new();
    for day in items {
        let Some(date) = day.get("date").and_then(Value::as_str).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).filter(|d| (2000..=2200).contains(&d.year())) else { continue };
        let offset_secs = match day.get("timeZoneUtcOffsetSeconds") {
            None | Some(Value::Null) => 0,
            Some(v) => match v.as_i64().filter(|o| o.unsigned_abs() <= MAX_OFFSET_SECONDS as u64).and_then(|o| i32::try_from(o).ok()) {
                Some(o) => o,
                None => continue,
            },
        };
        let titles: HashMap<String, String> = day
            .get("playedApps")
            .and_then(Value::as_array)
            .map(|apps| apps.iter().filter_map(|a| Some((a.get("applicationId")?.as_str()?.to_string(), a.get("title")?.as_str()?.trim().to_string()))).collect())
            .unwrap_or_default();
        let mut seconds: HashMap<String, i64> = HashMap::new();
        let players = day.get("devicePlayers").and_then(Value::as_array).cloned().unwrap_or_default();
        for player in players.iter().chain(day.get("anonymousPlayer").filter(|a| !a.is_null())) {
            for app in player.get("playedApps").and_then(Value::as_array).into_iter().flatten() {
                let (Some(id), Some(secs)) = (app.get("applicationId").and_then(Value::as_str), app.get("playingTime").and_then(Value::as_i64)) else { continue };
                let total = seconds.entry(id.to_string()).or_default();
                *total = (*total + secs.clamp(0, MAX_DAY_SECONDS)).min(MAX_DAY_SECONDS);
            }
        }
        let mut games: Vec<DayPlay> = seconds
            .into_iter()
            .filter(|(id, secs)| app_id_ok(id) && *secs >= 60)
            .map(|(id, secs)| DayPlay { device: device.to_string(), date, title: titles.get(&id).cloned().unwrap_or_else(|| id.clone()), application_id: id, minutes: secs / 60, offset_secs })
            .collect();
        games.sort_by(|a, b| a.application_id.cmp(&b.application_id));
        out.extend(games);
    }
    Ok(out)
}

/// What a sync does with one day of one game, given the minutes already recorded for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DayChange {
    /// No session yet for this day.
    Add(DayPlay),
    /// The day grew since it was recorded (today, while playing): its session is replaced.
    Replace(DayPlay),
}

/// The console key of days recorded before consoles were told apart.
pub const UNKNOWN_CONSOLE: &str = "unknown";

/// What `changes` looks a day up by: console, date, application id.
pub type DayKey = (String, NaiveDate, String);

impl DayPlay {
    pub fn key(&self) -> DayKey {
        (self.device.clone(), self.date, self.application_id.clone())
    }
}

/// `recorded` maps (console, date, application id) to the minutes already saved.
pub fn changes(recorded: &HashMap<DayKey, i64>, days: &[DayPlay]) -> Vec<DayChange> {
    days.iter()
        .filter_map(|d| match recorded.get(&d.key()) {
            None => Some(DayChange::Add(d.clone())),
            Some(m) if d.minutes > *m => Some(DayChange::Replace(d.clone())),
            Some(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAILY: &str = r#"{"count":2,"updatedRecently":true,"items":[
        {"deviceId":"d1","date":"2026-10-15","playingTime":7200,"timeZoneUtcOffsetSeconds":7200,
         "playedApps":[{"applicationId":"0100F2C0115B6000","title":"The Legend of Zelda: Tears of the Kingdom","firstPlayDate":"2023-05-12"},{"applicationId":"01006F8002326000","title":"Animal Crossing: New Horizons","firstPlayDate":"2020-03-20"}],
         "devicePlayers":[{"playerId":"p1","nickname":"Mira","playingTime":5400,"playedApps":[{"applicationId":"0100F2C0115B6000","firstPlayDate":"2023-05-12","playingTime":5400}]}],
         "anonymousPlayer":{"playingTime":1830,"playedApps":[{"applicationId":"0100F2C0115B6000","playingTime":600},{"applicationId":"01006F8002326000","playingTime":1230}]}},
        {"deviceId":"d1","date":"2026-10-14","playingTime":30,"devicePlayers":[{"playedApps":[{"applicationId":"01006F8002326000","playingTime":30}]}],"anonymousPlayer":null}
    ]}"#;

    #[test]
    fn the_sign_in_link_and_the_pasted_link() {
        let url = authorize_url("st4te", "ch4ll");
        assert!(url.starts_with("https://accounts.nintendo.com/connect/1.0.0/authorize?state=st4te"));
        assert!(url.contains("client_id=54789befb391a838") && url.contains("session_token_code_challenge_method=S256"));
        assert_eq!(code_from_link(crate::i18n::Lang::English, "npf54789befb391a838://auth#session_state=x&session_token_code=c0de&state=st4te", "st4te").unwrap(), "c0de");
        assert!(code_from_link(crate::i18n::Lang::English, "npf54789befb391a838://auth#session_token_code=c0de&state=other", "st4te").unwrap_err().contains("another sign-in"));
        assert!(code_from_link(crate::i18n::Lang::English, "https://example.com", "st4te").is_err());
    }

    #[test]
    fn a_days_minutes_are_summed_over_players_and_short_plays_dropped() {
        let days = parse_daily("d1", DAILY).unwrap();
        assert_eq!(days.len(), 2, "30 seconds of Animal Crossing on the 14th isn't a session");
        let zelda = days.iter().find(|d| d.application_id == "0100F2C0115B6000").unwrap();
        assert_eq!((zelda.minutes, zelda.title.as_str(), zelda.appid()), (100, "The Legend of Zelda: Tears of the Kingdom", "switch:0100f2c0115b6000".to_string()));
        let (start, end) = zelda.span();
        assert_eq!(start.to_rfc3339(), "2026-10-15T10:00:00+00:00", "noon at UTC+2");
        assert_eq!((end - start).num_minutes(), 100);
        assert!(parse_daily("d1", "{}").is_err());
    }

    #[test]
    fn a_day_is_added_once_and_replaced_when_it_grew() {
        let days = parse_daily("d1", DAILY).unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let key = |app: &str| ("d1".to_string(), date, app.to_string());
        let recorded = HashMap::from([(key("0100F2C0115B6000"), 60), (key("01006F8002326000"), 20)]);
        let c = changes(&recorded, &days);
        assert_eq!(c.len(), 1);
        assert!(matches!(&c[0], DayChange::Replace(d) if d.minutes == 100));
        assert_eq!(changes(&HashMap::new(), &days).len(), 2);
    }

    #[test]
    fn two_consoles_playing_the_same_game_on_one_day_are_separate_days() {
        let one = parse_daily("d1", DAILY).unwrap();
        let two = parse_daily("d2", DAILY).unwrap();
        assert!(one.iter().all(|d| d.device == "d1") && two.iter().all(|d| d.device == "d2"));
        let recorded: HashMap<DayKey, i64> = one.iter().map(|d| (d.key(), d.minutes)).collect();
        assert!(changes(&recorded, &one).is_empty());
        let c = changes(&recorded, &two);
        assert_eq!(c.len(), 2, "the other console's days are new, not a repeat");
        assert!(c.iter().all(|c| matches!(c, DayChange::Add(_))));
    }

    #[test]
    fn extreme_numbers_from_the_service_never_panic_and_are_not_believed() {
        let huge = [i64::MAX, i64::MIN, 9_000_000_000_000_000_000, 86_400, 86_401, -1, 0, 60];
        for secs in huge {
            for offset in [i64::MAX, i64::MIN, 99_999, 64_800, -64_800, 7200, 0] {
                for date in ["2026-10-15", "9999-12-31", "262142-12-31", "0000-01-01", "1999-12-31", "2200-12-31"] {
                    let json = format!(
                        r#"{{"items":[{{"date":"{date}","timeZoneUtcOffsetSeconds":{offset},"devicePlayers":[{{"playedApps":[{{"applicationId":"A","playingTime":{secs}}}]}},{{"playedApps":[{{"applicationId":"A","playingTime":{secs}}}]}}],"anonymousPlayer":null}}]}}"#
                    );
                    for d in parse_daily("d1", &json).unwrap() {
                        let (start, end) = d.span();
                        assert!(d.minutes <= 1440 && end >= start, "{d:?}");
                    }
                }
            }
        }
        let wild = DayPlay { device: "d".into(), date: NaiveDate::MAX, application_id: "A".into(), title: "A".into(), minutes: i64::MAX, offset_secs: i32::MIN };
        let (start, end) = wild.span();
        assert!(end >= start);
        let negative = DayPlay { minutes: i64::MIN, date: NaiveDate::MIN, offset_secs: i32::MAX, ..wild };
        let _ = negative.span();
    }

    #[test]
    fn a_day_with_an_impossible_offset_is_skipped_not_placed_in_utc() {
        let json = |off: &str| format!(r#"{{"items":[{{"date":"2026-10-15","timeZoneUtcOffsetSeconds":{off},"devicePlayers":[{{"playedApps":[{{"applicationId":"A","playingTime":3600}}]}}]}}]}}"#);
        assert!(parse_daily("d", &json("99999")).unwrap().is_empty());
        assert!(parse_daily("d", &json("\"x\"")).unwrap().is_empty());
        assert_eq!(parse_daily("d", &json("-18000")).unwrap()[0].offset_secs, -18000);
        assert_eq!(parse_daily("d", &json("null")).unwrap().len(), 1);
    }

    #[test]
    fn an_answer_that_isnt_json_is_told_apart_from_one_of_the_wrong_shape() {
        assert_eq!(parse_daily("d1", "<html>captive portal</html>"), Err(ParseError::NotJson));
        assert_eq!(parse_devices(""), Err(ParseError::NotJson));
        assert!(matches!(parse_daily("d1", "{}"), Err(ParseError::Shape(_))));
        assert!(matches!(parse_devices("[]"), Err(ParseError::Shape(_))));
    }

    #[test]
    fn devices_and_tokens() {
        let devices = parse_devices(r#"{"count":1,"items":[{"deviceId":"ABC-123","label":"Mira's Switch"},{"deviceId":"../x"}]}"#).unwrap();
        assert_eq!(devices, [("ABC-123".to_string(), "Mira's Switch".to_string())]);
        assert_eq!(parse_session_token(r#"{"session_token":"S","code":"x"}"#).as_deref(), Some("S"));
        assert_eq!(parse_access_token(r#"{"access_token":"A","id_token":"I"}"#).as_deref(), Some("A"));
        assert_eq!(parse_user_id(r#"{"id":"abc123"}"#).as_deref(), Some("abc123"));
        assert!(parse_user_id(r#"{"id":"a/b"}"#).is_none());
    }
}
