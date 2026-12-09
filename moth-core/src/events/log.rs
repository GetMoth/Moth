use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use super::ids::{DeviceId, EventId, Hlc};
use super::payload::{Attribution, Fact, Payload, Precision, Source};

pub const CURRENT_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "RawEvent")]
pub struct Event {
    pub id: EventId,
    pub hlc: Hlc,
    pub source: Source,
    pub precision: Precision,
    pub attribution: Attribution,
    pub schema: u32,
    pub payload: Payload,
    /// Fields of the event itself that a newer version added; kept so a stored or relayed event is not narrowed.
    pub extra: Map<String, Value>,
    /// Fields of the payload's data that a newer version added.
    pub payload_extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct RawEvent {
    id: EventId,
    hlc: Hlc,
    source: Source,
    precision: Precision,
    attribution: Attribution,
    schema: u32,
    payload: Value,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn unknown_data_fields(received: &Value, payload: &Payload) -> Map<String, Value> {
    let (Payload::Fact(fact), Some(data)) = (payload, received.get("data").and_then(Value::as_object)) else {
        return Map::new();
    };
    let known = serde_json::to_value(fact).ok().and_then(|v| v.get("data").and_then(Value::as_object).map(|o| o.keys().cloned().collect::<BTreeSet<_>>())).unwrap_or_default();
    data.iter().filter(|(k, _)| !known.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

impl TryFrom<RawEvent> for Event {
    type Error = String;
    fn try_from(raw: RawEvent) -> Result<Self, String> {
        let payload = Payload::from_value(raw.payload.clone(), raw.schema > CURRENT_SCHEMA)?;
        let payload_extra = unknown_data_fields(&raw.payload, &payload);
        Ok(Event { id: raw.id, hlc: raw.hlc, source: raw.source, precision: raw.precision, attribution: raw.attribution, schema: raw.schema, payload, extra: raw.extra, payload_extra })
    }
}

impl Serialize for Event {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Out<'a> {
            id: &'a EventId,
            hlc: &'a Hlc,
            source: Source,
            precision: Precision,
            attribution: Attribution,
            schema: u32,
            payload: Value,
            #[serde(flatten)]
            extra: &'a Map<String, Value>,
        }
        let mut payload = serde_json::to_value(&self.payload).map_err(serde::ser::Error::custom)?;
        if let Some(data) = payload.get_mut("data").and_then(Value::as_object_mut) {
            for (k, v) in &self.payload_extra {
                data.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        Out { id: &self.id, hlc: &self.hlc, source: self.source, precision: self.precision, attribution: self.attribution, schema: self.schema, payload, extra: &self.extra }.serialize(s)
    }
}

impl Event {
    /// Of two events with the same id and different content, whether this one is the one every device keeps.
    pub fn sorts_before(&self, other: &Event) -> bool {
        match self.hlc.cmp(&other.hlc) {
            std::cmp::Ordering::Equal => serde_json::to_string(self).unwrap_or_default() < serde_json::to_string(other).unwrap_or_default(),
            order => order.is_lt(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    Added,
    Duplicate,
    /// Same id, different content: the one that sorts first by (hlc, json) is kept, on every device.
    Replaced,
    Rejected,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventLog {
    events: BTreeMap<EventId, Event>,
}

impl EventLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn get(&self, id: &EventId) -> Option<&Event> {
        self.events.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Event> {
        self.events.values()
    }

    pub fn insert(&mut self, event: Event) -> Inserted {
        match self.events.get(&event.id) {
            None => {
                self.events.insert(event.id.clone(), event);
                Inserted::Added
            }
            Some(have) if *have == event => Inserted::Duplicate,
            Some(have) if event.sorts_before(have) => {
                self.events.insert(event.id.clone(), event);
                Inserted::Replaced
            }
            Some(_) => Inserted::Rejected,
        }
    }

    /// Returns how many events were new or changed.
    pub fn merge(&mut self, other: &EventLog) -> usize {
        other.iter().filter(|e| matches!(self.insert((*e).clone()), Inserted::Added | Inserted::Replaced)).count()
    }

    pub fn max_seq(&self, device: &DeviceId) -> Option<u64> {
        self.events.keys().filter(|id| &id.device == device).map(|id| id.seq).max()
    }

    pub fn max_hlc_of(&self, device: &DeviceId) -> Option<&Hlc> {
        self.events.values().filter(|e| &e.id.device == device).map(|e| &e.hlc).max()
    }

    /// Targets whose newest Reverted/Restored event (by hlc, then id) is a Reverted.
    pub fn reverted(&self) -> BTreeSet<EventId> {
        let mut latest: BTreeMap<&EventId, (&Hlc, &EventId, bool)> = BTreeMap::new();
        for e in self.events.values() {
            let (target, is_revert) = match &e.payload {
                Payload::Fact(Fact::Reverted { target }) => (target, true),
                Payload::Fact(Fact::Restored { target }) => (target, false),
                _ => continue,
            };
            let entry = (&e.hlc, &e.id, is_revert);
            match latest.get(target) {
                Some(cur) if (cur.0, cur.1) >= (entry.0, entry.1) => {}
                _ => {
                    latest.insert(target, entry);
                }
            }
        }
        latest.into_iter().filter(|(_, v)| v.2).map(|(k, _)| k.clone()).collect()
    }

    /// Events that have not been reverted, control events (Reverted/Restored) excluded.
    pub fn live(&self) -> Vec<&Event> {
        let reverted = self.reverted();
        self.events
            .values()
            .filter(|e| !reverted.contains(&e.id) && !matches!(e.payload, Payload::Fact(Fact::Reverted { .. } | Fact::Restored { .. })))
            .collect()
    }

    pub fn latest_set(&self, key: &str) -> Option<&Value> {
        self.live()
            .into_iter()
            .filter_map(|e| match &e.payload {
                Payload::Fact(Fact::Set { key: k, value }) if k == key => Some(((&e.hlc, &e.id), value)),
                _ => None,
            })
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, v)| v)
    }

    pub fn sessions(&self) -> Vec<&Event> {
        self.live().into_iter().filter(|e| matches!(e.payload, Payload::Fact(Fact::SessionRecorded(_)))).collect()
    }

    /// Two devices polling the same account see the same snapshot: one per (account, title, console,
    /// day, at, total), the lowest event id wins.
    pub fn snapshots(&self) -> Vec<&Event> {
        type Key<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, i64, u64);
        let mut seen: BTreeMap<Key, &Event> = BTreeMap::new();
        for e in self.live() {
            if let Payload::Fact(Fact::ConsoleSnapshot { account, title, device, day, at, total_minutes, .. }) = &e.payload {
                seen.entry((account.as_str(), title.as_str(), device.as_deref(), day.as_deref(), *at, *total_minutes)).or_insert(e);
            }
        }
        seen.into_values().collect()
    }
}
