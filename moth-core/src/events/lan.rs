use std::collections::BTreeMap;
use std::net::IpAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::chunk::NONCE_LEN;
use super::frame::{CLIENT_NONCE_LEN, MAX_FRAME_BYTES};
use super::ids::DeviceId;
use crate::i18n::{tr_with, Lang};

/// The version of the LAN conversation. It rides in the first message, so a later change can be told apart.
pub const PROTOCOL: u32 = 2;
pub const MAX_DEVICES: usize = 256;
const LOCAL_ONLY: &str = "origin";

pub const OLDER_PEER: &str = "the other device runs an older Moth that cannot share everything yet; update Moth there";
pub const NEWER_PEER: &str = "the other device runs a newer Moth; update Moth on this device";
pub const SAME_DEVICE: &str = "that is this device";
pub const UNANSWERED: &str = "the other device did not answer the hello";

/// The largest first frame a connection may announce before it has proved it holds the key: a hello lists
/// at most `MAX_DEVICES` devices, so a few kilobytes; anything bigger is dropped before a buffer is made.
pub const MAX_HELLO_FRAME_BYTES: usize = 64 * 1024;

/// How long a peer has to deliver its hello, and how long one whole connection may last.
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);
pub const CONNECTION_WITHIN: Duration = Duration::from_secs(300);

/// Connections served at once; the next one is dropped, not queued.
pub const MAX_CONNECTIONS: usize = 2;

/// The longest frame a connection may announce: small until the key has been proved, then a chunk's worth.
pub fn frame_limit(authenticated: bool) -> usize {
    if authenticated {
        MAX_FRAME_BYTES + NONCE_LEN + 16
    } else {
        MAX_HELLO_FRAME_BYTES
    }
}

/// How long the next read or write may wait: the per-step patience, cut to what is left of the whole
/// budget; `None` once the budget is spent. Reading byte by byte slowly cannot outlast the budget.
pub fn time_left(budget: Duration, elapsed: Duration, step: Duration) -> Option<Duration> {
    budget.checked_sub(elapsed).filter(|left| !left.is_zero()).map(|left| left.min(step))
}

/// Whether a connection came from the local network: loopback, private (10/8, 172.16/12, 192.168/16),
/// link-local and IPv6 unique-local addresses. Carrier-grade NAT (100.64/10), multicast, unspecified and
/// every public address are not local, and an IPv4 address inside IPv6 is judged as the IPv4 address.
pub fn is_local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local_address(IpAddr::V4(v4)),
            None => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// The first message each side sends: the version, who is speaking, and for the connecting side a fresh
/// nonce. `held` is the highest sequence number the sender holds of every device's events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub proto: u32,
    pub device: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub nonce: String,
    pub held: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<PeerLive>,
    /// The caller only wants the other side's hello (its `live` line), not a sync: the phone's background look
    /// for a game on another device (`playing_elsewhere`). The answer is the same hello and nothing else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub probe: bool,
    /// The sync level the sender speaks (`moth_core::sync_compat`), so each side can tell which one has to update.
    /// Same protocol version: a device that does not know the field ignores it, and one that sends none is taken
    /// as the baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<crate::sync_compat::SyncLevel>,
}

pub const LIVE_APPID_MAX: usize = 64;
pub const LIVE_NAME_MAX: usize = 120;
pub const LIVE_START_MAX: usize = 40;
pub const LIVE_FRESH_SECS: i64 = 150;

/// The game this device is recording right now, told to a paired device inside the sealed hello so it can show it. It is never stored in the event log: it is only true while the hello keeps repeating it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerLive {
    pub appid: String,
    pub name: String,
    pub start: String,
}

impl PeerLive {
    /// What a peer told us, kept only when every field is within its limit and the appid and start are not empty, so a bad hello cannot put a long or blank line on Tonight.
    pub fn accepted(self) -> Option<Self> {
        let fits = !self.appid.is_empty() && self.appid.len() <= LIVE_APPID_MAX && self.name.len() <= LIVE_NAME_MAX && !self.start.is_empty() && self.start.len() <= LIVE_START_MAX;
        fits.then_some(self)
    }

    /// The same line with a name and appid cut to the limits, for the sending side.
    pub fn cut(mut self) -> Self {
        self.appid = cut_to(&self.appid, LIVE_APPID_MAX);
        self.name = cut_to(&self.name, LIVE_NAME_MAX);
        self.start = cut_to(&self.start, LIVE_START_MAX);
        self
    }
}

fn cut_to(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// Whether a peer's live line, last heard `age_secs` ago, still counts. The hello repeats every pass, so a line that stopped repeating is over; a negative age (a clock set back) counts as not fresh.
pub fn live_is_fresh(age_secs: i64) -> bool {
    (0..=LIVE_FRESH_SECS).contains(&age_secs)
}

pub fn nonce_to_hex(nonce: &[u8; CLIENT_NONCE_LEN]) -> String {
    nonce.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn nonce_from_hex(text: &str) -> Option<[u8; CLIENT_NONCE_LEN]> {
    if text.len() != CLIENT_NONCE_LEN * 2 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; CLIENT_NONCE_LEN];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    out.iter().any(|b| *b != 0).then_some(out)
}

/// Reads a peer's first message. A peer on another protocol version is refused with a sentence that
/// says which side should update.
pub fn parse_hello(value: &Value, own: &DeviceId) -> Result<Hello, String> {
    let proto = value.get("proto").and_then(Value::as_u64).unwrap_or(1);
    if proto < u64::from(PROTOCOL) {
        return Err(OLDER_PEER.to_string());
    }
    if proto > u64::from(PROTOCOL) {
        return Err(NEWER_PEER.to_string());
    }
    let hello: Hello = serde_json::from_value(value.clone()).map_err(|e| format!("bad hello: {e}"))?;
    let device = DeviceId::new(hello.device.as_str()).map_err(|e| e.to_string())?;
    if &device == own {
        return Err(SAME_DEVICE.to_string());
    }
    if hello.held.len() > MAX_DEVICES {
        return Err("the other device lists too many devices".to_string());
    }
    Ok(hello)
}

/// What to send a peer: for every device whose events we hold further than the peer does, the
/// sequence number to send after. Events from before the log (the fixed `origin` device) belong to one
/// install and are never relayed. The peer's own streams (its id and its pre-log history) are never
/// offered back to it: it is the one that wrote them, and a peer that holds less of them than we do is
/// another install under its name.
pub fn plan_offers(mine: &BTreeMap<String, u64>, theirs: &BTreeMap<String, u64>, peer: &str) -> Vec<(String, u64)> {
    mine.iter()
        .filter(|(d, seq)| d.as_str() != LOCAL_ONLY && super::sessions::owner_of(d) != peer && **seq > theirs.get(*d).copied().unwrap_or(0))
        .map(|(d, _)| (d.clone(), theirs.get(d).copied().unwrap_or(0)))
        .collect()
}

/// Whether the peer holds more of this device's own stream than this device does. Nothing this device
/// wrote can be unknown to it, so another install writes under this id (a copied data folder) or this one
/// went back to an older file: either way it takes a new id, as the folder transport does.
pub fn peer_holds_more_of_ours(own: &DeviceId, have: u64, theirs: &BTreeMap<String, u64>) -> bool {
    theirs.get(own.as_str()).copied().is_some_and(|held| held != FORGOTTEN && held > have)
}

/// What a hello claims of a device it has forgotten: everything, so nothing is sent for it.
pub const FORGOTTEN: u64 = u64::MAX;

/// Whether the peer claims to hold all of this device's stream because it forgot this device.
pub fn peer_forgot_us(own: &DeviceId, theirs: &BTreeMap<String, u64>) -> bool {
    theirs.get(own.as_str()) == Some(&FORGOTTEN)
}

/// Why a conversation with a peer failed, as far as the person can act on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    PeerOlder,
    PeerNewer,
    SameDevice,
    NoAnswer,
    Unreachable,
}

pub fn fault_of(message: &str) -> Fault {
    if message.contains(OLDER_PEER) {
        Fault::PeerOlder
    } else if message.contains(NEWER_PEER) {
        Fault::PeerNewer
    } else if message.contains(SAME_DEVICE) {
        Fault::SameDevice
    } else if message.contains(UNANSWERED) {
        Fault::NoAnswer
    } else {
        Fault::Unreachable
    }
}

impl Fault {
    /// A refusal is the other side saying no and will not pass by waiting; an unreachable peer may only be off.
    pub fn is_refusal(self) -> bool {
        self != Fault::Unreachable
    }

    pub fn token(self) -> &'static str {
        match self {
            Fault::PeerOlder => "peer_older",
            Fault::PeerNewer => "peer_newer",
            Fault::SameDevice => "same_device",
            Fault::NoAnswer => "no_answer",
            Fault::Unreachable => "unreachable",
        }
    }

    /// What to tell the person about `peer`.
    pub fn sentence(self, lang: Lang, peer: &str) -> String {
        let text = match self {
            Fault::PeerOlder => "{} runs an older Moth. Update Moth on that device.",
            Fault::PeerNewer => "{} runs a newer Moth. Update Moth on this device.",
            Fault::SameDevice => "{} is this device, or a copy that has the same name. Take it out of the list, or give the copy its own data.",
            Fault::NoAnswer => "{} didn't answer. The devices may use different sync codes. Show the code on one device and enter it on the other.",
            Fault::Unreachable => "{} didn't answer. It may be off, asleep or on another network.",
        };
        tr_with(lang, text, &[peer])
    }
}

pub const REFUSAL_EVERY_SECS: i64 = 24 * 60 * 60;

/// Whether a refusal from a peer is worth recording again: at most once a day for the same refusal.
pub fn refusal_due(last_at: Option<i64>, now: i64) -> bool {
    last_at.is_none_or(|at| now.saturating_sub(at) >= REFUSAL_EVERY_SECS || at > now)
}

/// Whether a received chunk covering `first..=last` of a device we hold up to `have` is worth opening:
/// not empty, not already held, and not past a gap.
pub fn worth_opening(have: u64, first: u64, last: u64) -> bool {
    last != 0 && first <= have + 1 && last > have
}

/// Whether events of `device` may be taken from a peer: not this device's own stream and not the local-only one.
pub fn may_take(device: &DeviceId, own: &DeviceId) -> bool {
    device != own && device.as_str() != LOCAL_ONLY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::chunk::MAX_CHUNK_BYTES;
    use serde_json::json;

    fn dev(s: &str) -> DeviceId {
        DeviceId::new(s).unwrap()
    }

    fn map(pairs: &[(&str, u64)]) -> BTreeMap<String, u64> {
        pairs.iter().map(|(d, s)| (d.to_string(), *s)).collect()
    }

    #[test]
    fn a_peer_is_offered_every_device_it_lacks_events_of_including_ones_it_never_heard_of() {
        let offers = plan_offers(&map(&[("a", 10), ("b", 4), ("c", 7)]), &map(&[("a", 10), ("b", 1)]), "p");
        assert_eq!(offers, [("b".to_string(), 1), ("c".to_string(), 0)]);
    }

    #[test]
    fn nothing_is_offered_when_the_peer_holds_as_much_and_the_local_only_device_never_leaves() {
        assert!(plan_offers(&map(&[("a", 3)]), &map(&[("a", 3), ("z", 9)]), "p").is_empty());
        assert!(plan_offers(&map(&[("origin", 50)]), &BTreeMap::new(), "p").is_empty());
        assert!(!may_take(&dev("origin"), &dev("a")));
        assert!(!may_take(&dev("a"), &dev("a")));
        assert!(may_take(&dev("b"), &dev("a")));
    }

    #[test]
    fn a_peer_is_never_offered_its_own_streams_back() {
        let mine = map(&[("p", 9), ("origin-p", 4), ("q", 2)]);
        assert_eq!(plan_offers(&mine, &map(&[("p", 3)]), "p"), [("q".to_string(), 0)]);
        assert_eq!(plan_offers(&mine, &BTreeMap::new(), "q").len(), 2);
    }

    #[test]
    fn a_peer_that_holds_more_of_our_stream_than_we_do_is_the_shared_id_signal() {
        let own = dev("a");
        assert!(peer_holds_more_of_ours(&own, 4, &map(&[("a", 5)])));
        assert!(!peer_holds_more_of_ours(&own, 5, &map(&[("a", 5)])));
        assert!(!peer_holds_more_of_ours(&own, 0, &map(&[("b", 5)])));
        assert!(!peer_holds_more_of_ours(&own, 0, &map(&[("a", u64::MAX)])), "a forgotten claim is not a copied install");
        assert!(peer_forgot_us(&own, &map(&[("a", u64::MAX)])));
        assert!(!peer_forgot_us(&own, &map(&[("a", 5)])));
    }

    #[test]
    fn failures_are_told_apart_by_what_the_person_can_do_and_refusals_are_recorded_once_a_day() {
        assert_eq!(fault_of(&format!("2 address(es) tried: {OLDER_PEER}")), Fault::PeerOlder);
        assert_eq!(fault_of(NEWER_PEER), Fault::PeerNewer);
        assert_eq!(fault_of(SAME_DEVICE), Fault::SameDevice);
        assert_eq!(fault_of(&format!("{UNANSWERED}: the other device closed the connection")), Fault::NoAnswer);
        assert_eq!(fault_of("Connection refused (os error 111)"), Fault::Unreachable);
        assert!(Fault::PeerNewer.is_refusal() && !Fault::Unreachable.is_refusal());
        assert!(Fault::PeerOlder.sentence(Lang::English, "kitchen").contains("kitchen runs an older Moth"));
        assert!(refusal_due(None, 100));
        assert!(!refusal_due(Some(100), 100 + REFUSAL_EVERY_SECS - 1));
        assert!(refusal_due(Some(100), 100 + REFUSAL_EVERY_SECS));
        assert!(refusal_due(Some(500), 100), "a clock that went back does not silence it");
    }

    #[test]
    fn a_chunk_is_worth_opening_only_when_it_adds_something_without_a_gap() {
        assert!(worth_opening(5, 6, 9));
        assert!(worth_opening(5, 3, 9));
        assert!(!worth_opening(5, 7, 9));
        assert!(!worth_opening(9, 6, 9));
        assert!(!worth_opening(0, 1, 0));
    }

    #[test]
    fn a_hello_of_another_version_is_refused_by_saying_who_should_update() {
        let me = dev("a");
        let old = parse_hello(&json!({"device": "b", "held": 3}), &me).unwrap_err();
        assert!(old.contains("older Moth"), "{old}");
        let new = parse_hello(&json!({"proto": PROTOCOL + 1, "device": "b", "held": {}}), &me).unwrap_err();
        assert!(new.contains("update Moth on this device"), "{new}");
        assert!(parse_hello(&json!({"proto": PROTOCOL, "device": "a", "held": {}}), &me).is_err());
        let ok = parse_hello(&json!({"proto": PROTOCOL, "device": "b", "nonce": "00", "held": {"c": 4}}), &me).unwrap();
        assert_eq!(ok.held["c"], 4);
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn only_addresses_of_the_local_network_are_local() {
        for local in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.254", "192.168.1.20", "169.254.3.4", "::1", "fd12:3456::1", "fe80::1", "::ffff:192.168.0.7"] {
            assert!(is_local_address(ip(local)), "{local}");
        }
        for remote in ["8.8.8.8", "172.32.0.1", "172.15.0.1", "100.64.0.1", "100.127.255.255", "192.169.0.1", "11.0.0.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "2001:db8::1", "2606:4700::1111", "::", "::ffff:8.8.8.8", "fec0::1", "fb00::1"] {
            assert!(!is_local_address(ip(remote)), "{remote}");
        }
    }

    #[test]
    fn an_unproved_connection_may_announce_only_a_small_frame() {
        const { assert!(MAX_HELLO_FRAME_BYTES < 1024 * 1024) };
        assert_eq!(frame_limit(false), MAX_HELLO_FRAME_BYTES);
        assert!(frame_limit(true) > MAX_CHUNK_BYTES);
        let worst_hello = Hello { proto: PROTOCOL, device: "d".repeat(33), nonce: "0".repeat(CLIENT_NONCE_LEN * 2), held: (0..MAX_DEVICES).map(|i| (format!("d{i:032}"), u64::MAX)).collect(), live: Some(PeerLive { appid: "a".repeat(LIVE_APPID_MAX), name: "n".repeat(LIVE_NAME_MAX), start: "s".repeat(LIVE_START_MAX) }), probe: true, sync: Some(crate::sync_compat::SyncLevel { version: u32::MAX, min_reader: u32::MAX }) };
        assert!(serde_json::to_vec(&worst_hello).unwrap().len() + NONCE_LEN + 16 + 4 < MAX_HELLO_FRAME_BYTES, "a legitimate hello must fit");
    }

    #[test]
    fn a_hello_without_a_live_line_still_parses_and_one_with_it_round_trips() {
        let old = serde_json::json!({"proto": PROTOCOL, "device": "d1", "held": {}});
        assert_eq!(serde_json::from_value::<Hello>(old).unwrap().live, None);
        let live = PeerLive { appid: "1145360".into(), name: "Hades".into(), start: "2026-11-07T21:00:00+00:00".into() };
        let hello = Hello { proto: PROTOCOL, device: "d1".into(), nonce: String::new(), held: BTreeMap::new(), live: Some(live.clone()), probe: false, sync: None };
        assert_eq!(serde_json::from_value::<Hello>(serde_json::to_value(&hello).unwrap()).unwrap().live, Some(live));
        assert!(serde_json::to_value(&hello).unwrap().get("probe").is_none(), "a sync hello reads as before");
        let probe = serde_json::to_value(Hello { probe: true, ..hello }).unwrap();
        assert_eq!(probe["probe"], true);
        assert!(serde_json::from_value::<Hello>(probe).unwrap().probe);
    }

    #[test]
    fn a_hello_carries_the_sync_level_and_one_without_it_still_parses() {
        let me = DeviceId::new("a").unwrap();
        let old = parse_hello(&json!({"proto": PROTOCOL, "device": "b", "held": {}}), &me).unwrap();
        assert_eq!(old.sync, None);
        let level = crate::sync_compat::SyncLevel::THIS_BUILD;
        let hello = Hello { proto: PROTOCOL, device: "b".into(), nonce: String::new(), held: BTreeMap::new(), live: None, probe: false, sync: Some(level) };
        let wire = serde_json::to_value(&hello).unwrap();
        assert_eq!(wire["sync"]["version"], crate::sync_compat::SYNC_VERSION);
        assert_eq!(parse_hello(&wire, &me).unwrap().sync, Some(level));
        let newer = json!({"proto": PROTOCOL, "device": "b", "held": {}, "sync": {"version": 9, "min_reader": 7, "later": true}});
        assert_eq!(parse_hello(&newer, &me).unwrap().sync, Some(crate::sync_compat::SyncLevel { version: 9, min_reader: 7 }), "fields a newer build adds are ignored");
    }

    #[test]
    fn a_live_line_outside_its_limits_is_refused_and_a_long_one_is_cut_to_fit() {
        let line = |appid: &str, name: &str, start: &str| PeerLive { appid: appid.into(), name: name.into(), start: start.into() };
        assert!(line("1", "Hades", "2026-11-07T21:00:00+00:00").accepted().is_some());
        assert!(line("", "Hades", "x").accepted().is_none());
        assert!(line("1", "Hades", "").accepted().is_none());
        assert!(line("1", &"n".repeat(LIVE_NAME_MAX + 1), "x").accepted().is_none());
        assert!(line(&"a".repeat(LIVE_APPID_MAX + 1), "n", "x").accepted().is_none());
        let cut = line("1", &"é".repeat(LIVE_NAME_MAX), "x").cut();
        assert!(cut.name.len() <= LIVE_NAME_MAX && cut.accepted().is_some(), "cut on a character boundary");
    }

    #[test]
    fn a_live_line_counts_only_while_the_hello_keeps_repeating_it() {
        assert!(live_is_fresh(0) && live_is_fresh(LIVE_FRESH_SECS));
        assert!(!live_is_fresh(LIVE_FRESH_SECS + 1) && !live_is_fresh(-1));
    }

    #[test]
    fn waiting_is_cut_to_what_is_left_of_the_whole_budget() {
        let (budget, step) = (Duration::from_secs(10), Duration::from_secs(15));
        assert_eq!(time_left(budget, Duration::ZERO, step), Some(Duration::from_secs(10)));
        assert_eq!(time_left(budget, Duration::from_secs(4), Duration::from_secs(3)), Some(Duration::from_secs(3)));
        assert_eq!(time_left(budget, Duration::from_secs(9), step), Some(Duration::from_secs(1)));
        assert_eq!(time_left(budget, budget, step), None);
        assert_eq!(time_left(budget, Duration::from_secs(99), step), None);
    }

    #[test]
    fn a_nonce_survives_hex_and_an_all_zero_or_short_one_is_refused() {
        let nonce = [7u8; CLIENT_NONCE_LEN];
        assert_eq!(nonce_from_hex(&nonce_to_hex(&nonce)), Some(nonce));
        assert_eq!(nonce_from_hex(&nonce_to_hex(&[0u8; CLIENT_NONCE_LEN])), None);
        assert_eq!(nonce_from_hex("abcd"), None);
        assert_eq!(nonce_from_hex(&"zz".repeat(CLIENT_NONCE_LEN)), None);
    }
}
