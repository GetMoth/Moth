//! What the app does by itself for the licences it holds: which theme packs to fetch, and when a failed
//! fetch may be tried again. Pure: the licences, today and the clock (unix seconds) come in as arguments.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{judge, newest, Kind, Licence, Verdict};

/// A pack download that failed is tried again at most this often, unless the person adds a key by hand.
pub const PACK_RETRY_SECS: i64 = 24 * 3600;
/// A membership key is renewed from this many days before it ends. The 7-day grace sits inside this window.
pub const RENEW_WITHIN_DAYS: i64 = 10;
/// At most one renewal try a day per key, whatever came of the last one.
pub const RENEW_EVERY_SECS: i64 = 24 * 3600;
/// After the service said the membership lapsed, nothing is asked for a week.
pub const LAPSED_WAIT_SECS: i64 = 7 * 24 * 3600;

/// What this device remembers about renewing one membership key (unix seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewState {
    /// The last time a renewal was asked for, whatever the answer.
    #[serde(default)]
    pub tried_at: Option<i64>,
    /// The last time the service answered that the membership lapsed.
    #[serde(default)]
    pub lapsed_at: Option<i64>,
}

/// Whether to ask the licence service for a renewed copy of this key now: a membership key, still valid today
/// and within `RENEW_WITHIN_DAYS` of its end (which covers its grace days), not tried in the last day and not
/// found lapsed in the last week. A stamp from the future (the clock moved back) does not block.
pub fn renewal_due(licence: &Licence, today: NaiveDate, now: i64, state: &RenewState) -> bool {
    if licence.kind != Kind::Member || licence.lifetime {
        return false;
    }
    let Verdict::Valid { days_left, .. } = judge(licence, today) else { return false };
    let recent = |at: Option<i64>, gap: i64| at.is_some_and(|t| t <= now && now - t < gap);
    days_left <= RENEW_WITHIN_DAYS && !recent(state.tried_at, RENEW_EVERY_SECS) && !recent(state.lapsed_at, LAPSED_WAIT_SECS)
}

/// The themes whose pack the held licences open today: every theme a usable licence carries a key for.
/// Sorted, each once.
pub fn pack_themes(licences: &[Licence], today: NaiveDate) -> Vec<String> {
    let mut out: Vec<String> = licences
        .iter()
        .flat_map(|l| l.packs.iter().map(|p| p.theme.clone()))
        .filter(|theme| newest(licences, theme, today).is_some())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Whether a theme's pack may be fetched now: never failed, failed a day or more ago, or the person
/// just added a key by hand (`manual`).
pub fn pack_retry_due(failed_at: Option<i64>, now: i64, manual: bool) -> bool {
    manual || failed_at.is_none_or(|at| now.saturating_sub(at) >= PACK_RETRY_SECS || at > now)
}

/// Crockford base32: no I, L, O or U.
const CODE_ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 16;

/// A redeem code as the licence service wants it, `MOTH-XXXX-XXXX-XXXX-XXXX`, or None when the text is not one
/// (a licence token, say). Case, spaces and dashes are ignored, a leading `MOTH` is optional, and I/L read as 1
/// and O as 0, the way people misread them. Same rule as `worker-licences/src/codes.js` `normalizeCode`.
pub fn redeem_code(text: &str) -> Option<String> {
    let mut s: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    if s.len() == CODE_LEN + 4 && s.starts_with("MOTH") {
        s.drain(..4);
    }
    if s.len() != CODE_LEN {
        return None;
    }
    let body: String = s
        .chars()
        .map(|c| match c {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    if !body.bytes().all(|b| CODE_ALPHABET.contains(&b)) {
        return None;
    }
    Some(format!("MOTH-{}-{}-{}-{}", &body[0..4], &body[4..8], &body[8..12], &body[12..16]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::licence::{member_licence, pack_licence, PackKey, ALL};

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn key(theme: &str) -> PackKey {
        PackKey { theme: theme.into(), key: "k".into() }
    }

    #[test]
    fn the_themes_to_fetch_are_the_keyed_ones_a_usable_licence_covers() {
        let pack = pack_licence("P", "a", vec!["void".into()], vec![key("void")], day("2026-11-01"));
        let member = member_licence("M", "a", vec![key("arctic"), key("void"), key("christmas")], day("2026-11-01"));
        assert_eq!(pack_themes(&[pack.clone(), member.clone()], day("2026-11-14")), ["arctic", "christmas", "void"]);
        assert_eq!(pack_themes(&[pack.clone(), member], day("2027-06-01")), ["void"], "a lapsed member keeps only the owned pack");
        let keyless = Licence { themes: vec![ALL.into()], packs: vec![], ..pack.clone() };
        assert!(pack_themes(&[keyless], day("2026-11-14")).is_empty());
        let stray = Licence { packs: vec![key("void"), key("arctic")], ..pack };
        assert_eq!(pack_themes(&[stray], day("2026-11-14")), ["void"], "a key for a theme the licence does not cover is not used");
    }

    #[test]
    fn a_membership_is_renewed_in_its_last_ten_days_once_a_day_and_not_for_a_week_after_it_lapsed() {
        let member = member_licence("M", "a", vec![key("void")], day("2026-11-01"));
        assert_eq!(member.expires, day("2026-12-09"));
        let now = 1_800_000_000;
        let fresh = RenewState::default();
        assert!(!renewal_due(&member, day("2026-11-28"), now, &fresh), "eleven days left");
        assert!(renewal_due(&member, day("2026-11-29"), now, &fresh), "ten days left");
        assert!(renewal_due(&member, day("2026-12-05"), now, &fresh), "in its grace days");
        assert!(renewal_due(&member, day("2026-12-09"), now, &fresh), "on its last day");
        assert!(!renewal_due(&member, day("2026-12-10"), now, &fresh), "ended: a new key comes by email");
        let tried = RenewState { tried_at: Some(now - 3600), lapsed_at: None };
        assert!(!renewal_due(&member, day("2026-12-01"), now, &tried));
        assert!(renewal_due(&member, day("2026-12-01"), now + RENEW_EVERY_SECS, &tried));
        let lapsed = RenewState { tried_at: Some(now - 2 * RENEW_EVERY_SECS), lapsed_at: Some(now - 2 * RENEW_EVERY_SECS) };
        assert!(!renewal_due(&member, day("2026-12-01"), now, &lapsed));
        assert!(renewal_due(&member, day("2026-12-01"), now - 2 * RENEW_EVERY_SECS + LAPSED_WAIT_SECS, &lapsed));
        let future = RenewState { tried_at: Some(now + 3600), lapsed_at: Some(now + 3600) };
        assert!(renewal_due(&member, day("2026-12-01"), now, &future));
    }

    #[test]
    fn only_membership_keys_are_renewed() {
        let now = 1_800_000_000;
        let pack = pack_licence("P", "a", vec!["void".into()], vec![key("void")], day("2026-11-01"));
        assert!(!renewal_due(&pack, day("2026-11-01"), now, &RenewState::default()));
        let member = member_licence("M", "a", vec![key("void")], day("2026-11-01"));
        let subscriber = Licence { kind: crate::licence::Kind::Subscriber, ..member.clone() };
        assert!(!renewal_due(&subscriber, day("2026-12-01"), now, &RenewState::default()));
        let wrong = Licence { expires: day("2026-10-01"), ..member };
        assert!(!renewal_due(&wrong, day("2026-10-01"), now, &RenewState::default()), "a key whose dates make no sense is left alone");
    }

    #[test]
    fn a_redeem_code_is_read_however_it_was_typed_and_a_licence_token_is_not_a_code() {
        let want = Some("MOTH-ABCD-EFGH-JKMN-PQRS".to_string());
        assert_eq!(redeem_code("MOTH-ABCD-EFGH-JKMN-PQRS"), want);
        assert_eq!(redeem_code("  moth abcd-efgh\njkmn pqrs "), want);
        assert_eq!(redeem_code("abcdefghjkmnpqrs"), want);
        assert_eq!(redeem_code("MOTH-OOII-LL00-1111-0000").as_deref(), Some("MOTH-0011-1100-1111-0000"));
        for bad in ["", "MOTH-ABCD", "MOTH-ABCD-EFGH-JKMN-PQRU", "MOTH-ABCD-EFGH-JKMN-PQRS-T", "MOTH-LICENCE-1.eyJ.abc", "ÄBCDEFGHJKMNPQRS", "MOTX-ABCD-EFGH-JKMN-PQRS"] {
            assert_eq!(redeem_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_failed_fetch_waits_a_day_unless_the_person_adds_a_key() {
        let now = 1_000_000;
        assert!(pack_retry_due(None, now, false));
        assert!(!pack_retry_due(Some(now - 3600), now, false));
        assert!(pack_retry_due(Some(now - 3600), now, true));
        assert!(pack_retry_due(Some(now - PACK_RETRY_SECS), now, false));
        assert!(pack_retry_due(Some(now + 3600), now, false), "a failure stamped in the future (clock moved back) does not block for good");
    }
}
