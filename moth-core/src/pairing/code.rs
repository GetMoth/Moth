use std::net::{IpAddr, SocketAddr};

use crate::events::lan::is_local_address;

pub const CODE_LEN: usize = 8;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const SCHEME: &str = "moth-pair:1?";
pub const MAX_QR_ADDRS: usize = 4;

/// The eight characters of a typed or pasted code: upper-cased, dashes and spaces dropped, O read as 0 and I or L as 1.
/// `None` when it is not eight characters of the alphabet.
pub fn normalise(input: &str) -> Option<String> {
    let mut out = String::with_capacity(CODE_LEN);
    for c in input.chars() {
        if c == '-' || c.is_whitespace() {
            continue;
        }
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        if !c.is_ascii() || !ALPHABET.contains(&(c as u8)) {
            return None;
        }
        out.push(c);
    }
    (out.len() == CODE_LEN).then_some(out)
}

/// `K7QM-2XDF` from `K7QM2XDF`.
pub fn display(code: &str) -> String {
    if code.len() == CODE_LEN {
        format!("{}-{}", &code[..4], &code[4..])
    } else {
        code.to_string()
    }
}

/// A code from forty random bits (the caller supplies the randomness).
pub fn generate(random: &[u8; 5]) -> String {
    let bits = random.iter().fold(0u64, |acc, b| (acc << 8) | *b as u64);
    (0..CODE_LEN).map(|i| ALPHABET[((bits >> (5 * (CODE_LEN - 1 - i))) & 31) as usize] as char).collect()
}

/// What the QR code holds: the code and where the showing device listens on the local network.
pub fn qr_payload(code: &str, addrs: &[SocketAddr]) -> String {
    let list: Vec<String> = addrs.iter().filter(|a| is_local_address(a.ip())).take(MAX_QR_ADDRS).map(|a| a.to_string()).collect();
    format!("{SCHEME}c={code}&a={}", list.join(","))
}

/// Where to look for a device whose address the person typed: an IPv4 address on the local network,
/// with or without a port (`192.168.1.20`, `192.168.1.20:47801`). Pairing listens on IPv4 only, so an
/// IPv6 address, a name or a public address is `None`. Without a port every one of `ports` is tried.
pub fn typed_address(text: &str, ports: impl IntoIterator<Item = u16>) -> Option<Vec<SocketAddr>> {
    let t = text.trim();
    let with_port = t.parse::<SocketAddr>().ok().map(|a| vec![a]);
    let bare = || {
        t.parse::<IpAddr>().ok().map(|ip| ports.into_iter().map(|p| SocketAddr::new(ip, p)).collect::<Vec<_>>())
    };
    let addrs = with_port.or_else(bare)?;
    (!addrs.is_empty() && addrs.iter().all(|a| a.is_ipv4() && is_local_address(a.ip()) && a.port() != 0)).then_some(addrs)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub code: String,
    pub addrs: Vec<SocketAddr>,
}

/// A scanned QR text. Anything that is not a Moth code is `None` (it is ignored without a message); addresses outside the
/// local network are dropped, so a forged code cannot point a phone at the internet.
pub fn parse_scan(text: &str) -> Option<Scan> {
    let rest = text.trim().strip_prefix(SCHEME)?;
    let mut code = None;
    let mut addrs = Vec::new();
    for part in rest.split('&') {
        match part.split_once('=') {
            Some(("c", v)) => code = normalise(v),
            Some(("a", v)) => {
                for a in v.split(',').filter(|a| !a.is_empty()).take(MAX_QR_ADDRS) {
                    if let Ok(sa) = a.parse::<SocketAddr>() {
                        let ip: IpAddr = sa.ip();
                        if is_local_address(ip) {
                            addrs.push(sa);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Some(Scan { code: code?, addrs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_address_is_a_local_ipv4_with_or_without_a_port() {
        let ports = || 47800..=47802;
        let all: Vec<SocketAddr> = ["192.168.1.20:47800", "192.168.1.20:47801", "192.168.1.20:47802"].iter().map(|a| a.parse().unwrap()).collect();
        assert_eq!(typed_address(" 192.168.1.20 ", ports()), Some(all));
        assert_eq!(typed_address("10.0.0.5:47805", ports()), Some(vec!["10.0.0.5:47805".parse().unwrap()]));
        for bad in ["", "moth-pc", "8.8.8.8", "192.168.1.20:0", "192.168.1.20:", "fe80::1", "[fe80::1]:47800", "192.168.1", "192.168.1.20:99999"] {
            assert_eq!(typed_address(bad, ports()), None, "{bad:?}");
        }
    }

    #[test]
    fn typed_codes_read_like_crockford() {
        assert_eq!(normalise("k7qm-2xdf").as_deref(), Some("K7QM2XDF"));
        assert_eq!(normalise(" K7QM 2XDF ").as_deref(), Some("K7QM2XDF"));
        assert_eq!(normalise("OILO-OILO").as_deref(), Some("01100110"));
        assert_eq!(normalise("K7QM2XD"), None);
        assert_eq!(normalise("K7QM2XDFA"), None);
        assert_eq!(normalise("K7QU2XDF"), None, "U is not in the alphabet");
        assert_eq!(normalise("K7QM-2XD!"), None);
        assert_eq!(normalise("K7QM-2XDé"), None);
    }

    #[test]
    fn display_groups_in_fours() {
        assert_eq!(display("K7QM2XDF"), "K7QM-2XDF");
    }

    #[test]
    fn generated_codes_use_the_alphabet_and_cover_forty_bits() {
        assert_eq!(generate(&[0; 5]), "00000000");
        assert_eq!(generate(&[0xFF; 5]), "ZZZZZZZZ");
        let c = generate(&[1, 2, 3, 4, 5]);
        assert_eq!(c.len(), CODE_LEN);
        assert_eq!(normalise(&c).as_deref(), Some(c.as_str()));
        assert_ne!(generate(&[1, 2, 3, 4, 5]), generate(&[1, 2, 3, 4, 6]));
    }

    #[test]
    fn the_qr_round_trips_and_keeps_only_local_addresses() {
        let lan: SocketAddr = "192.168.1.5:40123".parse().unwrap();
        let public: SocketAddr = "8.8.8.8:40123".parse().unwrap();
        let text = qr_payload("K7QM2XDF", &[lan, public]);
        assert!(!text.contains("8.8.8.8"));
        let scan = parse_scan(&text).unwrap();
        assert_eq!(scan, Scan { code: "K7QM2XDF".into(), addrs: vec![lan] });
        let forged = parse_scan("moth-pair:1?c=K7QM2XDF&a=8.8.8.8:1,10.0.0.2:9").unwrap();
        assert_eq!(forged.addrs, vec!["10.0.0.2:9".parse().unwrap()]);
    }

    #[test]
    fn other_qr_codes_are_ignored() {
        assert_eq!(parse_scan("https://example.com"), None);
        assert_eq!(parse_scan("moth-pair:1?a=10.0.0.2:9"), None);
        assert_eq!(parse_scan("moth-pair:1?c=NOPE"), None);
    }
}
