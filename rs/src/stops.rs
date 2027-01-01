//! What Hammer stopped, who asked for it, and what has to happen next.
//!
//! Everything here is a plain function of the state and the time. A call only writes down what is wanted; `worker`
//! looks at Azure and carries it out, one step per look, so a restart in between loses nothing.
//!
//! An entry goes through these phases:
//!
//! - `pending`: somebody asked to stop it, nobody has looked yet. Does it not run, the entry ends: Hammer starts
//!   only what it stopped itself. A job somebody suspended before is of this kind: Hammer only ends what it still
//!   runs.
//! - `stopping`: it ran, that is written down, and the order to stop is given until Azure says that it stands, but
//!   not for longer than `Patience::insist`. Did Hammer tell Azure to start it before (`told_to_start`), Azure may
//!   say that it stands while it is about to run: then that counts only `Patience::settle` after the call.
//! - `stopped`: it stood once. From here on Hammer leaves it alone, also when somebody else starts it: only a new
//!   call stops it again. Could that call not see whether it runs, the entry keeps who stopped it first and notes
//!   the call beside it (`stop_again`), until a look tells.
//! - `starting`: somebody asked to start it again. It ends as soon as it runs.
//!
//! A look decides only about the calls it was made for: an entry whose orders are not the ones the worker knew when
//! it began to look waits for the next look. No clock is asked for that, so the instances need not agree on the
//! time.

use std::{collections::BTreeMap, time::Duration};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::state::{Caller, State, keep};

/// What can be stopped. The order is the one of a start: jobs come last, they need the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ContainerApp,
    FunctionApp,
    WebApp,
    Cluster,
    Job,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Pending,
    Stopping,
    Stopped,
    Starting,
}

/// What Azure says about a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Running,
    Stopped,
    Changing,
    /// A job that starts nothing new, while something it started still runs.
    Draining,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub by: Caller,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The calls an entry stands for at one moment. A new call changes them, so they tell whether an entry is still
/// about what it was about before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orders {
    stop: Order,
    start: Option<Order>,
    stop_again: Option<Order>,
}

/// Something that can be stopped, as Azure lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resource {
    /// In lower case: Azure does not always write it the same way.
    pub id: String,
    pub kind: Kind,
    /// What people call the subscription.
    pub subscription: String,
}

impl Resource {
    pub fn name(&self) -> &str {
        name_of(&self.id)
    }

    pub fn subscription_id(&self) -> &str {
        subscription_of(&self.id)
    }
}

/// The last part of an ID.
pub fn name_of(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or_default()
}

/// The second part of an ID is the one of the subscription.
pub fn subscription_of(id: &str) -> &str {
    id.split('/').nth(2).unwrap_or_default()
}

/// What can never be stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The subscription Hammer itself runs in.
    pub own_subscription: String,
    pub excluded_subscriptions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// No ID of a subscription or of a resource.
    Invalid,
    OwnSubscription,
    ExcludedSubscription,
    /// It does not exist, Hammer may not see it, or it is of no kind that can be stopped.
    NotFound,
}

impl Refusal {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Invalid => {
                "This is no ID of a subscription or of a resource in a resource group."
            }
            Self::OwnSubscription => {
                "Hammer runs in this subscription and never stops anything in it."
            }
            Self::ExcludedSubscription => {
                "The operator excluded this subscription: nothing in it is stopped."
            }
            Self::NotFound => {
                "Nothing that can be stopped was found: it does not exist, Hammer has no access, or it is of no \
                 kind Hammer stops."
            }
        }
    }
}

impl Limits {
    /// Why nothing in this subscription is stopped, if so.
    pub fn refusal(&self, subscription_id: &str) -> Option<Refusal> {
        if subscription_id == self.own_subscription {
            return Some(Refusal::OwnSubscription);
        }
        let is_excluded = self
            .excluded_subscriptions
            .iter()
            .any(|one| one == subscription_id);
        is_excluded.then_some(Refusal::ExcludedSubscription)
    }
}

/// Whether the people on the list were told something by SMS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Telling {
    #[default]
    No,
    /// It was written down and nothing was sent, because of the limit of the hour or because nobody was on the list.
    /// They are told as soon as an SMS can be sent, if it still holds then.
    Owed,
    Yes,
}

/// What the people on the list were told by SMS about an entry. It holds for the calls the entry stands for: with a
/// new call it begins anew. So they are told once, whatever restarts and however many instances look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// That it does not stop or start.
    #[serde(default)]
    pub stuck: Telling,
    /// That somebody else started it again.
    #[serde(default)]
    pub runs_again: Telling,
}

impl Said {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the signature serde asks for"
    )]
    fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

/// Something Hammer stopped, or is about to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    pub kind: Kind,
    pub subscription: String,
    /// Who asked to stop it.
    pub stop: Order,
    pub phase: Phase,
    /// Since when it is known to stand.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub stopped_at: Option<OffsetDateTime>,
    /// Who asked to start it again.
    #[serde(default)]
    pub start: Option<Order>,
    /// Who asked to stop it again when nobody could see whether it still stands. It becomes the order as soon as
    /// the resource is seen running.
    #[serde(default)]
    pub stop_again: Option<Order>,
    /// Hammer told Azure to start it, and nobody saw it run or stand for good since. For a while Azure may still
    /// say that it stands, although it is about to run.
    #[serde(default)]
    pub told_to_start: bool,
    #[serde(default, skip_serializing_if = "Said::is_nothing")]
    pub said: Said,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It runs again.
    Started,
    /// It did not run when Hammer looked, so nothing was stopped.
    NotRunning,
    /// Somebody asked to start it before Hammer had looked.
    Cancelled,
    /// It does not exist any more.
    Gone,
    /// The operator excluded its subscription before Hammer had stopped it. If an order was given already, it may
    /// stand all the same; Hammer does not start it.
    Excluded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastStop {
    pub id: String,
    #[serde(flatten)]
    pub stopped: Stopped,
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    pub outcome: Outcome,
}

/// What became of an order to stop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StopOrdered {
    pub accepted: Vec<Resource>,
    /// Those of the accepted ones that Hammer had stopped before and that did not stay so: somebody started them
    /// again, or they never stopped.
    pub again: Vec<String>,
    /// Hammer stopped these and they stand, or it is about to: the first order stays.
    pub already: Vec<String>,
    /// Hammer stopped these, and nobody could see whether they still stand: the call is noted beside the first
    /// order.
    pub unseen: Vec<String>,
}

/// Which of the stopped resources are meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    All,
    /// By the IDs of the subscriptions.
    Subscriptions(Vec<String>),
    /// By the IDs of the resources.
    Resources(Vec<String>),
}

/// What became of an order to start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StartOrdered {
    pub accepted: Vec<String>,
    /// These are starting already.
    pub already: Vec<String>,
    /// Nobody had looked at these yet, so they were never stopped.
    pub cancelled: Vec<String>,
    /// Hammer did not stop these, so it does not start them.
    pub not_stopped: Vec<String>,
}

/// Why a call to stop something again came to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unmet {
    /// It stands, as the call wanted.
    Stands,
    /// Nobody saw it in time, so nobody knows whether it ran.
    Unseen,
    /// The operator excluded its subscription meanwhile.
    Excluded,
}

/// What the worker does with an entry after a look at Azure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// It ran, and that is written down now. Then it is stopped.
    Remember,
    /// Give the order to stop again: it still runs.
    Stop,
    /// A job that somebody else suspended: end what it still runs, and write nothing down.
    Drain,
    /// It stands, and that is written down now.
    MarkStopped,
    /// It runs, and a call asked to stop it again: that call is the order now. Then it is stopped.
    StopAgain,
    /// The call that asked to stop it again is not carried out.
    Forget(Unmet),
    Start,
    End(Outcome),
}

/// What became of one entry after a look. The worker writes the log and gives the orders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub kind: Kind,
    pub next: Next,
    /// The calls the entry stands for after this step. What Azure was told for other ones belongs to an earlier
    /// matter.
    pub orders: Orders,
}

/// How long things take.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// So long a cluster stays stopped at least. Microsoft asks for 15 to 30 minutes.
    pub rest: Duration,
    /// So long a job waits for the others of its subscription to run.
    pub others: Duration,
    /// So long an order to stop may still take effect after Azure accepted it.
    pub settle: Duration,
    /// So long after a call the order to stop is given again to what still runs. After that only a new call does.
    pub insist: Duration,
}

impl Stopped {
    fn asked_to_start_at(&self, now: OffsetDateTime) -> OffsetDateTime {
        self.start.as_ref().map_or(now, |start| start.at)
    }

    pub fn orders(&self) -> Orders {
        Orders {
            stop: self.stop.clone(),
            start: self.start.clone(),
            stop_again: self.stop_again.clone(),
        }
    }

    /// Whether Hammer has stopped giving the order to stop: the call is too long ago.
    pub fn is_given_up(&self, insist: Duration, now: OffsetDateTime) -> bool {
        matches!(self.phase, Phase::Pending | Phase::Stopping) && self.stop.at + insist <= now
    }

    /// `condition` is nothing when the resource does not exist any more.
    pub fn next(
        &self,
        condition: Option<Condition>,
        patience: Patience,
        now: OffsetDateTime,
    ) -> Next {
        let Some(condition) = condition else {
            return Next::End(Outcome::Gone);
        };
        // a job that only drains is not stopped yet, but it can be started like one that stands
        let (runs, stands) = match condition {
            Condition::Changing => return Next::Nothing,
            Condition::Running => (true, false),
            Condition::Draining => (true, true),
            Condition::Stopped => (false, true),
        };
        let is_given_up = self.is_given_up(patience.insist, now);
        match self.phase {
            Phase::Stopped if self.stop_again.is_none() => Next::Nothing,
            Phase::Stopped if runs => Next::StopAgain,
            Phase::Stopped => Next::Forget(Unmet::Stands),
            // Somebody else suspended this job before anybody looked: it did not run, so it is not Hammer's to
            // start. What it started before still runs, and that is ended.
            Phase::Pending if stands && runs && is_given_up => Next::Nothing,
            Phase::Pending if stands && runs => Next::Drain,
            Phase::Pending if runs => Next::Remember,
            Phase::Pending => Next::End(Outcome::NotRunning),
            // Hammer's own order to start may still take effect: what stands now may run in a moment
            Phase::Stopping
                if !runs && self.told_to_start && self.stop.at + patience.settle > now =>
            {
                Next::Nothing
            }
            Phase::Stopping if !runs => Next::MarkStopped,
            Phase::Stopping if is_given_up => Next::Nothing,
            Phase::Stopping => Next::Stop,
            Phase::Starting if stands && self.stopped_at.is_none() => Next::MarkStopped,
            Phase::Starting if stands => Next::Start,
            // nobody saw it stand: an order to stop may still take effect, and then it has to be started
            Phase::Starting
                if self.stopped_at.is_none()
                    && self.asked_to_start_at(now) + patience.settle > now =>
            {
                Next::Nothing
            }
            Phase::Starting => Next::End(Outcome::Started),
        }
    }

    /// A cluster has to rest before it is started again, or it may break. Returns until when.
    pub fn rests_until(&self, rest: Duration, now: OffsetDateTime) -> Option<OffsetDateTime> {
        let until = self.stopped_at.unwrap_or(now) + rest;
        (self.kind == Kind::Cluster && until > now).then_some(until)
    }
}

impl State {
    /// Writes down what is to be stopped. Whether it runs is found out later. `seen` has what a look at Azure just
    /// showed of what Hammer stopped before; what could not be looked at is not in it.
    pub fn order_stop(
        &mut self,
        found: Vec<Resource>,
        seen: &BTreeMap<String, Condition>,
        insist: Duration,
        caller: &Caller,
        reason: &str,
        now: OffsetDateTime,
    ) -> StopOrdered {
        let mut ordered = StopOrdered::default();
        let stop = Order {
            by: caller.clone(),
            reason: reason.to_owned(),
            at: now,
        };
        for resource in found {
            match self.stopped.get_mut(&resource.id) {
                Some(known) => {
                    // By itself Hammer leaves alone what somebody started again, and it gives up on what does not
                    // stop. A call is a new order for both, and for what is about to run again: it is known that
                    // these ran.
                    let is_new = match (known.phase, seen.get(&resource.id)) {
                        (Phase::Starting, _) => true,
                        (Phase::Stopped, Some(Condition::Running | Condition::Draining)) => true,
                        (Phase::Stopped, Some(Condition::Stopped)) => false,
                        // Nobody can tell whether it runs. Who stopped it first, why and when stays true, so
                        // the call is noted beside it until a look tells.
                        (Phase::Stopped, Some(Condition::Changing) | None) => {
                            known.stop_again = Some(stop.clone());
                            ordered.unseen.push(resource.id);
                            continue;
                        }
                        (Phase::Pending | Phase::Stopping, _) => known.is_given_up(insist, now),
                    };
                    if !is_new {
                        ordered.already.push(resource.id);
                        continue;
                    }
                    if matches!(known.phase, Phase::Stopped | Phase::Stopping) {
                        ordered.again.push(resource.id.clone());
                    }
                    // what nobody saw run stays so
                    if known.phase != Phase::Pending {
                        known.phase = Phase::Stopping;
                    }
                    // `stopped_at` stays: it changes only when an order goes to Azure
                    known.stop = stop.clone();
                    known.start = None;
                    known.stop_again = None;
                    known.said = Said::default();
                }
                None => {
                    let entry = Stopped {
                        kind: resource.kind,
                        subscription: resource.subscription.clone(),
                        stop: stop.clone(),
                        phase: Phase::Pending,
                        stopped_at: None,
                        start: None,
                        stop_again: None,
                        told_to_start: false,
                        said: Said::default(),
                    };
                    self.stopped.insert(resource.id.clone(), entry);
                }
            }
            ordered.accepted.push(resource);
        }
        ordered
    }

    /// Writes down what is to run again: only what Hammer stopped itself.
    pub fn order_start(
        &mut self,
        which: &Which,
        caller: &Caller,
        reason: &str,
        now: OffsetDateTime,
    ) -> StartOrdered {
        let mut ordered = StartOrdered::default();
        let ids: Vec<String> = match which {
            Which::All => self.stopped.keys().cloned().collect(),
            Which::Subscriptions(subscriptions) => {
                let own = |id: &&String| subscriptions.iter().any(|one| one == subscription_of(id));
                self.stopped.keys().filter(own).cloned().collect()
            }
            Which::Resources(ids) => ids.clone(),
        };
        for id in ids {
            let Some(known) = self.stopped.get_mut(&id) else {
                ordered.not_stopped.push(id);
                continue;
            };
            match known.phase {
                Phase::Pending => {
                    self.end(&id, Outcome::Cancelled, now);
                    ordered.cancelled.push(id);
                }
                Phase::Starting => ordered.already.push(id),
                Phase::Stopping | Phase::Stopped => {
                    known.phase = Phase::Starting;
                    known.stop_again = None;
                    known.said = Said::default();
                    known.start = Some(Order {
                        by: caller.clone(),
                        reason: reason.to_owned(),
                        at: now,
                    });
                    ordered.accepted.push(id);
                }
            }
        }
        ordered
    }

    /// Carries every entry one step further after a look at Azure. `looks` has what Azure said about each, and
    /// nothing for what does not exist any more; what could not be looked at is not in it and stays as it is.
    /// `began` is the state the worker knew when it began to look. An entry whose orders are other ones now was
    /// called about since, maybe after it was looked at: it waits for the next look.
    ///
    /// The call checked the limits already, but the configuration may have changed since. So nothing is written
    /// down as to be stopped, and no order to stop is given again, in a subscription that is excluded now: the entry
    /// ends, and no later change of the configuration brings the old order back.
    pub fn follow(
        &mut self,
        began: &Self,
        looks: &BTreeMap<String, Option<Condition>>,
        limits: &Limits,
        patience: Patience,
        now: OffsetDateTime,
    ) -> Vec<Step> {
        let is_running = |id: &str| looks.get(id) == Some(&Some(Condition::Running));
        let mut steps = self.forget_what_nobody_saw(patience.insist, now);
        for (id, condition) in looks {
            // an entry that just learned that it stands may be started in the same round
            for _ in 0..2 {
                let Some(entry) = self.stopped.get(id) else {
                    break;
                };
                let orders = entry.orders();
                let known = began.stopped.get(id).map(Stopped::orders);
                if known.as_ref() != Some(&orders) {
                    break;
                }
                let (kind, next) = (entry.kind, entry.next(*condition, patience, now));
                let is_excluded = || limits.refusal(subscription_of(id)).is_some();
                let next = match next {
                    Next::Remember | Next::Stop | Next::Drain if is_excluded() => {
                        Next::End(Outcome::Excluded)
                    }
                    // what Hammer stopped before stays its to start
                    Next::StopAgain if is_excluded() => Next::Forget(Unmet::Excluded),
                    next => next,
                };
                match next {
                    Next::Nothing => break,
                    Next::Start if self.has_to_wait(id, patience, is_running, now) => break,
                    Next::Drain => {}
                    Next::Start => self.set(id, |entry| entry.told_to_start = true),
                    // an order goes to Azure: from now on nobody knows since when it stands
                    Next::Stop => self.set(id, |entry| {
                        entry.stopped_at = None;
                        entry.told_to_start = false;
                    }),
                    Next::Remember => self.set(id, |entry| entry.phase = Phase::Stopping),
                    Next::StopAgain => self.set(id, |entry| {
                        if let Some(wish) = entry.stop_again.take() {
                            entry.stop = wish;
                        }
                        entry.phase = Phase::Stopping;
                        entry.stopped_at = None;
                        entry.said = Said::default();
                    }),
                    Next::Forget(_) => self.set(id, |entry| entry.stop_again = None),
                    Next::MarkStopped => self.set(id, |entry| {
                        // it may stand since before: without an order to Azure a cluster rests no longer
                        entry.stopped_at.get_or_insert(now);
                        if entry.phase == Phase::Stopping {
                            entry.phase = Phase::Stopped;
                            entry.told_to_start = false;
                        }
                    }),
                    Next::End(outcome) => self.end(id, outcome, now),
                }
                let orders = self.stopped.get(id).map_or(orders, Stopped::orders);
                steps.push(Step {
                    id: id.clone(),
                    kind,
                    next,
                    orders,
                });
                if next != Next::MarkStopped {
                    break;
                }
            }
        }
        steps
    }

    /// A call to stop again counts for as long as an order to stop is insisted on. After that nobody knows
    /// whether the resource ran when the call came, and nothing is stopped on the strength of it.
    fn forget_what_nobody_saw(&mut self, insist: Duration, now: OffsetDateTime) -> Vec<Step> {
        let mut steps = Vec::new();
        for (id, entry) in &mut self.stopped {
            let is_late = |wish: &Order| wish.at + insist <= now;
            if entry.stop_again.take_if(|wish| is_late(wish)).is_some() {
                steps.push(Step {
                    id: id.clone(),
                    kind: entry.kind,
                    next: Next::Forget(Unmet::Unseen),
                    orders: entry.orders(),
                });
            }
        }
        steps
    }

    fn set(&mut self, id: &str, change: impl FnOnce(&mut Stopped)) {
        if let Some(entry) = self.stopped.get_mut(id) {
            change(entry);
        }
    }

    fn end(&mut self, id: &str, outcome: Outcome, now: OffsetDateTime) {
        if let Some(stopped) = self.stopped.remove(id) {
            let past = PastStop {
                id: id.to_owned(),
                stopped,
                ended_at: now,
                outcome,
            };
            keep(&mut self.past_stops, past);
        }
    }

    /// Whether it is too early to start this one. `is_running` tells what the last look at another entry showed.
    pub fn has_to_wait(
        &self,
        id: &str,
        patience: Patience,
        is_running: impl Fn(&str) -> bool,
        now: OffsetDateTime,
    ) -> bool {
        let Some(entry) = self.stopped.get(id) else {
            return false;
        };
        if entry.rests_until(patience.rest, now).is_some() {
            return true;
        }
        // a job needs the others, but one that does not start holds it up only for so long
        entry.kind == Kind::Job
            && entry.asked_to_start_at(now) + patience.others > now
            && self.stopped.iter().any(|(other_id, other)| {
                other.kind != Kind::Job
                    && other.phase == Phase::Starting
                    && subscription_of(other_id) == subscription_of(id)
                    && !is_running(other_id)
            })
    }

    /// Whether something is under way that the worker has to follow closely.
    pub fn is_moving(&self) -> bool {
        self.stopped
            .values()
            .any(|entry| entry.phase != Phase::Stopped || entry.stop_again.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{application, person};

    const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const MINUTE: Duration = Duration::from_secs(60);
    const PATIENCE: Patience = Patience {
        rest: Duration::from_secs(30 * 60),
        others: Duration::from_secs(20 * 60),
        settle: Duration::from_secs(2 * 60),
        insist: Duration::from_secs(30 * 60),
    };

    fn limits() -> Limits {
        Limits {
            own_subscription: "own".into(),
            excluded_subscriptions: vec!["platform".into()],
        }
    }

    fn resource(name: &str, kind: Kind) -> Resource {
        Resource {
            id: format!("/subscriptions/s1/resourcegroups/rg/providers/p/t/{name}"),
            kind,
            subscription: "shop".into(),
        }
    }

    fn id(name: &str) -> String {
        resource(name, Kind::ContainerApp).id
    }

    fn stop(state: &mut State, names: &[(&str, Kind)]) -> StopOrdered {
        let found = names
            .iter()
            .map(|(name, kind)| resource(name, *kind))
            .collect();
        let nothing = BTreeMap::new();
        state.order_stop(
            found,
            &nothing,
            PATIENCE.insist,
            &application(),
            "attack",
            NOW,
        )
    }

    /// An order of a person, after a look that showed `seen`.
    fn order(
        state: &mut State,
        found: Vec<Resource>,
        seen: &[(&str, Condition)],
        now: OffsetDateTime,
    ) -> StopOrdered {
        let seen = seen.iter().map(|(name, seen)| (id(name), *seen)).collect();
        state.order_stop(found, &seen, PATIENCE.insist, &person(), "again", now)
    }

    /// A person asks to stop `app` again.
    fn order_app(state: &mut State, seen: Option<Condition>, now: OffsetDateTime) -> StopOrdered {
        let found = vec![resource("app", Kind::ContainerApp)];
        let seen: Vec<_> = seen.map(|seen| ("app", seen)).into_iter().collect();
        order(state, found, &seen, now)
    }

    /// Looks at some entries as the worker does and returns what became of them.
    fn follow_at(
        state: &mut State,
        looks: &[(&str, Option<Condition>)],
        now: OffsetDateTime,
    ) -> Vec<Next> {
        let began = state.clone();
        follow_from(state, &began, looks, now)
    }

    /// The same for a round that began when the state was `began`.
    fn follow_from(
        state: &mut State,
        began: &State,
        looks: &[(&str, Option<Condition>)],
        now: OffsetDateTime,
    ) -> Vec<Next> {
        let looks = looks
            .iter()
            .map(|(name, condition)| (id(name), *condition))
            .collect();
        let steps = state.follow(began, &looks, &limits(), PATIENCE, now);
        steps.into_iter().map(|step| step.next).collect()
    }

    fn follow(state: &mut State, name: &str, condition: Condition) -> Vec<Next> {
        follow_at(state, &[(name, Some(condition))], NOW)
    }

    /// Brings entries to where Hammer stopped them.
    fn stopped(names: &[(&str, Kind)]) -> State {
        let mut state = State::default();
        stop(&mut state, names);
        for (name, _) in names {
            follow(&mut state, name, Condition::Running);
            follow(&mut state, name, Condition::Stopped);
        }
        state
    }

    #[test]
    fn the_own_subscription_and_the_excluded_ones_are_never_stopped() {
        let limits = limits();
        assert_eq!(limits.refusal("own"), Some(Refusal::OwnSubscription));
        assert_eq!(
            limits.refusal("platform"),
            Some(Refusal::ExcludedSubscription)
        );
        assert_eq!(limits.refusal("shop"), None);
    }

    #[test]
    fn what_was_excluded_after_the_call_is_not_stopped_and_not_kept() {
        let mut state = State::default();
        stop(
            &mut state,
            &[("new", Kind::ContainerApp), ("begun", Kind::WebApp)],
        );
        follow(&mut state, "begun", Condition::Running);
        let stands = stopped(&[("stands", Kind::Cluster)]);
        state.stopped.extend(stands.stopped);
        // the operator excludes the subscription of all three
        let excluded = Limits {
            own_subscription: "own".into(),
            excluded_subscriptions: vec!["s1".into()],
        };
        let looks = ["new", "begun", "stands"]
            .map(|name| (id(name), Some(Condition::Running)))
            .into();
        let steps = state.follow(&state.clone(), &looks, &excluded, PATIENCE, NOW);
        let next: Vec<Next> = steps.into_iter().map(|step| step.next).collect();
        // nothing is written down as to be stopped, and no order is given again
        assert_eq!(next, [Next::End(Outcome::Excluded); 2]);
        assert_eq!(state.past_stops.len(), 2);
        // what Hammer stopped before stays its to start
        assert_eq!(state.stopped.keys().collect::<Vec<_>>(), [&id("stands")]);
        state.order_start(&Which::All, &person(), "over", NOW);
        let looks = [(id("stands"), Some(Condition::Stopped))].into();
        let rested = NOW + PATIENCE.rest;
        let steps = state.follow(&state.clone(), &looks, &excluded, PATIENCE, rested);
        assert_eq!(steps[0].next, Next::Start);
        // the old orders do not come back with the old configuration
        assert_eq!(follow(&mut state, "new", Condition::Running), []);
    }

    #[test]
    fn it_is_written_down_that_it_ran_before_it_is_stopped() {
        let mut state = State::default();
        let ordered = stop(&mut state, &[("app", Kind::ContainerApp)]);
        assert_eq!(ordered.accepted.len(), 1);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Pending);
        assert_eq!(follow(&mut state, "app", Condition::Changing), []);
        assert_eq!(
            follow(&mut state, "app", Condition::Running),
            [Next::Remember]
        );
        assert_eq!(state.stopped[&id("app")].phase, Phase::Stopping);
        // the order is given until Azure says that it stands
        assert_eq!(follow(&mut state, "app", Condition::Running), [Next::Stop]);
        assert_eq!(follow(&mut state, "app", Condition::Changing), []);
        assert_eq!(
            follow(&mut state, "app", Condition::Stopped),
            [Next::MarkStopped]
        );
        let entry = &state.stopped[&id("app")];
        assert_eq!((entry.phase, entry.stopped_at), (Phase::Stopped, Some(NOW)));
        assert!(!state.is_moving());
    }

    #[test]
    fn what_did_not_run_is_not_started_later() {
        let mut state = State::default();
        stop(&mut state, &[("old", Kind::ContainerApp)]);
        let next = follow(&mut state, "old", Condition::Stopped);
        assert_eq!(next, [Next::End(Outcome::NotRunning)]);
        assert!(state.stopped.is_empty());
        assert_eq!(state.past_stops[0].outcome, Outcome::NotRunning);
        let started = state.order_start(&Which::All, &person(), "over", NOW);
        assert_eq!(started, StartOrdered::default());
    }

    #[test]
    fn what_stands_is_left_alone_when_somebody_else_starts_it() {
        let mut state = stopped(&[("app", Kind::ContainerApp)]);
        let before = state.clone();
        for condition in [Condition::Running, Condition::Changing, Condition::Stopped] {
            assert_eq!(follow(&mut state, "app", condition), []);
        }
        assert_eq!(state, before);
    }

    #[test]
    fn a_second_order_changes_nothing() {
        let mut state = State::default();
        stop(&mut state, &[("app", Kind::ContainerApp)]);
        let first = state.stopped[&id("app")].clone();
        let found = vec![
            resource("app", Kind::ContainerApp),
            resource("new", Kind::Job),
        ];
        let again = order(&mut state, found, &[], NOW + MINUTE);
        assert_eq!(again.already, [id("app")]);
        assert_eq!(again.accepted.len(), 1);
        assert_eq!(again.again, [] as [String; 0]);
        assert_eq!(state.stopped[&id("app")], first);
        // nor for what stands
        let mut state = stopped(&[("app", Kind::ContainerApp)]);
        let first = state.stopped[&id("app")].clone();
        let again = order_app(&mut state, Some(Condition::Stopped), NOW + MINUTE);
        assert_eq!(again.already, [id("app")]);
        assert_eq!(state.stopped[&id("app")], first);
    }

    #[test]
    fn a_call_stops_again_what_somebody_else_started() {
        let mut state = stopped(&[("app", Kind::ContainerApp), ("web", Kind::WebApp)]);
        let found = vec![
            resource("app", Kind::ContainerApp),
            resource("web", Kind::WebApp),
        ];
        let later = NOW + MINUTE;
        let seen = [("app", Condition::Running), ("web", Condition::Stopped)];
        let ordered = order(&mut state, found, &seen, later);
        assert_eq!(ordered.again, [id("app")]);
        assert_eq!(ordered.accepted.len(), 1);
        assert_eq!(ordered.already, [id("web")]);
        assert_eq!(ordered.unseen, [] as [String; 0]);
        let entry = &state.stopped[&id("app")];
        assert_eq!(entry.phase, Phase::Stopping);
        assert_eq!((entry.stop.by.clone(), entry.stop.at), (person(), later));
        let looks = [("app", Some(Condition::Running))];
        assert_eq!(follow_at(&mut state, &looks, later), [Next::Stop]);
    }

    #[test]
    fn a_look_from_before_a_call_decides_nothing_whatever_the_clocks_say() {
        let stood = stopped(&[("app", Kind::ContainerApp)]);
        let stands = [("app", Some(Condition::Stopped))];
        let runs = [("app", Some(Condition::Running))];
        let skew = 10 * MINUTE;
        // The clock of the instance that takes the call is behind the worker's, right, or ahead of it. The round
        // began before the call each time; its look shows how it stood before somebody started it.
        for called_at in [NOW - skew, NOW, NOW + skew] {
            let mut state = stood.clone();
            order_app(&mut state, Some(Condition::Running), called_at);
            assert_eq!(follow_from(&mut state, &stood, &stands, NOW), []);
            assert_eq!(state.stopped[&id("app")].phase, Phase::Stopping);
            // the next round knows the call, and its look counts
            assert_eq!(follow_at(&mut state, &runs, NOW), [Next::Stop]);
        }

        // the same for a stop of what is about to start
        let mut starting = stood.clone();
        starting.order_start(&Which::All, &person(), "over", NOW);
        let mut state = starting.clone();
        order_app(&mut state, None, NOW - skew);
        assert_eq!(follow_from(&mut state, &starting, &stands, NOW), []);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Stopping);
        // and for a start: this look saw it before the order
        assert_eq!(follow_from(&mut starting, &stood, &runs, NOW), []);
        assert_eq!(follow_at(&mut starting, &stands, NOW), [Next::Start]);
        // what was not there when the round began was not looked at for this call
        let mut new = State::default();
        stop(&mut new, &[("app", Kind::ContainerApp)]);
        assert_eq!(follow_from(&mut new, &State::default(), &runs, NOW), []);
    }

    #[test]
    fn a_call_that_cannot_see_keeps_the_first_order_and_is_noted() {
        let stood = stopped(&[("app", Kind::ContainerApp)]);
        let later = NOW + MINUTE;
        let noted = |seen| {
            let mut state = stood.clone();
            let ordered = order_app(&mut state, seen, later);
            assert_eq!(ordered.unseen, [id("app")]);
            assert_eq!(ordered.accepted.len() + ordered.already.len(), 0);
            state
        };
        // nobody could look, or Azure is at it
        assert_eq!(noted(None), noted(Some(Condition::Changing)));
        let mut state = noted(None);
        let entry = &state.stopped[&id("app")];
        let first = &stood.stopped[&id("app")];
        assert_eq!((&entry.stop, entry.phase), (&first.stop, Phase::Stopped));
        assert_eq!(entry.stopped_at, Some(NOW));
        let wish = entry.stop_again.as_ref().expect("the call is noted");
        assert_eq!((wish.by.clone(), wish.at), (person(), later));
        // the worker goes on looking
        assert!(state.is_moving());
        let looks = |condition| [("app", Some(condition))];
        assert_eq!(
            follow_at(&mut state, &looks(Condition::Changing), later),
            []
        );
        // a look from before the call does not count
        let before = follow_from(&mut state, &stood, &looks(Condition::Running), later);
        assert_eq!(before, []);

        // it runs: now the call is the order, and Azure gets it
        let mut runs = state.clone();
        let next = follow_at(&mut runs, &looks(Condition::Running), later);
        assert_eq!(next, [Next::StopAgain]);
        let entry = &runs.stopped[&id("app")];
        assert_eq!((entry.phase, entry.stopped_at), (Phase::Stopping, None));
        assert_eq!((entry.stop.by.clone(), entry.stop.at), (person(), later));
        assert_eq!(entry.stop_again, None);
        let next = follow_at(&mut runs, &looks(Condition::Running), later);
        assert_eq!(next, [Next::Stop]);

        // it stands, as the call wanted: everything is as it was
        let mut stands = state.clone();
        let next = follow_at(&mut stands, &looks(Condition::Stopped), later);
        assert_eq!(next, [Next::Forget(Unmet::Stands)]);
        assert_eq!(stands, stood);

        // nobody sees it in time: nothing is stopped on the strength of an old call
        let mut unseen = state.clone();
        let late = later + PATIENCE.insist;
        assert_eq!(follow_at(&mut unseen, &[], late - MINUTE), []);
        let next = follow_at(&mut unseen, &looks(Condition::Running), late);
        assert_eq!(next, [Next::Forget(Unmet::Unseen)]);
        assert_eq!(unseen, stood);

        // the subscription is excluded meanwhile
        let mut excluded = state.clone();
        let limits = Limits {
            own_subscription: "own".into(),
            excluded_subscriptions: vec!["s1".into()],
        };
        let running = [(id("app"), Some(Condition::Running))].into();
        let steps = excluded.follow(&excluded.clone(), &running, &limits, PATIENCE, later);
        assert_eq!(steps[0].next, Next::Forget(Unmet::Excluded));
        assert_eq!(excluded, stood);

        // who starts it does not want it stopped again
        state.order_start(&Which::All, &person(), "over", later);
        assert_eq!(state.stopped[&id("app")].stop_again, None);
    }

    #[test]
    fn a_cluster_rests_anew_only_after_an_order_to_azure() {
        let mut state = stopped(&[("cluster", Kind::Cluster)]);
        let later = NOW + MINUTE;
        let found = vec![resource("cluster", Kind::Cluster)];
        let order = |state: &mut State, now| {
            let seen = [("cluster", Condition::Running)];
            order(state, found.clone(), &seen, now)
        };
        // it stood again before Hammer told Azure anything
        order(&mut state, later);
        let stands = [("cluster", Some(Condition::Stopped))];
        assert_eq!(follow_at(&mut state, &stands, later), [Next::MarkStopped]);
        assert_eq!(state.stopped[&id("cluster")].stopped_at, Some(NOW));

        order(&mut state, later);
        let runs = [("cluster", Some(Condition::Running))];
        assert_eq!(follow_at(&mut state, &runs, later), [Next::Stop]);
        assert_eq!(state.stopped[&id("cluster")].stopped_at, None);
        let stood = later + MINUTE;
        assert_eq!(follow_at(&mut state, &stands, stood), [Next::MarkStopped]);
        assert_eq!(state.stopped[&id("cluster")].stopped_at, Some(stood));
    }

    #[test]
    fn what_does_not_stop_is_given_up_until_somebody_calls_again() {
        let mut state = State::default();
        stop(&mut state, &[("app", Kind::ContainerApp)]);
        follow(&mut state, "app", Condition::Running);
        let looks = [("app", Some(Condition::Running))];
        let late = NOW + PATIENCE.insist;
        assert_eq!(follow_at(&mut state, &looks, late - MINUTE), [Next::Stop]);
        assert_eq!(follow_at(&mut state, &looks, late), []);
        assert!(state.stopped[&id("app")].is_given_up(PATIENCE.insist, late));
        // should it stand after all, Hammer knows that it stopped it
        let mut stood = state.clone();
        let stands = [("app", Some(Condition::Stopped))];
        assert_eq!(follow_at(&mut stood, &stands, late), [Next::MarkStopped]);

        let ordered = order_app(&mut state, None, late);
        assert_eq!(ordered.again, [id("app")]);
        assert_eq!(follow_at(&mut state, &looks, late), [Next::Stop]);
    }

    #[test]
    fn only_what_hammer_stopped_is_started() {
        let mut state = stopped(&[("app", Kind::ContainerApp)]);
        stop(&mut state, &[("unseen", Kind::WebApp)]);
        let which = Which::Resources(vec![id("app"), id("unseen"), id("other")]);
        let ordered = state.order_start(&which, &person(), "over", NOW);
        assert_eq!(ordered.accepted, [id("app")]);
        assert_eq!(ordered.cancelled, [id("unseen")]);
        assert_eq!(ordered.not_stopped, [id("other")]);
        assert_eq!(state.past_stops[0].outcome, Outcome::Cancelled);
        let again = state.order_start(&which, &person(), "over", NOW);
        assert_eq!(again.already, [id("app")]);

        assert_eq!(follow(&mut state, "app", Condition::Stopped), [Next::Start]);
        assert_eq!(follow(&mut state, "app", Condition::Changing), []);
        let next = follow(&mut state, "app", Condition::Running);
        assert_eq!(next, [Next::End(Outcome::Started)]);
        let past = state.past_stops.back().expect("it is past");
        assert_eq!(past.stopped.start.as_ref().expect("an order").by, person());
        assert!(state.stopped.is_empty());
    }

    #[test]
    fn a_start_that_comes_early_waits_until_it_is_clear_what_became_of_the_stop() {
        let mut state = State::default();
        stop(&mut state, &[("app", Kind::ContainerApp)]);
        follow(&mut state, "app", Condition::Running);
        state.order_start(&Which::All, &person(), "mistake", NOW);
        // the order to stop may still take effect
        assert_eq!(follow(&mut state, "app", Condition::Running), []);
        assert_eq!(follow(&mut state, "app", Condition::Changing), []);
        // it is written down when it stood, and it is started in the same round
        let next = follow(&mut state, "app", Condition::Stopped);
        assert_eq!(next, [Next::MarkStopped, Next::Start]);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Starting);

        let mut never_stood = State::default();
        stop(&mut never_stood, &[("app", Kind::ContainerApp)]);
        follow(&mut never_stood, "app", Condition::Running);
        never_stood.order_start(&Which::All, &person(), "mistake", NOW);
        let later = NOW + PATIENCE.settle;
        let next = follow_at(
            &mut never_stood,
            &[("app", Some(Condition::Running))],
            later,
        );
        assert_eq!(next, [Next::End(Outcome::Started)]);
    }

    #[test]
    fn stopping_again_what_is_about_to_start_is_a_new_order() {
        let mut state = stopped(&[("app", Kind::ContainerApp)]);
        state.order_start(&Which::All, &person(), "over", NOW);
        let later = NOW + MINUTE;
        let again = order_app(&mut state, None, later);
        assert_eq!(again.accepted.len(), 1);
        assert_eq!(again.again, [] as [String; 0]);
        let entry = &state.stopped[&id("app")];
        assert_eq!(entry.phase, Phase::Stopping);
        assert_eq!(
            (entry.stop.by.clone(), entry.start.clone()),
            (person(), None)
        );
        // it did not start yet, so it stands at once
        let stands = [("app", Some(Condition::Stopped))];
        assert_eq!(follow_at(&mut state, &stands, later), [Next::MarkStopped]);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Stopped);
    }

    #[test]
    fn what_hammer_told_to_start_does_not_stand_at_once() {
        let stands = [("app", Some(Condition::Stopped))];
        let runs = [("app", Some(Condition::Running))];
        let told_to_start = || {
            let mut state = stopped(&[("app", Kind::ContainerApp)]);
            state.order_start(&Which::All, &person(), "over", NOW);
            assert_eq!(follow(&mut state, "app", Condition::Stopped), [Next::Start]);
            state
        };
        let called_at = NOW + MINUTE;
        let settled_at = called_at + PATIENCE.settle;

        // Azure got the order to start and may still say that it stands: that does not count yet
        let mut state = told_to_start();
        order_app(&mut state, None, called_at);
        assert_eq!(follow_at(&mut state, &stands, called_at), []);
        let shortly_before = settled_at - Duration::from_secs(1);
        assert_eq!(follow_at(&mut state, &stands, shortly_before), []);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Stopping);
        // the start took effect: it is stopped, and when it stands after that, it stands
        assert_eq!(follow_at(&mut state, &runs, shortly_before), [Next::Stop]);
        let next = follow_at(&mut state, &stands, shortly_before);
        assert_eq!(next, [Next::MarkStopped]);
        assert_eq!(state.stopped[&id("app")].phase, Phase::Stopped);

        // the start never took effect: after the time an order may take, it stands
        let mut state = told_to_start();
        order_app(&mut state, None, called_at);
        assert_eq!(
            follow_at(&mut state, &stands, settled_at),
            [Next::MarkStopped]
        );
        // a later start and stop begin anew: nothing is left of the first order to start
        state.order_start(&Which::All, &person(), "over", settled_at);
        order_app(&mut state, None, settled_at);
        assert_eq!(
            follow_at(&mut state, &stands, settled_at),
            [Next::MarkStopped]
        );
    }

    #[test]
    fn a_job_stands_only_when_nothing_it_started_runs() {
        let mut state = State::default();
        stop(&mut state, &[("job", Kind::Job)]);
        follow(&mut state, "job", Condition::Running);
        // it is suspended now, but what it started runs: that is stopped, too
        assert_eq!(follow(&mut state, "job", Condition::Draining), [Next::Stop]);
        assert_eq!(state.stopped[&id("job")].phase, Phase::Stopping);
        assert_eq!(
            follow(&mut state, "job", Condition::Stopped),
            [Next::MarkStopped]
        );
        // to start it, it need not wait for what still runs
        let mut state = State::default();
        stop(&mut state, &[("job", Kind::Job)]);
        follow(&mut state, "job", Condition::Running);
        state.order_start(&Which::All, &person(), "over", NOW);
        let next = follow(&mut state, "job", Condition::Draining);
        assert_eq!(next, [Next::MarkStopped, Next::Start]);
    }

    #[test]
    fn a_job_somebody_else_suspended_is_not_hammers_to_start() {
        let mut state = State::default();
        stop(&mut state, &[("job", Kind::Job)]);
        // what it started is ended, but nothing says that Hammer stopped the job
        for _ in 0..2 {
            assert_eq!(
                follow(&mut state, "job", Condition::Draining),
                [Next::Drain]
            );
            assert_eq!(state.stopped[&id("job")].phase, Phase::Pending);
        }
        // so a start does not resume it
        let mut started = state.clone();
        let ordered = started.order_start(&Which::All, &person(), "over", NOW);
        assert_eq!(ordered.cancelled, [id("job")]);
        // and when nothing runs any more, the entry ends
        let mut ended = state.clone();
        let next = follow(&mut ended, "job", Condition::Stopped);
        assert_eq!(next, [Next::End(Outcome::NotRunning)]);

        // Hammer does not go on for ever; a new call tries again
        let late = NOW + PATIENCE.insist;
        let drains = [("job", Some(Condition::Draining))];
        assert_eq!(follow_at(&mut state, &drains, late), []);
        let found = vec![resource("job", Kind::Job)];
        let ordered = order(&mut state, found, &[], late);
        assert_eq!(ordered.accepted.len(), 1);
        assert_eq!(state.stopped[&id("job")].phase, Phase::Pending);
        assert_eq!(follow_at(&mut state, &drains, late), [Next::Drain]);
    }

    #[test]
    fn what_is_gone_ends_and_what_was_not_looked_at_stays() {
        let mut state = State::default();
        stop(
            &mut state,
            &[("app", Kind::ContainerApp), ("other", Kind::Job)],
        );
        let next = follow_at(&mut state, &[("app", None)], NOW);
        assert_eq!(next, [Next::End(Outcome::Gone)]);
        assert_eq!(state.stopped.len(), 1);
        assert_eq!(state.stopped[&id("other")].phase, Phase::Pending);
    }

    #[test]
    fn a_cluster_rests_and_a_job_waits_for_the_others() {
        let names = [
            ("cluster", Kind::Cluster),
            ("job", Kind::Job),
            ("app", Kind::ContainerApp),
        ];
        let mut state = stopped(&names);
        let which = Which::Subscriptions(vec!["s1".into()]);
        assert_eq!(
            state
                .order_start(&which, &person(), "over", NOW)
                .accepted
                .len(),
            3
        );
        let all = |condition| names.map(|(name, _)| (name, Some(condition)));
        let steps = state.follow(
            &state.clone(),
            &all(Condition::Stopped)
                .map(|(name, look)| (id(name), look))
                .into(),
            &limits(),
            PATIENCE,
            NOW,
        );
        // only the app: the cluster rests, the job waits for both
        assert_eq!(steps.len(), 1);
        assert_eq!(
            (steps[0].id.clone(), steps[0].next),
            (id("app"), Next::Start)
        );

        let rested = NOW + PATIENCE.rest;
        let entry = &state.stopped[&id("cluster")];
        assert_eq!(entry.rests_until(PATIENCE.rest, NOW), Some(rested));
        assert_eq!(entry.rests_until(PATIENCE.rest, rested), None);
        let looks = [
            ("app", Some(Condition::Running)),
            ("cluster", Some(Condition::Stopped)),
            ("job", Some(Condition::Stopped)),
        ];
        let next = follow_at(&mut state, &looks, NOW + MINUTE);
        assert_eq!(next, [Next::End(Outcome::Started)]);
        // one that does not start holds a job up only for so long
        let next = follow_at(&mut state, &looks[1..], NOW + PATIENCE.others);
        assert_eq!(next, [Next::Start]);
        assert_eq!(state.stopped.len(), 2);
        let next = follow_at(&mut state, &looks[1..], rested);
        assert_eq!(next, [Next::Start, Next::Start]);
    }

    #[test]
    fn another_subscription_holds_no_job_up() {
        let mut state = stopped(&[("job", Kind::Job), ("app", Kind::ContainerApp)]);
        let app = state.stopped.remove(&id("app")).expect("it is there");
        let elsewhere = "/subscriptions/s2/resourcegroups/rg/providers/p/t/app";
        state.stopped.insert(elsewhere.into(), app);
        state.order_start(&Which::All, &person(), "over", NOW);
        assert_eq!(follow(&mut state, "job", Condition::Stopped), [Next::Start]);
    }
}
