use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use super::ids::EventId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    PcWatcher,
    AndroidUsage,
    PsnPoll,
    XboxPoll,
    SwitchPoll,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Precision {
    Measured,
    Derived,
    Lump,
}

/// How sure we are which game the time belongs to; separate from `Precision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attribution {
    Exact,
    Confirmed,
    Inferred,
    Unattributed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Fact {
    SessionRecorded(SessionRecorded),
    SessionAmended(SessionAmended),
    ConsoleSnapshot {
        account: String,
        title: String,
        total_minutes: u64,
        play_count: Option<u32>,
        last_played: Option<i64>,
        at: i64,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        device: Option<String>,
        #[serde(default)]
        day: Option<String>,
        #[serde(default)]
        offset_secs: Option<i32>,
    },
    ConsolePoll {
        account: String,
        at: i64,
        #[serde(default)]
        unreadable: Vec<String>,
        #[serde(default)]
        removed: Vec<String>,
        #[serde(default)]
        fresh: bool,
    },
    Set { key: String, value: Value },
    Reverted { target: EventId },
    Restored { target: EventId },
}

/// Times and text are kept exactly as the database stored them (RFC 3339 strings, `minutes` as
/// recorded) so a projection can be compared with the old table field for field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecorded {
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
    /// What a derived session was worked out from (`derive::psn_basis` / `switch_basis`), so the same
    /// derivation is never recorded twice, even after the session is changed or removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// Its end was set by crash or restart recovery, not by the player stopping it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
}

/// A clock disagreement noticed when a session arrived, and roughly how many minutes the two clocks were apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ClockOff {
    pub device: String,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub minutes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub seen_by: Option<String>,
}

/// A partial change to one recorded session; absent fields are left as they were.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionAmended {
    pub target: EventId,
    pub appid: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub minutes: Option<f64>,
    pub edited: Option<bool>,
    pub flagged: Option<bool>,
    /// Marks the session's clock as having looked wrong; a later `clock_kept` wins over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_off: Option<ClockOff>,
    /// The player kept the times as they are; the clock mark stays off for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_kept: Option<bool>,
}

impl SessionAmended {
    pub fn of(target: EventId) -> Self {
        Self { target, appid: None, start: None, end: None, minutes: None, edited: None, flagged: None, clock_off: None, clock_kept: None }
    }
}

pub const KNOWN_KINDS: [&str; 7] = ["session_recorded", "session_amended", "console_snapshot", "console_poll", "set", "reverted", "restored"];

#[derive(Debug, Clone, PartialEq)]
pub enum Payload {
    Fact(Fact),
    Unknown { kind: String, data: Value },
}

impl Serialize for Payload {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Payload::Fact(f) => f.serialize(s),
            Payload::Unknown { kind, data } => serde_json::json!({ "kind": kind, "data": data }).serialize(s),
        }
    }
}

impl Payload {
    pub fn kind(&self) -> &str {
        match self {
            Payload::Fact(Fact::SessionRecorded(_)) => "session_recorded",
            Payload::Fact(Fact::SessionAmended(_)) => "session_amended",
            Payload::Fact(Fact::ConsoleSnapshot { .. }) => "console_snapshot",
            Payload::Fact(Fact::ConsolePoll { .. }) => "console_poll",
            Payload::Fact(Fact::Set { .. }) => "set",
            Payload::Fact(Fact::Reverted { .. }) => "reverted",
            Payload::Fact(Fact::Restored { .. }) => "restored",
            Payload::Unknown { kind, .. } => kind,
        }
    }

    /// A kind we do not know is kept as-is. A kind we do know that fails to parse is an error
    /// for the current schema, and kept as-is when it came from a newer one.
    pub(super) fn from_value(value: Value, from_newer_schema: bool) -> Result<Self, String> {
        let kind = value.get("kind").and_then(Value::as_str).ok_or("payload has no kind")?.to_string();
        match serde_json::from_value::<Fact>(value.clone()) {
            Ok(f) => Ok(Payload::Fact(f)),
            Err(e) if KNOWN_KINDS.contains(&kind.as_str()) && !from_newer_schema => Err(format!("bad {kind} payload: {e}")),
            Err(_) => Ok(Payload::Unknown { kind, data: value.get("data").cloned().unwrap_or(Value::Null) }),
        }
    }
}
