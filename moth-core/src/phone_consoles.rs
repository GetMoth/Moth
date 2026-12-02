//! When the phone checks the consoles itself (G6, ROADMAP 1.8). A computer that is on checks PlayStation,
//! Nintendo and Xbox every `SYNC_EVERY_HOURS`; the phone does the same work only while no computer
//! covers it, so console play is not late when the computer stays off. Two devices polling the same
//! account never count play twice either way: both write to the console event log, whose baselines
//! decide what is new (`events::console`). Plain data in, plain data out; `now` is the caller's.
//! See src-tauri/README.md "Consoles from the phone".

use crate::unofficial::Connector;

/// A paired computer heard from within this long counts as on.
pub const COMPUTER_ON_SECS: i64 = 6 * 3600;
/// A computer covers a console only when it wrote something about that console's account this recently.
/// PlayStation and Xbox write a poll every check; Nintendo writes only when play changed, so a quiet week
/// on the Switch lets the phone check too (harmless: the log keeps the two from double counting).
pub const COMPUTER_COVERS_SECS: i64 = 7 * 24 * 3600;

/// What the phone knows about one connector, as ages in seconds (`None`: never).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhoneCheck {
    /// This phone's last good check of the connector.
    pub own_check_secs: Option<i64>,
    /// The freshest paired computer (desktop or Deck, not another phone), by its last sync with this phone.
    pub computer_seen_secs: Option<i64>,
    /// The newest console event another device wrote for this connector's account.
    pub others_wrote_secs: Option<i64>,
}

/// Whether the phone checks the connector now: its own check is due, and no computer that is on
/// evidently checks it. `every_secs` is the connector's normal background interval, so the phone is
/// never more frequent than a computer.
pub fn phone_checks(c: &PhoneCheck, every_secs: i64) -> bool {
    let due = c.own_check_secs.is_none_or(|s| s < 0 || s >= every_secs);
    let computer_on = c.computer_seen_secs.is_some_and(|s| s < COMPUTER_ON_SECS);
    let computer_covers = c.others_wrote_secs.is_some_and(|s| s < COMPUTER_COVERS_SECS);
    due && !(computer_on && computer_covers)
}

/// The connector an event-log target (`console:<account>`) belongs to: PlayStation's single account is
/// `me`, Xbox accounts are `xbox:<xuid>`, anything else is a Nintendo account id.
pub fn console_of_target(target: &str) -> Option<Connector> {
    let account = target.strip_prefix("console:")?;
    Some(if account == "me" {
        Connector::PlayStation
    } else if account.starts_with("xbox:") {
        Connector::XboxLive
    } else {
        Connector::Nintendo
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;
    const EVERY: i64 = 12 * H;

    fn check(own: Option<i64>, computer: Option<i64>, others: Option<i64>) -> PhoneCheck {
        PhoneCheck { own_check_secs: own, computer_seen_secs: computer, others_wrote_secs: others }
    }

    #[test]
    fn with_no_computer_the_phone_checks_on_the_normal_interval() {
        assert!(phone_checks(&check(None, None, None), EVERY));
        assert!(phone_checks(&check(Some(EVERY), None, None), EVERY));
        assert!(!phone_checks(&check(Some(EVERY - 1), None, None), EVERY), "never more often than the interval");
        assert!(phone_checks(&check(Some(-5), None, None), EVERY), "a clock set back does not block forever");
    }

    #[test]
    fn a_computer_that_is_on_and_checks_the_console_covers_it() {
        assert!(!phone_checks(&check(None, Some(2 * H), Some(3 * H)), EVERY));
        assert!(phone_checks(&check(None, Some(COMPUTER_ON_SECS), Some(3 * H)), EVERY), "the computer has been off for six hours");
    }

    #[test]
    fn a_computer_that_never_checks_this_console_does_not_hold_the_phone_back() {
        assert!(phone_checks(&check(None, Some(H), None), EVERY));
        assert!(phone_checks(&check(None, Some(H), Some(COMPUTER_COVERS_SECS)), EVERY));
    }

    #[test]
    fn targets_map_to_their_console() {
        assert_eq!(console_of_target("console:me"), Some(Connector::PlayStation));
        assert_eq!(console_of_target("console:xbox:2533"), Some(Connector::XboxLive));
        assert_eq!(console_of_target("console:8f3a"), Some(Connector::Nintendo));
        assert_eq!(console_of_target("session:abc"), None);
    }
}
