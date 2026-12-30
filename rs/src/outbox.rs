//! Sends what was written down to be told, and asks the provider whether it arrived.
//!
//! This is the third loop of the worker. It waits for the provider and for nothing else: neither the list for the
//! gateway nor a stop waits for an SMS, and no SMS waits for Azure.
//!
//! A message is sent by the instance that marked it in the file, a few at a time. What the provider said about them
//! is written down before the next ones are marked; an instance that dies between the two leaves marks that run
//! out, and another instance sends those few once more.
//!
//! The log is told about a notice that did not reach somebody before the file says that it was told: an instance
//! that dies between the two leaves the alarm to the next round, and it may come twice, never not at all.

use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    time::Duration,
};

use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use tokio::time::Instant;

use crate::{
    AppState,
    alerts::{Event, Failure, MessageKey, Outcome, Outgoing, Step},
    audit,
    sms::{Delivery, Sms, SmsError},
    state::State,
    store::{StoreError, sleep_unless},
};

/// So many requests to the provider are under way at once, and so many messages are marked before what became of
/// them is written down.
const AT_ONCE: usize = 8;
/// The provider is asked about a message it took after a pause that doubles up to this one.
const LONGEST_PAUSE: Duration = Duration::from_secs(5 * 60);

/// What the loop remembers from round to round.
struct Course {
    /// What marks the messages of this instance in the file. After a restart it is another one, so that nothing an
    /// instance marked in an earlier life is taken for under way.
    me: String,
    /// What the provider said and could not be written down yet.
    unwritten: Vec<(MessageKey, Outcome)>,
    /// When the provider is asked again about a message it took, and how long the last pause was.
    asked: BTreeMap<MessageKey, (Instant, Duration)>,
    /// Since when no round gets through.
    fails_since: Option<Instant>,
}

/// Sends for as long as the server runs. A Hammer that tells nobody has nothing to do here.
pub async fn run(app: &AppState) {
    let Some(sms) = &app.sms else {
        return;
    };
    let pace = app.config.pace;
    let mut changes = app.keeper.subscribe();
    let mut course = Course {
        me: format!("{:016x}", RandomState::new().hash_one(std::process::id())),
        unwritten: Vec::new(),
        asked: BTreeMap::new(),
        fails_since: None,
    };
    loop {
        let before = changes.borrow_and_update().clone();
        match round(app, sms, &mut course).await {
            Ok(()) => course.fails_since = None,
            Err(error) => {
                let since = course.fails_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= pace.failing {
                    tracing::error!(alarm = "store", %error, "no SMS is sent");
                } else {
                    tracing::warn!(%error, "a round of sending did not get through");
                }
            }
        }
        // a call that tells the list does not wait for the next round
        let told = |state: &State| state.alerts.last_notice;
        sleep_unless(&mut changes, pace.interval, before.as_deref(), told).await;
    }
}

async fn round(app: &AppState, sms: &Sms, course: &mut Course) -> Result<(), StoreError> {
    let sending = app.config.pace.sending;
    let me = course.me.clone();
    let me = me.as_str();
    // a message the provider took is not sent again because the file could not be written
    write_down(app, course).await?;
    while app.keeper.current().await?.alerts.has_queued() {
        let claim = |state: &mut State| {
            let now = OffsetDateTime::now_utc();
            Ok::<_, StoreError>(state.alerts.claim(me, sending, AT_ONCE, now))
        };
        let given_up = app.keeper.change(claim).await?;
        tell(&given_up);
        // The file says whose a message is, whatever became of the write. A request that could still be under way
        // when the mark runs out is not begun: the message is marked anew.
        let state = app.keeper.current().await?;
        let in_time = OffsetDateTime::now_utc() + sending.takes;
        let outgoing = state.alerts.claimed_by(me, in_time);
        if outgoing.is_empty() {
            break;
        }
        let sent = stream::iter(outgoing).map(|message| send(sms, message));
        course.unwritten = sent.buffer_unordered(AT_ONCE).collect().await;
        write_down(app, course).await?;
    }
    ask(app, sms, course).await?;
    alarm(app).await
}

/// Hands one message to the provider.
async fn send(sms: &Sms, message: Outgoing) -> (MessageKey, Outcome) {
    let Outgoing { key, number, text } = message;
    let outcome = match sms.send(&number, &text).await {
        Ok(id) => Outcome::Accepted { id },
        Err(SmsError::Refused { code, .. }) => Outcome::Refused { code },
        Err(error @ SmsError::Unanswered(_)) => {
            let (notice, recipient) = (key.notice, key.to);
            tracing::warn!(notice, recipient, %error, "a message was not sent");
            Outcome::Unanswered
        }
    };
    (key, outcome)
}

/// Writes down what the provider said. Until that worked, nothing else is sent.
async fn write_down(app: &AppState, course: &mut Course) -> Result<(), StoreError> {
    if course.unwritten.is_empty() {
        return Ok(());
    }
    let sending = app.config.pace.sending;
    let (me, results) = (course.me.as_str(), &course.unwritten);
    let record = |state: &mut State| {
        let now = OffsetDateTime::now_utc();
        Ok::<_, StoreError>(state.alerts.record(me, results, sending, now))
    };
    let events = app.keeper.change(record).await?;
    course.unwritten.clear();
    tell(&events);
    Ok(())
}

/// Tells the log once per notice that a message did not reach its recipient, whichever instance found that out.
async fn alarm(app: &AppState) -> Result<(), StoreError> {
    if app.keeper.current().await?.alerts.unalarmed().is_empty() {
        return Ok(());
    }
    // another instance may just have told it
    let failures = app.keeper.refresh().await?.alerts.unalarmed();
    for failure in &failures {
        let Failure {
            notice,
            kind,
            why,
            code,
        } = *failure;
        tracing::error!(
            alarm = "sms_failed",
            notice,
            kind = audit::name(&kind),
            why = audit::name(&why),
            code,
            "an SMS did not reach its recipient"
        );
    }
    let notices: Vec<u64> = failures.iter().map(|failure| failure.notice).collect();
    let note = |state: &mut State| {
        state.alerts.note_alarmed(&notices);
        Ok::<_, StoreError>(())
    };
    app.keeper.change(note).await
}

/// Asks the provider about the messages it took, each after a pause that grows.
async fn ask(app: &AppState, sms: &Sms, course: &mut Course) -> Result<(), StoreError> {
    let pace = app.config.pace;
    let state = app.keeper.current().await?;
    let awaited = state
        .alerts
        .awaited(pace.sending, OffsetDateTime::now_utc());
    let is_awaited = |key: &MessageKey| awaited.iter().any(|(known, _)| known == key);
    course.asked.retain(|key, _| is_awaited(key));
    let now = Instant::now();
    let mut due = Vec::new();
    for (key, id) in awaited {
        match course.asked.get(&key) {
            // the provider has only just taken it
            None => drop(
                course
                    .asked
                    .insert(key, (now + pace.interval, pace.interval)),
            ),
            Some((at, _)) if *at > now => {}
            Some(_) => due.push((key, id)),
        }
    }
    let asked = stream::iter(due).map(|(key, id)| async move { (key, sms.delivery(&id).await) });
    let answers: Vec<(MessageKey, Result<Delivery, SmsError>)> =
        asked.buffer_unordered(AT_ONCE).collect().await;
    for (key, answer) in answers {
        let outcome = match answer {
            Ok(Delivery::Delivered) => Outcome::Delivered,
            Ok(Delivery::Failed { code }) => Outcome::Undelivered { code },
            Ok(Delivery::Pending) | Err(_) => {
                if let Some((at, pause)) = course.asked.get_mut(&key) {
                    *pause = (*pause * 2).min(LONGEST_PAUSE);
                    *at = now + *pause;
                }
                continue;
            }
        };
        course.unwritten.push((key, outcome));
    }
    write_down(app, course).await
}

/// Writes the log: what became of each message.
fn tell(events: &[Event]) {
    for event in events {
        let Event { key, kind, step } = *event;
        let (notice, recipient, kind) = (key.notice, key.to, audit::name(&kind));
        match step {
            Step::Accepted => {
                tracing::info!(action = "sms_accepted", notice, recipient, kind, "audit");
            }
            Step::Delivered => {
                tracing::info!(action = "sms_delivered", notice, recipient, kind, "audit");
            }
            Step::Failed { why, code } => {
                let why = audit::name(&why);
                tracing::info!(
                    action = "sms_failed",
                    notice,
                    recipient,
                    kind,
                    why,
                    code,
                    "audit"
                );
            }
        }
    }
}
