//! Carries out what was ordered: looks at Azure, stops and starts, and tidies the bans that have ended.
//!
//! Nothing is carried out step by step. Each round compares what the file says with what Azure says and orders what
//! is missing, so a restart or a second instance in between does no harm: an order given twice changes nothing.
//!
//! Three loops run side by side. One reads the file again and again, so that the list for the gateway and the bans
//! never wait for Azure. The second one looks at Azure and gives the orders. The third one sends the SMS (`outbox`),
//! at a Hammer that tells people.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use time::OffsetDateTime;
use tokio::{task::JoinSet, time::Instant};

use crate::{
    AppState,
    alerting::{self, Troubles},
    arm::{Act, ArmError},
    audit, outbox,
    state::State,
    stops::{Condition, Kind, Next, Orders, Outcome, Phase, Step, Unmet, subscription_of},
    store::{StoreError, sleep_unless},
};

/// So many requests to Azure are under way at once.
const AT_ONCE: usize = 8;
/// A subscription that takes no more requests is left alone for so long at most.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// Only after so many looks in a row that find nothing a resource counts as gone: Azure says so now and then about
/// what is there.
const GONE_AFTER: u32 = 3;

/// What the last look showed of one resource.
#[derive(Debug, Clone)]
pub struct Seen {
    /// Nothing when it could not be looked at.
    pub condition: Option<Condition>,
    /// Why it could not be looked at, or why an order failed.
    pub error: Option<String>,
    pub at: OffsetDateTime,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    /// By the ID of the resource.
    pub resources: BTreeMap<String, Seen>,
    /// Why the last round did not get through.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Worker {
    view: RwLock<View>,
}

/// What the loop remembers from round to round.
#[derive(Default)]
struct Course {
    /// When everything was looked at last.
    looked_at: Option<Instant>,
    /// Which order each resource got last, when, and for which calls.
    ordered: BTreeMap<String, (Act, Instant, Orders)>,
    /// What was told about already: what runs again, and what does not get on.
    runs_again: BTreeSet<String>,
    stuck: BTreeSet<String>,
    /// How often in a row Azure did not find a resource.
    missing: BTreeMap<String, u32>,
    /// The subscriptions in which Azure takes no more requests for now, and until when.
    busy: BTreeMap<String, Instant>,
    /// Since when no round gets through.
    fails_since: Option<Instant>,
}

impl Course {
    /// Whether Azure asked to be left alone in the subscription of this resource.
    fn is_busy(&self, id: &str) -> bool {
        let until = self.busy.get(subscription_of(id));
        until.is_some_and(|until| *until > Instant::now())
    }

    /// Whether Azure got this order a moment ago, for the same calls: then it is not given again yet. An order that
    /// was given before the last call about the resource belongs to an earlier matter and does not hold this one
    /// up.
    fn is_repeated(&self, step: &Step, act: Act, repeat: Duration) -> bool {
        let Some((last, at, orders)) = self.ordered.get(&step.id) else {
            return false;
        };
        *last == act && *orders == step.orders && at.elapsed() < repeat
    }

    /// Azure limits the requests of each subscription by itself, so the others go on.
    fn rest(&mut self, id: &str, retry_after: Option<Duration>, interval: Duration) {
        let wait = retry_after
            .unwrap_or(interval)
            .clamp(interval, LONGEST_WAIT);
        let subscription = subscription_of(id).to_owned();
        self.busy.insert(subscription, Instant::now() + wait);
    }
}

#[derive(Debug, thiserror::Error)]
enum RoundError {
    #[error("the state cannot be read or written: {0}")]
    Store(#[from] StoreError),
    #[error("a task ended early: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl Worker {
    /// Looks at the view; `look` must be quick.
    pub fn view<T>(&self, look: impl FnOnce(&View) -> T) -> T {
        look(&self.view.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn update(&self, change: impl FnOnce(&mut View)) {
        change(&mut self.view.write().unwrap_or_else(PoisonError::into_inner));
    }

    fn note(&self, id: &str, error: String) {
        self.update(|view| {
            if let Some(seen) = view.resources.get_mut(id) {
                seen.error = Some(error);
            }
        });
    }
}

/// Works for as long as the server runs.
pub async fn run(app: Arc<AppState>) {
    tokio::join!(keep_reading(&app), carry_out(&app), outbox::run(&app));
}

/// Reads the file again and again and tidies the bans that have ended. It never waits for Azure.
async fn keep_reading(app: &AppState) {
    let pace = app.config.pace;
    let mut fails_since: Option<Instant> = None;
    loop {
        match read(app).await {
            Ok(()) => fails_since = None,
            Err(error) => {
                let since = fails_since.get_or_insert_with(Instant::now);
                // a file that is gone does not come back by waiting
                if since.elapsed() >= pace.failing || matches!(error, StoreError::Missing) {
                    tracing::error!(alarm = "store", %error, "the state is not read");
                } else {
                    tracing::warn!(%error, "the state was not read");
                }
            }
        }
        tokio::time::sleep(pace.interval).await;
    }
}

async fn read(app: &AppState) -> Result<(), StoreError> {
    let now = OffsetDateTime::now_utc();
    let state = app.keeper.refresh().await?;
    if !state.has_ended_bans(now) {
        return Ok(());
    }
    let ended = state.bans.iter().filter(|(_, ban)| ban.until <= now);
    let ended: Vec<_> = ended.map(|(ip, _)| *ip).collect();
    app.keeper
        .change(|state| {
            state.tidy(now);
            Ok::<_, StoreError>(())
        })
        .await?;
    for ip in ended {
        tracing::info!(action = "expire", %ip, "audit");
    }
    Ok(())
}

/// Looks at Azure and gives the orders, round by round.
async fn carry_out(app: &Arc<AppState>) {
    let mut changes = app.keeper.subscribe();
    let mut course = Course::default();
    let pace = app.config.pace;
    loop {
        let before = changes.borrow_and_update().clone();
        let result = round(app, &mut course).await;
        let error = result.err().map(|error| error.to_string());
        if let Some(error) = &error {
            let since = course.fails_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= pace.failing {
                tracing::error!(alarm = "worker", error, "nothing is carried out");
            } else {
                tracing::warn!(error, "a round did not get through");
            }
        } else {
            course.fails_since = None;
        }
        app.worker.update(|view| view.error = error);
        // a call that orders something does not wait for the next round
        let orders = |state: &State| state.stopped.clone();
        sleep_unless(&mut changes, pace.interval, before.as_deref(), orders).await;
    }
}

async fn round(app: &Arc<AppState>, course: &mut Course) -> Result<(), RoundError> {
    let pace = app.config.pace;
    let now = OffsetDateTime::now_utc();
    // What is ordered from here on may be newer than what the looks show: `follow` leaves it to the next round.
    let began = app.keeper.current().await?;
    if began.stopped.is_empty() {
        *course = Course {
            fails_since: course.fails_since,
            ..Course::default()
        };
        app.worker.update(|view| view.resources.clear());
        return Ok(());
    }
    let is_due = course.looked_at.is_none_or(|at| at.elapsed() >= pace.idle);
    if !began.is_moving() && !is_due {
        return Ok(());
    }
    let looks = look(app, &began, course).await?;
    course.looked_at = Some(Instant::now());
    let alerting = app.config.alerting.as_ref();
    // what the people on the list are told about a step is written down with it
    let (steps, told) = app
        .keeper
        .change(|state| {
            let limits = &app.config.limits;
            let steps = state.follow(&began, &looks, limits, pace.patience, now);
            let told = alerting::tell_steps(alerting, state, &steps, now);
            Ok::<_, StoreError>((steps, told))
        })
        .await?;
    told.iter().for_each(alerting::log);
    act(app, &steps, &looks, course).await?;
    let state = app.keeper.current().await?;
    let troubles = tell(app, &state, &looks, course, now);
    let Some(alerting) = alerting else {
        return Ok(());
    };
    let troubles = troubles.untold(alerting, &state, OffsetDateTime::now_utc());
    if troubles.is_empty() {
        return Ok(());
    }
    // The log is told by every instance and after every restart; the people on the list are told once, so that is
    // in the file.
    let told = app
        .keeper
        .change(|changed| {
            let now = OffsetDateTime::now_utc();
            let told = alerting::tell_troubles(Some(alerting), changed, &state, &troubles, now);
            Ok::<_, StoreError>(told)
        })
        .await?;
    told.iter().for_each(alerting::log);
    Ok(())
}

/// Asks Azure about everything in the file. Returns what it said, and nothing for what does not exist any more;
/// what could not be looked at is left out.
async fn look(
    app: &Arc<AppState>,
    state: &State,
    course: &mut Course,
) -> Result<BTreeMap<String, Option<Condition>>, RoundError> {
    let pace = app.config.pace;
    let at = OffsetDateTime::now_utc();
    let unseen = |why: String| Seen {
        condition: None,
        error: Some(why),
        at,
    };
    let entries: Vec<(String, Kind)> = state
        .stopped
        .iter()
        .map(|(id, entry)| (id.clone(), entry.kind))
        .collect();
    let mut looks = BTreeMap::new();
    let mut seen = BTreeMap::new();
    for some in entries.chunks(AT_ONCE) {
        let mut tasks = JoinSet::new();
        for (id, kind) in some.iter().cloned() {
            if course.is_busy(&id) {
                seen.insert(id, unseen(ArmError::Busy { retry_after: None }.to_string()));
                continue;
            }
            let app = Arc::clone(app);
            tasks.spawn(async move {
                let looked = app.arm.look(&id, kind).await;
                (id, looked)
            });
        }
        while let Some(joined) = tasks.join_next().await {
            let (id, looked) = joined?;
            let missed = match &looked {
                Err(ArmError::Gone) => course.missing.get(&id).copied().unwrap_or_default() + 1,
                _ => 0,
            };
            course.missing.insert(id.clone(), missed);
            let now = match looked {
                Ok(condition) => {
                    looks.insert(id.clone(), Some(condition));
                    Seen {
                        condition: Some(condition),
                        error: None,
                        at,
                    }
                }
                Err(ArmError::Gone) if missed >= GONE_AFTER => {
                    looks.insert(id, None);
                    continue;
                }
                Err(error) => {
                    if let ArmError::Busy { retry_after } = error {
                        course.rest(&id, retry_after, pace.interval);
                    }
                    unseen(error.to_string())
                }
            };
            seen.insert(id, now);
        }
    }
    course
        .missing
        .retain(|id, _| state.stopped.contains_key(id));
    app.worker.update(|view| view.resources = seen);
    Ok(looks)
}

/// Writes the log and gives Azure the orders.
async fn act(
    app: &Arc<AppState>,
    steps: &[Step],
    looks: &BTreeMap<String, Option<Condition>>,
    course: &mut Course,
) -> Result<(), RoundError> {
    let pace = app.config.pace;
    let mut orders = Vec::new();
    for step in steps {
        let Step { id, kind, next, .. } = step;
        let resource = id.as_str();
        // a job that takes nothing new any more only has to end what it started
        let drains = looks.get(id) == Some(&Some(Condition::Draining));
        let stop = if drains {
            Act::EndExecutions
        } else {
            Act::Stop
        };
        let act = match next {
            Next::Nothing => continue,
            // the log is the second copy: whoever loses the file finds here what has to be started
            Next::Remember => {
                tracing::info!(
                    action = "remember",
                    resource,
                    kind = audit::name(kind),
                    "audit"
                );
                stop
            }
            Next::Stop => stop,
            Next::Drain => Act::EndExecutions,
            Next::StopAgain => {
                tracing::info!(action = "stop_again", resource, "audit");
                stop
            }
            Next::Forget(why) => {
                match why {
                    Unmet::Stands => {}
                    Unmet::Unseen => tracing::error!(
                        alarm = "unseen",
                        resource,
                        "it is not stopped again: nobody saw in time whether it runs"
                    ),
                    Unmet::Excluded => tracing::error!(
                        alarm = "excluded",
                        resource,
                        "it is not stopped again: its subscription is excluded now"
                    ),
                }
                let why = audit::name(why);
                tracing::info!(action = "forget_stop_again", resource, why, "audit");
                continue;
            }
            Next::Start => Act::Start,
            Next::MarkStopped => {
                tracing::info!(action = "stopped", resource, "audit");
                // whatever is ordered after this is a new matter
                course.ordered.remove(id);
                continue;
            }
            Next::End(outcome) => {
                if *outcome == Outcome::Excluded {
                    tracing::error!(
                        alarm = "excluded",
                        resource,
                        "it is not stopped: its subscription is excluded now"
                    );
                }
                tracing::info!(
                    action = "end",
                    resource,
                    outcome = audit::name(outcome),
                    "audit"
                );
                course.ordered.remove(id);
                continue;
            }
        };
        if course.is_repeated(step, act, pace.repeat) {
            continue;
        }
        // Azure asked to be left alone there; the order is given in a later round
        if course.is_busy(id) {
            continue;
        }
        orders.push((id.clone(), *kind, act, step.orders.clone()));
    }
    for some in orders.chunks(AT_ONCE) {
        let mut tasks = JoinSet::new();
        for (id, kind, act, orders) in some.iter().cloned() {
            let app = Arc::clone(app);
            tasks.spawn(async move {
                let ordered = app.arm.act(&id, kind, act).await;
                (id, act, orders, ordered)
            });
        }
        while let Some(joined) = tasks.join_next().await {
            let (id, act, orders, ordered) = joined?;
            let (resource, action) = (id.as_str(), act.name());
            match ordered {
                Ok(()) => tracing::info!(action, resource, "audit"),
                // somebody else changes it; the next look tells what became of it
                Err(ArmError::Conflict) => {
                    tracing::info!(action, resource, "Azure is busy with it")
                }
                Err(error) => {
                    tracing::warn!(action, resource, %error, "an order failed");
                    app.worker.note(&id, error.to_string());
                    if let ArmError::Busy { retry_after } = error {
                        course.rest(&id, retry_after, pace.interval);
                        continue;
                    }
                }
            }
            course.ordered.insert(id, (act, Instant::now(), orders));
        }
    }
    Ok(())
}

/// Tells the log once about what somebody else started again and about what does not get on. Returns all of it.
fn tell(
    app: &AppState,
    state: &State,
    looks: &BTreeMap<String, Option<Condition>>,
    course: &mut Course,
    now: OffsetDateTime,
) -> Troubles {
    let pace = app.config.pace;
    let mut runs_again = BTreeSet::new();
    let mut stuck = BTreeSet::new();
    for (id, entry) in &state.stopped {
        let resource = id.as_str();
        let is_running = looks.get(id) == Some(&Some(Condition::Running));
        let (since, allowed) = match entry.phase {
            Phase::Stopped if is_running => {
                runs_again.insert(id.clone());
                if !course.runs_again.contains(id) {
                    tracing::warn!(
                        alarm = "runs_again",
                        resource,
                        "somebody started what Hammer stopped"
                    );
                }
                continue;
            }
            Phase::Stopped => continue,
            Phase::Pending | Phase::Stopping => (entry.stop.at, pace.stuck),
            Phase::Starting => {
                let asked_at = entry.start.as_ref().map_or(now, |start| start.at);
                let rest = match entry.kind {
                    Kind::Cluster | Kind::Job => pace.patience.rest,
                    _ => Duration::ZERO,
                };
                (asked_at, pace.stuck + rest)
            }
        };
        if since + allowed <= now {
            stuck.insert(id.clone());
            if !course.stuck.contains(id) {
                let phase = audit::name(&entry.phase);
                tracing::error!(alarm = "stuck", resource, phase, "it does not get on");
            }
        }
        // what nobody saw yet is stopped whenever it is seen, so nothing is given up there
        let drains = looks.get(id) == Some(&Some(Condition::Draining));
        let is_tried = entry.phase == Phase::Stopping || drains;
        if is_tried && entry.is_given_up(pace.patience.insist, now) {
            let gave_up =
                "It does not stop, and Hammer has given up. A new call of stop tries again.";
            app.worker.note(id, gave_up.into());
        }
    }
    let troubles = Troubles {
        stuck: stuck.iter().cloned().collect(),
        runs_again: runs_again.iter().cloned().collect(),
    };
    course.runs_again = runs_again;
    course.stuck = stuck;
    course
        .ordered
        .retain(|id, _| state.stopped.contains_key(id));
    troubles
}
