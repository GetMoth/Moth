//! Xbox Live with a Microsoft account (G5): the second Xbox route, beside OpenXBL. Moth signs in the
//! way Game Radar (MIT, Darvelize/game-radar) and Playnite's Xbox library do and calls Xbox Live
//! itself. None of it is published for third parties; UNVERIFIED against a live account, see
//! src-tauri/README.md "Xbox with a Microsoft account". Pure: URLs, request bodies and answers.
//!
//! - Sign-in: OAuth 2 for a public client (PKCE, a loopback redirect `http://localhost:<port>/`) at
//!   `login.microsoftonline.com/consumers`, scope `XboxLive.signin offline_access`, with the client id
//!   Nenad registers (`src-tauri/xbox_client_id.txt`, empty = the route is hidden).
//! - Token chain: the Microsoft access token → `user.auth.xboxlive.com/user/authenticate`
//!   (`RpsTicket: d=<token>`) → `xsts.auth.xboxlive.com/xsts/authorize` (relying party
//!   `http://xboxlive.com`) → `Authorization: XBL3.0 x=<uhs>;<xsts>`; the XSTS answer names the xuid.
//! - Titles: `titlehub…/users/xuid(<xuid>)/titles/titlehistory/decoration/achievement,detail`
//!   (contract 2): `titleId`, `name`, `type`, `devices`, `titleHistory.lastTimePlayed`, `achievement`.
//! - Minutes: `userstats.xboxlive.com/batch` (contract 2), `MinutesPlayed` per title (`xbox.rs`).
//! - Sessions: the lifetime minutes go through `psn::plan` with `XBOX_CATEGORY`.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::i18n::{tr, tr_with, Lang};

pub const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
pub const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
pub const USER_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
pub const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
pub const TITLEHUB: &str = "https://titlehub.xboxlive.com";
pub const USERSTATS: &str = "https://userstats.xboxlive.com";
pub const ACHIEVEMENTS: &str = "https://achievements.xboxlive.com";
pub const SCOPE: &str = "XboxLive.signin offline_access";

/// The client id when it looks like an Azure application id (a GUID); anything else (empty, a
/// placeholder) means this build has no Microsoft sign-in.
pub fn client_id(raw: &str) -> Option<String> {
    let id = raw.trim();
    let groups: Vec<&str> = id.split('-').collect();
    let shape = [8, 4, 4, 4, 12];
    (groups.len() == 5 && groups.iter().zip(shape).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()))).then(|| id.to_ascii_lowercase())
}

pub fn authorize_url(client_id: &str, redirect: &str, state: &str, challenge: &str) -> String {
    let mut u = url::Url::parse(AUTHORIZE_URL).expect("constant URL");
    u.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", SCOPE)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("prompt", "select_account");
    u.into()
}

/// The form that redeems the code the browser brought back.
pub fn code_form(client_id: &str, code: &str, redirect: &str, verifier: &str) -> Vec<(&'static str, String)> {
    vec![("client_id", client_id.into()), ("scope", SCOPE.into()), ("grant_type", "authorization_code".into()), ("code", code.into()), ("redirect_uri", redirect.into()), ("code_verifier", verifier.into())]
}

/// The form that renews the sign-in from the kept refresh token.
pub fn refresh_form(client_id: &str, refresh: &str) -> Vec<(&'static str, String)> {
    vec![("client_id", client_id.into()), ("scope", SCOPE.into()), ("grant_type", "refresh_token".into()), ("refresh_token", refresh.into())]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsTokens {
    pub access: String,
    /// Microsoft rotates it on each refresh; a refresh without one keeps the old.
    pub refresh: Option<String>,
}

pub fn parse_ms_tokens(body: &str) -> Option<MsTokens> {
    let v: Value = serde_json::from_str(body).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty() && x.len() <= 16_384).map(String::from);
    Some(MsTokens { access: s("access_token")?, refresh: s("refresh_token") })
}

/// The OAuth error of a refused token call (`invalid_grant`, `unauthorized_client`...).
pub fn ms_error(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.get("error").and_then(Value::as_str).filter(|e| e.len() <= 64).map(String::from)
}

/// A refused renewal that only a new sign-in in the browser can fix.
pub fn needs_sign_in(error: &str) -> bool {
    matches!(error, "invalid_grant" | "interaction_required" | "consent_required" | "login_required")
}

pub fn user_token_body(ms_access: &str) -> Value {
    json!({"RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT", "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_access}")}})
}

pub fn xsts_body(user_token: &str) -> Value {
    json!({"RelyingParty": "http://xboxlive.com", "TokenType": "JWT", "Properties": {"UserTokens": [user_token], "SandboxId": "RETAIL"}})
}

/// The `Token` of a user-token or XSTS answer.
pub fn parse_user_token(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.get("Token").and_then(Value::as_str).filter(|t| !t.is_empty() && t.len() <= 16_384).map(String::from)
}

/// What the Xbox Live services need, from an XSTS answer.
#[derive(Clone, PartialEq, Eq)]
pub struct Xsts {
    pub token: String,
    pub uhs: String,
    pub xuid: String,
    pub gamertag: Option<String>,
    pub not_after: Option<DateTime<Utc>>,
}

impl std::fmt::Debug for Xsts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Xsts").field("token", &"<hidden>").field("xuid", &self.xuid).field("gamertag", &self.gamertag).finish()
    }
}

impl Xsts {
    pub fn header(&self) -> String {
        format!("XBL3.0 x={};{}", self.uhs, self.token)
    }
}

fn digits(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())).then_some(s)
}

pub fn parse_xsts(body: &str) -> Option<Xsts> {
    let v: Value = serde_json::from_str(body).ok()?;
    let token = parse_user_token(body)?;
    let claims = v.get("DisplayClaims")?.get("xui")?.as_array()?.first()?;
    let uhs = claims.get("uhs")?.as_str().filter(|u| !u.is_empty() && u.len() <= 64 && !u.contains(';'))?.to_string();
    let xuid = digits(claims.get("xid")?)?;
    let gamertag = crate::json_read::clean_text(claims.get("gtg"), 60);
    let not_after = v.get("NotAfter").and_then(Value::as_str).and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc));
    Some(Xsts { token, uhs, xuid, gamertag, not_after })
}

/// Why XSTS refused the account (its `XErr`), in words the person can act on.
pub fn xsts_refusal(lang: Lang, body: &str) -> String {
    let code = serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("XErr")?.as_u64());
    match code {
        Some(2148916233) => tr(lang, "This Microsoft account has no Xbox profile yet. Sign in once on xbox.com to make one, then try again."),
        Some(2148916238) => tr(lang, "This is a child account: an adult has to add it to a Microsoft family before Xbox lets Moth read it."),
        Some(c) => tr_with(lang, "Xbox refused this account (code {}).", &[&c.to_string()]),
        None => tr_with(lang, "Xbox refused this account (code {}).", &["?"]),
    }
}

pub fn titlehub_url(base: &str, xuid: &str) -> String {
    format!("{base}/users/xuid({xuid})/titles/titlehistory/decoration/achievement,detail")
}

pub fn minutes_url(base: &str) -> String {
    format!("{base}/batch")
}

pub fn achievements_url(base: &str, xuid: &str) -> String {
    format!("{base}/users/xuid({xuid})/achievements")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_guid_is_a_client_id() {
        assert_eq!(client_id(" BD8F6BBF-2cb1-44ac-9f58-9413bfb9b119\n").as_deref(), Some("bd8f6bbf-2cb1-44ac-9f58-9413bfb9b119"));
        for bad in ["", "PASTE-YOUR-ID", "bd8f6bbf2cb144ac9f589413bfb9b119", "bd8f6bbf-2cb1-44ac-9f58-9413bfb9b11z"] {
            assert_eq!(client_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_sign_in_asks_for_xbox_live_with_pkce() {
        let u = url::Url::parse(&authorize_url("id", "http://localhost:5000/", "st", "ch")).unwrap();
        let q: std::collections::HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(u.host_str(), Some("login.microsoftonline.com"));
        assert_eq!((q["scope"].as_str(), q["code_challenge_method"].as_str(), q["redirect_uri"].as_str(), q["state"].as_str()), (SCOPE, "S256", "http://localhost:5000/", "st"));
        assert!(code_form("id", "c", "r", "v").contains(&("code_verifier", "v".to_string())));
        assert!(refresh_form("id", "R").contains(&("grant_type", "refresh_token".to_string())));
    }

    #[test]
    fn microsoft_tokens_and_errors_are_read() {
        let t = parse_ms_tokens(r#"{"token_type":"bearer","expires_in":3600,"scope":"XboxLive.signin offline_access","access_token":"A","refresh_token":"R"}"#).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_deref()), ("A", Some("R")));
        assert_eq!(parse_ms_tokens(r#"{"access_token":"A"}"#).unwrap().refresh, None);
        assert!(parse_ms_tokens(r#"{"error":"invalid_grant"}"#).is_none());
        assert_eq!(ms_error(r#"{"error":"invalid_grant","error_description":"AADSTS70000"}"#).as_deref(), Some("invalid_grant"));
        assert!(needs_sign_in("invalid_grant") && !needs_sign_in("unauthorized_client"));
    }

    #[test]
    fn the_token_chain_bodies_and_answers_match_what_xbox_live_expects() {
        assert_eq!(user_token_body("abc")["Properties"]["RpsTicket"], "d=abc");
        assert_eq!(xsts_body("U")["Properties"]["UserTokens"], json!(["U"]));
        assert_eq!(xsts_body("U")["RelyingParty"], "http://xboxlive.com");
        // xbox-webapi-python's auth_user_token.json and auth_xsts_token.json fixtures.
        assert_eq!(parse_user_token(r#"{"IssueInstant":"2010-10-10T03:04:29.6037497Z","NotAfter":"2999-10-24T03:04:29.6037497Z","Token":"abcdefg","DisplayClaims":{"xui":[{"uhs":"abcdefg"}]}}"#).as_deref(), Some("abcdefg"));
        let x = parse_xsts(r#"{"IssueInstant":"2010-10-10T03:06:35.5251155Z","NotAfter":"2999-10-10T19:06:35.5251155Z","Token":"123456789","DisplayClaims":{"xui":[{"gtg":"e","xid":"2669321029139235","uhs":"abcdefg","agg":"Adult","usr":"","utr":"","prv":""}]}}"#).unwrap();
        assert_eq!((x.xuid.as_str(), x.gamertag.as_deref(), x.header()), ("2669321029139235", Some("e"), "XBL3.0 x=abcdefg;123456789".to_string()));
        assert!(!format!("{x:?}").contains("123456789"), "Debug never shows the token");
        assert!(parse_xsts(r#"{"Token":"t","DisplayClaims":{"xui":[{"uhs":"u"}]}}"#).is_none(), "no xuid");
        assert!(parse_xsts(r#"{"Token":"t","DisplayClaims":{"xui":[{"uhs":"a;b","xid":"1"}]}}"#).is_none(), "a hash that would break the header");
    }

    #[test]
    fn a_refused_account_says_why() {
        assert!(xsts_refusal(Lang::English, r#"{"Identity":"0","XErr":2148916233,"Message":""}"#).contains("no Xbox profile"));
        assert!(xsts_refusal(Lang::English, r#"{"XErr":2148916238}"#).contains("child account"));
        assert_eq!(xsts_refusal(Lang::English, r#"{"XErr":5}"#), "Xbox refused this account (code 5).");
        assert_eq!(titlehub_url(TITLEHUB, "1"), "https://titlehub.xboxlive.com/users/xuid(1)/titles/titlehistory/decoration/achievement,detail");
    }
}
