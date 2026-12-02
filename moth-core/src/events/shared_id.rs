//! Telling that another install writes under this device's id (a copied data folder): the shared
//! place holds chunks of "our" stream that our own log does not match.

use std::collections::BTreeMap;

use super::{Event, Hlc};

/// A chunk of this device's own id reaches past the last event this install wrote.
pub fn reaches_past_log(have: u64, chunks: &[(u64, u64)]) -> bool {
    chunks.iter().any(|(_, last, ..)| *last > have)
}

/// The own-id chunks not yet compared with the log: the ones ending after `verified`, inside what the log holds.
/// A range held in several copies (Drive keeps one per sync code) appears once.
pub fn to_compare(verified: u64, have: u64, chunks: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut found: Vec<(u64, u64)> = chunks.iter().copied().filter(|(_, last)| *last > verified && *last <= have).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// A sweep over the own chunks already sent starts at most this often.
pub const RECHECK_EVERY_SECS: i64 = 86_400;

/// How many own chunks one pass looks at while a sweep runs.
pub const RECHECK_BATCH: usize = 20;

/// Where the daily sweep stands: the chunks to open this pass, the position to keep and when the sweep began.
#[derive(Debug, PartialEq, Eq)]
pub struct Recheck {
    pub batch: Vec<(u64, u64)>,
    pub cursor: u64,
    pub started: Option<i64>,
}

/// The next slice of the daily sweep over own chunks up to `sent`. A sweep begins when none ran for a
/// day (or the clock went back), then walks the chunks in order `limit` at a time, one slice per pass;
/// `cursor` is the end of the last chunk looked at and 0 when no sweep is running.
pub fn recheck(started: Option<i64>, cursor: u64, now: i64, sent: u64, chunks: &[(u64, u64)], limit: usize) -> Recheck {
    let running = cursor > 0;
    if !running && !started.is_none_or(|t| t > now || now - t >= RECHECK_EVERY_SECS) {
        return Recheck { batch: Vec::new(), cursor: 0, started };
    }
    let mut ranges: Vec<(u64, u64)> = chunks.iter().copied().filter(|(_, last)| *last > cursor && *last <= sent).collect();
    ranges.sort_by_key(|(first, last)| (*last, *first));
    ranges.dedup();
    let batch: Vec<(u64, u64)> = ranges.into_iter().take(limit).collect();
    let next = if batch.len() < limit { 0 } else { batch.last().map_or(0, |(_, last)| *last) };
    Recheck { batch, cursor: next, started: if running { started } else { Some(now) } }
}

/// Whether every sequence number of `range` lies inside one of the `good` chunks (ranges that open under the current key).
pub fn covered(range: (u64, u64), good: &[(u64, u64)]) -> bool {
    let mut sorted: Vec<(u64, u64)> = good.iter().copied().filter(|(first, last)| *last >= range.0 && *first <= range.1).collect();
    sorted.sort_unstable();
    let mut next = u128::from(range.0);
    for (first, last) in sorted {
        if u128::from(first) > next {
            return false;
        }
        next = next.max(u128::from(last) + 1);
    }
    next > u128::from(range.1)
}

/// Whether two chunk ranges share a sequence number.
pub fn overlaps(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

/// The stretches of `1..=exported` that no listed chunk name touches, left to right. Names only: what a
/// chunk holds is not looked at.
pub fn holes(exported: u64, chunks: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut sorted: Vec<(u64, u64)> = chunks.iter().copied().filter(|(first, _)| *first <= exported).collect();
    sorted.sort_unstable();
    let mut out = Vec::new();
    let mut next = 1u128;
    for (first, last) in sorted {
        if u128::from(first) > next {
            out.push((next as u64, first - 1));
        }
        next = next.max(u128::from(last) + 1);
    }
    if next <= u128::from(exported) {
        out.push((next as u64, exported));
    }
    out
}

/// Whether some other chunk in `others` strictly contains `range`.
pub fn inside_wider(range: (u64, u64), others: &[(u64, u64)]) -> bool {
    others.iter().any(|o| *o != range && o.0 <= range.0 && o.1 >= range.1)
}

/// Whether a range none of whose copies opens is a candidate for being sealed again from the local log: at least one
/// copy was read and failed to open, none is in a newer format, and the range lies inside what the current
/// code has exported (`exported`), where its export leaves no hole. Whether other chunks cover it is `covered`.
pub fn mend_candidate(last: u64, exported: u64, any_failed_to_open: bool, any_newer_format: bool) -> bool {
    any_failed_to_open && !any_newer_format && last <= exported
}

/// How far the log has been checked after a clean comparison: the end of the last chunk inside the log.
pub fn verified_after(verified: u64, have: u64, chunks: &[(u64, u64)]) -> u64 {
    chunks.iter().map(|(_, last)| *last).filter(|last| *last <= have).fold(verified, u64::max)
}

/// Whether a chunk holds an event that is not the one this log has at that sequence number (same
/// clock stamp), or one the log lacks above `compacted_through`; below that mark compaction removed it.
pub fn differs_from_log(local: &BTreeMap<u64, Hlc>, chunk: &[Event], compacted_through: u64) -> bool {
    chunk.iter().any(|e| match local.get(&e.id.seq) {
        Some(hlc) => hlc != &e.hlc,
        None => e.id.seq > compacted_through,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_past_what_the_log_holds_is_foreign() {
        assert!(reaches_past_log(10, &[(1, 10), (11, 12)]));
        assert!(!reaches_past_log(10, &[(1, 10), (5, 10)]));
        assert!(!reaches_past_log(0, &[]));
    }

    #[test]
    fn only_new_chunks_inside_the_log_are_compared() {
        let chunks = [(1, 5), (6, 9), (10, 14)];
        assert_eq!(to_compare(5, 9, &chunks), [(6, 9)]);
        assert_eq!(verified_after(5, 9, &chunks), 9);
        assert_eq!(verified_after(5, 4, &chunks), 5);
    }

    #[test]
    fn a_range_held_twice_is_compared_once() {
        assert_eq!(to_compare(0, 9, &[(1, 5), (1, 5), (6, 9)]), [(1, 5), (6, 9)]);
    }

    #[test]
    fn a_range_is_covered_when_good_chunks_leave_no_hole_in_it() {
        assert!(covered((3, 6), &[(1, 4), (5, 9)]));
        assert!(covered((3, 4), &[(1, 9)]));
        assert!(!covered((3, 6), &[(1, 4), (6, 9)]));
        assert!(!covered((3, 6), &[]));
        assert!(!covered((3, 6), &[(1, 4)]));
        assert!(!covered((3, 6), &[(5, 9)]));
        assert!(covered((u64::MAX, u64::MAX), &[(1, u64::MAX)]));
    }

    #[test]
    fn only_a_range_inside_the_export_that_failed_to_open_and_is_not_newer_is_a_candidate() {
        assert!(mend_candidate(5, 5, true, false));
        assert!(!mend_candidate(6, 5, true, false), "past what this code exported");
        assert!(!mend_candidate(5, 5, false, false), "nothing was read that failed to open");
        assert!(!mend_candidate(5, 5, true, true), "a newer format is never replaced");
        assert!(overlaps((1, 3), (3, 5)) && !overlaps((1, 2), (3, 5)));
    }

    #[test]
    fn holes_are_the_stretches_no_chunk_name_touches() {
        assert_eq!(holes(9, &[(6, 9)]), [(1, 5)]);
        assert_eq!(holes(9, &[(1, 3), (7, 9)]), [(4, 6)]);
        assert_eq!(holes(9, &[(1, 4), (3, 9)]), []);
        assert_eq!(holes(9, &[(1, 4)]), [(5, 9)]);
        assert_eq!(holes(9, &[]), [(1, 9)]);
        assert_eq!(holes(0, &[]), []);
        assert_eq!(holes(5, &[(1, 5), (6, 9)]), [], "chunks past the export are ignored");
        assert_eq!(holes(5, &[(1, 5), (1, 5)]), []);
    }

    #[test]
    fn a_range_is_inside_a_wider_one_only_when_strictly_contained() {
        assert!(inside_wider((3, 4), &[(1, 9)]));
        assert!(inside_wider((3, 4), &[(3, 9)]));
        assert!(!inside_wider((3, 4), &[(3, 4)]));
        assert!(!inside_wider((3, 6), &[(1, 4), (5, 9)]));
    }

    #[test]
    fn the_sweep_starts_once_a_day_and_walks_the_sent_chunks_in_slices() {
        let chunks = [(1, 2), (3, 4), (5, 6), (7, 8), (9, 10)];
        let first = recheck(None, 0, 1000, 8, &chunks, 3);
        assert_eq!(first, Recheck { batch: vec![(1, 2), (3, 4), (5, 6)], cursor: 6, started: Some(1000) });
        let second = recheck(first.started, first.cursor, 1060, 8, &chunks, 3);
        assert_eq!(second, Recheck { batch: vec![(7, 8)], cursor: 0, started: Some(1000) }, "chunks past `sent` are not looked at");
        let quiet = recheck(second.started, 0, 1000 + RECHECK_EVERY_SECS - 1, 8, &chunks, 3);
        assert_eq!(quiet, Recheck { batch: vec![], cursor: 0, started: Some(1000) });
        let again = recheck(Some(1000), 0, 1000 + RECHECK_EVERY_SECS, 8, &chunks, 3);
        assert_eq!((again.batch.len(), again.started), (3, Some(1000 + RECHECK_EVERY_SECS)));
        let back = recheck(Some(5000), 0, 1000, 8, &chunks, 3);
        assert_eq!(back.started, Some(1000), "a sweep dated in the future is due");
    }

    #[test]
    fn a_slice_that_ends_exactly_at_the_last_chunk_finishes_on_the_next_pass() {
        let chunks = [(1, 2), (3, 4)];
        let a = recheck(None, 0, 10, 4, &chunks, 2);
        assert_eq!((a.batch.len(), a.cursor), (2, 4));
        let b = recheck(a.started, a.cursor, 70, 4, &chunks, 2);
        assert_eq!((b.batch.len(), b.cursor), (0, 0));
    }

    #[test]
    fn a_hole_below_the_compaction_mark_is_not_foreign() {
        use super::super::{Attribution, DeviceId, Fact, Payload, Precision, Source, Writer};
        let mut w = Writer::new(DeviceId::new("pc").unwrap(), 60_000);
        let chunk: Vec<Event> = (1..=3)
            .map(|n| w.write(n * 1000, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(Fact::Set { key: "k".into(), value: n.into() })).unwrap())
            .collect();
        let mut local: BTreeMap<u64, Hlc> = chunk.iter().map(|e| (e.id.seq, e.hlc.clone())).collect();
        assert!(!differs_from_log(&local, &chunk, 0));
        local.remove(&2);
        assert!(differs_from_log(&local, &chunk, 0));
        assert!(differs_from_log(&local, &chunk, 1));
        assert!(!differs_from_log(&local, &chunk, 2));
        local.insert(2, chunk[0].hlc.clone());
        assert!(differs_from_log(&local, &chunk, 9), "a stamp mismatch still counts");
    }
}
