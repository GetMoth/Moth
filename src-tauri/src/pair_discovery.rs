use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use moth_core::events::lan::is_local_address;
use moth_core::pairing::DeviceKind;

use crate::onboarding::NearbyProvider;
use moth_core::first_run::NearbyIn;

const SERVICE: &str = "_moth-pair._tcp.local.";
const GLANCE: Duration = Duration::from_millis(700);

fn kind_tag(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Pc => "pc",
        DeviceKind::Phone => "phone",
        DeviceKind::Deck => "deck",
        DeviceKind::Tv => "tv",
    }
}

fn kind_of(tag: &str) -> DeviceKind {
    match tag {
        "phone" => DeviceKind::Phone,
        "deck" => DeviceKind::Deck,
        "tv" => DeviceKind::Tv,
        _ => DeviceKind::Pc,
    }
}

/// Announces a showing screen on the local network. The name is random and the record holds the pairing version and the device
/// type only, so it says nothing about the person, the profile or the code. Dropping it takes the announcement down.
pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    pub fn start(port: u16, kind: DeviceKind, ips: &[IpAddr]) -> Option<Self> {
        if ips.is_empty() {
            return None;
        }
        let daemon = ServiceDaemon::new().ok()?;
        let id: String = crate::device_sync::random_bytes::<6>().iter().map(|b| format!("{b:02x}")).collect();
        let host = format!("moth-{id}.local.");
        let list = ips.iter().map(|ip| ip.to_string()).collect::<Vec<_>>().join(",");
        let props = [("v", "1"), ("k", kind_tag(kind))];
        let info = ServiceInfo::new(SERVICE, &format!("moth-{id}"), &host, list, port, &props[..]).ok()?;
        let fullname = info.get_fullname().to_string();
        daemon.register(info).ok()?;
        log::info!("pairing announced");
        Some(Self { daemon, fullname })
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
        log::info!("pairing announcement withdrawn");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub instance: String,
    pub addr: SocketAddr,
    pub kind: DeviceKind,
}

/// Looks for showing screens for up to `within`.
pub fn browse(within: Duration) -> Vec<Found> {
    let Ok(daemon) = ServiceDaemon::new() else { return vec![] };
    let Ok(events) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return vec![];
    };
    let until = Instant::now() + within;
    let mut found: Vec<Found> = vec![];
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let kind = kind_of(info.get_property_val_str("k").unwrap_or("pc"));
                let instance = info.get_fullname().to_string();
                for ip in info.get_addresses_v4() {
                    let addr = SocketAddr::new(IpAddr::V4(ip), info.get_port());
                    if is_local_address(addr.ip()) && !found.iter().any(|f| f.addr == addr) {
                        found.push(Found { instance: instance.clone(), addr, kind });
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.stop_browse(SERVICE);
    let _ = daemon.shutdown();
    found
}

/// What the first-run "A device nearby" suggestion may know before the code has been proved: that a Moth of some type is
/// showing a code on this network. Not a name, not a profile.
pub struct LanNearby;

impl NearbyProvider for LanNearby {
    fn nearby(&self) -> Vec<NearbyIn> {
        if cfg!(test) {
            return vec![];
        }
        let _lock = crate::pairing_app::hold_multicast();
        let mut kinds: Vec<DeviceKind> = vec![];
        for f in browse(GLANCE) {
            if !kinds.contains(&f.kind) {
                kinds.push(f.kind);
            }
        }
        kinds.into_iter().map(|k| NearbyIn { name: format!("A Moth {}", k.noun()) }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_announcement_names_no_one() {
        let source = include_str!("pair_discovery.rs");
        let props = source.lines().find(|l| l.contains("let props")).unwrap();
        assert!(props.contains("\"v\"") && props.contains("\"k\""));
        assert!(!props.contains("name") && !props.contains("code") && !props.contains("profile"));
    }

    #[test]
    fn device_types_round_trip_through_the_record() {
        for kind in [DeviceKind::Pc, DeviceKind::Phone, DeviceKind::Deck, DeviceKind::Tv] {
            assert_eq!(kind_of(kind_tag(kind)), kind);
        }
        assert_eq!(kind_of("surprise"), DeviceKind::Pc);
    }

    #[test]
    fn nothing_is_announced_without_an_address() {
        assert!(Advertiser::start(1, DeviceKind::Pc, &[]).is_none());
    }

    #[test]
    fn the_nearby_suggestion_is_quiet_in_tests() {
        assert!(LanNearby.nearby().is_empty());
    }
}
