//! The unofficial PlayStation connector (Phase 15c): Sony's PlayStation App play history, read the
//! way the open-source `psn-api` library reads it (Sony publishes none of this). Pure: parsing and the
//! rule for what each sync records.
//!
//! - Sign-in: the person pastes the 64-character `npsso` from `ca.account.sony.com/api/v1/ssocookie`.
//!   `GET …/authz/v3/oauth/authorize` with it as a cookie answers a redirect whose `?code=` is
//!   exchanged at `…/oauth/token` for an access and refresh token.
//! - Titles: `GET https://m.np.playstation.com/api/gamelist/v2/users/me/titles` (paged by
//!   `offset`/`nextOffset`), each with `titleId`, `name`, `category`, `playDuration` (ISO 8601) and
//!   `lastPlayedDateTime`.
//! - What a sync records (Nenad, 2026-10-16): the first time a title is seen, its lifetime minutes are
//!   its hours from before Moth (no session); after that, what it gained since the last sync becomes
//!   one dated session ending when it was last played. A total that went down records nothing and does
//!   not lower the stored total until a second sync confirms it. A title first seen after the previous
//!   sync, last played after it, is play with Moth. No gain is larger than the time since the last sync.
//! - The same rule serves Xbox Live's lifetime minutes (`xbox_live.rs`, G5): an Xbox title is a `Title`
//!   whose `category` is `XBOX_CATEGORY`, so its appid is `xbox:<titleId>` and its device "Xbox". One rule,
//!   one fold (`events::console::psn_fold`), two consoles. The EA app's lifetime seconds (`ea.rs`, G9)
//!   go the same way under `EA_CATEGORY`: appid `ea:<game slug>`, device "PC".

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

use crate::unofficial::ParseError;

pub const AUTH_BASE: &str = "https://ca.account.sony.com/api/authz/v3/oauth";
pub const CLIENT_ID: &str = "09515159-7237-4370-9b40-3806e67c0891";
pub const REDIRECT_URI: &str = "com.scee.psxandroid.scecompcall://redirect";
pub const SCOPE: &str = "psn:mobile.v2.core psn:clientapp";
/// The app's public client credential, as `psn-api` sends it (not a secret of the person's).
pub const BASIC_AUTH: &str = "Basic MDk1MTUxNTktNzIzNy00MzcwLTliNDAtMzgwNmU2N2MwODkxOnVjUGprYTV0bnRCMktxc1A=";
pub const TITLES_URL: &str = "https://m.np.playstation.com/api/gamelist/v2/users/me/titles";
pub const PAGE: u32 = 200;
/// Most pages one sync reads; a list that goes on past them is partial and never deletes games.
pub const MAX_PAGES: u32 = 50;
/// The most lifetime minutes believed for one title (100 000 hours); anything above is not read.
pub const MAX_LIFETIME_MINUTES: i64 = 6_000_000;
/// How far a gain may exceed the time since the last sync: Sony's totals lag a little.
pub const GAIN_SLACK_MINUTES: i64 = 60;

/// The pasted token, trimmed of the `{"npsso":"…"}` around it if the whole line was copied.
pub fn clean_npsso(pasted: &str) -> Result<String, String> {
    let t = pasted.trim();
    let t = serde_json::from_str::<Value>(t).ok().and_then(|v| v.get("npsso")?.as_str().map(String::from)).unwrap_or_else(|| t.trim_matches('"').to_string());
    if t.len() == 64 && t.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(t)
    } else {
        Err(crate::i18n::i18n_key("That isn't a sign-in token: it's 64 letters and digits, from the token page after you sign in.").into())
    }
}

pub fn authorize_url() -> String {
    let mut u = url::Url::parse(&format!("{AUTH_BASE}/authorize")).expect("constant URL");
    u.query_pairs_mut()
        .append_pair("access_type", "offline")
        .append_pair("client_id", CLIENT_ID)
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPE);
    u.into()
}

/// The access code in the authorize redirect's `Location` (`…://redirect/?code=v3.XXXX&cid=…`).
pub fn code_from_location(location: &str) -> Option<String> {
    let query = location.split_once('?')?.1;
    url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == "code").map(|(_, v)| v.into_owned()).filter(|c| !c.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// Seconds the access token lasts.
    pub expires_in: i64,
}

pub fn parse_tokens(json: &str) -> Option<Tokens> {
    let v: Value = serde_json::from_str(json).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty()).map(String::from);
    Some(Tokens { access: s("access_token")?, refresh: s("refresh_token")?, expires_in: v.get("expires_in").and_then(Value::as_i64).unwrap_or(3600) })
}

/// Whole minutes in an ISO 8601 duration like `PT228H56M33S` (or `P1DT2H`).
pub fn duration_minutes(iso: &str) -> Option<i64> {
    let rest = iso.strip_prefix('P')?;
    let (days, time) = match rest.split_once('T') {
        Some((d, t)) => (d, t),
        None => (rest, ""),
    };
    let mut secs: f64 = 0.0;
    let mut take = |part: &str, units: &[(char, f64)]| -> Option<()> {
        let mut num = String::new();
        for c in part.chars() {
            if c.is_ascii_digit() || c == '.' {
                num.push(c);
            } else {
                let mult = units.iter().find(|(u, _)| *u == c)?.1;
                secs += num.parse::<f64>().ok()? * mult;
                num.clear();
            }
        }
        num.is_empty().then_some(())
    };
    take(days, &[('D', 86_400.0), ('W', 604_800.0)])?;
    take(time, &[('H', 3600.0), ('M', 60.0), ('S', 1.0)])?;
    let minutes = (secs / 60.0).floor();
    (minutes.is_finite() && (0.0..=MAX_LIFETIME_MINUTES as f64).contains(&minutes)).then_some(minutes as i64)
}

/// The `category` of an Xbox Live title run through the same rule (Sony's own categories are
/// `ps4_game`, `ps5_native_game`...).
pub const XBOX_CATEGORY: &str = "xbox";

/// The `category` of an EA app game run through the same rule (G9); its `title_id` is the game's slug.
pub const EA_CATEGORY: &str = "ea";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub title_id: String,
    pub name: String,
    /// `ps4_game`, `ps5_native_game`..., `XBOX_CATEGORY` for an Xbox Live title, or `EA_CATEGORY` for an
    /// EA app game.
    pub category: String,
    pub minutes: i64,
    pub last_played: Option<DateTime<Utc>>,
}

impl Title {
    pub fn appid(&self) -> String {
        if self.is_xbox() {
            format!("xbox:{}", self.title_id)
        } else if self.is_ea() {
            format!("ea:{}", self.title_id)
        } else {
            format!("ps:{}", self.title_id.to_ascii_lowercase())
        }
    }

    pub fn is_xbox(&self) -> bool {
        self.category == XBOX_CATEGORY
    }

    pub fn is_ea(&self) -> bool {
        self.category == EA_CATEGORY
    }

    /// The device its play counts on.
    pub fn device(&self) -> &'static str {
        if self.is_xbox() {
            "Xbox"
        } else if self.is_ea() {
            crate::devices::PC
        } else if self.category.starts_with("ps4") {
            "PS4"
        } else {
            "PS5"
        }
    }
}

fn title_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// One page of titles, the next page's offset, and the titles whose play time couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    pub titles: Vec<Title>,
    pub next: Option<u32>,
    /// Appids of titles with a missing or garbled `playDuration` or no name: left out of `titles`,
    /// since they can't be used, but still on the list (never treated as removed).
    pub unreadable: Vec<String>,
    /// Rows with no usable title id at all: they can't be matched to anything Moth holds, so a list
    /// that had any is not trusted to say what was removed.
    pub skipped: usize,
    /// The picture each title's row named (`connector_art::psn_images`), by appid.
    pub images: Vec<(String, String)>,
}

pub fn parse_titles(json: &str) -> Result<Page, ParseError> {
    let v: Value = serde_json::from_str(json).map_err(|_| ParseError::NotJson)?;
    let rows = v.get("titles").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("the play history had no titles list".into()))?;
    let mut page = Page::default();
    for r in rows {
        let Some(title_id) = r.get("titleId").and_then(Value::as_str).filter(|id| title_id_ok(id)).map(String::from) else {
            page.skipped += 1;
            continue;
        };
        let Some(name) = r.get("name").or_else(|| r.get("localizedName")).and_then(Value::as_str).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) else {
            page.unreadable.push(format!("ps:{}", title_id.to_ascii_lowercase()));
            continue;
        };
        let last_played = r.get("lastPlayedDateTime").and_then(Value::as_str).and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|d| d.with_timezone(&Utc));
        let category = r.get("category").and_then(Value::as_str).unwrap_or("unknown").to_string();
        match r.get("playDuration").and_then(Value::as_str).and_then(duration_minutes) {
            Some(minutes) => page.titles.push(Title { title_id, name, category, minutes, last_played }),
            None => page.unreadable.push(format!("ps:{}", title_id.to_ascii_lowercase())),
        }
    }
    page.next = v.get("nextOffset").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    page.images = crate::connector_art::psn_images(json);
    Ok(page)
}

/// The account a sign-in belongs to, from the claims of its access token: only the stable account
/// claims count (`sub` may differ between sign-ins, so it is never an identity; unknown never wipes).
pub fn account_from_claims(claims: &Value) -> Option<String> {
    ["account_id", "user_id"].iter().find_map(|k| match claims.get(*k)? {
        Value::String(s) if !s.is_empty() && s.len() <= 64 => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// A session a sync records: the gain since the last sync, ending when the title was last played.
#[derive(Debug, Clone, PartialEq)]
pub struct Gain {
    pub appid: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub minutes: f64,
    pub device: &'static str,
}

/// What a sync stores for one title: its total (also what the Library shows) and, when the title
/// reported less than before, that lower reading awaiting a second sync's confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub appid: String,
    pub minutes: i64,
    pub lower: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub gains: Vec<Gain>,
    pub stored: Vec<Stored>,
    /// Gains cut to the time since the last sync.
    pub capped: usize,
    /// Titles first seen since the last sync and played after it: recorded as play with Moth.
    pub new_play: usize,
    /// Totals that went down and are waiting for a second sync to agree.
    pub lower: usize,
    /// Minutes PlayStation counted that the rules above left out, for the person to count or not.
    pub cuts: Vec<Cut>,
}

/// Time PlayStation reports that no session holds: a gain cut to the time since the last sync, or the
/// recent play of a title first seen with more hours than that time could hold. Counting it would add
/// a session of `extra` minutes ending at `end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    pub appid: String,
    pub extra: i64,
    pub end: DateTime<Utc>,
    pub device: &'static str,
    pub first_seen: bool,
}

fn gain(t: &Title, minutes: i64, since: Option<DateTime<Utc>>, now: DateTime<Utc>, plan: &mut Plan) {
    let allowed = since.map(|s| (now - s).num_minutes().max(0).saturating_add(GAIN_SLACK_MINUTES));
    let m = allowed.map_or(minutes, |a| minutes.min(a));
    let end = t.last_played.unwrap_or(now).min(now);
    if m < minutes {
        plan.capped += 1;
        let held = Duration::try_minutes(m).and_then(|d| end.checked_sub_signed(d));
        plan.cuts.push(Cut { appid: t.appid(), extra: minutes - m, end: held.unwrap_or(end), device: t.device(), first_seen: false });
    }
    let Some(start) = (m > 0).then(|| Duration::try_minutes(m)).flatten().and_then(|d| end.checked_sub_signed(d)) else { return };
    plan.gains.push(Gain { appid: t.appid(), start, end, minutes: m as f64, device: t.device() });
}

/// The stored total of a title that was listed but whose play time isn't known (unreadable, out of
/// range, or a corrupt stored value): it is never a brand-new title, and its next readable total is
/// taken as a baseline without crediting play.
pub const UNKNOWN_MINUTES: i64 = -1;

/// What a sync records for each title. `previous` is each appid's stored minutes, `lower` a lower
/// reading seen once, `unreadable` the titles on the list whose total couldn't be read, `since` the
/// last successful sync. A title not seen before is its hours before Moth, unless it was last played
/// after `since` and its whole total fits in the time since (a genuinely new game). A title that
/// gained time records one session, no longer than the time since `since`. A lower total changes
/// nothing until a second sync reads it again (not lower than the first reading), so one bad answer
/// can't reset a title's baseline. A total outside 0..=`MAX_LIFETIME_MINUTES` is not believed; a
/// title listed without a believable total, or whose stored total is corrupt, is `UNKNOWN_MINUTES`
/// until it reads fine, and then gets a baseline without any credit.
pub fn plan(previous: &HashMap<String, i64>, lower: &HashMap<String, i64>, titles: &[Title], unreadable: &[String], since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Plan {
    let believable = |m: i64| (0..=MAX_LIFETIME_MINUTES).contains(&m);
    let mut best: Vec<(Title, i64)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut doubtful: Vec<String> = unreadable.to_vec();
    for t in titles {
        if !believable(t.minutes) {
            doubtful.push(t.appid());
            continue;
        }
        match index.get(&t.appid()) {
            Some(&i) => {
                let slot = &mut best[i];
                slot.1 = slot.1.max(t.minutes);
                slot.0.last_played = slot.0.last_played.max(t.last_played);
            }
            None => {
                index.insert(t.appid(), best.len());
                best.push((t.clone(), t.minutes));
            }
        }
    }
    let mut plan = Plan::default();
    for (t, minutes) in best {
        let appid = t.appid();
        let stored = |minutes, lower| Stored { appid: appid.clone(), minutes, lower };
        match previous.get(&appid).copied() {
            None => {
                let fits = since.is_some_and(|s| minutes <= (now - s).num_minutes().max(0).saturating_add(GAIN_SLACK_MINUTES));
                if fits && since.is_some_and(|s| t.last_played.is_some_and(|p| p > s)) {
                    plan.new_play += 1;
                    gain(&t, minutes, since, now, &mut plan);
                } else if let Some(window) = since.filter(|s| t.last_played.is_some_and(|p| p > *s)).map(|s| (now - s).num_minutes().max(0).min(minutes)).filter(|w| *w > 0) {
                    plan.cuts.push(Cut { appid: appid.clone(), extra: window, end: t.last_played.unwrap_or(now).min(now), device: t.device(), first_seen: true });
                }
                plan.stored.push(stored(minutes, None));
            }
            Some(old) if !believable(old) => plan.stored.push(stored(minutes, None)),
            Some(old) if minutes >= old => {
                if minutes > old {
                    gain(&t, minutes - old, since, now, &mut plan);
                }
                plan.stored.push(stored(minutes, None));
            }
            Some(old) => match lower.get(&appid) {
                Some(seen) if minutes >= *seen => plan.stored.push(stored(minutes, None)),
                _ => {
                    plan.lower += 1;
                    plan.stored.push(stored(old, Some(minutes)));
                }
            },
        }
    }
    for appid in doubtful {
        if !previous.contains_key(&appid) && !plan.stored.iter().any(|s| s.appid == appid) {
            plan.stored.push(Stored { appid, minutes: UNKNOWN_MINUTES, lower: None });
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_token_is_64_letters_and_digits_even_pasted_with_its_json() {
        let token = "a".repeat(32) + &"7".repeat(32);
        assert_eq!(clean_npsso(&format!("  {token} ")).unwrap(), token);
        assert_eq!(clean_npsso(&format!("{{\"npsso\":\"{token}\"}}")).unwrap(), token);
        assert!(clean_npsso("short").is_err());
        assert!(clean_npsso(&"x".repeat(63)).is_err());
    }

    #[test]
    fn the_access_code_comes_from_the_redirect() {
        assert_eq!(code_from_location("com.scee.psxandroid.scecompcall://redirect/?code=v3.AbC123&cid=x").as_deref(), Some("v3.AbC123"));
        assert_eq!(code_from_location("https://ca.account.sony.com/login"), None);
        assert!(authorize_url().contains("client_id=09515159-7237-4370-9b40-3806e67c0891"));
        let t = parse_tokens(r#"{"access_token":"A","refresh_token":"R","expires_in":3599}"#).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_str(), t.expires_in), ("A", "R", 3599));
        assert!(parse_tokens(r#"{"error":"invalid_grant"}"#).is_none());
    }

    #[test]
    fn an_xbox_title_runs_through_the_same_rule_under_its_own_appid_and_device() {
        let x = Title { title_id: "1717113201".into(), name: "Sea of Thieves".into(), category: XBOX_CATEGORY.into(), minutes: 700, last_played: Some(played()) };
        assert_eq!((x.appid().as_str(), x.device()), ("xbox:1717113201", "Xbox"));
        let p = plan(&HashMap::from([("xbox:1717113201".to_string(), 600)]), &HashMap::new(), &[x], &[], None, now());
        assert_eq!((p.gains.len(), p.gains[0].appid.as_str(), p.gains[0].minutes, p.gains[0].device), (1, "xbox:1717113201", 100.0, "Xbox"));
    }

    #[test]
    fn durations_are_read_to_the_minute() {
        assert_eq!(duration_minutes("PT228H56M33S"), Some(228 * 60 + 56));
        assert_eq!(duration_minutes("PT45S"), Some(0));
        assert_eq!(duration_minutes("P1DT2H"), Some(26 * 60));
        assert_eq!(duration_minutes("PT1.5H"), Some(90));
        assert_eq!(duration_minutes("228:56"), None);
    }

    #[test]
    fn titles_are_parsed_with_their_device_and_paging() {
        let json = r#"{"titles":[
            {"titleId":"PPSA01234_00","name":"Elden Ring","category":"ps5_native_game","playDuration":"PT10H5M","lastPlayedDateTime":"2026-10-15T21:00:00.000Z"},
            {"titleId":"CUSA01433_00","name":"Rocket League®","category":"ps4_game","playDuration":"PT2H"},
            {"titleId":"../x","name":"Bad","playDuration":"PT1H"}
        ],"nextOffset":200,"totalItemCount":350}"#;
        let Page { titles, next, unreadable, skipped, .. } = parse_titles(json).unwrap();
        assert_eq!((titles.len(), unreadable.len(), skipped), (2, 0, 1));
        assert_eq!((titles[0].appid(), titles[0].minutes, titles[0].device()), ("ps:ppsa01234_00".to_string(), 605, "PS5"));
        assert_eq!(titles[1].device(), "PS4");
        assert_eq!(next, Some(200));
        assert_eq!(parse_titles("{}"), Err(ParseError::Shape("the play history had no titles list".into())));
        assert_eq!(parse_titles("<html>"), Err(ParseError::NotJson));
    }

    #[test]
    fn a_row_that_cannot_be_read_is_still_on_the_list_when_it_has_an_id() {
        let json = r#"{"titles":[
            {"titleId":"PPSA01234_00","name":"","category":"ps5_native_game","playDuration":"PT10H5M"},
            {"titleId":"CUSA01433_00","category":"ps4_game","playDuration":"PT2H"},
            {"titleId":"CUSA00001_00","name":"  ","localizedName":"","playDuration":"PT1H"},
            {"titleId":"","name":"No id","playDuration":"PT1H"},
            {"name":"Missing id"},
            {"titleId":"bad id!","name":"Odd","playDuration":"PT1H"}
        ]}"#;
        let page = parse_titles(json).unwrap();
        assert!(page.titles.is_empty());
        assert_eq!(page.unreadable, ["ps:ppsa01234_00", "ps:cusa01433_00", "ps:cusa00001_00"]);
        assert_eq!(page.skipped, 3);
    }

    fn t(id: &str, minutes: i64, played: Option<DateTime<Utc>>) -> Title {
        Title { title_id: id.into(), name: id.into(), category: "ps5_native_game".into(), minutes, last_played: played }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 16, 12, 0, 0).unwrap()
    }

    fn played() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 15, 22, 0, 0).unwrap()
    }

    fn run(previous: &[(&str, i64)], lower: &[(&str, i64)], titles: &[Title], since: Option<DateTime<Utc>>) -> Plan {
        let map = |v: &[(&str, i64)]| v.iter().map(|(a, m)| (a.to_string(), *m)).collect::<HashMap<_, _>>();
        plan(&map(previous), &map(lower), titles, &[], since, now())
    }

    #[test]
    fn the_first_sync_is_before_moth_and_later_gains_become_sessions() {
        let p = run(&[], &[], &[t("A", 600, Some(played()))], None);
        assert!(p.gains.is_empty(), "first sight: hours before Moth, no session");
        assert_eq!(p.stored, [Stored { appid: "ps:a".into(), minutes: 600, lower: None }]);
        let p = run(&[("ps:a", 600), ("ps:b", 100)], &[], &[t("A", 672, Some(played())), t("B", 90, Some(played())), t("C", 50, Some(played()))], None);
        assert_eq!(p.gains.len(), 1, "B went down, C is new");
        let g = &p.gains[0];
        assert_eq!((g.minutes, g.end, g.start), (72.0, played(), played() - Duration::minutes(72)));
    }

    #[test]
    fn a_lower_total_waits_for_a_second_sync_and_never_makes_a_double_count() {
        let first = run(&[("ps:a", 600)], &[], &[t("A", 5, Some(played()))], None);
        assert!(first.gains.is_empty());
        assert_eq!(first.stored, [Stored { appid: "ps:a".into(), minutes: 600, lower: Some(5) }], "the baseline stays, the lower reading is noted");
        let back = run(&[("ps:a", 600)], &[("ps:a", 5)], &[t("A", 610, Some(played()))], None);
        assert_eq!((back.gains.len(), back.gains[0].minutes), (1, 10.0), "only the 10 minutes since 600");
        assert_eq!(back.stored[0].lower, None);
        let confirmed = run(&[("ps:a", 600)], &[("ps:a", 580)], &[t("A", 580, Some(played()))], None);
        assert_eq!(confirmed.stored, [Stored { appid: "ps:a".into(), minutes: 580, lower: None }]);
        assert!(confirmed.gains.is_empty());
        let lower_still = run(&[("ps:a", 600)], &[("ps:a", 580)], &[t("A", 570, Some(played()))], None);
        assert_eq!(lower_still.stored[0], Stored { appid: "ps:a".into(), minutes: 600, lower: Some(570) });
    }

    #[test]
    fn a_gain_is_never_longer_than_the_time_since_the_last_sync() {
        let since = now() - Duration::hours(2);
        let p = run(&[("ps:a", 600)], &[], &[t("A", 600 + 5000, Some(played()))], Some(since));
        assert_eq!((p.gains[0].minutes, p.capped), (180.0, 1), "2 hours and the slack");
        assert_eq!(p.stored[0].minutes, 5600, "the total is still taken, the excess is not play");
        let small = run(&[("ps:a", 600)], &[], &[t("A", 630, Some(played()))], Some(since));
        assert_eq!((small.gains[0].minutes, small.capped), (30.0, 0));
        let future = run(&[("ps:a", 600)], &[], &[t("A", 700, Some(played()))], Some(now() + Duration::days(3)));
        assert_eq!(future.gains[0].minutes, 60.0, "a clock that ran backwards allows only the slack");
    }

    #[test]
    fn a_title_first_played_after_the_last_sync_is_play_with_moth() {
        let since = now() - Duration::hours(10);
        let after = now() - Duration::hours(3);
        let p = run(&[], &[], &[t("NEW", 95, Some(after)), t("OLD", 400, Some(since - Duration::days(30))), t("NODATE", 70, None)], Some(since));
        assert_eq!(p.new_play, 1);
        assert_eq!((p.gains.len(), p.gains[0].appid.as_str(), p.gains[0].minutes, p.gains[0].end), (1, "ps:new", 95.0, after));
        assert_eq!(p.stored.len(), 3, "all three get a baseline");
        let first_connect = run(&[], &[], &[t("NEW", 95, Some(after))], None);
        assert!(first_connect.gains.is_empty(), "nothing is known about before the connection");
    }

    #[test]
    fn titles_with_totals_outside_the_believable_range_are_left_alone() {
        let p = run(&[("ps:a", 600)], &[], &[t("A", -5, None), t("A", i64::MAX, None), t("B", i64::MIN, None)], None);
        assert!(p.gains.is_empty());
        assert_eq!(p.stored, [Stored { appid: "ps:b".into(), minutes: UNKNOWN_MINUTES, lower: None }], "A keeps its baseline untouched; B is listed but unknown");
    }

    #[test]
    fn a_title_once_listed_without_a_readable_total_is_never_brand_new() {
        let since = now() - Duration::hours(10);
        let recent = Some(now() - Duration::hours(2));
        let unknown = run_unreadable(&[], &[], &[], &["ps:old".to_string()], Some(since));
        assert_eq!(unknown.stored, [Stored { appid: "ps:old".into(), minutes: UNKNOWN_MINUTES, lower: None }]);
        let back = run(&[("ps:old", UNKNOWN_MINUTES)], &[], &[t("OLD", 4000, recent)], Some(since));
        assert!(back.gains.is_empty() && back.new_play == 0, "no fabricated session for an old title");
        assert_eq!(back.stored[0].minutes, 4000);
        let range_filtered = run_unreadable(&[], &[], &[t("BIG", MAX_LIFETIME_MINUTES + 1, recent)], &[], Some(since));
        assert_eq!(range_filtered.stored[0].minutes, UNKNOWN_MINUTES);
        let corrupt = run(&[("ps:old", i64::MIN)], &[], &[t("OLD", 4000, recent)], Some(since));
        assert!(corrupt.gains.is_empty());
        assert_eq!(corrupt.stored[0].minutes, 4000, "the baseline is repaired");
    }

    #[test]
    fn an_old_title_that_first_appears_after_a_partial_list_is_not_credited_whole() {
        let since = now() - Duration::hours(10);
        let p = run(&[], &[], &[t("OLDBIG", 4000, Some(now() - Duration::hours(1)))], Some(since));
        assert!(p.gains.is_empty() && p.new_play == 0, "4000 minutes can't have been played in 10 hours");
        assert_eq!(p.stored[0].minutes, 4000);
    }

    #[test]
    fn duplicates_merge_to_the_largest_total_and_the_latest_play_and_stay_fast() {
        let oct1 = Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap();
        let oct15 = Utc.with_ymd_and_hms(2026, 10, 15, 0, 0, 0).unwrap();
        let p = run(&[("ps:a", 90)], &[], &[t("A", 100, Some(oct1)), t("A", 150, Some(oct15))], None);
        assert_eq!((p.gains.len(), p.gains[0].minutes, p.gains[0].end), (1, 60.0, oct15));
        let many: Vec<Title> = (0..10_000).map(|i| t(&format!("T{i}"), 10, None)).collect();
        let started = std::time::Instant::now();
        let big = run(&[], &[], &many, None);
        assert_eq!(big.stored.len(), 10_000);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    fn run_unreadable(previous: &[(&str, i64)], lower: &[(&str, i64)], titles: &[Title], unreadable: &[String], since: Option<DateTime<Utc>>) -> Plan {
        let map = |v: &[(&str, i64)]| v.iter().map(|(a, m)| (a.to_string(), *m)).collect::<HashMap<_, _>>();
        plan(&map(previous), &map(lower), titles, unreadable, since, now())
    }

    #[test]
    fn extreme_numbers_never_panic() {
        for iso in ["PT99999999999999999999999H", "P9999999999999999999999999D", "PT1e999H", "P99999999999999999999999999999999999999999999999999999999W", "PT.H", "PT-5H", "P"] {
            assert!(duration_minutes(iso).is_none_or(|m| (0..=MAX_LIFETIME_MINUTES).contains(&m)), "{iso}");
        }
        assert_eq!(duration_minutes("PT99999999999H"), None);
        let extremes = [i64::MIN, -1, 0, 1, 60, 1_000_000, MAX_LIFETIME_MINUTES, MAX_LIFETIME_MINUTES + 1, i64::MAX / 60_000, i64::MAX];
        let dates = [None, Some(DateTime::<Utc>::MIN_UTC), Some(DateTime::<Utc>::MAX_UTC), Some(played())];
        for &m in &extremes {
            for &prev in &extremes {
                for d in dates {
                    for since in [None, Some(DateTime::<Utc>::MIN_UTC), Some(DateTime::<Utc>::MAX_UTC), Some(played())] {
                        let previous = HashMap::from([("ps:a".to_string(), prev)]);
                        let _ = plan(&previous, &HashMap::new(), &[t("A", m, d), t("B", m, d)], &["ps:c".to_string()], since, now());
                    }
                }
            }
        }
    }

    #[test]
    fn unreadable_durations_leave_the_title_out_but_on_the_list() {
        let json = r#"{"titles":[{"titleId":"A","name":"A","playDuration":"garbage"},{"titleId":"B","name":"B"},{"titleId":"C","name":"C","playDuration":"PT1H"},{"titleId":"D","name":"D","playDuration":"PT99999999999H"}]}"#;
        let page = parse_titles(json).unwrap();
        assert_eq!(page.titles.iter().map(|t| t.title_id.as_str()).collect::<Vec<_>>(), ["C"]);
        assert_eq!(page.unreadable, ["ps:a", "ps:b", "ps:d"]);
    }

    #[test]
    fn the_account_is_read_from_the_token_claims() {
        let claims = |j: &str| serde_json::from_str::<Value>(j).unwrap();
        assert_eq!(account_from_claims(&claims(r#"{"account_id":"123","sub":"x"}"#)).as_deref(), Some("123"));
        assert_eq!(account_from_claims(&claims(r#"{"sub":"abc"}"#)), None, "sub is not a stable account id");
        assert_eq!(account_from_claims(&claims(r#"{"user_id":4567}"#)).as_deref(), Some("4567"));
        assert_eq!(account_from_claims(&claims(r#"{"scope":"x"}"#)), None);
    }

    #[test]
    fn a_capped_gain_and_a_first_seen_title_over_the_window_report_what_was_left_out() {
        let since = Some(now() - Duration::hours(1));
        let capped = run(&[("ps:a", 0)], &[], &[t("A", 1000, Some(played().max(now() - Duration::minutes(5))))], since);
        assert_eq!(capped.capped, 1);
        assert_eq!(capped.cuts.len(), 1);
        assert_eq!(capped.cuts[0].extra, 1000 - 120);
        assert!(!capped.cuts[0].first_seen);
        let first = run(&[], &[], &[t("A", 10_000, Some(now() - Duration::minutes(5)))], since);
        assert!(first.gains.is_empty());
        assert_eq!(first.cuts.len(), 1);
        assert_eq!((first.cuts[0].extra, first.cuts[0].first_seen), (60, true));
        let fits = run(&[("ps:a", 100)], &[], &[t("A", 130, Some(now() - Duration::minutes(5)))], since);
        assert!(fits.cuts.is_empty());
        let before_moth = run(&[], &[], &[t("A", 10_000, Some(now() - Duration::hours(3)))], since);
        assert!(before_moth.cuts.is_empty());
    }
}
