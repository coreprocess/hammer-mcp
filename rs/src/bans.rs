//! Who is banned, by whom, why and until when.
//!
//! Everything here is a plain function of the state and the time. `store` keeps the state; the gateway in front of the
//! applications fetches the list of `State::effective` and refuses what is on it.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    net::{Net, is_public},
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
    pub ip: Ipv4Addr,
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
    fn protects(&self, ip: Ipv4Addr) -> bool {
        self.protected.iter().any(|net| net.contains(ip))
    }

    pub fn guards(&self, ip: Ipv4Addr) -> bool {
        self.guarded.iter().any(|net| net.contains(ip))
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
            Self::NoAddress => "This is no single IPv4 address. Ranges and IPv6 cannot be banned.",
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
    pub ip: Ipv4Addr,
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Banned {
    pub banned: Vec<Ipv4Addr>,
    pub kept: Vec<Kept>,
    pub refused: Vec<Refused>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Unbanned {
    pub unbanned: Vec<Ipv4Addr>,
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
    pub fn active_bans(&self, now: OffsetDateTime) -> impl Iterator<Item = (Ipv4Addr, &Ban)> {
        let is_active = move |(_, ban): &(&Ipv4Addr, &Ban)| ban.until > now;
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
        let ended: Vec<Ipv4Addr> = self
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

    /// Bans every address that can be banned. An address that is banned already gets the new term, reason and
    /// caller, unless its ban lasts longer: nobody shortens a ban by banning again.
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
                .parse::<Ipv4Addr>()
                .map_err(|_| Refusal::NoAddress)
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

    fn check(&self, guard: &Guard, allows_guarded: bool, ip: Ipv4Addr) -> Result<(), Refusal> {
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

    /// Takes bans back.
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
            let ip = text.trim().parse::<Ipv4Addr>().ok();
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

    /// The addresses to refuse now, in their order.
    pub fn effective(&self, guard: &Guard, now: OffsetDateTime) -> Vec<Ipv4Addr> {
        self.listing(guard, now).addresses
    }

    /// What the gateway gets, and why it does not get the rest. The operator can protect or guard an address
    /// after it was banned, and can make the list smaller: then the bans that came first stay.
    pub fn listing(&self, guard: &Guard, now: OffsetDateTime) -> Listing {
        let mut withheld = BTreeMap::new();
        let mut bans: Vec<(OffsetDateTime, Ipv4Addr)> = Vec::new();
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
        let mut addresses: Vec<Ipv4Addr> = bans.into_iter().map(|(_, ip)| ip).collect();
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
    pub addresses: Vec<Ipv4Addr>,
    pub withheld: BTreeMap<Ipv4Addr, Refusal>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{application, person};

    const HOUR: Duration = Duration::from_secs(60 * 60);
    const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn guard() -> Guard {
        Guard {
            protected: vec!["198.18.5.0/24".parse().expect("a range")],
            guarded: vec!["198.18.9.9".parse().expect("an address")],
            max_bans: 3,
        }
    }

    fn ip(text: &str) -> Ipv4Addr {
        text.parse().expect("an address")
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
                "::1",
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
            protected: vec!["198.18.0.1".parse().expect("an address")],
            guarded: vec!["198.18.0.2".parse().expect("an address")],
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
        ban(&mut state, &["198.18.0.1", "198.18.0.2"], 1, START);
        let asked = texts(&["198.18.0.1"]);
        state
            .unban(&asked, &person(), "enough", START)
            .expect("a complete call");
        state.tidy(START + HOUR);
        let text = serde_json::to_string(&state).expect("JSON");
        assert_eq!(
            serde_json::from_str::<State>(&text).expect("a state"),
            state
        );
    }
}
