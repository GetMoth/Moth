//! Finding a paired device again after its address changed. A device that listens announces itself on the local network under a tag only
//! the holders of the sync code can compute, so a router handing out a new address no longer needs a re-pairing: the pass that
//! cannot reach a saved address looks for the tag of the device that address belonged to and uses the address it now has.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use moth_core::events::chunk::SyncKey;
use moth_core::events::lan::is_local_address;
use sha2::{Digest, Sha256};

const SERVICE: &str = "_moth-sync._tcp.local.";

/// Sixteen hex digits naming `owner` to the holders of `key` and to no one else.
pub fn tag(key: &SyncKey, owner: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"moth find 1");
    hash.update(key.as_bytes());
    hash.update(owner.as_bytes());
    hash.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The announcement of a listening device; dropping it takes it down.
pub struct Announcement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Announcement {
    pub fn start(port: u16, tag: &str, ips: &[IpAddr]) -> Option<Self> {
        if ips.is_empty() {
            return None;
        }
        let daemon = ServiceDaemon::new().ok()?;
        let list = ips.iter().map(|ip| ip.to_string()).collect::<Vec<_>>().join(",");
        let props = [("t", tag)];
        let info = ServiceInfo::new(SERVICE, &format!("moth-{tag}"), &format!("moth-{tag}.local."), list, port, &props[..]).ok()?.enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info).ok()?;
        log::info!("sync announced");
        Some(Self { daemon, fullname })
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Every announced sync address seen within `within`, with its tag.
pub fn browse(within: Duration) -> Vec<(String, SocketAddr)> {
    let Ok(daemon) = ServiceDaemon::new() else { return vec![] };
    let Ok(events) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return vec![];
    };
    let until = Instant::now() + within;
    let mut found: Vec<(String, SocketAddr)> = vec![];
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let Some(tag) = info.get_property_val_str("t").map(str::to_string) else { continue };
                for ip in info.get_addresses_v4() {
                    let addr = SocketAddr::new(IpAddr::V4(ip), info.get_port());
                    if is_local_address(addr.ip()) && !found.iter().any(|(_, a)| *a == addr) {
                        found.push((tag.clone(), addr));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_depends_on_both_the_code_and_the_device() {
        let (a, b) = (SyncKey::from_bytes([1; 32]), SyncKey::from_bytes([2; 32]));
        assert_eq!(tag(&a, "phone"), tag(&a, "phone"));
        assert_ne!(tag(&a, "phone"), tag(&b, "phone"));
        assert_ne!(tag(&a, "phone"), tag(&a, "pc"));
        assert_eq!(tag(&a, "phone").len(), 16);
    }
}
