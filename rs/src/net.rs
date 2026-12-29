//! IPv4 addresses and ranges: what may be banned at all.

use std::{fmt, net::Ipv4Addr, str::FromStr};

/// A range in CIDR notation; a single address is a /32.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Net {
    address: u32,
    bits: u8,
}

impl Net {
    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        let mask = mask(self.bits);
        u32::from(ip) & mask == self.address & mask
    }
}

fn mask(bits: u8) -> u32 {
    u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0)
}

impl FromStr for Net {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || format!("'{text}' is no IPv4 address or range");
        let (address, bits) = text.trim().split_once('/').unwrap_or((text.trim(), "32"));
        let address: Ipv4Addr = address.parse().map_err(|_| wrong())?;
        let bits: u8 = bits.parse().map_err(|_| wrong())?;
        if bits > 32 {
            return Err(wrong());
        }
        Ok(Self {
            address: address.into(),
            bits,
        })
    }
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", Ipv4Addr::from(self.address), self.bits)
    }
}

/// Whether somebody on the internet can have the address.
///
/// 198.18.0.0/15 counts, though nobody has it: it is reserved for tests of networks, and this project's own tests and
/// examples ban addresses from it.
pub fn is_public(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let is_reserved = a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0);
    !(is_reserved
        || ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(text: &str) -> Net {
        text.parse().expect("a range")
    }

    fn ip(text: &str) -> Ipv4Addr {
        text.parse().expect("an address")
    }

    #[test]
    fn a_range_holds_its_addresses() {
        assert!(net("198.18.0.0/24").contains(ip("198.18.0.255")));
        assert!(!net("198.18.0.0/24").contains(ip("198.18.1.0")));
        assert!(net("198.18.0.7").contains(ip("198.18.0.7")));
        assert!(!net("198.18.0.7").contains(ip("198.18.0.8")));
        assert!(net("0.0.0.0/0").contains(ip("203.0.113.9")));
        assert_eq!(net("198.18.0.0/15").to_string(), "198.18.0.0/15");
        for wrong in ["198.18.0.0/33", "1.2.3", "::1", "198.18.0.0/", "a/8", ""] {
            assert!(wrong.parse::<Net>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_public_addresses_can_be_banned() {
        // the first and the last address next to a reserved range
        for public in [
            "198.18.0.1",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "172.32.0.0",
            "192.169.0.0",
            "223.255.255.255",
        ] {
            assert!(is_public(ip(public)), "{public}");
        }
        for other in [
            "0.0.0.1",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.1.1",
            "172.16.0.1",
            "192.0.0.8",
            "192.0.2.1",
            "192.168.1.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!is_public(ip(other)), "{other}");
        }
    }
}
