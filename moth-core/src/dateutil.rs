use chrono::{DateTime, Duration, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, Timelike};

pub const FIRST_YEAR: i32 = 1970;

pub fn parse_dt(s: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(s).unwrap_or_else(|e| panic!("invalid datetime {s:?}: {e}"))
}

pub fn parse_date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap_or_else(|e| panic!("invalid date {s:?}: {e}"))
}

/// For text that came from outside (a backup file, an old database): `None` instead of a panic.
pub fn try_parse_dt(s: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(s).ok()
}

pub fn try_parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

const GAP_STEP_MINUTES: i64 = 1;
const GAP_LIMIT_MINUTES: i64 = 180;

/// A wall-clock time as a stamp at the offset in force at that moment. An ambiguous time (clocks
/// going back) takes the earlier instant; a time that doesn't exist (clocks going forward) moves to
/// the first moment that does. `resolve` is the zone: the system's in the app, a fixed one in tests.
pub fn resolve_local(local: NaiveDateTime, resolve: impl Fn(&NaiveDateTime) -> LocalResult<DateTime<FixedOffset>>) -> Result<DateTime<FixedOffset>, String> {
    let mut at = local;
    while at - local <= Duration::minutes(GAP_LIMIT_MINUTES) {
        match resolve(&at) {
            LocalResult::Single(t) => return Ok(t),
            LocalResult::Ambiguous(first, second) => return Ok(first.min(second)),
            LocalResult::None => at = at.with_second(0).and_then(|t| t.with_nanosecond(0)).unwrap_or(at) + Duration::minutes(GAP_STEP_MINUTES),
        }
    }
    Err(format!("that local time doesn't exist: {local}"))
}

#[cfg(test)]
pub(crate) mod test_zone {
    use chrono::{FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, TimeZone};

    /// Central Europe with the 2026 rules: +01:00, and +02:00 from 29 Mar 01:00Z to 25 Oct 01:00Z.
    #[derive(Debug, Clone, Copy)]
    pub struct Europe;

    #[derive(Debug, Clone, Copy)]
    pub struct EuOffset(FixedOffset);

    impl Offset for EuOffset {
        fn fix(&self) -> FixedOffset {
            self.0
        }
    }

    impl std::fmt::Display for EuOffset {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.fmt(f)
        }
    }

    fn at(m: u32, d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(1, 0, 0).unwrap()
    }

    fn east(hours: i32) -> EuOffset {
        EuOffset(FixedOffset::east_opt(hours * 3600).unwrap())
    }

    impl TimeZone for Europe {
        type Offset = EuOffset;

        fn from_offset(_: &EuOffset) -> Europe {
            Europe
        }

        fn offset_from_local_date(&self, _: &NaiveDate) -> MappedLocalTime<EuOffset> {
            MappedLocalTime::Single(east(1))
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<EuOffset> {
            let (spring, autumn) = (at(3, 29), at(10, 25));
            if *local >= spring + chrono::Duration::hours(1) && *local < spring + chrono::Duration::hours(2) {
                MappedLocalTime::None
            } else if *local >= autumn + chrono::Duration::hours(1) && *local < autumn + chrono::Duration::hours(2) {
                MappedLocalTime::Ambiguous(east(2), east(1))
            } else if *local >= spring + chrono::Duration::hours(2) && *local < autumn + chrono::Duration::hours(1) {
                MappedLocalTime::Single(east(2))
            } else {
                MappedLocalTime::Single(east(1))
            }
        }

        fn offset_from_utc_date(&self, _: &NaiveDate) -> EuOffset {
            east(1)
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> EuOffset {
            if *utc >= at(3, 29) && *utc < at(10, 25) { east(2) } else { east(1) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use test_zone::Europe;

    fn local(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap()
    }

    fn stamp(s: &str) -> String {
        resolve_local(local(s), |t| Europe.from_local_datetime(t).map(|d| d.fixed_offset())).unwrap().to_rfc3339()
    }

    #[test]
    fn a_summer_day_resolves_at_the_summer_offset_whatever_the_season_now() {
        assert_eq!(stamp("2026-07-10T20:00"), "2026-07-10T20:00:00+02:00");
        assert_eq!(stamp("2026-01-10T20:00"), "2026-01-10T20:00:00+01:00");
    }

    #[test]
    fn an_ambiguous_time_takes_the_earlier_instant() {
        assert_eq!(stamp("2026-10-25T02:30"), "2026-10-25T02:30:00+02:00");
    }

    #[test]
    fn a_time_in_the_gap_moves_to_the_first_moment_that_exists() {
        assert_eq!(stamp("2026-03-29T02:30"), "2026-03-29T03:00:00+02:00");
        assert_eq!(stamp("2026-03-29T01:59"), "2026-03-29T01:59:00+01:00");
        assert_eq!(stamp("2026-03-29T03:00"), "2026-03-29T03:00:00+02:00");
    }

    #[test]
    fn any_time_in_the_gap_lands_exactly_on_its_end() {
        for t in ["02:00", "02:10", "02:29", "02:45", "02:59"] {
            assert_eq!(stamp(&format!("2026-03-29T{t}")), "2026-03-29T03:00:00+02:00", "{t}");
        }
    }

    #[test]
    fn a_half_hour_gap_ends_on_the_half_hour() {
        let lord_howe = |t: &NaiveDateTime| {
            let (from, to) = (local("2026-10-04T02:00"), local("2026-10-04T02:30"));
            if *t >= from && *t < to { LocalResult::None } else { LocalResult::Single(FixedOffset::east_opt(11 * 3600).unwrap().from_local_datetime(t).unwrap()) }
        };
        for t in ["02:00", "02:07", "02:29"] {
            assert_eq!(resolve_local(local(&format!("2026-10-04T{t}")), lord_howe).unwrap().to_rfc3339(), "2026-10-04T02:30:00+11:00", "{t}");
        }
    }

    #[test]
    fn a_zone_that_never_resolves_is_an_error() {
        assert!(resolve_local(local("2026-03-29T02:30"), |_| LocalResult::None).is_err());
    }
}
