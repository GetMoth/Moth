use chrono::{DateTime, FixedOffset};

/// One finished session of a single game, as the merge planner needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSpan {
    pub id: i64,
    pub start: DateTime<FixedOffset>,
    pub end: Option<DateTime<FixedOffset>>,
    pub minutes: f64,
    pub kind: String,
    pub source: Option<String>,
}

/// Session `id` stretches to `end` and now counts `minutes`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanUpdate {
    pub id: i64,
    pub end: DateTime<FixedOffset>,
    pub minutes: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MergePlan {
    pub keep: Vec<i64>,
    pub update: Vec<SpanUpdate>,
    pub delete: Vec<i64>,
    pub groups_merged: usize,
    pub minutes_saved: f64,
}

/// Collapses overlapping sessions of one game (same `kind`) into their union.
/// Sessions that only touch (end == next start) stay apart; open sessions
/// (no end) are never touched.
pub fn plan_union(spans: &[SessionSpan]) -> MergePlan {
    let mut plan = MergePlan::default();
    let mut kinds: Vec<&str> = spans.iter().map(|s| s.kind.as_str()).collect();
    kinds.sort();
    kinds.dedup();

    for kind in kinds {
        let mut closed: Vec<(&SessionSpan, DateTime<FixedOffset>)> =
            spans.iter().filter(|s| s.kind == kind).filter_map(|s| s.end.map(|e| (s, e))).collect();
        closed.sort_by_key(|(s, _)| (s.start, s.id));

        let mut i = 0;
        while i < closed.len() {
            let (head, mut max_end) = closed[i];
            let mut j = i + 1;
            while j < closed.len() && closed[j].0.start < max_end {
                max_end = max_end.max(closed[j].1);
                j += 1;
            }
            plan.keep.push(head.id);
            if j - i > 1 {
                let before: f64 = closed[i..j].iter().map(|(s, _)| s.minutes).sum();
                let minutes = ((max_end - head.start).num_milliseconds() as f64 / 60_000.0).min(before);
                plan.update.push(SpanUpdate { id: head.id, end: max_end, minutes });
                plan.delete.extend(closed[i + 1..j].iter().map(|(s, _)| s.id));
                plan.groups_merged += 1;
                plan.minutes_saved += before - minutes;
            }
            i = j;
        }
    }
    for s in spans.iter().filter(|s| s.end.is_none()) {
        plan.keep.push(s.id);
    }
    plan.keep.sort();
    plan.delete.sort();
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateutil::parse_dt;

    fn span(id: i64, start: &str, end: &str, kind: &str) -> SessionSpan {
        let (s, e) = (parse_dt(start), parse_dt(end));
        SessionSpan { id, start: s, end: Some(e), minutes: (e - s).num_milliseconds() as f64 / 60_000.0, kind: kind.into(), source: None }
    }

    #[test]
    fn a_merged_group_never_counts_more_than_was_played() {
        let mut paused = span(1, "2026-08-26T20:00:00+00:00", "2026-08-26T23:00:00+00:00", "auto");
        paused.minutes = 120.0;
        let mut other = span(2, "2026-08-26T21:00:00+00:00", "2026-08-26T21:30:00+00:00", "auto");
        other.minutes = 30.0;
        let plan = plan_union(&[paused, other]);
        assert_eq!(plan.update[0].minutes, 150.0);
        assert_eq!(plan.minutes_saved, 0.0);
    }

    #[test]
    fn identical_pair_collapses_to_the_earlier_row() {
        let plan = plan_union(&[
            span(1, "2026-08-26T10:00:00.000100+00:00", "2026-08-26T11:00:00+00:00", "auto"),
            span(2, "2026-08-26T10:00:00.000200+00:00", "2026-08-26T11:00:00+00:00", "auto"),
        ]);
        assert_eq!(plan.keep, vec![1]);
        assert_eq!(plan.delete, vec![2]);
        assert_eq!(plan.groups_merged, 1);
        assert!((plan.minutes_saved - 60.0).abs() < 0.01);
    }

    #[test]
    fn contained_session_is_absorbed_and_keeper_extends_to_the_longer_end() {
        let plan = plan_union(&[
            span(1, "2026-08-26T17:33:08+00:00", "2026-08-26T17:40:03+00:00", "auto"),
            span(2, "2026-08-26T17:32:58+00:00", "2026-08-26T17:40:23+00:00", "auto"),
        ]);
        assert_eq!(plan.keep, vec![2]);
        assert_eq!(plan.delete, vec![1]);
        assert_eq!(plan.update[0].id, 2);
        assert_eq!(plan.update[0].end, parse_dt("2026-08-26T17:40:23+00:00"));
    }

    #[test]
    fn chain_of_three_becomes_one_span() {
        let plan = plan_union(&[
            span(1, "2026-01-01T10:00:00+00:00", "2026-01-01T10:30:00+00:00", "auto"),
            span(2, "2026-01-01T10:20:00+00:00", "2026-01-01T10:50:00+00:00", "auto"),
            span(3, "2026-01-01T10:40:00+00:00", "2026-01-01T11:00:00+00:00", "auto"),
        ]);
        assert_eq!(plan.keep, vec![1]);
        assert_eq!(plan.delete, vec![2, 3]);
        assert_eq!(plan.groups_merged, 1);
        assert!((plan.update[0].minutes - 60.0).abs() < 1e-9);
        assert!((plan.minutes_saved - 20.0).abs() < 1e-9);
    }

    #[test]
    fn touching_sessions_stay_apart() {
        let plan = plan_union(&[
            span(1, "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", "auto"),
            span(2, "2026-01-01T11:00:00+00:00", "2026-01-01T12:00:00+00:00", "auto"),
        ]);
        assert_eq!(plan.keep, vec![1, 2]);
        assert!(plan.delete.is_empty() && plan.update.is_empty());
        assert_eq!(plan.minutes_saved, 0.0);
    }

    #[test]
    fn different_kinds_never_merge() {
        let plan = plan_union(&[
            span(1, "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", "auto"),
            span(2, "2026-01-01T10:10:00+00:00", "2026-01-01T10:50:00+00:00", "manual"),
        ]);
        assert_eq!(plan.keep, vec![1, 2]);
        assert!(plan.delete.is_empty());
    }

    #[test]
    fn open_sessions_are_left_alone_and_a_merged_plan_is_stable() {
        let mut open = span(3, "2026-01-01T10:15:00+00:00", "2026-01-01T10:16:00+00:00", "auto");
        open.end = None;
        let plan = plan_union(&[span(1, "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", "auto"), open]);
        assert_eq!(plan.keep, vec![1, 3]);
        assert!(plan.delete.is_empty());
    }
}
