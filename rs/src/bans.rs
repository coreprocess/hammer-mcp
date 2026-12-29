//! Who is banned, by whom, why and until when.
//!
//! A ban names a `Source`: one IPv4 address, or the /64 network of an IPv6 address. "Address" means either below.
//!
//! Everything here is a plain function of the state and the time. `store` keeps the state; the gateway in front of the
//! applications fetches the list of `State::effective` and refuses what is on it.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    net::{Net, Source, is_public},
    state::{Caller, State, keep, one_line, refused_text},
};

pub const MAX_REASON: usize = 200;
/// Addresses one call may name.
pub const MAX_ADDRESSES: usize = 500;
/// A ban lasts at most seven days.
pub const MAX_HOURS: u32 = 168;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ban {
    pub reason: String,
    pub by: Caller,
    #[serde(with = "time::serde::rfc3339")]
    pub banned_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
    /// The caller banned the address although it is guarded.
    #[serde(default, skip_serializing_if = "is_false")]
    pub allows_guarded: bool,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature serde asks for"
)]
fn is_false(value: &bool) -> bool {
    !value
}

/// How a ban came to its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum End {
    Expired,
    Unbanned { by: Caller, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastBan {
    pub ip: Source,
    #[serde(flatten)]
    pub ban: Ban,
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    pub end: End,
}

/// The limits an operator sets.
#[derive(Debug, Clone)]
pub struct Guard {
    /// Nobody can ban these.
    pub protected: Vec<Net>,
    /// These are banned only by a caller who says so expressly.
    pub guarded: Vec<Net>,
    /// So many bans there can be at once.
    pub max_bans: usize,
}

impl Guard {
    /// What the configuration leaves open without anybody having said so, for a warning at the start. An IPv4
    /// range protects no IPv6 address: whoever protects sites by their IPv4 addresses alone has not protected
    /// their IPv6 networks.
    pub fn gap(&self) -> Option<&'static str> {
        if self.protected.is_empty() {
            return Some("PROTECTED_IPS is empty: every public address can be banned");
        }
        if !self.protected.iter().any(Net::is_ipv6) {
            return Some(
                "PROTECTED_IPS names no IPv6 range: every public IPv6 network can be banned, also those of the \
                 sites whose IPv4 addresses are protected",
            );
        }
        None
    }

    /// A network is protected as soon as one of its addresses is.
    fn protects(&self, ip: Source) -> bool {
        self.protected.iter().any(|net| net.touches(ip))
    }

    pub fn guards(&self, ip: Source) -> bool {
        self.guarded.iter().any(|net| net.touches(ip))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    NoAddress,
    NotPublic,
    Protected,
    Guarded,
    ListFull,
}

impl Refusal {
    pub const fn message(self) -> &'static str {
        match self {
            Self::NoAddress => {
                "This is neither a single IPv4 address nor an IPv6 address or /64 network. Other ranges \
                 cannot be banned."
            }
            Self::NotPublic => {
                "This address is private or reserved; nobody on the internet has it."
            }
            Self::Protected => "This address is protected and can never be banned.",
            Self::Guarded => {
                "This address is guarded: it is banned only when the call sets allow_guarded."
            }
            Self::ListFull => "The list of bans is full.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refused {
    pub ip: String,
    pub code: Refusal,
    pub message: &'static str,
}

/// An address that stays banned as it was, because its ban lasts longer than the new one would.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub ip: Source,
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Banned {
    pub banned: Vec<Source>,
    pub kept: Vec<Kept>,
    pub refused: Vec<Refused>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Unbanned {
    pub unbanned: Vec<Source>,
    /// What was not banned, or is no address.
    pub not_banned: Vec<String>,
}

/// Why a call as a whole is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    #[error("Say why: a reason is required.")]
    NoReason,
    #[error("The reason is longer than {MAX_REASON} characters.")]
    LongReason,
    #[error("Name at least one address.")]
    NoAddresses,
    #[error("Name at most {MAX_ADDRESSES} addresses per call.")]
    ManyAddresses,
    #[error("A ban lasts between 1 and {MAX_HOURS} hours.")]
    Hours,
}

/// The reason as it is kept.
pub fn reason(text: &str) -> Result<String, CallError> {
    match one_line(text, MAX_REASON) {
        None => Err(CallError::LongReason),
        Some(text) if text.is_empty() => Err(CallError::NoReason),
        Some(text) => Ok(text),
    }
}

fn count(addresses: &[String]) -> Result<(), CallError> {
    match addresses.len() {
        0 => Err(CallError::NoAddresses),
        1..=MAX_ADDRESSES => Ok(()),
        _ => Err(CallError::ManyAddresses),
    }
}

/// What is no address can be of any length, and can hold anything.
fn shortened(text: &str) -> String {
    refused_text(text, 64)
}

/// What one call asks for.
#[derive(Debug, Clone, Copy)]
pub struct Wish<'a> {
    pub addresses: &'a [String],
    pub reason: &'a str,
    pub hours: u32,
    pub allows_guarded: bool,
}

impl State {
    pub fn active_bans(&self, now: OffsetDateTime) -> impl Iterator<Item = (Source, &Ban)> {
        let is_active = move |(_, ban): &(&Source, &Ban)| ban.until > now;
        self.bans
            .iter()
            .filter(is_active)
            .map(|(ip, ban)| (*ip, ban))
    }

    /// Whether `tidy` would change something.
    pub fn has_ended_bans(&self, now: OffsetDateTime) -> bool {
        self.bans.values().any(|ban| ban.until <= now)
    }

    /// Moves the bans that have ended to what is past.
    pub fn tidy(&mut self, now: OffsetDateTime) {
        let ended: Vec<Source> = self
            .bans
            .iter()
            .filter(|(_, ban)| ban.until <= now)
            .map(|(ip, _)| *ip)
            .collect();
        for ip in ended {
            if let Some(ban) = self.bans.remove(&ip) {
                let ended_at = ban.until;
                let past = PastBan {
                    ip,
                    ban,
                    ended_at,
                    end: End::Expired,
                };
                keep(&mut self.past_bans, past);
            }
        }
    }

    /// Bans every address that can be banned; an IPv6 address stands for its network. An address that is banned
    /// already gets the new term, reason and caller, unless its ban lasts longer: nobody shortens a ban by banning
    /// again.
    pub fn ban(
        &mut self,
        guard: &Guard,
        caller: &Caller,
        wish: Wish,
        now: OffsetDateTime,
    ) -> Result<Banned, CallError> {
        let why = reason(wish.reason)?;
        count(wish.addresses)?;
        if !(1..=MAX_HOURS).contains(&wish.hours) {
            return Err(CallError::Hours);
        }
        self.tidy(now);
        let until = now + Duration::from_secs(u64::from(wish.hours) * 60 * 60);
        let mut outcome = Banned::default();
        let mut seen = BTreeSet::new();
        for text in wish.addresses {
            let text = text.trim();
            let checked = text
                .parse::<Source>()
                .map_err(|()| Refusal::NoAddress)
                .and_then(|ip| self.check(guard, wish.allows_guarded, ip).map(|()| ip));
            let ip = match checked {
                Ok(ip) if !seen.insert(ip) => continue,
                Ok(ip) => ip,
                Err(code) => {
                    outcome.refused.push(Refused {
                        ip: shortened(text),
                        code,
                        message: code.message(),
                    });
                    continue;
                }
            };
            if let Some(known) = self.bans.get(&ip).filter(|known| known.until >= until) {
                outcome.kept.push(Kept {
                    ip,
                    until: known.until,
                });
                continue;
            }
            let ban = Ban {
                reason: why.clone(),
                by: caller.clone(),
                banned_at: now,
                until,
                allows_guarded: wish.allows_guarded && guard.guards(ip),
            };
            self.bans.insert(ip, ban);
            outcome.banned.push(ip);
        }
        Ok(outcome)
    }

    fn check(&self, guard: &Guard, allows_guarded: bool, ip: Source) -> Result<(), Refusal> {
        if !is_public(ip) {
            return Err(Refusal::NotPublic);
        }
        if guard.protects(ip) {
            return Err(Refusal::Protected);
        }
        if guard.guards(ip) && !allows_guarded {
            return Err(Refusal::Guarded);
        }
        if !self.bans.contains_key(&ip) && self.bans.len() >= guard.max_bans {
            return Err(Refusal::ListFull);
        }
        Ok(())
    }

    /// Takes bans back. Every address of a banned network names its ban.
    pub fn unban(
        &mut self,
        addresses: &[String],
        caller: &Caller,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<Unbanned, CallError> {
        let why = reason(why)?;
        count(addresses)?;
        self.tidy(now);
        let mut outcome = Unbanned::default();
        for text in addresses {
            let ip = text.trim().parse::<Source>().ok();
            let Some((ip, ban)) = ip.and_then(|ip| Some((ip, self.bans.remove(&ip)?))) else {
                outcome.not_banned.push(shortened(text.trim()));
                continue;
            };
            let end = End::Unbanned {
                by: caller.clone(),
                reason: why.clone(),
            };
            let past = PastBan {
                ip,
                ban,
                ended_at: now,
                end,
            };
            keep(&mut self.past_bans, past);
            outcome.unbanned.push(ip);
        }
        Ok(outcome)
    }

    /// The addresses to refuse now, in their order: the IPv4 addresses, then the networks.
    pub fn effective(&self, guard: &Guard, now: OffsetDateTime) -> Vec<Source> {
        self.listing(guard, now).addresses
    }

    /// What the gateway gets, and why it does not get the rest. The operator can protect or guard an address
    /// after it was banned, and can make the list smaller: then the bans that came first stay.
    pub fn listing(&self, guard: &Guard, now: OffsetDateTime) -> Listing {
        let mut withheld = BTreeMap::new();
        let mut bans: Vec<(OffsetDateTime, Source)> = Vec::new();
        for (ip, ban) in self.active_bans(now) {
            let why = if !is_public(ip) {
                Refusal::NotPublic
            } else if guard.protects(ip) {
                Refusal::Protected
            } else if guard.guards(ip) && !ban.allows_guarded {
                Refusal::Guarded
            } else {
                bans.push((ban.banned_at, ip));
                continue;
            };
            withheld.insert(ip, why);
        }
        bans.sort_unstable();
        let too_many = bans.split_off(guard.max_bans.min(bans.len()));
        withheld.extend(too_many.into_iter().map(|(_, ip)| (ip, Refusal::ListFull)));
        let mut addresses: Vec<Source> = bans.into_iter().map(|(_, ip)| ip).collect();
        addresses.sort_unstable();
        Listing {
            addresses,
            withheld,
        }
    }
}

/// The list for the gateway, and the bans in effect that are not in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub addresses: Vec<Source>,
    pub withheld: BTreeMap<Source, Refusal>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{application, person};

    const HOUR: Duration = Duration::from_secs(60 * 60);
    const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn guard() -> Guard {
        Guard {
            protected: nets(&["198.18.5.0/24", "2001:2:0:50::/60", "2001:2:0:77::1"]),
            guarded: nets(&["198.18.9.9", "2001:2:0:99::/64"]),
            max_bans: 3,
        }
    }

    fn nets(ranges: &[&str]) -> Vec<Net> {
        let parse = |range: &&str| range.parse().expect("a range");
        ranges.iter().map(parse).collect()
    }

    fn ip(text: &str) -> Source {
        text.parse().expect("an address or a /64 network")
    }

    fn texts(addresses: &[&str]) -> Vec<String> {
        addresses.iter().map(|text| (*text).to_owned()).collect()
    }

    fn ban(state: &mut State, addresses: &[&str], hours: u32, now: OffsetDateTime) -> Banned {
        let addresses = texts(addresses);
        let wish = Wish {
            addresses: &addresses,
            reason: "scans",
            hours,
            allows_guarded: false,
        };
        state
            .ban(&guard(), &person(), wish, now)
            .expect("a complete call")
    }

    fn codes(outcome: &Banned) -> Vec<Refusal> {
        outcome.refused.iter().map(|refused| refused.code).collect()
    }

    #[test]
    fn only_single_public_addresses_are_banned() {
        let mut state = State::default();
        let outcome = ban(
            &mut state,
            &[
                " 198.18.0.1 ",
                "198.18.0.0/24",
                "198.18.0.2/32",
                "10.0.0.1",
                "198.18.5.7",
                "198.18.0.1",
            ],
            24,
            START,
        );
        assert_eq!(outcome.banned, [ip("198.18.0.1")]);
        assert_eq!(
            codes(&outcome),
            [
                Refusal::NoAddress,
                Refusal::NoAddress,
                Refusal::NotPublic,
                Refusal::Protected
            ]
        );
        assert_eq!(state.bans[&ip("198.18.0.1")].until, START + HOUR * 24);
    }

    #[test]
    fn a_guard_without_ipv6_says_so() {
        let with = |protected: &[&str]| Guard {
            protected: nets(protected),
            guarded: nets(&["2001:2:0:99::/64"]),
            max_bans: 3,
        };
        let gap = |protected: &[&str]| with(protected).gap().unwrap_or_default();
        assert!(gap(&[]).contains("PROTECTED_IPS is empty"));
        // what is guarded is not protected
        assert!(gap(&["198.18.5.0/24", "198.18.6.1"]).contains("no IPv6 range"));
        assert_eq!(with(&["198.18.5.0/24", "2001:2:0:50::/60"]).gap(), None);
        assert_eq!(with(&["2001:2:0:50::1"]).gap(), None);
    }

    #[test]
    fn an_ipv6_address_is_banned_as_its_network() {
        let mut state = State::default();
        let asked = [
            " 2001:2:0:1::7 ",
            // the same network again, however it is written
            "2001:2:0:1:FFFF:ffff:ffff:ffff",
            "2001:0002:0000:0001::/64",
            "2001:2:0:2::/64",
            // no other range, no zone, nothing around it
            "2001:2::/48",
            "2001:2:0:3::/65",
            "2001:2:0:3::1%eth0",
            "[2001:2:0:3::1]",
            // nobody on the internet has these
            "::1",
            "::ffff:198.18.0.1",
            "64:ff9b::198.18.0.1",
            "2001:db8::1",
            "fe80::1",
            "fd00::1",
        ];
        let outcome = ban(&mut state, &asked, 24, START);
        assert_eq!(
            outcome.banned,
            [ip("2001:2:0:1::/64"), ip("2001:2:0:2::/64")]
        );
        let none = [Refusal::NoAddress; 4];
        let not_public = [Refusal::NotPublic; 6];
        assert_eq!(codes(&outcome), [none.as_slice(), &not_public].concat());
        let texts: Vec<String> = state.bans.keys().map(Source::to_string).collect();
        assert_eq!(texts, ["2001:2:0:1::/64", "2001:2:0:2::/64"]);
        assert_eq!(state.bans[&ip("2001:2:0:1::")].until, START + HOUR * 24);
        // a network counts as one address, and the list has room for three
        let more = ban(&mut state, &["198.18.0.1", "2001:2:0:3::1"], 24, START);
        assert_eq!(more.banned, [ip("198.18.0.1")]);
        assert_eq!(codes(&more), [Refusal::ListFull]);
        assert_eq!(more.refused[0].ip, "2001:2:0:3::1");
        // the IPv4 addresses come first
        assert_eq!(
            state.effective(&guard(), START),
            [
                ip("198.18.0.1"),
                ip("2001:2:0:1::/64"),
                ip("2001:2:0:2::/64")
            ]
        );
    }

    #[test]
    fn a_network_is_banned_again_ends_and_is_taken_back_like_an_address() {
        let mut state = State::default();
        ban(&mut state, &["2001:2:0:1::7", "2001:2:0:2::7"], 24, START);
        // another address of the network is the same ban
        let shorter = ban(&mut state, &["2001:2:0:1::8"], 1, START + HOUR);
        assert!(shorter.banned.is_empty());
        assert_eq!(shorter.kept[0].ip, ip("2001:2:0:1::/64"));
        assert_eq!(shorter.kept[0].until, START + HOUR * 24);
        let longer = ban(&mut state, &["2001:2:0:1::/64"], 48, START + HOUR);
        assert_eq!(longer.banned, [ip("2001:2:0:1::/64")]);
        assert_eq!(state.bans.len(), 2);
        assert_eq!(state.bans[&ip("2001:2:0:1::")].until, START + HOUR * 49);
        // the other one ends by itself
        state.tidy(START + HOUR * 24);
        assert_eq!(state.past_bans[0].ip, ip("2001:2:0:2::/64"));
        assert_eq!(state.past_bans[0].end, End::Expired);
        // and any address of the network takes the ban back, but not one of the network beside it
        let asked = texts(&[
            "2001:2:0:0:ffff:ffff:ffff:ffff",
            "2001:2:0:1:9::",
            "2001:2::/48",
        ]);
        let outcome = state
            .unban(&asked, &application(), "false alarm", START + HOUR * 25)
            .expect("a complete call");
        assert_eq!(outcome.unbanned, [ip("2001:2:0:1::/64")]);
        assert_eq!(
            outcome.not_banned,
            ["2001:2:0:0:ffff:ffff:ffff:ffff", "2001:2::/48"]
        );
        assert!(state.bans.is_empty());
        assert_eq!(state.past_bans[1].ip, ip("2001:2:0:1::/64"));
    }

    #[test]
    fn a_network_is_protected_or_guarded_as_soon_as_one_of_its_addresses_is() {
        let mut state = State::default();
        let asked = [
            // within a protected range, and around a protected address
            "2001:2:0:50::1",
            "2001:2:0:5f:ffff:ffff:ffff:ffff",
            "2001:2:0:77::2",
            "2001:2:0:77:ffff::/64",
            // guarded
            "2001:2:0:99::1",
            // the networks beside them
            "2001:2:0:4f::1",
            "2001:2:0:60::1",
            "2001:2:0:78::1",
        ];
        let outcome = ban(&mut state, &asked, 1, START);
        let protected = [Refusal::Protected; 4];
        assert_eq!(
            codes(&outcome),
            [protected.as_slice(), &[Refusal::Guarded]].concat()
        );
        assert_eq!(
            outcome.banned,
            [
                ip("2001:2:0:4f::/64"),
                ip("2001:2:0:60::/64"),
                ip("2001:2:0:78::/64")
            ]
        );
        let mut state = State::default();
        let guarded = texts(&["2001:2:0:99:1::"]);
        let wish = Wish {
            addresses: &guarded,
            reason: "taken over",
            hours: 1,
            allows_guarded: true,
        };
        let banned = state
            .ban(&guard(), &person(), wish, START)
            .expect("a complete call");
        assert_eq!(banned.banned, [ip("2001:2:0:99::/64")]);
        assert!(state.bans[&ip("2001:2:0:99::")].allows_guarded);
        // an address that becomes protected later takes its whole network from the list
        ban(&mut state, &["2001:2:0:1::1"], 1, START);
        let stricter = Guard {
            protected: nets(&["2001:2:0:1:a:b:c:d"]),
            guarded: nets(&["2001:2:0:99::/64"]),
            max_bans: 3,
        };
        let listing = state.listing(&stricter, START);
        assert_eq!(listing.addresses, [ip("2001:2:0:99::/64")]);
        let why = [(ip("2001:2:0:1::/64"), Refusal::Protected)];
        assert_eq!(listing.withheld, BTreeMap::from(why));
    }

    #[test]
    fn a_call_needs_a_reason_addresses_and_a_term() {
        let mut state = State::default();
        let mut call = |count: usize, reason: &str, hours: u32| {
            let addresses = vec!["198.18.0.1".to_owned(); count];
            let wish = Wish {
                addresses: &addresses,
                reason,
                hours,
                allows_guarded: false,
            };
            state.ban(&guard(), &person(), wish, START).err()
        };
        assert_eq!(call(1, " \n ", 1), Some(CallError::NoReason));
        assert_eq!(call(1, &"x".repeat(201), 1), Some(CallError::LongReason));
        assert_eq!(call(0, "x", 1), Some(CallError::NoAddresses));
        assert_eq!(call(501, "x", 1), Some(CallError::ManyAddresses));
        assert_eq!(call(1, "x", 0), Some(CallError::Hours));
        assert_eq!(call(1, "x", 169), Some(CallError::Hours));
        assert_eq!(call(500, "x", 168), None);
    }

    #[test]
    fn banning_again_never_shortens_a_ban() {
        let mut state = State::default();
        ban(&mut state, &["198.18.0.1"], 24, START);
        let shorter = ban(&mut state, &["198.18.0.1"], 1, START + HOUR);
        assert!(shorter.banned.is_empty());
        assert_eq!(shorter.kept[0].until, START + HOUR * 24);
        let longer = ban(&mut state, &["198.18.0.1"], 48, START + HOUR);
        assert_eq!(longer.banned, [ip("198.18.0.1")]);
        let known = &state.bans[&ip("198.18.0.1")];
        assert_eq!(known.until, START + HOUR * 49);
        assert_eq!(known.banned_at, START + HOUR);
    }

    #[test]
    fn a_ban_ends_by_itself_and_stays_known() {
        let mut state = State::default();
        ban(&mut state, &["198.18.0.1", "198.18.0.2"], 1, START);
        ban(&mut state, &["198.18.0.2"], 2, START);
        assert_eq!(state.effective(&guard(), START + HOUR), [ip("198.18.0.2")]);
        assert!(state.has_ended_bans(START + HOUR));
        state.tidy(START + HOUR);
        assert!(!state.has_ended_bans(START + HOUR));
        assert_eq!(state.bans.len(), 1);
        assert_eq!(state.past_bans[0].ip, ip("198.18.0.1"));
        assert_eq!(state.past_bans[0].end, End::Expired);
        assert_eq!(state.past_bans[0].ended_at, START + HOUR);
    }

    #[test]
    fn everybody_takes_a_ban_back_and_it_says_who() {
        let mut state = State::default();
        ban(&mut state, &["198.18.0.1"], 24, START);
        let asked = texts(&["198.18.0.1", "198.18.0.2", "nothing"]);
        let outcome = state
            .unban(&asked, &application(), "false alarm", START + HOUR)
            .expect("a complete call");
        assert_eq!(outcome.unbanned, [ip("198.18.0.1")]);
        assert_eq!(outcome.not_banned, ["198.18.0.2", "nothing"]);
        assert!(state.bans.is_empty());
        let End::Unbanned { by, reason } = &state.past_bans[0].end else {
            panic!("it was taken back");
        };
        assert_eq!((by, reason.as_str()), (&application(), "false alarm"));
        assert_eq!(
            state.unban(&asked, &person(), " ", START),
            Err(CallError::NoReason)
        );
        // and the same caller bans it again at once: no rule is for agents alone
        let wish = Wish {
            addresses: &asked[..1],
            reason: "again",
            hours: 1,
            allows_guarded: false,
        };
        let again = state.ban(&guard(), &application(), wish, START + HOUR);
        assert_eq!(again.expect("a complete call").banned.len(), 1);
    }

    #[test]
    fn a_guarded_address_is_banned_only_expressly() {
        let guarded = texts(&["198.18.9.9", "198.18.0.1"]);
        for caller in [person(), application()] {
            let mut state = State::default();
            let mut wish = Wish {
                addresses: &guarded,
                reason: "taken over",
                hours: 1,
                allows_guarded: false,
            };
            let refused = state
                .ban(&guard(), &caller, wish, START)
                .expect("a complete call");
            assert_eq!(codes(&refused), [Refusal::Guarded]);
            assert_eq!(refused.banned, [ip("198.18.0.1")]);
            wish.allows_guarded = true;
            wish.hours = 2;
            let banned = state
                .ban(&guard(), &caller, wish, START)
                .expect("a complete call");
            assert_eq!(banned.banned.len(), 2);
            assert!(state.bans[&ip("198.18.9.9")].allows_guarded);
            // only a guarded address carries the mark
            assert!(!state.bans[&ip("198.18.0.1")].allows_guarded);
            assert_eq!(state.effective(&guard(), START).len(), 2);
        }
    }

    #[test]
    fn what_becomes_protected_or_guarded_leaves_the_list() {
        let mut state = State::default();
        ban(&mut state, &["198.18.0.1", "198.18.0.2"], 24, START);
        let stricter = Guard {
            protected: nets(&["198.18.0.1"]),
            guarded: nets(&["198.18.0.2"]),
            max_bans: 3,
        };
        let listing = state.listing(&stricter, START);
        assert!(listing.addresses.is_empty());
        let why = [
            (ip("198.18.0.1"), Refusal::Protected),
            (ip("198.18.0.2"), Refusal::Guarded),
        ];
        assert_eq!(listing.withheld, BTreeMap::from(why));
        assert_eq!(state.effective(&guard(), START).len(), 2);
        assert!(state.listing(&guard(), START).withheld.is_empty());
    }

    #[test]
    fn a_full_list_takes_no_new_address() {
        let mut state = State::default();
        let four = ["198.18.0.1", "198.18.0.2", "198.18.0.3", "198.18.0.4"];
        let outcome = ban(&mut state, &four, 1, START);
        assert_eq!(outcome.banned.len(), 3);
        assert_eq!(codes(&outcome), [Refusal::ListFull]);
        // a known one can still be banned for longer, and an ended one makes room
        assert_eq!(ban(&mut state, &["198.18.0.1"], 5, START).banned.len(), 1);
        let later = ban(&mut state, &["198.18.0.4"], 1, START + HOUR * 2);
        assert_eq!(later.banned, [ip("198.18.0.4")]);
        // a smaller list keeps the bans that came first
        let smaller = Guard {
            max_bans: 1,
            ..guard()
        };
        let listing = state.listing(&smaller, START + HOUR * 2);
        assert_eq!(listing.addresses, [ip("198.18.0.1")]);
        let why = [(ip("198.18.0.4"), Refusal::ListFull)];
        assert_eq!(listing.withheld, BTreeMap::from(why));
    }

    #[test]
    fn the_state_survives_being_written() {
        let mut state = State::default();
        let asked = ["198.18.0.1", "2001:2:0:1::7", "2001:2:0:2::7"];
        ban(&mut state, &asked[..1], 1, START);
        ban(&mut state, &asked[1..], 2, START);
        let asked = texts(&["2001:2:0:2::"]);
        state
            .unban(&asked, &person(), "enough", START)
            .expect("a complete call");
        state.tidy(START + HOUR);
        let text = serde_json::to_string(&state).expect("JSON");
        assert!(text.contains(r#""bans":{"2001:2:0:1::/64":{"#), "{text}");
        assert!(text.contains(r#"{"ip":"2001:2:0:2::/64","#), "{text}");
        assert_eq!(
            serde_json::from_str::<State>(&text).expect("a state"),
            state
        );
    }
}
