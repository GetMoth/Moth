//! When a chunk file that cannot be read has failed for long enough to tell the person.

/// A chunk that fails to read is only reported once it has been failing this long; a file still being
/// downloaded or held open by another program usually clears by itself.
pub const REPORT_AFTER_SECS: i64 = 60 * 60;

/// Failures further apart than this are not one failure: the file read fine in between, or nothing was
/// looking (Moth closed, the device asleep). A few sync passes' worth.
pub const CONTINUOUS_GAP_SECS: i64 = 10 * 60;

/// When the current run of failures began, given when the stored run began and when its latest failure
/// was seen. A run that went quiet for longer than `CONTINUOUS_GAP_SECS`, or is dated in the future,
/// starts again at `now`.
pub fn run_started(first_failed: Option<i64>, last_failed: Option<i64>, now: i64) -> i64 {
    match (first_failed, last_failed) {
        (Some(first), Some(last)) if first <= last && last <= now && now - last <= CONTINUOUS_GAP_SECS => first,
        _ => now,
    }
}

/// Whether a chunk that first failed to read at `first_failed` has now failed for long enough to report.
/// A first failure dated in the future (the clock went back) counts as not long enough.
pub fn persistent(first_failed: i64, now: i64) -> bool {
    now >= first_failed && now - first_failed >= REPORT_AFTER_SECS
}

/// One chunk that could not be taken in: its range and why.
pub type Failed = (u64, u64, String);

/// Which of a pass's refused and unreadable chunks still matter once the pass is over: a range that ends at or
/// below `held` was taken by a later chunk (or was held already), so nothing is left to tell. A refused range
/// that overlaps a standing unreadable range is also held back until the unreadable file can be read: the
/// unreadable file may be the replacement (new sync code or another copy) that supersedes it, so we don't raise
/// a misleading "different sync code" warning alongside an unreadable-file warning. Ranges appear once.
pub fn standing(refused: &[Failed], unread: &[Failed], held: u64) -> (Vec<Failed>, Vec<Failed>) {
    let keep = |list: &[Failed]| {
        let mut out: Vec<Failed> = Vec::new();
        for item in list.iter().filter(|(_, last, _)| *last > held) {
            if !out.iter().any(|o| (o.0, o.1) == (item.0, item.1)) {
                out.push(item.clone());
            }
        }
        out
    };
    let unread = keep(unread);
    let refused = keep(refused)
        .into_iter()
        .filter(|(first, last, _)| !unread.iter().any(|(u_first, u_last, _)| *first <= *u_last && *u_first <= *last))
        .collect();
    (refused, unread)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_a_later_chunk_made_up_for_does_not_stand() {
        let f = |a: u64, b: u64| (a, b, "why".to_string());
        let (refused, unread) = standing(&[f(1, 3), f(1, 3), f(7, 9)], &[f(4, 5), f(4, 5), f(1, 2)], 5);
        assert_eq!((refused, unread), (vec![f(7, 9)], vec![]));
        assert_eq!(standing(&[f(1, 3), f(1, 3)], &[], 0).0, vec![f(1, 3)]);
    }

    #[test]
    fn a_refused_chunk_overlapping_a_standing_unreadable_chunk_is_held_back() {
        let f = |a: u64, b: u64| (a, b, "why".to_string());
        assert_eq!(standing(&[f(1, 3)], &[f(1, 5)], 0), (vec![], vec![f(1, 5)]), "wider unreadable replacement");
        assert_eq!(standing(&[f(1, 5)], &[f(1, 5)], 0), (vec![], vec![f(1, 5)]), "same range, another copy unreadable");
        assert_eq!(standing(&[f(1, 5)], &[f(1, 3)], 0), (vec![], vec![f(1, 3)]), "earlier unreadable chunk blocks later ones");
        assert_eq!(standing(&[f(10, 12)], &[f(1, 3)], 0), (vec![f(10, 12)], vec![f(1, 3)]), "disjoint ranges stay separate");
    }

    #[test]
    fn a_failure_is_reported_only_after_an_hour() {
        assert!(!persistent(1000, 1000));
        assert!(!persistent(1000, 1000 + REPORT_AFTER_SECS - 1));
        assert!(persistent(1000, 1000 + REPORT_AFTER_SECS));
        assert!(!persistent(5000, 1000), "a failure from the future is not old");
    }

    #[test]
    fn only_an_unbroken_run_of_failures_keeps_its_start() {
        assert_eq!(run_started(None, None, 900), 900);
        assert_eq!(run_started(Some(100), Some(500), 560), 100);
        assert_eq!(run_started(Some(100), Some(500), 500 + CONTINUOUS_GAP_SECS), 100);
        assert_eq!(run_started(Some(100), Some(500), 500 + CONTINUOUS_GAP_SECS + 1), 500 + CONTINUOUS_GAP_SECS + 1, "a long quiet spell restarts the hour");
        assert_eq!(run_started(Some(100), None, 560), 560, "an old record without a last failure restarts");
        assert_eq!(run_started(Some(100), Some(900), 560), 560, "a failure from the future restarts");
    }
}
