//! What callers can do. People and agents come the same way and do the same.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use futures_util::{StreamExt, stream};
use serde::Serialize;
use time::OffsetDateTime;

use crate::{
    AppState, alerting,
    alerts::{NoticeKind, Queueing},
    arm::{ArmError, Found, is_resource_id, is_subscription_id},
    audit,
    bans::{self, Ban, Banned, End, PastBan, Unbanned, Wish},
    deadline::Deadline,
    error::{ApiError, ApiResult},
    net::Source,
    state::{Caller, CallerKind, State, one_line, refused_text},
    stops::{
        Condition, Kind, Order, Outcome, PastStop, Phase, Refusal, Resource, StartOrdered,
        StopOrdered, Stopped, Which, name_of, subscription_of,
    },
};

/// So many looks at Azure a call has under way at once, and so long it waits for them.
const LOOKS_AT_ONCE: usize = 8;
const LOOKS_TAKE: Duration = Duration::from_secs(10);
const DEFAULT_PAGE: usize = 50;
const MAX_PAGE: usize = 200;
/// Subscriptions and resources one call may name.
pub const MAX_SUBSCRIPTIONS: usize = 20;
pub const MAX_RESOURCES: usize = 100;

/// Who did something, as lists show it. The ID stays in the file and in the log.
#[derive(Debug, Serialize)]
pub struct Who {
    pub name: String,
    pub kind: CallerKind,
}

impl From<&Caller> for Who {
    fn from(caller: &Caller) -> Self {
        Self {
            name: caller.name.clone(),
            kind: caller.kind,
        }
    }
}

/// Which part of a list is asked for; `page` counts from 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct Paging {
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct Paged<T> {
    pub entries: Vec<T>,
    pub total: usize,
    pub page: usize,
    pub pages: usize,
}

impl Paging {
    pub(crate) fn cut<T, U>(self, found: &[T], entry: impl Fn(&T) -> U) -> Paged<U> {
        let size = self.page_size.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
        let pages = found.len().div_ceil(size).max(1);
        let page = self.page.unwrap_or(1).clamp(1, pages);
        let shown = found.iter().skip((page - 1) * size).take(size);
        Paged {
            entries: shown.map(entry).collect(),
            total: found.len(),
            page,
            pages,
        }
    }
}

fn audit_ban(action: &str, caller: &Caller, ip: Source, hours: Option<u32>) {
    let Caller { id, name, kind } = caller;
    let by_kind = audit::name(kind);
    tracing::info!(action, %ip, by = name, by_id = id, by_kind, hours, "audit");
}

/// The reason is what somebody wrote: the file keeps it, and the log shows it only to whoever asks for `debug`.
pub(crate) fn note_reason(action: &str, caller: &Caller, reason: &str) {
    tracing::debug!(action, by_id = caller.id, reason, "the reason of a call");
}

pub async fn ban(
    app: &AppState,
    caller: &Caller,
    wish: Wish<'_>,
    deadline: Deadline,
) -> ApiResult<Banned> {
    let guard = &app.config.guard;
    let now = OffsetDateTime::now_utc();
    let outcome = app
        .keeper
        .change_by(Some(deadline), |state| {
            Ok::<_, ApiError>(state.ban(guard, caller, wish, now)?)
        })
        .await?;
    for ip in &outcome.banned {
        audit_ban("ban", caller, *ip, Some(wish.hours));
    }
    for refused in &outcome.refused {
        let (ip, code, by) = (&refused.ip, audit::name(&refused.code), &caller.name);
        tracing::info!(
            action = "refuse_ban",
            ip,
            code,
            by,
            by_id = caller.id,
            "audit"
        );
    }
    // the reason as it was kept
    note_reason("ban", caller, &bans::reason(wish.reason)?);
    Ok(outcome)
}

pub async fn unban(
    app: &AppState,
    caller: &Caller,
    addresses: &[String],
    reason: &str,
    deadline: Deadline,
) -> ApiResult<Unbanned> {
    let now = OffsetDateTime::now_utc();
    let outcome = app
        .keeper
        .change_by(Some(deadline), |state| {
            Ok::<_, ApiError>(state.unban(addresses, caller, reason, now)?)
        })
        .await?;
    for ip in &outcome.unbanned {
        audit_ban("unban", caller, *ip, None);
    }
    note_reason("unban", caller, &bans::reason(reason)?);
    Ok(outcome)
}

#[derive(Debug, Serialize)]
pub struct BanEntry {
    /// An IPv4 address, or the /64 network of the IPv6 addresses that are banned.
    pub ip: Source,
    pub reason: String,
    pub by: Who,
    #[serde(with = "time::serde::rfc3339")]
    pub banned_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
    /// The address is guarded and was banned expressly.
    pub guarded: bool,
    /// Why the gateway does not get this ban although it is in effect: the configuration changed after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_in_list: Option<bans::Refusal>,
    /// Only for bans that have ended.
    #[serde(flatten)]
    pub end: Option<BanEnd>,
}

#[derive(Debug, Serialize)]
pub struct BanEnd {
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    /// `expired` or `unbanned`.
    pub end: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unbanned_by: Option<Who>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unban_reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BanList {
    #[serde(flatten)]
    pub bans: Paged<BanEntry>,
    /// So many bans there can be at once.
    pub capacity: usize,
}

#[derive(Debug, Clone, Default)]
pub struct BanFilter {
    /// Part of the address, the reason or the name.
    pub search: String,
    /// The bans that have ended instead of those in effect.
    pub ended: bool,
    pub paging: Paging,
}

fn ban_entry(ip: Source, ban: &Ban, end: Option<BanEnd>) -> BanEntry {
    BanEntry {
        ip,
        reason: ban.reason.clone(),
        by: Who::from(&ban.by),
        banned_at: ban.banned_at,
        until: ban.until,
        guarded: ban.allows_guarded,
        not_in_list: None,
        end,
    }
}

fn ban_end(past: &PastBan) -> BanEnd {
    let (end, unbanned_by, unban_reason) = match &past.end {
        End::Expired => ("expired", None, None),
        End::Unbanned { by, reason } => ("unbanned", Some(Who::from(by)), Some(reason.clone())),
    };
    BanEnd {
        ended_at: past.ended_at,
        end,
        unbanned_by,
        unban_reason,
    }
}

/// The bans in effect, or those that have ended; the last ones first.
pub async fn list_bans(app: &AppState, filter: &BanFilter) -> ApiResult<BanList> {
    let state = app.keeper.refresh().await?;
    let now = OffsetDateTime::now_utc();
    let search = filter.search.trim().to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&search);
    // an IPv6 address finds the ban of its network, however it is written
    let searched: Option<Source> = search.parse().ok();
    let matches = |ip: Source, ban: &Ban| {
        searched == Some(ip) || has(&ip.to_string()) || has(&ban.reason) || has(&ban.by.name)
    };
    let bans = if filter.ended {
        // what ended but is not tidied yet is past, too
        let mut state = State::clone(&state);
        state.tidy(now);
        let found: Vec<&PastBan> = state
            .past_bans
            .iter()
            .rev()
            .filter(|past| matches(past.ip, &past.ban))
            .collect();
        let entry = |past: &&PastBan| ban_entry(past.ip, &past.ban, Some(ban_end(past)));
        filter.paging.cut(&found, entry)
    } else {
        let mut found: Vec<(Source, &Ban)> = state
            .active_bans(now)
            .filter(|(ip, ban)| matches(*ip, ban))
            .collect();
        found.sort_by_key(|(ip, ban)| (std::cmp::Reverse(ban.banned_at), *ip));
        let withheld = state.listing(&app.config.guard, now).withheld;
        filter.paging.cut(&found, |(ip, ban)| BanEntry {
            not_in_list: withheld.get(ip).copied(),
            ..ban_entry(*ip, ban, None)
        })
    };
    Ok(BanList {
        bans,
        capacity: app.config.guard.max_bans,
    })
}

#[derive(Debug, Serialize)]
pub struct Target {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

#[derive(Debug, Serialize)]
pub struct TargetGroup {
    /// The ID of the subscription.
    pub id: String,
    pub name: String,
    /// How many there are of each kind.
    pub counts: BTreeMap<Kind, usize>,
    /// How many more there are that Hammer cannot stop, because of how they or their resource groups are named.
    pub skipped: usize,
    /// Only when the call names the subscription.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<Vec<Target>>,
}

#[derive(Debug, Serialize)]
pub struct Targets {
    pub subscriptions: Vec<TargetGroup>,
    /// The IDs of what Hammer cannot stop because of its name, the first ones.
    pub skipped: Vec<String>,
}

/// So many IDs of what was skipped are named, and so much of each: the longest ID Azure gives is shorter.
const MAX_SKIPPED: usize = 50;
const MAX_ID: usize = 400;

/// The IDs of what Hammer leaves alone because of its name, for an answer. Somebody else chose these names.
fn skipped_ids(skipped: &[&Resource]) -> Vec<String> {
    if !skipped.is_empty() {
        tracing::warn!(
            count = skipped.len(),
            "resources were skipped: Hammer cannot use their IDs"
        );
    }
    let named = skipped.iter().take(MAX_SKIPPED);
    let texts = named.filter_map(|resource| one_line(&resource.id, usize::MAX));
    texts.map(|id| id.chars().take(MAX_ID).collect()).collect()
}

fn invalid_target(code: Refusal) -> ApiError {
    ApiError::invalid(code.message())
}

/// What can be stopped: the subscriptions with what is in them, or everything in one of them.
pub async fn list_targets(app: &AppState, subscription: Option<&str>) -> ApiResult<Targets> {
    let limits = &app.config.limits;
    let asked = subscription.map(|text| text.trim().to_lowercase());
    if let Some(id) = &asked {
        if !is_subscription_id(id) {
            return Err(invalid_target(Refusal::Invalid));
        }
        if let Some(code) = limits.refusal(id) {
            return Err(invalid_target(code));
        }
    }
    let found = app.arm.list(asked.as_slice()).await?;
    let is_open = |resource: &&Resource| limits.refusal(resource.subscription_id()).is_none();
    let mut groups: BTreeMap<String, TargetGroup> = BTreeMap::new();
    let new_group = |resource: &Resource| TargetGroup {
        id: resource.subscription_id().to_owned(),
        name: resource.subscription.clone(),
        counts: BTreeMap::new(),
        skipped: 0,
        resources: asked.is_some().then(Vec::new),
    };
    let skipped: Vec<&Resource> = found.skipped.iter().filter(is_open).collect();
    for resource in &skipped {
        let id = resource.subscription_id().to_owned();
        let group = groups.entry(id).or_insert_with(|| new_group(resource));
        group.skipped += 1;
    }
    for resource in found.resources.iter().filter(is_open) {
        let id = resource.subscription_id().to_owned();
        let group = groups.entry(id).or_insert_with(|| new_group(resource));
        *group.counts.entry(resource.kind).or_default() += 1;
        if let Some(resources) = &mut group.resources {
            resources.push(Target {
                name: resource.name().to_owned(),
                kind: resource.kind,
                id: resource.id.clone(),
            });
        }
    }
    let mut subscriptions: Vec<TargetGroup> = groups.into_values().collect();
    subscriptions.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Targets {
        subscriptions,
        skipped: skipped_ids(&skipped),
    })
}

#[derive(Debug, Serialize)]
pub struct RefusedTarget {
    pub target: String,
    pub code: Refusal,
    pub message: &'static str,
}

#[derive(Debug, Serialize)]
pub struct AcceptedTarget {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub subscription: String,
    /// Hammer had stopped it before, and it did not stay so: this call stops it again.
    pub again: bool,
}

#[derive(Debug, Serialize)]
pub struct StopResult {
    /// These are stopped now, in the background. `list_stopped` shows how far it is.
    pub accepted: Vec<AcceptedTarget>,
    /// Hammer stopped these and they stand, or it is about to: the first order stays.
    pub already: Vec<String>,
    /// Hammer stopped these before, and Azure did not say in time whether they still stand. Hammer stops them as
    /// soon as it sees them running; `list_stopped` shows the call as `stop_again` until then.
    pub unseen: Vec<String>,
    pub refused: Vec<RefusedTarget>,
    /// These are in the subscriptions of the call and are not stopped: Hammer cannot use their IDs. The first ones.
    pub skipped: Vec<String>,
    /// Only at a Hammer that tells people by SMS, and only when something was accepted: `queued`, or why they are
    /// not told (`limit`, `no_recipients`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sms: Option<Queueing>,
}

#[derive(Debug, Clone, Copy)]
pub struct StopWish<'a> {
    pub subscriptions: &'a [String],
    pub resources: &'a [String],
    pub reason: &'a str,
}

/// What is no ID can be of any length, and can hold anything.
fn shortened(text: &str) -> String {
    refused_text(text, 200)
}

fn count(subscriptions: &[String], resources: &[String]) -> ApiResult<()> {
    if subscriptions.len() > MAX_SUBSCRIPTIONS || resources.len() > MAX_RESOURCES {
        return Err(ApiError::invalid(format!(
            "Name at most {MAX_SUBSCRIPTIONS} subscriptions and {MAX_RESOURCES} resources per call."
        )));
    }
    Ok(())
}

/// What Azure shows right now of those that Hammer stopped before. What cannot be looked at in time is left out:
/// nobody knows whether it runs.
async fn seen_now(app: &AppState, found: &[Resource]) -> ApiResult<BTreeMap<String, Condition>> {
    let state = app.keeper.current().await?;
    let is_stopped = |resource: &&Resource| {
        let known = state.stopped.get(&resource.id);
        known.is_some_and(|known| known.phase == Phase::Stopped)
    };
    let stopped = found.iter().filter(is_stopped);
    let stopped: Vec<(String, Kind)> = stopped.map(|one| (one.id.clone(), one.kind)).collect();
    let mut seen = BTreeMap::new();
    let looks = stream::iter(stopped)
        .map(|(id, kind)| async move {
            let looked = match app.arm.look(&id, kind).await {
                Ok(condition) => Some(condition),
                // what is gone does not run
                Err(ArmError::Gone) => Some(Condition::Stopped),
                Err(_) => None,
            };
            (id, looked)
        })
        .buffer_unordered(LOOKS_AT_ONCE);
    let all = looks.for_each(|(id, looked)| {
        if let Some(condition) = looked {
            seen.insert(id, condition);
        }
        std::future::ready(())
    });
    if tokio::time::timeout(LOOKS_TAKE, all).await.is_err() {
        tracing::warn!("Azure did not say in time what runs again");
    }
    Ok(seen)
}

/// Orders to stop everything in the subscriptions and the resources. Each target is checked by itself; what is
/// refused does not hold the others up.
pub async fn stop(
    app: &AppState,
    caller: &Caller,
    wish: StopWish<'_>,
    deadline: Deadline,
) -> ApiResult<StopResult> {
    let limits = &app.config.limits;
    let reason = bans::reason(wish.reason)?;
    if wish.subscriptions.is_empty() && wish.resources.is_empty() {
        return Err(ApiError::invalid(
            "Name the subscriptions or the resources to stop.",
        ));
    }
    count(wish.subscriptions, wish.resources)?;
    let mut refused = Vec::new();
    let mut refuse = |target: &str, code: Refusal| {
        tracing::info!(
            action = "refuse_stop",
            asked = shortened(target),
            code = audit::name(&code),
            by = caller.name,
            by_id = caller.id,
            "audit"
        );
        refused.push(RefusedTarget {
            target: shortened(target),
            code,
            message: code.message(),
        });
    };
    // what is asked for, after the checks that need no look at Azure
    let mut subscriptions = BTreeSet::new();
    let mut resources = BTreeSet::new();
    for text in wish.subscriptions {
        let id = text.trim().to_lowercase();
        match limits.refusal(&id) {
            _ if !is_subscription_id(&id) => refuse(text, Refusal::Invalid),
            Some(code) => refuse(text, code),
            None => drop(subscriptions.insert(id)),
        }
    }
    for text in wish.resources {
        let id = text.trim().to_lowercase();
        match limits.refusal(subscription_of(&id)) {
            _ if !is_resource_id(&id) => refuse(text, Refusal::Invalid),
            Some(code) => refuse(text, code),
            None => drop(resources.insert(id)),
        }
    }
    let mut asked: BTreeSet<String> = subscriptions.clone();
    asked.extend(resources.iter().map(|id| subscription_of(id).to_owned()));
    let there = if asked.is_empty() {
        Found::default()
    } else {
        let asked: Vec<String> = asked.into_iter().collect();
        app.arm.list(&asked).await?
    };
    // "everything in the subscription" leaves these out, and the caller has to know
    let is_wanted = |one: &&Resource| subscriptions.contains(one.subscription_id());
    let skipped: Vec<&Resource> = there.skipped.iter().filter(is_wanted).collect();
    let skipped = skipped_ids(&skipped);
    let there = there.resources;
    let mut found: BTreeMap<String, Resource> = BTreeMap::new();
    for id in &subscriptions {
        let own: Vec<&Resource> = there
            .iter()
            .filter(|one| one.subscription_id() == id)
            .collect();
        if own.is_empty() {
            refuse(id, Refusal::NotFound);
        }
        found.extend(own.into_iter().map(|one| (one.id.clone(), one.clone())));
    }
    for id in &resources {
        match there.iter().find(|one| one.id == *id) {
            Some(one) => drop(found.insert(one.id.clone(), one.clone())),
            None => refuse(id, Refusal::NotFound),
        }
    }
    let found: Vec<Resource> = found.into_values().collect();
    let (ordered, told) = if found.is_empty() {
        (StopOrdered::default(), None)
    } else {
        let seen = seen_now(app, &found).await?;
        let insist = app.config.pace.patience.insist;
        let alerting = app.config.alerting.as_ref();
        let mut once = alerting::Once::default();
        // the time of the order is the time it is written down, and with it that the people on the list are told
        let mut order = |state: &mut State| {
            if let Some(done) = once.done(&state.alerts) {
                return done;
            }
            let now = OffsetDateTime::now_utc();
            let ordered = state.order_stop(found.clone(), &seen, insist, caller, &reason, now);
            let ids: Vec<&str> = ordered.accepted.iter().map(|one| one.id.as_str()).collect();
            let order = (NoticeKind::Stop, caller, reason.as_str());
            let told = alerting::tell_order(alerting, &mut state.alerts, order, &ids, now);
            once.note(told, &(ordered.clone(), told));
            (ordered, told)
        };
        app.keeper
            .change_by(Some(deadline), |state| Ok::<_, ApiError>(order(state)))
            .await?
    };
    if let Some(told) = &told {
        alerting::log(told);
    }
    let accepted = ordered.accepted.into_iter().map(|resource| {
        let Caller { id, name, kind } = caller;
        let again = ordered.again.contains(&resource.id);
        let by_kind = audit::name(kind);
        tracing::info!(
            action = "order_stop",
            resource = resource.id,
            again,
            by = name,
            by_id = id,
            by_kind,
            "audit"
        );
        AcceptedTarget {
            name: resource.name().to_owned(),
            kind: resource.kind,
            subscription: resource.subscription,
            id: resource.id,
            again,
        }
    });
    let accepted = accepted.collect();
    for resource in &ordered.unseen {
        tracing::info!(
            action = "note_stop_again",
            resource,
            by = caller.name,
            by_id = caller.id,
            by_kind = audit::name(&caller.kind),
            "audit"
        );
    }
    note_reason("stop", caller, &reason);
    Ok(StopResult {
        accepted,
        already: ordered.already,
        unseen: ordered.unseen,
        refused,
        skipped,
        sms: told.map(|told| told.sms),
    })
}

#[derive(Debug, Clone, Copy)]
pub struct StartWish<'a> {
    pub all: bool,
    pub subscriptions: &'a [String],
    pub resources: &'a [String],
    pub reason: &'a str,
}

#[derive(Debug, Serialize)]
pub struct StartResult {
    #[serde(flatten)]
    pub ordered: StartOrdered,
    /// Only at a Hammer that tells people by SMS, and only when the call changed something: `queued`, or why they
    /// are not told (`limit`, `no_recipients`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sms: Option<Queueing>,
}

/// Orders to start what Hammer stopped: all of it, what is in some subscriptions, or single resources.
pub async fn start(
    app: &AppState,
    caller: &Caller,
    wish: StartWish<'_>,
    deadline: Deadline,
) -> ApiResult<StartResult> {
    let reason = bans::reason(wish.reason)?;
    count(wish.subscriptions, wish.resources)?;
    let lower = |texts: &[String]| {
        texts
            .iter()
            .map(|text| text.trim().to_lowercase())
            .collect()
    };
    let which = match (wish.all, wish.subscriptions, wish.resources) {
        (true, [], []) => Which::All,
        (false, subscriptions @ [_, ..], []) => Which::Subscriptions(lower(subscriptions)),
        (false, [], resources @ [_, ..]) => Which::Resources(lower(resources)),
        _ => {
            return Err(ApiError::invalid(
                "Say what to start in one way: all, some subscriptions, or some resources.",
            ));
        }
    };
    let alerting = app.config.alerting.as_ref();
    let mut once = alerting::Once::default();
    // the time of the order is the time it is written down, as for a stop
    let mut order = |state: &mut State| {
        if let Some(done) = once.done(&state.alerts) {
            return done;
        }
        let now = OffsetDateTime::now_utc();
        let ordered = state.order_start(&which, caller, &reason, now);
        // a stop that is called off was told about, too
        let changed = ordered.accepted.iter().chain(&ordered.cancelled);
        let ids: Vec<&str> = changed.map(String::as_str).collect();
        let order = (NoticeKind::Start, caller, reason.as_str());
        let told = alerting::tell_order(alerting, &mut state.alerts, order, &ids, now);
        once.note(told, &(ordered.clone(), told));
        (ordered, told)
    };
    let (ordered, told) = app
        .keeper
        .change_by(Some(deadline), |state| Ok::<_, ApiError>(order(state)))
        .await?;
    if let Some(told) = &told {
        alerting::log(told);
    }
    let Caller { id, name, kind } = caller;
    let by_kind = audit::name(kind);
    for resource in &ordered.accepted {
        tracing::info!(
            action = "order_start",
            resource,
            by = name,
            by_id = id,
            by_kind,
            "audit"
        );
    }
    for resource in &ordered.cancelled {
        tracing::info!(
            action = "cancel_stop",
            resource,
            by = name,
            by_id = id,
            by_kind,
            "audit"
        );
    }
    note_reason("start", caller, &reason);
    Ok(StartResult {
        ordered,
        sms: told.map(|told| told.sms),
    })
}

#[derive(Debug, Serialize)]
pub struct OrderEntry {
    pub by: Who,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl From<&Order> for OrderEntry {
    fn from(order: &Order) -> Self {
        Self {
            by: Who::from(&order.by),
            reason: order.reason.clone(),
            at: order.at,
        }
    }
}

/// What Azure said at the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Azure {
    Running,
    Stopped,
    Changing,
    /// A job that starts nothing new, while something it started still runs.
    Draining,
    /// Nobody could look yet.
    Unknown,
}

#[derive(Debug, Serialize)]
pub struct StoppedEntry {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub subscription_id: String,
    pub subscription: String,
    pub stop: OrderEntry,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub stopped_at: Option<OffsetDateTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<OrderEntry>,
    /// Who asked to stop it again while nobody could see whether it still stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_again: Option<OrderEntry>,
    #[serde(flatten)]
    pub now: Option<StoppedNow>,
    #[serde(flatten)]
    pub end: Option<StoppedEnd>,
}

/// Only for what is in the file still.
#[derive(Debug, Serialize)]
pub struct StoppedNow {
    pub phase: Phase,
    pub azure: Azure,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub seen_at: Option<OffsetDateTime>,
    /// Hammer stopped it, and somebody else started it again.
    pub runs_again: bool,
    /// A cluster rests after a stop; before this time it is not started.
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub starts_not_before: Option<OffsetDateTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Only for what is past.
#[derive(Debug, Serialize)]
pub struct StoppedEnd {
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    pub outcome: Outcome,
}

#[derive(Debug, Serialize)]
pub struct StoppedList {
    #[serde(flatten)]
    pub stopped: Paged<StoppedEntry>,
    /// Why Hammer cannot look at Azure or at its memory at the moment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn stopped_entry(
    id: &str,
    stopped: &Stopped,
    now: Option<StoppedNow>,
    end: Option<StoppedEnd>,
) -> StoppedEntry {
    StoppedEntry {
        id: id.to_owned(),
        name: name_of(id).to_owned(),
        kind: stopped.kind,
        subscription_id: subscription_of(id).to_owned(),
        subscription: stopped.subscription.clone(),
        stop: OrderEntry::from(&stopped.stop),
        stopped_at: stopped.stopped_at,
        start: stopped.start.as_ref().map(OrderEntry::from),
        stop_again: stopped.stop_again.as_ref().map(OrderEntry::from),
        now,
        end,
    }
}

/// What Hammer stopped, with what Azure says about it now; or what is past, the last first.
pub async fn list_stopped(app: &AppState, ended: bool, paging: Paging) -> ApiResult<StoppedList> {
    let state = app.keeper.refresh().await?;
    let error = app.worker.view(|view| view.error.clone());
    if ended {
        let found: Vec<&PastStop> = state.past_stops.iter().rev().collect();
        let entry = |past: &&PastStop| {
            let end = StoppedEnd {
                ended_at: past.ended_at,
                outcome: past.outcome,
            };
            stopped_entry(&past.id, &past.stopped, None, Some(end))
        };
        let stopped = paging.cut(&found, entry);
        return Ok(StoppedList { stopped, error });
    }
    let now = OffsetDateTime::now_utc();
    let rest = app.config.pace.patience.rest;
    let seen = app.worker.view(|view| view.resources.clone());
    let found: Vec<(&String, &Stopped)> = state.stopped.iter().collect();
    let entry = |(id, stopped): &(&String, &Stopped)| {
        let seen = seen.get(*id);
        let azure = match seen.and_then(|seen| seen.condition) {
            Some(Condition::Running) => Azure::Running,
            Some(Condition::Stopped) => Azure::Stopped,
            Some(Condition::Changing) => Azure::Changing,
            Some(Condition::Draining) => Azure::Draining,
            None => Azure::Unknown,
        };
        let is_starting = stopped.phase == Phase::Starting;
        let current = StoppedNow {
            phase: stopped.phase,
            azure,
            seen_at: seen.map(|seen| seen.at),
            runs_again: stopped.phase == Phase::Stopped && azure == Azure::Running,
            starts_not_before: stopped.rests_until(rest, now).filter(|_| is_starting),
            error: seen.and_then(|seen| seen.error.clone()),
        };
        stopped_entry(id, stopped, Some(current), None)
    };
    let stopped = paging.cut(&found, entry);
    Ok(StoppedList { stopped, error })
}
