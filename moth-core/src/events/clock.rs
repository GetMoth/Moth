use super::ids::{DeviceId, EventId, Hlc};
use super::log::{Event, EventLog, CURRENT_SCHEMA};
use super::payload::{Attribution, Payload, Precision, Source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockError {
    /// The remote stamp is further ahead of our clock than the allowed skew.
    TooFarAhead { ahead_ms: u64 },
    CounterOverflow,
}

impl std::fmt::Display for ClockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClockError::TooFarAhead { ahead_ms } => write!(f, "another device's clock is {ahead_ms} ms ahead of this one"),
            ClockError::CounterOverflow => write!(f, "logical clock counter overflowed"),
        }
    }
}

impl std::error::Error for ClockError {}

#[derive(Debug, Clone)]
pub struct Clock {
    device: DeviceId,
    wall_ms: u64,
    counter: u32,
    max_skew_ms: u64,
}

impl Clock {
    pub fn new(device: DeviceId, max_skew_ms: u64) -> Self {
        Self { device, wall_ms: 0, counter: 0, max_skew_ms }
    }

    pub fn last(&self) -> Hlc {
        Hlc { wall_ms: self.wall_ms, counter: self.counter, device: self.device.clone() }
    }

    pub fn tick(&mut self, now_ms: u64) -> Result<Hlc, ClockError> {
        self.advance(now_ms, None)
    }

    pub fn observe(&mut self, now_ms: u64, remote: &Hlc) -> Result<Hlc, ClockError> {
        let ahead = remote.wall_ms.saturating_sub(now_ms);
        if ahead > self.max_skew_ms {
            return Err(ClockError::TooFarAhead { ahead_ms: ahead });
        }
        self.advance(now_ms, Some(remote))
    }

    fn advance(&mut self, now_ms: u64, remote: Option<&Hlc>) -> Result<Hlc, ClockError> {
        let remote_wall = remote.map_or(0, |r| r.wall_ms);
        let remote_counter = remote.map_or(0, |r| r.counter);
        let wall = self.wall_ms.max(remote_wall).max(now_ms);
        let mut counter: Option<u32> = None;
        if wall == self.wall_ms {
            counter = Some(self.counter);
        }
        if wall == remote_wall {
            counter = Some(counter.map_or(remote_counter, |c| c.max(remote_counter)));
        }
        let counter = match counter {
            Some(c) => c.checked_add(1).ok_or(ClockError::CounterOverflow)?,
            None => 0,
        };
        self.wall_ms = wall;
        self.counter = counter;
        Ok(self.last())
    }
}

#[derive(Debug, Clone)]
pub struct Writer {
    clock: Clock,
    next_seq: u64,
}

impl Writer {
    pub fn new(device: DeviceId, max_skew_ms: u64) -> Self {
        Self { clock: Clock::new(device, max_skew_ms), next_seq: 1 }
    }

    /// For a store that keeps its own counters: the next seq and the newest stamp already written.
    pub fn from_state(device: DeviceId, max_skew_ms: u64, next_seq: u64, last: Option<(u64, u32)>) -> Self {
        let mut writer = Self::new(device, max_skew_ms);
        writer.next_seq = next_seq.max(1);
        if let Some((wall_ms, counter)) = last {
            writer.clock.wall_ms = wall_ms;
            writer.clock.counter = counter;
        }
        writer
    }

    /// Continues after the newest event this device has already written to `log`.
    pub fn resume(device: DeviceId, max_skew_ms: u64, log: &EventLog) -> Self {
        let mut writer = Self::new(device.clone(), max_skew_ms);
        writer.next_seq = log.max_seq(&device).map_or(1, |s| s + 1);
        if let Some(hlc) = log.max_hlc_of(&device) {
            writer.clock.wall_ms = hlc.wall_ms;
            writer.clock.counter = hlc.counter;
        }
        writer
    }

    pub fn device(&self) -> &DeviceId {
        &self.clock.device
    }

    /// The newest stamp this writer has produced or resumed from.
    pub fn last(&self) -> Hlc {
        self.clock.last()
    }

    pub fn observe(&mut self, now_ms: u64, remote: &Hlc) -> Result<(), ClockError> {
        self.clock.observe(now_ms, remote).map(|_| ())
    }

    pub fn write(&mut self, now_ms: u64, source: Source, precision: Precision, attribution: Attribution, payload: Payload) -> Result<Event, ClockError> {
        let hlc = self.clock.tick(now_ms)?;
        let id = EventId { device: self.clock.device.clone(), seq: self.next_seq };
        self.next_seq += 1;
        Ok(Event { id, hlc, source, precision, attribution, schema: CURRENT_SCHEMA, payload, extra: Default::default(), payload_extra: Default::default() })
    }
}
