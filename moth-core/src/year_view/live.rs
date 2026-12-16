use chrono::{Duration, NaiveDateTime};

use super::{YearInput, YearSession};

/// Id of the running session's stand-in row; real ids are positive.
pub const LIVE_ID: i64 = -1;

/// The session being recorded now, for the Year totals and timeline until it is saved.
#[derive(Debug, Clone)]
pub struct LiveSession {
    /// The game's primary copy.
    pub appid: String,
    /// Local wall-clock start.
    pub start: NaiveDateTime,
    /// Minutes played so far, not counting pauses.
    pub elapsed_minutes: f64,
    pub device: String,
    pub store: String,
}

impl LiveSession {
    fn as_session(&self) -> YearSession {
        YearSession {
            id: LIVE_ID,
            appid: self.appid.clone(),
            start: self.start,
            end: Some(self.start + Duration::seconds((self.elapsed_minutes * 60.0).round() as i64)),
            minutes: self.elapsed_minutes,
            kind: "auto".to_string(),
            source: Some("live".to_string()),
            device: self.device.clone(),
            store: self.store.clone(),
            edited: false,
            recovered: false,
            clock_off: None,
        }
    }
}

/// The input with the running session added as one more row, when there is one.
pub(super) fn with_live(input: &YearInput) -> Option<YearInput> {
    let live = input.live.as_ref()?;
    let mut out = input.clone();
    out.sessions.push(live.as_session());
    Some(out)
}
