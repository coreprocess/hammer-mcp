//! Addresses and ranges: what a ban names, and what may be banned at all.

use std::{
    fmt,
    net::{Ipv4Addr, Ipv6Addr},
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// An IPv6 network of this size is what one connection usually gets, so it is what a ban of an IPv6 address means.
const NETWORK_BITS: u32 = 64;

/// Where requests come from, as a ban names it: one IPv4 address, or the /64 network of an IPv6 address.
///
/// Its text is the one way to write it: `198.18.0.7`, or `2001:2:0:1::/64` (the network's address as RFC 5952
/// writes it, then `/64`). The file of the state, the answers of the tools, the log and the list for the gateway
/// all use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Address(Ipv4Addr),
    /// The first 64 bits of the addresses in the network.
    Network(u64),
}

impl From<Ipv6Addr> for Source {
    fn from(ip: Ipv6Addr) -> Self {
        let [a, b, c, d, ..] = ip.segments();
        let first_half = [a, b, c, d]
            .into_iter()
            .fold(0, |half, group| (half << 16) | u64::from(group));
        Self::Network(first_half)
    }
}

impl FromStr for Source {
    type Err = ();

    /// Reads an IPv4 address, an IPv6 address, or an IPv6 address with `/64`. Nothing else: no other range, no
    /// zone, no brackets, no white space.
    fn from_str(text: &str) -> Result<Self, ()> {
        if let Ok(ip) = text.parse::<Ipv4Addr>() {
            return Ok(Self::Address(ip));
        }
        let address = text.strip_suffix("/64").unwrap_or(text);
        let ip: Ipv6Addr = address.parse().map_err(|_| ())?;
        Ok(ip.into())
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(ip) => ip.fmt(f),
            Self::Network(first_half) => {
                let network = Ipv6Addr::from(u128::from(*first_half) << NETWORK_BITS);
                write!(f, "{network}/{NETWORK_BITS}")
            }
        }
    }
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(|()| {
            de::Error::custom("neither an IPv4 address nor an IPv6 address or /64 network")
        })
    }
}

/// A range in CIDR notation, IPv4 or IPv6; a single address is a /32 or a /128.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Net {
    V4 { address: u32, bits: u8 },
    V6 { address: u128, bits: u8 },
}

/// Where IPv4 addresses written as IPv6 begin: `::ffff:198.18.0.7`. The older way to write them, `::198.18.0.7`,
/// begins with nothing but zeros.
const MAPPED: u128 = 0xffff << 32;

impl Net {
    pub const fn is_ipv6(&self) -> bool {
        matches!(self, Self::V6 { .. })
    }

    /// Whether the range is one of IPv4 addresses written as IPv6. No visitor has such an address, so the range
    /// would protect nothing; whoever writes it means the IPv4 range. `::` and `::1` are no IPv4 addresses.
    fn is_ipv4_in_disguise(address: u128, bits: u8) -> bool {
        let first_96 = address >> 32;
        let is_within_one = bits >= 96;
        let is_mapped = first_96 == MAPPED >> 32;
        let is_compatible = first_96 == 0 && !(bits == 128 && address <= 1);
        is_within_one && (is_mapped || is_compatible)
    }

    /// Whether the range and the source have an address in common: the range holds the IPv4 address, or it holds
    /// the IPv6 network, or it lies within it.
    pub fn touches(&self, source: Source) -> bool {
        match (*self, source) {
            (Self::V4 { address, bits }, Source::Address(ip)) => {
                let mask = u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0);
                u32::from(ip) & mask == address & mask
            }
            (Self::V6 { address, bits }, Source::Network(first_half)) => {
                let compared = u32::from(bits).min(NETWORK_BITS);
                let mask = u128::MAX.checked_shl(128 - compared).unwrap_or(0);
                (u128::from(first_half) << NETWORK_BITS) & mask == address & mask
            }
            (Self::V4 { .. }, Source::Network(_)) | (Self::V6 { .. }, Source::Address(_)) => false,
        }
    }
}

impl FromStr for Net {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || format!("'{text}' is no address or range");
        // the length as CIDR writes it: digits only, and no zero in front
        let length = |bits: &str| {
            let is_plain = bits.bytes().all(|digit| digit.is_ascii_digit())
                && (bits == "0" || !bits.starts_with('0'));
            bits.parse::<u8>().ok().filter(|_| is_plain)
        };
        let (address, bits) = match text.trim().split_once('/') {
            Some((address, bits)) => (address, Some(length(bits).ok_or_else(wrong)?)),
            None => (text.trim(), None),
        };
        if let Ok(ip) = address.parse::<Ipv4Addr>() {
            let bits = bits.unwrap_or(32);
            let address = u32::from(ip);
            return (bits <= 32)
                .then_some(Self::V4 { address, bits })
                .ok_or_else(wrong);
        }
        let ip: Ipv6Addr = address.parse().map_err(|_| wrong())?;
        let bits = bits.unwrap_or(128);
        let address = u128::from(ip);
        if bits > 128 {
            return Err(wrong());
        }
        if Self::is_ipv4_in_disguise(address, bits) {
            return Err(format!(
                "'{text}' is a range of IPv4 addresses written as IPv6, which no visitor has: write the IPv4 range \
                 itself"
            ));
        }
        Ok(Self::V6 { address, bits })
    }
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::V4 { address, bits } => write!(f, "{}/{bits}", Ipv4Addr::from(address)),
            Self::V6 { address, bits } => write!(f, "{}/{bits}", Ipv6Addr::from(address)),
        }
    }
}

/// Whether somebody on the internet can have the address, or an address of the network.
pub fn is_public(source: Source) -> bool {
    match source {
        Source::Address(ip) => is_public_address(ip),
        Source::Network(first_half) => is_public_network(first_half),
    }
}

/// 198.18.0.0/15 counts, though nobody has it: it is reserved for tests of networks, and this project's own tests and
/// examples ban addresses from it.
fn is_public_address(ip: Ipv4Addr) -> bool {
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

/// Only 2000::/3 is given out to networks on the internet. Everything else is none of a visitor: loopback, IPv4
/// addresses written as IPv6 (`::ffff:0:0/96`, `::/96`), translated ones (`64:ff9b::/96`, `64:ff9b:1::/48`),
/// local (`fc00::/7`), link-local (`fe80::/10`) and multicast (`ff00::/8`) addresses. Within it, the ranges for
/// protocols (`2001::/23`, with Teredo) and for documentation (`2001:db8::/32`, `3fff::/20`) are nobody's either.
///
/// 2001:2::/48 counts, though nobody has it and it lies in 2001::/23: like 198.18.0.0/15 it is reserved for tests of
/// networks, and this project's own tests and examples ban networks from it.
fn is_public_network(first_half: u64) -> bool {
    let is_in = |range: u64, bits: u32| {
        first_half >> (NETWORK_BITS - bits) == range >> (NETWORK_BITS - bits)
    };
    let is_for_protocols = is_in(0x2001_0000_0000_0000, 23) && !is_in(0x2001_0002_0000_0000, 48);
    let is_documentation = is_in(0x2001_0db8_0000_0000, 32) || is_in(0x3fff_0000_0000_0000, 20);
    is_in(0x2000_0000_0000_0000, 3) && !is_for_protocols && !is_documentation
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(text: &str) -> Net {
        text.parse().expect("a range")
    }

    fn source(text: &str) -> Source {
        text.parse().expect("an address or a /64 network")
    }

    #[test]
    fn a_range_holds_its_addresses() {
        assert!(net("198.18.0.0/24").touches(source("198.18.0.255")));
        assert!(!net("198.18.0.0/24").touches(source("198.18.1.0")));
        assert!(net("198.18.0.7").touches(source("198.18.0.7")));
        assert!(!net("198.18.0.7").touches(source("198.18.0.8")));
        assert!(net("0.0.0.0/0").touches(source("203.0.113.9")));
        assert_eq!(net("198.18.0.0/15").to_string(), "198.18.0.0/15");
        assert_eq!(net(" 2001:DB8::/32 ").to_string(), "2001:db8::/32");
        for wrong in [
            "198.18.0.0/33",
            "1.2.3",
            "198.18.0.0/",
            "a/8",
            "",
            "2001:2::/129",
            "2001:2::/",
            "2001:2::/-1",
            "2001:2::%eth0",
            "[2001:2::]",
            "2001:2::/64/64",
            // the length as CIDR writes it
            "198.18.0.0/+24",
            "198.18.0.0/024",
            "198.18.0.0/ 24",
            "198.18.0.0/00",
            "2001:2::/+48",
            "2001:2::/048",
        ] {
            assert!(wrong.parse::<Net>().is_err(), "{wrong}");
        }
        assert!(net("0.0.0.0/0").touches(source("198.18.0.7")));
        assert!(net("198.18.0.0/8").touches(source("198.18.0.7")));
    }

    #[test]
    fn an_ipv4_range_written_as_ipv6_is_refused() {
        // it would read as a range of IPv6 addresses nobody has, and protect nothing
        for disguised in [
            "::ffff:198.18.0.7",
            "::ffff:198.18.0.0/120",
            "::ffff:0:0/96",
            "::ffff:c612:7",
            "::198.18.0.0/120",
            "::198.18.0.7",
            "::/96",
        ] {
            let error = disguised.parse::<Net>().expect_err(disguised);
            assert!(error.contains("write the IPv4 range itself"), "{error}");
        }
        // no IPv4 addresses: everything, the address of nobody, this machine, and what holds more than IPv4
        for other in [
            "::/0",
            "::/8",
            "::",
            "::1",
            "::ffff:0:0/95",
            "::ffff:0:0:0/96",
            "64:ff9b::/96",
        ] {
            assert!(other.parse::<Net>().is_ok(), "{other}");
        }
    }

    #[test]
    fn a_range_touches_a_network_it_holds_or_lies_in() {
        // wider than the network, as wide, and within it down to one address
        for range in [
            "2001:2::/48",
            "2001:2:0:1::/64",
            "2001:2:0:1:8000::/65",
            "2001:2:0:1::7",
            "2001:2:0:1:ffff:ffff:ffff:ffff/128",
            "2001:2:0:1::7/64",
            "::/0",
        ] {
            assert!(net(range).touches(source("2001:2:0:1::/64")), "{range}");
        }
        for range in [
            "2001:2:0:2::/64",
            "2001:2:0:0:ffff:ffff:ffff:ffff",
            "2001:2:1::/48",
            "2001:2:0:2::/63",
            "0.0.0.0/0",
            "198.18.0.7",
        ] {
            assert!(!net(range).touches(source("2001:2:0:1::/64")), "{range}");
        }
        // the neighbours on both sides of a range that ends within the first half
        assert!(net("2001:2:0:2::/63").touches(source("2001:2:0:3:1::")));
        assert!(!net("2001:2:0:2::/63").touches(source("2001:2:0:4::")));
        // no IPv6 range holds an IPv4 address
        for range in ["::/0", "::/8", "2000::/3"] {
            assert!(!net(range).touches(source("198.18.0.7")), "{range}");
        }
    }

    /// Whether two ranges of addresses have one in common, counted out from their first and last addresses.
    fn overlap(net: Net, first_half: u64) -> bool {
        let Net::V6 { address, bits } = net else {
            return false;
        };
        let rest = u128::MAX.checked_shr(u32::from(bits)).unwrap_or(0);
        let (first, last) = (address & !rest, address | rest);
        let network = u128::from(first_half) << 64;
        first <= (network | u128::from(u64::MAX)) && network <= last
    }

    #[test]
    fn a_range_touches_exactly_the_networks_it_shares_an_address_with() {
        let mut value: u128 = 0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c834;
        let mut next = || {
            value = value
                .wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
                .wrapping_add(0x5851_f42d_4c95_7f2d_1405_7b7e_f767_814f);
            value
        };
        let mut touching = 0;
        for round in 0..50_000_u32 {
            let address = next();
            let bits = u8::try_from(round % 129).expect("at most 128");
            let net = Net::V6 { address, bits };
            // a network near the range: the same one, or one that differs in a few of its last bits
            let low = |number: u128| (number & u128::from(u64::MAX)) as u64;
            let difference = if round % 7 > 2 { low(next()) & 0xff } else { 0 };
            let near = low(address >> 64) ^ difference;
            for first_half in [
                near,
                near.wrapping_add(1),
                near.wrapping_sub(1),
                low(next()),
            ] {
                let expected = overlap(net, first_half);
                assert_eq!(
                    net.touches(Source::Network(first_half)),
                    expected,
                    "{net} {first_half:x}"
                );
                touching += u32::from(expected);
            }
        }
        // both answers were seen often
        assert!((20_000..180_000).contains(&touching), "{touching}");
    }

    #[test]
    fn a_source_is_written_in_one_way() {
        assert_eq!(source("198.18.0.7").to_string(), "198.18.0.7");
        // every address of a network, and every way to write it, is the same network
        for same in [
            "2001:2:0:1::",
            "2001:2:0:1::/64",
            "2001:0002:0000:0001:0000:0000:0000:0000",
            "2001:2:0:1:0:0:0:0/64",
            "2001:2:0:1:FFFF:ffff:FFFF:ffff",
            "2001:2:0:1::198.18.0.7",
            "2001:2:0:1:a:B:c:D/64",
        ] {
            assert_eq!(source(same), source("2001:2:0:1::/64"), "{same}");
            assert_eq!(source(same).to_string(), "2001:2:0:1::/64", "{same}");
        }
        assert_ne!(source("2001:2:0:1::"), source("2001:2:0:2::"));
        // an IPv4 address written as IPv6 is no IPv4 address
        assert_eq!(source("::ffff:198.18.0.7").to_string(), "::/64");
        assert_ne!(source("::ffff:198.18.0.7"), source("198.18.0.7"));
    }

    #[test]
    fn nothing_else_is_a_source() {
        for wrong in [
            "",
            " 198.18.0.7",
            "198.18.0.7 ",
            "198.18.0.0/24",
            "198.18.0.7/32",
            "198.18.0.7/64",
            "198.18.0.07",
            "0xc6.18.0.7",
            "3323068423",
            "2001:2::/48",
            "2001:2::/63",
            "2001:2::/65",
            "2001:2::/128",
            "2001:2::/064",
            "2001:2::/+64",
            "2001:2::/64 ",
            "2001:2::/ 64",
            "2001:2::/64/64",
            "2001:2::/",
            "2001:2::%eth0",
            "2001:2::%eth0/64",
            "2001:2::%25eth0",
            "[2001:2::]",
            "[2001:2::]/64",
            "2001:2:::1",
            "2001:2::1::2",
            "2001:2:0:1:0:0:0:0:0",
            "2001:00002::",
            "2001:2::g",
            "\u{ff12}001:2::",
            "/64",
            "example.com",
        ] {
            assert!(wrong.parse::<Source>().is_err(), "{wrong}");
        }
    }

    /// The rule the README gives a gateway, written out without the library: the first four groups in lower-case
    /// hexadecimal without leading zeros, without the groups at the end that are zero, then `::/64`.
    fn as_a_gateway_writes(first_half: u64) -> String {
        let bytes = first_half.to_be_bytes();
        let pairs = bytes.as_chunks::<2>().0;
        let group = |pair: &[u8; 2]| format!("{:x}", u16::from_be_bytes(*pair));
        let mut groups: Vec<String> = pairs.iter().map(group).collect();
        while groups.last().is_some_and(|group| group == "0") {
            groups.pop();
        }
        format!("{}::/64", groups.join(":"))
    }

    #[test]
    fn a_gateway_can_write_a_network_by_a_simple_rule() {
        let mut first_halves = vec![
            0x2001_0002_0000_0001,
            0x2001_0002_0000_0000,
            0x2001_0000_0000_0001,
            0x2001_0000_0001_0000,
            0x2000_0000_0000_0000,
            0x2001_0002_0abc_00ff,
            0x3fff_ffff_ffff_ffff,
            0x2000_0000_0000_ffff,
            0x0000_0000_0000_0001,
            0x0000_0000_0000_0000,
            0x0000_ffff_0000_0000,
            u64::MAX,
        ];
        // and many more, spread over all values and with groups that are zero
        let mut value: u64 = 0x9e37_79b9_7f4a_7c15;
        for round in 0..20_000_u32 {
            value = value
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let zeroed = (0..4).filter(|group| (round >> group) & 1 == 1);
            let mask = zeroed.fold(u64::MAX, |mask, group| mask & !(0xffff << (group * 16)));
            first_halves.push(value & mask);
        }
        for first_half in first_halves {
            let written = Source::Network(first_half).to_string();
            assert_eq!(written, as_a_gateway_writes(first_half));
            assert_eq!(source(&written), Source::Network(first_half));
        }
    }

    #[test]
    fn a_source_survives_being_written() {
        for text in ["198.18.0.7", "2001:2:0:1::/64"] {
            let json = serde_json::to_string(&source(text)).expect("JSON");
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(
                serde_json::from_str::<Source>(&json).expect("a source"),
                source(text)
            );
        }
        let read: Source = serde_json::from_str("\"2001:2:0:1::9\"").expect("a source");
        assert_eq!(read, source("2001:2:0:1::/64"));
        for wrong in ["\"2001:2::/48\"", "\"x\"", "7"] {
            assert!(serde_json::from_str::<Source>(wrong).is_err(), "{wrong}");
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
            assert!(is_public(source(public)), "{public}");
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
            assert!(!is_public(source(other)), "{other}");
        }
    }

    #[test]
    fn only_public_networks_can_be_banned() {
        // the first and the last network next to a reserved range, and the range for tests
        for public in [
            "2000::",
            "2001:2::",
            "2001:2:0:ffff:ffff:ffff:ffff:ffff",
            "2001:200::",
            "2001:db7:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001:db9::",
            // an IPv4 address that tunnels (6to4) is a visitor like any other
            "2002:c612:1::",
            "3ffe:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "3fff:1000::",
            "3fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        ] {
            assert!(is_public(source(public)), "{public}");
        }
        for other in [
            "::",
            "::1",
            "::198.18.0.7",
            "::ffff:198.18.0.7",
            "::ffff:0:198.18.0.7",
            "64:ff9b::198.18.0.7",
            "64:ff9b:1::198.18.0.7",
            "100::1",
            "1fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001::1",
            "2001:0:c612:7::1",
            "2001:1::1",
            "2001:1:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001:2:1::",
            "2001:3::1",
            "2001:20::1",
            "2001:1ff:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001:db8::1",
            "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff",
            "3fff::1",
            "3fff:fff:ffff:ffff:ffff:ffff:ffff:ffff",
            "4000::",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        ] {
            assert!(!is_public(source(other)), "{other}");
        }
    }
}
