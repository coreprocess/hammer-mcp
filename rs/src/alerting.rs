//! What callers can do about alerts and about the list of the people who are told by SMS, and what Hammer tells them
//! by itself. People and agents come the same way and do the same.
//!
//! Nothing here sends: a call writes down what is to be told, together with its change, and `outbox` sends it.
//!
//! No number of a recipient is in an answer of anything but the list of recipients, and no number, no name of a
//! recipient and no text of a message is in a line of the log.

use std::cmp::Reverse;

use serde::Serialize;
use time::OffsetDateTime;

use crate::{
    AppState,
    actions::{Paged, Paging, Who, note_reason},
    alerts::{
        AddOutcome, Alert, AlertError, Alerts, Audience, EndOutcome, MAX_RECIPIENTS, NoticeKind,
        Number, OpenOutcome, PastAlert, Queueing, Recipient, Stage, Tally, Told, Why, Wish,
    },
    audit, bans,
    config::Alerting,
    deadline::Deadline,
    error::{ApiError, ApiResult},
    state::{Caller, State},
    stops::{Next, Order, Said, Step, Telling, Unmet, name_of},
};

impl From<AlertError> for ApiError {
    fn from(error: AlertError) -> Self {
        Self::invalid(error.to_string())
    }
}

/// The tools for alerts are offered only by a Hammer that has them.
fn alerting(app: &AppState) -> ApiResult<&Alerting> {
    let alerting = app.config.alerting.as_ref();
    alerting.ok_or_else(|| ApiError::invalid("This Hammer has no alerts."))
}

/// Writes the log about a notice: that the list is told, or why it is not.
pub fn log(told: &Told) {
    let Told {
        notice,
        kind,
        sms,
        recipients,
        is_new_limit,
        ..
    } = *told;
    let kind = audit::name(&kind);
    tracing::info!(
        action = "notify",
        notice,
        kind,
        sms = audit::name(&sms),
        recipients,
        "audit"
    );
    if is_new_limit {
        tracing::error!(
            alarm = "sms_limit",
            notice,
            kind,
            "nobody is told: the limit of the hour is reached"
        );
    }
    // a test names one recipient, and its answer says when that one is not on the list
    if sms == Queueing::NoRecipients && told.kind != NoticeKind::Test {
        tracing::error!(
            alarm = "sms_nobody",
            notice,
            kind,
            "nobody is told: nobody is on the list"
        );
    }
}

/// What a change did that told the list, kept across the runs of its closure. A change can be made twice: when
/// nobody knows whether its first write got through, and another instance wrote in between (`Keeper::change`). A
/// notice cannot be written down twice without a second SMS, or without the log missing the first. So a run that
/// finds the notice of an earlier one in the file knows that the change is made, and tells what that run did.
#[derive(Debug)]
pub struct Once<T> {
    made: Option<(Told, T)>,
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self { made: None }
    }
}

impl<T: Clone> Once<T> {
    /// What an earlier run did, if its notice is in the file.
    pub fn done(&self, alerts: &Alerts) -> Option<T> {
        let (told, result) = self.made.as_ref()?;
        alerts.has(told).then(|| result.clone())
    }

    /// Keeps what this run did, if it wrote a notice down.
    pub fn note(&mut self, told: Option<Told>, result: &T) {
        self.made = told.map(|told| (told, result.clone()));
    }
}

/// What a call learns about the SMS it caused.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Sms {
    /// `queued`, or why nothing is sent: `limit`, `no_recipients`.
    pub sms: Queueing,
    /// To how many people it is sent.
    pub recipients: usize,
}

impl From<Told> for Sms {
    fn from(told: Told) -> Self {
        Self {
            sms: told.sms,
            recipients: told.recipients,
        }
    }
}

/// Writes down that the list is to be told about a call that was accepted for these resources. Nothing when this
/// Hammer tells nobody, or when the call changed nothing.
pub fn tell_order(
    alerting: Option<&Alerting>,
    alerts: &mut Alerts,
    (kind, caller, reason): (NoticeKind, &Caller, &str),
    ids: &[&str],
    now: OffsetDateTime,
) -> Option<Told> {
    let Alerting { wording, rules, .. } = alerting.filter(|_| !ids.is_empty())?;
    let names: Vec<&str> = ids.iter().map(|id| name_of(id)).collect();
    let text = match kind {
        NoticeKind::Start => wording.start(caller, &names, reason),
        _ => wording.stop(caller, &names, reason),
    };
    Some(alerts.notify(rules, kind, text, Audience::All, now))
}

/// Writes down that the list is to be told about what the worker just did by itself: a call that was noted became
/// an order to stop, or it was dropped because nobody saw in time whether the resource runs.
pub fn tell_steps(
    alerting: Option<&Alerting>,
    state: &mut State,
    steps: &[Step],
    now: OffsetDateTime,
) -> Vec<Told> {
    let Some(Alerting { wording, rules, .. }) = alerting else {
        return Vec::new();
    };
    // one call may have named several resources: they are told about together
    let mut stopped: Vec<(&Order, Vec<&str>)> = Vec::new();
    let mut unseen = Vec::new();
    for step in steps {
        match step.next {
            Next::StopAgain => {
                let Some(entry) = state.stopped.get(&step.id) else {
                    continue;
                };
                match stopped.iter_mut().find(|(order, _)| **order == entry.stop) {
                    Some((_, names)) => names.push(name_of(&step.id)),
                    None => stopped.push((&entry.stop, vec![name_of(&step.id)])),
                }
            }
            Next::Forget(Unmet::Unseen) => unseen.push(name_of(&step.id)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for (order, names) in stopped {
        let text = wording.stop(&order.by, &names, &order.reason);
        texts.push((NoticeKind::Stop, text));
    }
    if !unseen.is_empty() {
        texts.push((
            NoticeKind::Unseen,
            wording.trouble(NoticeKind::Unseen, &unseen),
        ));
    }
    let alerts = &mut state.alerts;
    let notify = |(kind, text)| alerts.notify(rules, kind, text, Audience::All, now);
    texts.into_iter().map(notify).collect()
}

/// What the worker saw that the list is to be told about, by the IDs of the resources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Troubles {
    /// What does not stop or start.
    pub stuck: Vec<String>,
    /// What somebody else started again.
    pub runs_again: Vec<String>,
}

impl Troubles {
    pub fn is_empty(&self) -> bool {
        self.stuck.is_empty() && self.runs_again.is_empty()
    }

    /// Only what there is to write down now: what the list was not told yet, and what it is owed once an SMS can
    /// be sent again.
    #[must_use]
    pub fn untold(mut self, alerting: &Alerting, state: &State, now: OffsetDateTime) -> Self {
        let can_send = state.alerts.would_send(&alerting.rules, now);
        let is_due = |said: Telling| is_due(said, can_send);
        let said = |id: &String| state.stopped.get(id).map(|entry| entry.said);
        self.stuck
            .retain(|id| said(id).is_some_and(|said| is_due(said.stuck)));
        self.runs_again
            .retain(|id| said(id).is_some_and(|said| is_due(said.runs_again)));
        self
    }
}

/// Where an entry keeps whether the list was told about this trouble.
const fn said_about(said: &mut Said, kind: NoticeKind) -> &mut Telling {
    match kind {
        NoticeKind::Stuck => &mut said.stuck,
        _ => &mut said.runs_again,
    }
}

/// Whether a trouble is to be written down now. What is owed is not written down again and again while nothing
/// can be sent.
const fn is_due(said: Telling, can_send: bool) -> bool {
    match said {
        Telling::No => true,
        Telling::Owed => can_send,
        Telling::Yes => false,
    }
}

/// Writes down that the list is to be told about trouble, once for each resource. What cannot be sent, because of
/// the limit of the hour or because nobody is on the list, is owed and told when it can be, if it still holds.
/// `seen` is the state the worker decided on: an entry that was called about since is another matter and is left
/// out.
pub fn tell_troubles(
    alerting: Option<&Alerting>,
    state: &mut State,
    seen: &State,
    troubles: &Troubles,
    now: OffsetDateTime,
) -> Vec<Told> {
    let Some(Alerting { wording, rules, .. }) = alerting else {
        return Vec::new();
    };
    let can_send = state.alerts.would_send(rules, now);
    let mut told = Vec::new();
    for (kind, ids) in [
        (NoticeKind::Stuck, &troubles.stuck),
        (NoticeKind::RunsAgain, &troubles.runs_again),
    ] {
        let is_meant = |id: &&String| {
            let (Some(entry), Some(known)) = (state.stopped.get(*id), seen.stopped.get(*id)) else {
                return false;
            };
            let is_same = entry.orders() == known.orders() && entry.phase == known.phase;
            let mut said = entry.said;
            is_same && is_due(*said_about(&mut said, kind), can_send)
        };
        let meant: Vec<&String> = ids.iter().filter(is_meant).collect();
        if meant.is_empty() {
            continue;
        }
        let names: Vec<&str> = meant.iter().map(|id| name_of(id)).collect();
        let notice = state.alerts.notify(
            rules,
            kind,
            wording.trouble(kind, &names),
            Audience::All,
            now,
        );
        let telling = match notice.sms {
            Queueing::Queued => Telling::Yes,
            Queueing::Limit | Queueing::NoRecipients => Telling::Owed,
        };
        for id in meant {
            if let Some(entry) = state.stopped.get_mut(id) {
                *said_about(&mut entry.said, kind) = telling;
            }
        }
        told.push(notice);
    }
    told
}

fn audit_alert(action: &str, key: &str, caller: &Caller) {
    let Caller { id, name, kind } = caller;
    let by_kind = audit::name(kind);
    tracing::info!(action, key, by = name, by_id = id, by_kind, "audit");
}

fn refuse_alert(key: &str, code: &str, caller: &Caller) {
    let Caller { id, name, .. } = caller;
    tracing::info!(
        action = "refuse_alert",
        key,
        code,
        by = name,
        by_id = id,
        "audit"
    );
}

#[derive(Debug, Serialize)]
pub struct OpenAnswer {
    pub key: String,
    pub outcome: OpenOutcome,
    #[serde(flatten)]
    pub sms: Option<Sms>,
}

/// Opens an alert: the people on the list get the text of the caller.
pub async fn open(
    app: &AppState,
    caller: &Caller,
    wish: Wish<'_>,
    deadline: Deadline,
) -> ApiResult<OpenAnswer> {
    let Alerting { wording, rules, .. } = alerting(app)?;
    let mut once = Once::default();
    let open = |state: &mut State| {
        if let Some(opened) = once.done(&state.alerts) {
            return Ok(opened);
        }
        let now = OffsetDateTime::now_utc();
        let sms = |text: &str| wording.alert(text);
        let opened = state.alerts.open(rules, wish, sms, caller, now)?;
        once.note(opened.told, &opened);
        Ok::<_, ApiError>(opened)
    };
    let opened = app.keeper.change_by(Some(deadline), open).await?;
    match opened.outcome {
        OpenOutcome::Opened => audit_alert("open_alert", &opened.key, caller),
        OpenOutcome::AlreadyOpen => refuse_alert(&opened.key, "already_open", caller),
    }
    if let Some(told) = &opened.told {
        log(told);
    }
    // the reason as it was kept
    note_reason("alert", caller, &bans::reason(wish.reason)?);
    Ok(OpenAnswer {
        key: opened.key,
        outcome: opened.outcome,
        sms: opened.told.map(Sms::from),
    })
}

#[derive(Debug, Serialize)]
pub struct EndAnswer {
    pub key: String,
    pub outcome: EndOutcome,
    #[serde(flatten)]
    pub sms: Option<Sms>,
}

/// Ends an alert: the people on the list learn that it is over.
pub async fn end(
    app: &AppState,
    caller: &Caller,
    key: &str,
    reason: &str,
    deadline: Deadline,
) -> ApiResult<EndAnswer> {
    let Alerting { wording, rules, .. } = alerting(app)?;
    let mut once = Once::default();
    let end = |state: &mut State| {
        if let Some(ended) = once.done(&state.alerts) {
            return Ok(ended);
        }
        let now = OffsetDateTime::now_utc();
        let sms = |key: &str, reason: &str| wording.alert_ended(key, caller, reason);
        let ended = state.alerts.end(rules, key, reason, sms, caller, now)?;
        once.note(ended.told, &ended);
        Ok::<_, ApiError>(ended)
    };
    let ended = app.keeper.change_by(Some(deadline), end).await?;
    match ended.outcome {
        EndOutcome::Ended => audit_alert("end_alert", &ended.key, caller),
        EndOutcome::NotOpen => refuse_alert(&ended.key, "not_open", caller),
    }
    if let Some(told) = &ended.told {
        log(told);
    }
    note_reason("end_alert", caller, &bans::reason(reason)?);
    Ok(EndAnswer {
        key: ended.key,
        outcome: ended.outcome,
        sms: ended.told.map(Sms::from),
    })
}

#[derive(Debug, Serialize)]
pub struct AlertEntry {
    pub key: String,
    /// What the caller wrote and the people on the list got.
    pub text: String,
    pub reason: String,
    pub by: Who,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    /// How far the messages got. Nothing when the notice is too old to be kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sms: Option<Tally>,
    /// Only for alerts that have ended.
    #[serde(flatten)]
    pub end: Option<AlertEnd>,
}

#[derive(Debug, Serialize)]
pub struct AlertEnd {
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    pub ended_by: Who,
    pub end_reason: String,
    /// How far the messages got that said it is over. Nothing when nobody was told: the list never heard of the
    /// alert.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_sms: Option<Tally>,
}

#[derive(Debug, Serialize)]
pub struct AlertList {
    #[serde(flatten)]
    pub alerts: Paged<AlertEntry>,
    /// How many people are on the list now.
    pub recipients: usize,
}

/// How far the messages of a notice got. Of one that is too old to be kept this is known only when nothing was
/// sent.
fn tally(alerts: &Alerts, notice: u64, sms: Queueing) -> Option<Tally> {
    let kept = alerts.notice(notice).map(|notice| notice.tally());
    kept.or_else(|| (sms != Queueing::Queued).then(|| Tally::unsent(sms)))
}

fn alert_entry(alerts: &Alerts, key: &str, alert: &Alert, end: Option<AlertEnd>) -> AlertEntry {
    AlertEntry {
        key: key.to_owned(),
        text: alert.text.clone(),
        reason: alert.reason.clone(),
        by: Who::from(&alert.by),
        opened_at: alert.opened_at,
        sms: tally(alerts, alert.notice, alert.sms),
        end,
    }
}

/// The open alerts, or those that have ended; the last ones first.
pub async fn list(app: &AppState, ended: bool, paging: Paging) -> ApiResult<AlertList> {
    alerting(app)?;
    let state = app.keeper.refresh().await?;
    let alerts = &state.alerts;
    let end_tally = |notice: u64| alerts.notice(notice).map(|notice| notice.tally());
    let listed = if ended {
        let found: Vec<&PastAlert> = alerts.past.iter().rev().collect();
        paging.cut(&found, |past| {
            let end = AlertEnd {
                ended_at: past.ended_at,
                ended_by: Who::from(&past.ended_by),
                end_reason: past.end_reason.clone(),
                end_sms: past.end_notice.and_then(end_tally),
            };
            alert_entry(alerts, &past.key, &past.alert, Some(end))
        })
    } else {
        let mut found: Vec<(&String, &Alert)> = alerts.open.iter().collect();
        found.sort_by_key(|(key, alert)| (Reverse(alert.opened_at), *key));
        paging.cut(&found, |(key, alert)| alert_entry(alerts, key, alert, None))
    };
    Ok(AlertList {
        alerts: listed,
        recipients: alerts.recipients.len(),
    })
}

/// What became of the last message to a recipient.
#[derive(Debug, Serialize)]
pub struct LastMessage {
    /// What it was about.
    pub kind: NoticeKind,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub stage: Stage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// The number the provider gives the failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct RecipientEntry {
    pub id: u32,
    pub name: String,
    pub number: String,
    pub added_by: Who,
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<LastMessage>,
}

#[derive(Debug, Serialize)]
pub struct RecipientList {
    pub recipients: Vec<RecipientEntry>,
    /// So many people the list can hold.
    pub capacity: usize,
}

/// The people who are told, with their numbers: only for whoever may keep the list.
pub async fn recipients(app: &AppState) -> ApiResult<RecipientList> {
    alerting(app)?;
    let state = app.keeper.refresh().await?;
    let alerts = &state.alerts;
    let entry = |(id, recipient): (&u32, &Recipient)| {
        let last = alerts
            .last_message(*id)
            .map(|(notice, message)| LastMessage {
                kind: notice.kind,
                at: notice.at,
                stage: message.stage,
                why: message.why,
                code: message.code,
            });
        RecipientEntry {
            id: *id,
            name: recipient.name.clone(),
            number: recipient.number.as_str().to_owned(),
            added_by: Who::from(&recipient.added_by),
            added_at: recipient.added_at,
            last,
        }
    };
    let mut recipients: Vec<RecipientEntry> = alerts.recipients.iter().map(entry).collect();
    recipients.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    Ok(RecipientList {
        recipients,
        capacity: MAX_RECIPIENTS,
    })
}

fn audit_recipient(action: &str, recipient: u32, caller: &Caller) {
    let Caller { id, name, kind } = caller;
    let by_kind = audit::name(kind);
    tracing::info!(action, recipient, by = name, by_id = id, by_kind, "audit");
}

#[derive(Debug, Serialize)]
pub struct AddAnswer {
    pub outcome: AddOutcome,
    pub id: u32,
    /// The name the number is listed under: another one than the call gave when it was on the list already.
    pub name: String,
}

pub async fn add_recipient(
    app: &AppState,
    caller: &Caller,
    name: &str,
    number: &str,
    deadline: Deadline,
) -> ApiResult<AddAnswer> {
    alerting(app)?;
    let add = |state: &mut State| {
        let now = OffsetDateTime::now_utc();
        Ok::<_, ApiError>(state.alerts.add_recipient(name, number, caller, now)?)
    };
    let added = app.keeper.change_by(Some(deadline), add).await?;
    if added.outcome == AddOutcome::Added {
        audit_recipient("add_recipient", added.id, caller);
    }
    Ok(AddAnswer {
        outcome: added.outcome,
        id: added.id,
        name: added.name,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveOutcome {
    Removed,
    /// The number was not on the list.
    NotListed,
}

#[derive(Debug, Serialize)]
pub struct RemoveAnswer {
    pub outcome: RemoveOutcome,
}

pub async fn remove_recipient(
    app: &AppState,
    caller: &Caller,
    number: &str,
    deadline: Deadline,
) -> ApiResult<RemoveAnswer> {
    alerting(app)?;
    let remove = |state: &mut State| Ok::<_, ApiError>(state.alerts.remove_recipient(number)?);
    let removed = app.keeper.change_by(Some(deadline), remove).await?;
    if let Some(id) = removed {
        audit_recipient("remove_recipient", id, caller);
    }
    let outcome = match removed {
        Some(_) => RemoveOutcome::Removed,
        None => RemoveOutcome::NotListed,
    };
    Ok(RemoveAnswer { outcome })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestOutcome {
    /// The message is sent; the list of recipients shows what became of it.
    Queued,
    /// Nothing is sent: too many notices in the last hour.
    Limit,
    /// The number is not on the list.
    NotListed,
}

#[derive(Debug, Serialize)]
pub struct TestAnswer {
    pub outcome: TestOutcome,
}

/// Sends a fixed text to one recipient, to find out whether the number is right.
pub async fn test_recipient(
    app: &AppState,
    caller: &Caller,
    number: &str,
    deadline: Deadline,
) -> ApiResult<TestAnswer> {
    let Alerting { wording, rules, .. } = alerting(app)?;
    let number: Number = number.parse()?;
    let mut once = Once::default();
    let mut test = |state: &mut State| {
        let alerts = &mut state.alerts;
        if let Some(told) = once.done(alerts) {
            return told;
        }
        let now = OffsetDateTime::now_utc();
        let to = Audience::One(alerts.recipient_with(&number)?);
        let told = Some(alerts.notify(rules, NoticeKind::Test, wording.test(), to, now));
        once.note(told, &told);
        told
    };
    let told = app
        .keeper
        .change_by(Some(deadline), |state| Ok::<_, ApiError>(test(state)))
        .await?;
    let outcome = match told.map(|told| told.sms) {
        Some(Queueing::Queued) => TestOutcome::Queued,
        Some(Queueing::Limit) => TestOutcome::Limit,
        Some(Queueing::NoRecipients) | None => TestOutcome::NotListed,
    };
    if let Some(told) = &told {
        log(told);
        let Caller { id, name, kind } = caller;
        let (notice, by_kind) = (told.notice, audit::name(kind));
        tracing::info!(
            action = "test_recipient",
            notice,
            by = name,
            by_id = id,
            by_kind,
            "audit"
        );
    }
    Ok(TestAnswer { outcome })
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::PathBuf, time::Duration};

    use super::*;
    use crate::{
        alerts::Rules,
        config::Provider,
        state::testing::person,
        stops::{Kind, Resource},
        wording::{Language, Wording},
    };

    const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn alerting(max_per_hour: usize) -> Alerting {
        Alerting {
            provider: Provider::File(PathBuf::new()),
            wording: Wording {
                name: "North".into(),
                language: Language::English,
            },
            rules: Rules { max_per_hour },
        }
    }

    fn id(name: &str) -> String {
        format!("/subscriptions/s1/resourcegroups/rg/providers/p/t/{name}")
    }

    /// A Hammer with somebody on its list that was told to stop these.
    fn stopping(names: &[&str]) -> State {
        let mut state = State::default();
        let added = state
            .alerts
            .add_recipient("Ada", "+447700900001", &person(), NOW);
        added.expect("a recipient");
        let resource = |name: &&str| Resource {
            id: id(name),
            kind: Kind::ContainerApp,
            subscription: "shop".into(),
        };
        let found = names.iter().map(resource).collect();
        state.order_stop(found, &BTreeMap::new(), HOUR, &person(), "attack", NOW);
        state
    }

    fn said(state: &State, name: &str) -> Said {
        state.stopped[&id(name)].said
    }

    fn kinds(told: &[Told]) -> Vec<(NoticeKind, Queueing)> {
        told.iter().map(|told| (told.kind, told.sms)).collect()
    }

    #[test]
    fn trouble_that_cannot_be_told_is_owed_until_it_can() {
        let alerting = alerting(1);
        let mut state = stopping(&["app", "web"]);
        let troubles = Troubles {
            stuck: vec![id("app")],
            runs_again: vec![id("web")],
        };
        // the hour is used up
        let stop = (NoticeKind::Stop, &person(), "attack");
        let ids = [id("app"), id("web")];
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let told = tell_order(Some(&alerting), &mut state.alerts, stop, &ids, NOW);
        assert_eq!(told.map(|told| told.sms), Some(Queueing::Queued));

        let seen = state.clone();
        assert_eq!(troubles.clone().untold(&alerting, &state, NOW), troubles);
        let told = tell_troubles(Some(&alerting), &mut state, &seen, &troubles, NOW);
        let limit = [
            (NoticeKind::Stuck, Queueing::Limit),
            (NoticeKind::RunsAgain, Queueing::Limit),
        ];
        assert_eq!(kinds(&told), limit);
        assert_eq!(said(&state, "app").stuck, Telling::Owed);
        assert_eq!(said(&state, "web").runs_again, Telling::Owed);
        // while nothing can be sent, nothing more is written down, whoever looks and however often
        let soon = NOW + HOUR / 2;
        assert!(troubles.clone().untold(&alerting, &state, soon).is_empty());
        let seen = state.clone();
        let again = tell_troubles(Some(&alerting), &mut state, &seen, &troubles, soon);
        assert!(again.is_empty());

        // After the hour there is room for one notice. The other trouble stays owed.
        let later = NOW + HOUR;
        assert_eq!(troubles.clone().untold(&alerting, &state, later), troubles);
        let told = tell_troubles(Some(&alerting), &mut state, &seen, &troubles, later);
        let one = [
            (NoticeKind::Stuck, Queueing::Queued),
            (NoticeKind::RunsAgain, Queueing::Limit),
        ];
        assert_eq!(kinds(&told), one);
        assert_eq!(said(&state, "app").stuck, Telling::Yes);
        assert_eq!(said(&state, "web").runs_again, Telling::Owed);
        let still = troubles.clone().untold(&alerting, &state, later);
        assert!(still.is_empty());
        let last = NOW + 2 * HOUR;
        let owed = Troubles {
            stuck: Vec::new(),
            runs_again: vec![id("web")],
        };
        assert_eq!(troubles.clone().untold(&alerting, &state, last), owed);
        let seen = state.clone();
        let told = tell_troubles(Some(&alerting), &mut state, &seen, &owed, last);
        assert_eq!(kinds(&told), [(NoticeKind::RunsAgain, Queueing::Queued)]);
        assert_eq!(said(&state, "web").runs_again, Telling::Yes);
        // told is told
        assert!(
            troubles
                .clone()
                .untold(&alerting, &state, last + HOUR)
                .is_empty()
        );
    }

    #[test]
    fn trouble_about_an_entry_somebody_called_about_since_is_left_out() {
        let alerting = alerting(20);
        let mut state = stopping(&["app"]);
        let seen = state.clone();
        let troubles = Troubles {
            stuck: vec![id("app")],
            runs_again: Vec::new(),
        };
        // a start came in between: what the worker saw is another matter
        let which = crate::stops::Which::All;
        state.order_start(&which, &person(), "over", NOW);
        let told = tell_troubles(Some(&alerting), &mut state, &seen, &troubles, NOW);
        assert!(told.is_empty());
        assert!(state.alerts.notices.is_empty());
        // a Hammer that tells nobody writes nothing down
        let mut state = stopping(&["app"]);
        let seen = state.clone();
        assert!(tell_troubles(None, &mut state, &seen, &troubles, NOW).is_empty());
        assert_eq!(said(&state, "app"), Said::default());
    }

    #[test]
    fn a_change_that_is_made_again_finds_its_notice() {
        let alerting = alerting(20);
        let mut state = stopping(&["app"]);
        let stop = (NoticeKind::Stop, &person(), "attack");
        let told = tell_order(Some(&alerting), &mut state.alerts, stop, &["app"], NOW);
        let mut once = Once::default();
        assert_eq!(once.done(&state.alerts), None::<u8>);
        once.note(told, &7_u8);
        assert_eq!(once.done(&state.alerts), Some(7));
        // the write did not get through: the notice of that number is another one's, or there is none
        let mut other = State::default();
        assert_eq!(once.done(&other.alerts), None);
        let start = (NoticeKind::Start, &person(), "over");
        tell_order(Some(&alerting), &mut other.alerts, start, &["app"], NOW);
        assert_eq!(once.done(&other.alerts), None);
        // a run that told nobody has nothing to find
        once.note(None, &8);
        assert_eq!(once.done(&state.alerts), None);
    }
}
