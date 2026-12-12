use std::time::Duration;

use chrono::Utc;
use moth_core::nintendo;
use moth_core::psn;
use moth_core::unofficial::{self, Connector, ParseError};

use crate::wiping::Wiping;

/// Why a sync failed: worth trying later, the person must sign in again, the service changed, Moth
/// couldn't save on this computer (retried, never "stopped working"), Delete all is running, or
/// the same connector is already refreshing.
#[derive(Debug, PartialEq, Clone)]
pub enum Failure {
    Unreachable,
    SignIn(String),
    Changed(String),
    /// Nothing is wrong; the pass waits for the person (an open question). Not counted.
    Waiting(String),
    /// "Not found" or "bad request" from a data call: counted, and only the third in a row is a change.
    Gone(String),
    Local(String),
    Wiping,
    Busy(Connector),
    /// The service answered 429: left alone for this many seconds (its `Retry-After`, else an hour).
    Limited(u64),
}

impl Failure {
    pub(super) fn sentence(&self, lang: moth_core::i18n::Lang, c: Connector) -> String {
        let co = c.company();
        match self {
            Failure::Unreachable | Failure::Gone(_) | Failure::Limited(_) => moth_core::i18n::tr_with(lang, "Couldn't reach {}; Moth tries again later.", &[co]),
            Failure::SignIn(_) => unofficial::sign_in_again(lang),
            Failure::Changed(_) => unofficial::stopped_working(lang, c),
            Failure::Local(_) => unofficial::couldnt_save(lang, c),
            Failure::Waiting(why) => moth_core::i18n::tr(lang, why),
            Failure::Wiping => moth_core::i18n::tr(lang, "Moth is deleting its data, so this was stopped."),
            Failure::Busy(c) => unofficial::already_syncing(lang, *c),
        }
    }
}

impl Failure {
    /// The same failure as the person sees it while connecting: a refused sign-in says why, and an
    /// unreachable service does not promise a retry nobody has scheduled.
    pub(crate) fn connect_sentence(&self, lang: moth_core::i18n::Lang, c: Connector) -> String {
        match self {
            Failure::SignIn(why) if SIGN_IN_WHY.contains(&why.as_str()) => moth_core::i18n::tr(lang, why),
            Failure::SignIn(why) => {
                let mut chars = why.trim().trim_end_matches('.').chars();
                let first = chars.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
                format!("{first}{}.", chars.as_str())
            }
            Failure::Unreachable | Failure::Gone(_) | Failure::Limited(_) => moth_core::i18n::tr_with(lang, moth_core::ipc_error::UNREACHABLE, &[c.company()]),
            other => other.sentence(lang, c),
        }
    }
}

/// Why a sign-in was refused, as whole sentences the connect dialog shows in the reader's language.
pub(crate) const SIGN_IN_WHY: [&str; 8] = [
    moth_core::i18n::i18n_key("Sony didn't accept that token. Sign in on playstation.com and copy a fresh one."),
    moth_core::i18n::i18n_key("Sony didn't give a sign-in."),
    moth_core::i18n::i18n_key("Nintendo didn't give a sign-in."),
    moth_core::i18n::i18n_key("Microsoft wants you to sign in again."),
    moth_core::i18n::i18n_key("Microsoft refused the sign-in."),
    moth_core::i18n::i18n_key("EA refused the token."),
    moth_core::i18n::i18n_key("EA's token has run out."),
    moth_core::i18n::i18n_key("The sign-in expired or was refused."),
];

/// Where the services are; tests point it at a local stub.
#[derive(Debug, Clone)]
pub struct Net {
    pub psn_auth: String,
    pub psn_titles: String,
    /// Sony's trophy service (G4); `None` skips trophies (tests that are not about them).
    pub psn_trophy: Option<String>,
    pub nintendo_accounts: String,
    pub nintendo_user: String,
    pub nintendo_moon: String,
    pub xbox: crate::xbox_live::XboxNet,
    /// EA's GraphQL endpoint (G9).
    pub ea: String,
}

impl Net {
    pub fn live() -> Net {
        Net {
            ea: moth_core::ea::GRAPHQL_URL.into(),
            psn_auth: psn::AUTH_BASE.into(),
            psn_titles: psn::TITLES_URL.into(),
            psn_trophy: Some(moth_core::psn_trophies::TROPHY_BASE.into()),
            nintendo_accounts: nintendo::ACCOUNTS.into(),
            nintendo_user: nintendo::USER_URL.into(),
            nintendo_moon: nintendo::MOON.into(),
            xbox: crate::xbox_live::XboxNet::live(),
        }
    }
}

/// What a sync is given: the services, the Delete all flag and the clock.
pub struct Ctx<'a> {
    pub net: &'a Net,
    pub wiping: &'a Wiping,
    pub now: chrono::DateTime<Utc>,
}

impl Ctx<'_> {
    /// Quietly stops a sync once Delete all has begun, before anything is written or sent.
    pub(crate) fn go(&self) -> Result<(), Failure> {
        if self.wiping.active() { Err(Failure::Wiping) } else { Ok(()) }
    }
}

pub(super) static FOLLOWING: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
pub(super) static NOT_FOLLOWING: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();

/// The shared client (pooled connections); the one for sign-ins and tokens never follows a redirect.
pub(crate) fn client(redirects: bool) -> Result<reqwest::blocking::Client, Failure> {
    let cell = if redirects { &FOLLOWING } else { &NOT_FOLLOWING };
    if let Some(c) = cell.get() {
        return Ok(c.clone());
    }
    let b = reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).connect_timeout(crate::fetch::CONNECT_TIMEOUT);
    let b = if redirects { b } else { b.redirect(reqwest::redirect::Policy::none()) };
    let built = b.build().map_err(unreachable)?;
    Ok(cell.get_or_init(|| built).clone())
}

/// A transport error, logged without its URL (queries can carry codes), as a bad day.
pub(crate) fn unreachable(e: reqwest::Error) -> Failure {
    log::info!("connector request failed reason={}", moth_core::diag_log::value(&e.without_url().to_string()));
    Failure::Unreachable
}

/// The answer's text for a 200, else the kind of failure. 401/403 mean the sign-in no longer works;
/// a 404, 410 or 400 is counted (three in a row mean the service moved or changed); every other status
/// (a 5xx, a rate limit) is a bad day and is tried again later. JSON of an unknown shape is a change.
pub(crate) fn text(resp: Result<reqwest::blocking::Response, reqwest::Error>, what: &str) -> Result<String, Failure> {
    text_capped(resp, what, crate::bounded::PAGE)
}

/// `text` for an answer that holds a whole library (Xbox Live's title history), read under `cap`.
pub(crate) fn text_capped(resp: Result<reqwest::blocking::Response, reqwest::Error>, what: &str, cap: u64) -> Result<String, Failure> {
    let resp = resp.map_err(unreachable)?;
    let status = resp.status();
    if status.is_success() {
        return crate::bounded::text(resp, cap).map_err(|_| Failure::Unreachable);
    }
    if status.as_u16() == 429 {
        log::info!("answer rate limited call={what}");
        return Err(Failure::Limited(crate::fetch::retry_after_secs(resp.headers())));
    }
    if status.as_u16() == 401 || status.as_u16() == 403 || (status.as_u16() == 400 && what.contains("token")) {
        return Err(Failure::SignIn(SIGN_IN_WHY[7].into()));
    }
    log::info!("answer unexpected call={what} status={}", status.as_u16());
    if matches!(status.as_u16(), 400 | 404 | 410) {
        return Err(Failure::Gone(format!("{what} answered {status}")));
    }
    Err(Failure::Unreachable)
}

/// A 200 that isn't JSON (a captive portal, a maintenance page) is the network's fault. Checked
/// without building a tree; `json_value` when the caller wants the tree.
pub(crate) fn json_text(body: String) -> Result<String, Failure> {
    serde_json::from_str::<serde::de::IgnoredAny>(&body).map(|_| body).map_err(|_| Failure::Unreachable)
}

pub(crate) fn json_value(body: &str) -> Result<serde_json::Value, Failure> {
    serde_json::from_str(body).map_err(|_| Failure::Unreachable)
}

pub(crate) fn read<T>(parsed: Result<T, ParseError>) -> Result<T, Failure> {
    parsed.map_err(|e| match e {
        ParseError::NotJson => Failure::Unreachable,
        ParseError::Shape(why) => Failure::Changed(why),
    })
}
