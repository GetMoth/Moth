use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{Duration, NaiveDate};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "MOTH-LICENCE-1";
pub const NOTICE_DAYS: i64 = 14;
pub const NOT_YET_GRACE_DAYS: i64 = 1;
/// Themes built into every build and never locked. Every other theme id is paid, whether this build has a card for it or not: adding
/// a theme takes its pack and its Settings card, never a list of paid ids, and an id nobody expected fails closed.
pub const FREE_THEMES: &[&str] = &["night"];
/// The theme worn in place of a saved one that is locked.
pub const DEFAULT_THEME: &str = "night";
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

/// Whether `incoming` may take the place of `held`, two copies of one licence id (a renewal is a newer token for the
/// same id): only when it runs at least as long. An older copy, arriving late from another device or pasted again
/// from an old email, never shortens a key.
pub fn replaces(held: &Licence, incoming: &Licence) -> bool {
    incoming.expires >= held.expires
}

/// One copy per licence id, the one that runs longest (the first of equals); order otherwise kept.
pub fn one_per_id<T>(copies: Vec<(Licence, T)>) -> Vec<(Licence, T)> {
    let mut out: Vec<(Licence, T)> = Vec::with_capacity(copies.len());
    for (l, extra) in copies {
        match out.iter_mut().find(|(o, _)| o.id == l.id) {
            Some(slot) if slot.0.expires < l.expires => *slot = (l, extra),
            Some(_) => {}
            None => out.push((l, extra)),
        }
    }
    out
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

/// Whether a theme needs a licence: every theme but the built-in free ones (`FREE_THEMES`), known or unknown.
pub fn is_paid(theme: &str) -> bool {
    !FREE_THEMES.contains(&theme)
}

/// Whether `theme` may be worn: every free theme, and a paid one only while a licence covers it (owned or ending, not locked or past its grace).
/// The licence alone decides, so a covered theme whose pack has not downloaded yet counts as usable; the page shows Night until the pack arrives.
pub fn theme_usable(licences: &[Licence], theme: &str, today: NaiveDate) -> bool {
    !is_paid(theme) || matches!(access(licences, theme, today), Access::Owned | Access::Ending(_))
}

/// The theme to apply for a saved one: Night when the saved theme is paid and not covered. The saved value is never touched.
pub fn applied_theme<'a>(licences: &[Licence], saved: &'a str, today: NaiveDate) -> &'a str {
    if theme_usable(licences, saved, today) { saved } else { DEFAULT_THEME }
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

mod paste;
mod upkeep;
pub use paste::*;
pub use upkeep::*;

#[cfg(test)]
mod tests;
