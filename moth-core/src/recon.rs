use crate::numeric::round;
use crate::stores::Store;

pub const MIN_DIFF_HOURS: f64 = 0.25;

/// A store's lifetime hours for one game next to Moth's record of it.
#[derive(Debug, Clone, Default)]
pub struct StoreHours {
    pub appid: String,
    pub store: String,
    pub store_hours: f64,
    pub moth_hours: f64,
    /// The store value the user chose to ignore last time, if any.
    pub ignored_store_hours: Option<f64>,
    /// How many hours more than the store Moth counted when the user chose to keep Moth's count, if ever.
    pub ignored_excess_hours: Option<f64>,
    /// The game has open Needs-you questions about these hours.
    pub held: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mismatch {
    pub appid: String,
    pub store: String,
    pub store_hours: f64,
    pub moth_hours: f64,
    /// Store minus Moth. Positive: play Moth missed. Negative: Moth counted
    /// more (idle time, for example).
    pub diff_hours: f64,
    /// Needs-you already asks about this game's hours, so the card does not offer to add them.
    pub held: bool,
}

/// Whether a copy is part of the store-hours check: its store reports lifetime playtime and
/// reported some. GOG and Epic are left out: their first snapshot holds no play time, so Moth's
/// own total would start from zero and every played game would look like a mismatch.
pub fn is_checked(appid: &str, store_minutes: i64) -> bool {
    store_minutes > 0 && Store::of(appid).facts().reports_lifetime_playtime && !crate::stores::zero_means_unasked(appid)
}

/// The key a store value the user chose to ignore is kept under.
pub fn ignore_key(appid: &str, store: &str) -> String {
    format!("{appid}:{store}")
}

/// The key the excess the user chose to keep is held under: Moth's count above the store's, in minutes.
pub fn excess_ignore_key(appid: &str, store: &str) -> String {
    format!("{}:excess", ignore_key(appid, store))
}

/// v20 `recon`: differences of at least a quarter hour, unless the user
/// already ignored this exact store value (a new store value asks again).
pub fn mismatches(rows: &[StoreHours]) -> Vec<Mismatch> {
    rows.iter()
        .filter_map(|r| {
            let store = round(r.store_hours, 1);
            let diff = round(store - r.moth_hours, 1);
            if diff.abs() < MIN_DIFF_HOURS || r.ignored_store_hours.is_some_and(|i| round(i, 1) == store) || (diff < 0.0 && r.ignored_excess_hours.is_some_and(|kept| -diff <= round(kept, 1))) {
                return None;
            }
            Some(Mismatch { appid: r.appid.clone(), store: r.store.clone(), store_hours: store, moth_hours: r.moth_hours, diff_hours: diff, held: r.held })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(store: f64, moth: f64, ignored: Option<f64>) -> StoreHours {
        StoreHours { appid: "1".into(), store: "Steam".into(), store_hours: store, moth_hours: moth, ignored_store_hours: ignored, ..Default::default() }
    }

    #[test]
    fn flags_differences_of_a_quarter_hour_either_way() {
        assert_eq!(mismatches(&[row(12.0, 10.2, None)])[0].diff_hours, 1.8);
        assert_eq!(mismatches(&[row(9.0, 10.0, None)])[0].diff_hours, -1.0);
        assert!(mismatches(&[row(10.2, 10.0, None)]).is_empty());
    }

    #[test]
    fn every_reporting_store_with_minutes_is_checked() {
        assert!(is_checked("1", 60) && is_checked("xbox:1", 60));
        assert!(!is_checked("1", 0) && !is_checked("gog:1", 60) && !is_checked("itch:1", 60) && !is_checked("local:x", 60));
        assert_eq!(ignore_key("xbox:1", "Xbox"), "xbox:1:Xbox");
    }

    #[test]
    fn only_steam_and_xbox_copies_with_minutes_are_checked() {
        assert!(is_checked("5", 60) && is_checked("xbox:1", 60));
        assert!(!is_checked("5", 0) && !is_checked("gog:5", 60) && !is_checked("epic:a", 60) && !is_checked("itch:1", 60));
    }

    #[test]
    fn a_kept_excess_stays_quiet_until_moths_excess_grows() {
        let kept = |store: f64, moth: f64| StoreHours { ignored_excess_hours: Some(2.0), ..row(store, moth, None) };
        assert!(mismatches(&[kept(10.0, 12.0)]).is_empty());
        assert!(mismatches(&[kept(11.0, 12.5)]).is_empty(), "the store moved and Moth's excess shrank");
        assert_eq!(mismatches(&[kept(10.0, 12.5)]).len(), 1, "half an hour more than the excess the person kept");
        assert_eq!(mismatches(&[StoreHours { ignored_excess_hours: Some(2.0), ..row(12.5, 10.0, None) }]).len(), 1, "a kept excess never hides missed play");
    }

    #[test]
    fn an_ignored_value_stays_quiet_until_the_store_changes() {
        assert!(mismatches(&[row(12.0, 10.0, Some(12.0))]).is_empty());
        assert_eq!(mismatches(&[row(13.0, 10.0, Some(12.0))]).len(), 1);
    }
}
