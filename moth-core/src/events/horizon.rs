use std::collections::BTreeMap;

use super::ids::DeviceId;
use super::log::Event;

pub const HORIZON_MS: u64 = 5 * 60 * 1000;

pub fn ahead_ms(now_ms: u64, wall_ms: u64) -> u64 {
    wall_ms.saturating_sub(now_ms)
}

/// Whether the event's stamp is further ahead of `now_ms` than `horizon_ms` allows.
pub fn beyond(now_ms: u64, horizon_ms: u64, event: &Event) -> bool {
    ahead_ms(now_ms, event.hlc.wall_ms) > horizon_ms
}

/// What was held back from one device and how far ahead its newest held stamp is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSkew {
    pub device: DeviceId,
    pub held: usize,
    pub ahead_ms: u64,
}

/// The held events grouped by the device that wrote them, devices in id order.
pub fn summarize<'a>(now_ms: u64, held: impl IntoIterator<Item = &'a Event>) -> Vec<PeerSkew> {
    let mut by_device: BTreeMap<&DeviceId, (usize, u64)> = BTreeMap::new();
    for event in held {
        let entry = by_device.entry(&event.id.device).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.max(ahead_ms(now_ms, event.hlc.wall_ms));
    }
    by_device.into_iter().map(|(device, (held, ahead_ms))| PeerSkew { device: device.clone(), held, ahead_ms }).collect()
}

/// A span in plain words, rounded: "less than a minute", "about 12 minutes", "about 3 hours", "about 4 days".
pub fn describe_span(ms: u64) -> String {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let plural = |n: u64, unit: &str| if n == 1 { format!("about 1 {unit}") } else { format!("about {n} {unit}s") };
    if ms < MINUTE {
        "less than a minute".to_string()
    } else if ms < HOUR {
        plural((ms + MINUTE / 2) / MINUTE, "minute")
    } else if ms < 2 * DAY {
        plural((ms + HOUR / 2) / HOUR, "hour")
    } else {
        plural((ms + DAY / 2) / DAY, "day")
    }
}

/// The sentence for a problem list: who, how many changes, how far ahead.
pub fn describe(peers: &[PeerSkew]) -> String {
    peers
        .iter()
        .map(|p| {
            let changes = if p.held == 1 { "1 change".to_string() } else { format!("{} changes", p.held) };
            format!("{changes} from device {} dated {} ahead of this device's clock", crate::diag_log::short_id(p.device.as_str()), describe_span(p.ahead_ms))
        })
        .collect::<Vec<_>>()
        .join("; ")
}
