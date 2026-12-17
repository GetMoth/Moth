use std::collections::BTreeMap;

use super::ids::{DeviceId, EventId};
use super::log::{Event, EventLog};
use super::payload::{ClockOff, Fact, Payload, Precision, SessionAmended, SessionRecorded, Source};

/// One session as the `sessions` table shows it, derived from the log.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionState {
    pub appid: String,
    pub start: String,
    pub end: Option<String>,
    pub minutes: Option<f64>,
    pub source: Option<String>,
    pub flagged: bool,
    pub note: Option<String>,
    pub edited: bool,
    pub kind: String,
    pub place: Option<String>,
    pub recovered: bool,
    pub clock_off: Option<ClockOff>,
    pub clock_kept: bool,
}

impl From<&SessionRecorded> for SessionState {
    fn from(r: &SessionRecorded) -> Self {
        Self {
            appid: r.appid.clone(),
            start: r.start.clone(),
            end: r.end.clone(),
            minutes: r.minutes,
            source: r.source.clone(),
            flagged: r.flagged,
            note: r.note.clone(),
            edited: r.edited,
            kind: r.kind.clone(),
            place: r.place.clone(),
            recovered: r.recovered,
            clock_off: None,
            clock_kept: false,
        }
    }
}

impl From<SessionState> for SessionRecorded {
    fn from(s: SessionState) -> Self {
        Self { appid: s.appid, start: s.start, end: s.end, minutes: s.minutes, source: s.source, flagged: s.flagged, note: s.note, edited: s.edited, kind: s.kind, place: s.place, basis: None, recovered: s.recovered }
    }
}

impl SessionState {
    fn amend(&mut self, a: &SessionAmended) {
        if let Some(v) = &a.appid {
            self.appid = v.clone();
        }
        if let Some(v) = &a.start {
            self.start = v.clone();
        }
        if let Some(v) = &a.end {
            self.end = Some(v.clone());
        }
        if let Some(v) = a.minutes {
            self.minutes = Some(v);
        }
        if let Some(v) = a.edited {
            self.edited = v;
        }
        if let Some(v) = a.flagged {
            self.flagged = v;
        }
        if let Some(v) = &a.clock_off {
            self.clock_off = Some(v.clone());
        }
        if a.clock_kept == Some(true) {
            self.clock_kept = true;
        }
    }

    /// The clock mark the player still has to answer: kept or edited times settle it.
    pub fn clock_flag(&self) -> Option<&ClockOff> {
        self.clock_off.as_ref().filter(|_| !self.clock_kept && !self.edited)
    }
}

/// The state of one session, or `None` when it was never recorded or is currently reverted.
/// Amendments apply oldest first by (hlc, id), skipping any that were reverted.
pub fn session_state(log: &EventLog, id: &EventId) -> Option<SessionState> {
    project(log).remove(id)
}

/// Sessions whose minutes are not a plausible length of play (a peer's bad unit) are left out, and an amendment that would set such a length is ignored, so no reader turns them into a time and overflows.
pub fn project(log: &EventLog) -> BTreeMap<EventId, SessionState> {
    let live = log.live();
    let mut out: BTreeMap<EventId, SessionState> = BTreeMap::new();
    for e in &live {
        if let Payload::Fact(Fact::SessionRecorded(r)) = &e.payload {
            let state: SessionState = r.into();
            if crate::data_io::session_minutes_ok(state.minutes) {
                out.insert(e.id.clone(), state);
            }
        }
    }
    let mut amendments: Vec<_> = live
        .iter()
        .filter_map(|e| match &e.payload {
            Payload::Fact(Fact::SessionAmended(a)) => Some((&e.hlc, &e.id, a)),
            _ => None,
        })
        .collect();
    amendments.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    for (_, _, a) in amendments {
        if !crate::data_io::session_minutes_ok(a.minutes) {
            continue;
        }
        if let Some(state) = out.get_mut(&a.target) {
            state.amend(a);
        }
    }
    out
}

/// Which source and precision an existing `sessions.source` value stands for. Watcher rows (no
/// source) and hand-entered ones are measured; store and console imports are derived.
pub fn classify(source: Option<&str>) -> (Source, Precision) {
    match source {
        None | Some("watcher") | Some("detected") => (Source::PcWatcher, Precision::Measured),
        Some("nintendo") => (Source::SwitchPoll, Precision::Derived),
        Some("playstation") => (Source::PsnPoll, Precision::Derived),
        Some("xbox") => (Source::XboxPoll, Precision::Derived),
        Some("ea") => (Source::User, Precision::Derived),
        Some("android_usage") => (Source::AndroidUsage, Precision::Measured),
        Some(_) => (Source::User, Precision::Measured),
    }
}

/// The stream a device publishes its pre-log history under: `origin-<device>`. A session from before the log is
/// `origin-<device>:N`, N being its row id on that device, so two devices' history never shares an id.
pub fn prelog_device(own: &DeviceId) -> Option<DeviceId> {
    let tail: String = own.as_str().chars().take(MAX_SCOPED_TAIL).collect();
    DeviceId::new(format!("{ORIGIN}-{tail}")).ok()
}

/// Whose a session is: the device that wrote it, or for a pre-log stream the device it belongs to.
pub fn owner_of(device: &str) -> &str {
    device.strip_prefix("origin-").unwrap_or(device)
}

const ORIGIN: &str = "origin";
const MAX_SCOPED_TAIL: usize = 57;

/// An edit of a session that still carries the bare pre-log device `origin` (written by a build before the stream
/// had its own name) is re-aimed at `origin-<sender>:N`, the stream its sender publishes.
pub fn scoped_to_sender(event: &Event) -> Event {
    let mut event = event.clone();
    let Some(scoped) = prelog_device(&event.id.device) else { return event };
    let target = match &mut event.payload {
        Payload::Fact(Fact::SessionAmended(a)) => &mut a.target,
        Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) => target,
        _ => return event,
    };
    if target.device.as_str() == ORIGIN {
        target.device = scoped;
    }
    event
}

/// The target session an event is about, for indexing: the session it records, amends, reverts or restores.
pub fn session_of(payload: &Payload, own: &EventId) -> Option<EventId> {
    match payload {
        Payload::Fact(Fact::SessionRecorded(_)) => Some(own.clone()),
        Payload::Fact(Fact::SessionAmended(a)) => Some(a.target.clone()),
        Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) => Some(target.clone()),
        _ => None,
    }
}
