use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{Duration, NaiveDate};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "MOTH-LICENCE-1";
pub const NOTICE_DAYS: i64 = 14;
pub const NOT_YET_GRACE_DAYS: i64 = 1;
pub const PAID_THEMES: &[&str] = &["void", "arctic", "sweetheart", "christmas"];
pub const ALL: &str = "all";
pub const MEMBER_PERIOD_DAYS: i64 = 31;
pub const MEMBER_GRACE_DAYS: i64 = 7;
const MAX_TOKEN: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Subscriber,
    Contributor,
    Member,
    Pack,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackKey {
    pub theme: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Licence {
    pub id: String,
    pub holder: String,
    pub kind: Kind,
    pub themes: Vec<String>,
    pub issued: NaiveDate,
    pub expires: NaiveDate,
    #[serde(default)]
    pub lifetime: bool,
    pub packs: Vec<PackKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Valid { until: NaiveDate, days_left: i64, notice: bool },
    Expired { on: NaiveDate },
    NotYet { on: NaiveDate },
    Wrong,
}

impl Licence {
    pub fn covers(&self, theme: &str) -> bool {
        self.themes.iter().any(|t| t == ALL || t == theme)
    }

    pub fn pack_key(&self, theme: &str) -> Option<&str> {
        self.packs.iter().find(|p| p.theme == theme).map(|p| p.key.as_str())
    }
}

pub fn sign(licence: &Licence, seed: &[u8; 32]) -> String {
    let body = serde_json::to_vec(licence).unwrap_or_default();
    let sig = SigningKey::from_bytes(seed).sign(&signed_bytes(&body));
    format!("{PREFIX}.{}.{}", URL_SAFE_NO_PAD.encode(&body), URL_SAFE_NO_PAD.encode(sig.to_bytes()))
}

fn signed_bytes(body: &[u8]) -> Vec<u8> {
    let mut out = format!("{PREFIX}.").into_bytes();
    out.extend_from_slice(body);
    out
}

pub fn public_key(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

pub fn read(token: &str, public: &[u8; 32]) -> Option<Licence> {
    if token.len() > MAX_TOKEN {
        return None;
    }
    let token: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    let mut parts = token.split('.');
    let (head, body, sig) = (parts.next()?, parts.next()?, parts.next()?);
    if head != PREFIX || parts.next().is_some() {
        return None;
    }
    let body = URL_SAFE_NO_PAD.decode(body).ok()?;
    let sig = Signature::from_slice(&URL_SAFE_NO_PAD.decode(sig).ok()?).ok()?;
    VerifyingKey::from_bytes(public).ok()?.verify(&signed_bytes(&body), &sig).ok()?;
    serde_json::from_slice(&body).ok()
}

pub fn judge(licence: &Licence, today: NaiveDate) -> Verdict {
    if licence.expires < licence.issued {
        return Verdict::Wrong;
    }
    if today.checked_add_signed(Duration::days(NOT_YET_GRACE_DAYS)).is_some_and(|t| t < licence.issued) {
        return Verdict::NotYet { on: licence.issued };
    }
    if licence.lifetime {
        return Verdict::Valid { until: licence.expires, days_left: i64::MAX, notice: false };
    }
    if today > licence.expires {
        return Verdict::Expired { on: licence.expires };
    }
    let days_left = (licence.expires - today).num_days();
    Verdict::Valid { until: licence.expires, days_left, notice: days_left <= NOTICE_DAYS }
}

pub fn check(token: &str, public: &[u8; 32], today: NaiveDate) -> Verdict {
    match read(token, public) {
        Some(l) => judge(&l, today),
        None => Verdict::Wrong,
    }
}

pub fn newest<'a>(licences: &'a [Licence], theme: &str, today: NaiveDate) -> Option<&'a Licence> {
    licences
        .iter()
        .filter(|l| l.covers(theme) && l.pack_key(theme).is_some() && matches!(judge(l, today), Verdict::Valid { .. }))
        .max_by_key(|l| (l.lifetime, l.expires))
}

/// What a paid theme's card shows: usable, usable with an end date close, or shut with the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Owned,
    Locked,
    Ending(NaiveDate),
    Expired(NaiveDate),
}

/// A lifetime licence or the longest-running valid one decides; with none valid, the latest lapsed one says "Expired".
pub fn access(licences: &[Licence], theme: &str, today: NaiveDate) -> Access {
    if let Some(l) = newest(licences, theme, today) {
        return match judge(l, today) {
            Verdict::Valid { until, notice: true, .. } if !l.lifetime => Access::Ending(until),
            _ => Access::Owned,
        };
    }
    licences
        .iter()
        .filter(|l| l.covers(theme) && l.pack_key(theme).is_some())
        .filter_map(|l| match judge(l, today) {
            Verdict::Expired { on } => Some(on),
            _ => None,
        })
        .max()
        .map_or(Access::Locked, Access::Expired)
}

/// Whether `theme` may be worn: every free theme, and a paid one only while a licence covers it (owned or ending, not locked or past its grace).
pub fn theme_usable(licences: &[Licence], paid: &[&str], theme: &str, today: NaiveDate) -> bool {
    !paid.contains(&theme) || matches!(access(licences, theme, today), Access::Owned | Access::Ending(_))
}

/// The theme to apply for a saved one: Night when the saved theme is paid and not covered. The saved value is never touched.
pub fn applied_theme<'a>(licences: &[Licence], paid: &[&str], saved: &'a str, today: NaiveDate) -> &'a str {
    if theme_usable(licences, paid, saved, today) { saved } else { "night" }
}

pub fn member_until(paid_on: NaiveDate) -> NaiveDate {
    paid_on.checked_add_signed(Duration::days(MEMBER_PERIOD_DAYS + MEMBER_GRACE_DAYS)).unwrap_or(paid_on)
}

pub fn pack_licence(id: &str, holder: &str, themes: Vec<String>, packs: Vec<PackKey>, issued: NaiveDate) -> Licence {
    Licence { id: id.into(), holder: holder.into(), kind: Kind::Pack, themes, issued, expires: issued, lifetime: true, packs }
}

pub fn member_licence(id: &str, holder: &str, packs: Vec<PackKey>, paid_on: NaiveDate) -> Licence {
    Licence { id: id.into(), holder: holder.into(), kind: Kind::Member, themes: vec![ALL.into()], issued: paid_on, expires: member_until(paid_on), lifetime: false, packs }
}

pub fn year_from(start: NaiveDate) -> NaiveDate {
    start.checked_add_signed(Duration::days(364)).unwrap_or(start)
}

#[cfg(test)]
mod tests;
