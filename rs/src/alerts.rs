//! Whom Hammer tells by SMS, about what, and how far every message got.
//!
//! The people on the list are told in two cases: something was stopped or started, and somebody who would stop
//! something cannot and opens an alert. Hammer also tells them what it notices itself about what it stopped. What is
//! to be told is a `Notice` with one `Message` for every recipient. A call writes the notice down together with its
//! change; `outbox` sends the messages.
//!
//! An order to Azure can be given twice, an SMS cannot. So an instance marks a message as its own in the file
//! before it sends (`Alerts::claim`), for a while: if it dies in between, another one sends after that time. Rather
//! twice than never holds only for this rest.
//!
//! Everything here is a plain function of the state and the time.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    str::FromStr,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    bans::{self, CallError},
    state::{Caller, keep, one_line},
};

/// An SMS has 160 characters, or 70 with a character outside its alphabet; a longer text is sent in parts.
pub const MAX_TEXT: usize = 300;
pub const MAX_KEY: usize = 40;
pub const MAX_RECIPIENTS: usize = 20;
pub const MAX_RECIPIENT_NAME: usize = 60;
/// So many alerts can be open at once: enough for every case of a bad night, and a bound for the file.
pub const MAX_OPEN: usize = 100;
/// So many notices stay in the file, the latest ones.
const MAX_NOTICES: usize = 500;
/// The limit of an hour can be no higher than this: all notices that count towards it have to stay in the file.
pub const MOST_PER_HOUR: usize = 200;
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Why a call as a whole is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AlertError {
    #[error("{0}")]
    Reason(#[from] CallError),
    #[error("Say what the people on the list have to know: a text is required.")]
    NoText,
    #[error("The text is longer than {MAX_TEXT} characters.")]
    LongText,
    #[error(
        "A key is 1 to {MAX_KEY} letters, digits and the characters - _ . : # /, such as the number of a case."
    )]
    Key,
    #[error(
        "A number is written in the international form: + and 8 to 15 digits, such as +447700900123."
    )]
    Number,
    #[error("A name is required, of at most {MAX_RECIPIENT_NAME} characters.")]
    Name,
    #[error("The list is full: it holds at most {MAX_RECIPIENTS} recipients.")]
    ListFull,
    #[error(
        "{MAX_OPEN} alerts are open, and that is as many as there can be: end those that are over."
    )]
    TooMany,
}

/// A mobile number in the international form: `+` and 8 to 15 digits.
///
/// It is somebody's personal data. It does not print itself, so that it reaches no log by a slip; only the provider
/// and the list of recipients read it (`as_str`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Number(String);

impl Number {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Number {
    type Err = AlertError;

    /// People write numbers with spaces.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let written: String = text.chars().filter(|c| *c != ' ').collect();
        let digits = written.strip_prefix('+').ok_or(AlertError::Number)?;
        let is_number = (8..=15).contains(&digits.len())
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && !digits.starts_with('0');
        if is_number {
            Ok(Self(written))
        } else {
            Err(AlertError::Number)
        }
    }
}

impl TryFrom<String> for Number {
    type Error = AlertError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Number> for String {
    fn from(number: Number) -> Self {
        number.0
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Number")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipient {
    pub name: String,
    pub number: Number,
    pub added_by: Caller,
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
}

/// What a notice is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Stop,
    Start,
    Alert,
    AlertEnded,
    /// Something does not stop or start.
    Stuck,
    /// A call to stop something again was dropped: nobody saw in time whether it runs.
    Unseen,
    /// Somebody started what Hammer stopped.
    RunsAgain,
    /// To find out whether a number is right.
    Test,
}

/// What became of a notice when it was written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Queueing {
    /// Its messages are sent.
    Queued,
    /// Nothing is sent: too many notices in the last hour.
    Limit,
    /// Nothing is sent: nobody is on the list.
    NoRecipients,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// It is to be sent.
    Queued,
    /// The provider took it. Whether it arrived is not known, or not yet.
    Sent,
    Delivered,
    Failed,
}

/// Why a message failed for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The provider did not take it.
    Refused,
    /// The provider took it and could not deliver it.
    Undelivered,
    /// The provider did not answer, at every attempt.
    NoAnswer,
    /// The recipient was taken off the list before it was sent.
    Removed,
    /// It could not be sent in time, and what it says is old by now.
    Late,
}

/// The mark of the instance that sends a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub by: String,
    /// After this time another instance may send.
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}

/// One SMS to one recipient. The number stays in the list of recipients alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The ID of the recipient.
    pub to: u32,
    pub stage: Stage,
    /// How often an instance set out to send it.
    #[serde(default)]
    pub attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<Claim>,
    /// After a failed attempt: not before this time.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub retry_at: Option<OffsetDateTime>,
    /// What the provider calls the message, for as long as its delivery is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub sent_at: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// The number the provider gives the failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
}

impl Message {
    const fn queued(to: u32) -> Self {
        Self {
            to,
            stage: Stage::Queued,
            attempts: 0,
            claim: None,
            retry_at: None,
            id: None,
            sent_at: None,
            why: None,
            code: None,
        }
    }

    fn fail(&mut self, why: Why, code: Option<u32>) {
        self.stage = Stage::Failed;
        self.claim = None;
        self.retry_at = None;
        self.id = None;
        self.why = Some(why);
        self.code = code;
    }
}

/// One occasion to tell the people on the list: one text, and a message for each of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub id: u64,
    pub kind: NoticeKind,
    pub text: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub sms: Queueing,
    #[serde(default)]
    pub messages: Vec<Message>,
    /// The log was told that a message of this notice did not reach its recipient.
    #[serde(default)]
    pub alarmed: bool,
}

/// How far the messages of a notice got. It names nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub sms: Queueing,
    pub recipients: usize,
    /// Not sent yet.
    pub pending: usize,
    /// The provider took them; whether they arrived is not known, or not yet.
    pub sent: usize,
    pub delivered: usize,
    pub failed: usize,
}

impl Tally {
    /// Of a notice nothing was sent of.
    pub const fn unsent(sms: Queueing) -> Self {
        Self {
            sms,
            recipients: 0,
            pending: 0,
            sent: 0,
            delivered: 0,
            failed: 0,
        }
    }
}

impl Notice {
    pub fn tally(&self) -> Tally {
        let count = |stage: Stage| {
            self.messages
                .iter()
                .filter(|message| message.stage == stage)
                .count()
        };
        Tally {
            sms: self.sms,
            recipients: self.messages.len(),
            pending: count(Stage::Queued),
            sent: count(Stage::Sent),
            delivered: count(Stage::Delivered),
            failed: count(Stage::Failed),
        }
    }
}

/// An alert somebody opened: the people on the list were asked to come.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    /// What was sent.
    pub text: String,
    pub reason: String,
    pub by: Caller,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    /// The notice that told the list.
    pub notice: u64,
    /// Whether the list was told. An alert nobody was told about does not stand in the way of a new one with its
    /// key, and nobody is told that it is over.
    pub sms: Queueing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastAlert {
    pub key: String,
    #[serde(flatten)]
    pub alert: Alert,
    #[serde(with = "time::serde::rfc3339")]
    pub ended_at: OffsetDateTime,
    pub ended_by: Caller,
    pub end_reason: String,
    /// The notice that told the list that it is over. Nothing when the list was never told about the alert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_notice: Option<u64>,
}

/// What the operator sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// So many notices are sent in an hour. It bounds what a loop of calls can cost.
    pub max_per_hour: usize,
}

/// How the messages are sent.
#[derive(Debug, Clone, Copy)]
pub struct Sending {
    /// So long a message is the sending instance's own.
    pub claim: Duration,
    /// So long a message waits after its first failed attempt, and twice as long after every further one.
    pub retry: Duration,
    /// After so many attempts without an answer of the provider a message has failed.
    pub attempts: u32,
    /// For so long after a message was sent the provider is asked whether it arrived.
    pub ask_for: Duration,
    /// So long a request to the provider may take. A host the network does not let through shows as this, not as
    /// a refusal.
    pub takes: Duration,
    /// So long after its notice a message is still sent. What waited longer, because Hammer did not run or did not
    /// send, says something old: it fails instead.
    pub fresh: Duration,
}

/// Which message is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageKey {
    pub notice: u64,
    pub to: u32,
}

/// A message this instance is to send now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub key: MessageKey,
    pub number: Number,
    pub text: String,
}

/// What the provider said about a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It took the message and calls it so.
    Accepted {
        id: String,
    },
    /// It does not take the message, and will not take it later.
    Refused {
        code: Option<u32>,
    },
    /// It did not answer, or failed itself: nobody knows whether the message is on its way.
    Unanswered,
    Delivered,
    Undelivered {
        code: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Accepted,
    Delivered,
    Failed { why: Why, code: Option<u32> },
}

/// What became of a message, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub key: MessageKey,
    pub kind: NoticeKind,
    pub step: Step,
}

/// A notice with a message that did not reach its recipient, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub notice: u64,
    pub kind: NoticeKind,
    pub why: Why,
    pub code: Option<u32>,
}

/// What became of a notice when it was written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    pub notice: u64,
    pub kind: NoticeKind,
    pub at: OffsetDateTime,
    pub sms: Queueing,
    /// How many messages are sent.
    pub recipients: usize,
    /// It is the first notice in an hour that is not sent because of the limit: the log is told once.
    pub is_new_limit: bool,
}

/// Who gets a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everybody on the list.
    All,
    /// The recipient with this ID.
    One(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenOutcome {
    Opened,
    /// An alert with this key is open and the list was told about it: nothing was changed and nothing sent.
    AlreadyOpen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub key: String,
    pub outcome: OpenOutcome,
    pub told: Option<Told>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndOutcome {
    Ended,
    /// No alert with this key is open.
    NotOpen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub key: String,
    pub outcome: EndOutcome,
    pub told: Option<Told>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AddOutcome {
    Added,
    /// The number is on the list, under the name the answer gives.
    Already,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub outcome: AddOutcome,
    pub id: u32,
    pub name: String,
}

/// Whom Hammer tells, the alerts, and what was told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alerts {
    /// By their IDs. An ID is never given twice.
    #[serde(default)]
    pub recipients: BTreeMap<u32, Recipient>,
    /// The open alerts, by their keys.
    #[serde(default)]
    pub open: BTreeMap<String, Alert>,
    /// The alerts that ended, the oldest first.
    #[serde(default)]
    pub past: VecDeque<PastAlert>,
    /// What was told, the oldest first.
    #[serde(default)]
    pub notices: VecDeque<Notice>,
    /// The IDs given last.
    #[serde(default)]
    pub last_recipient: u32,
    #[serde(default)]
    pub last_notice: u64,
}

/// The key of an alert as it is kept.
pub fn key(text: &str) -> Result<String, AlertError> {
    let key = text.trim();
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_.:#/".contains(c);
    if key.is_empty() || key.len() > MAX_KEY || !key.chars().all(is_plain) {
        return Err(AlertError::Key);
    }
    Ok(key.to_owned())
}

/// The text of an alert as it is sent.
pub fn text(text: &str) -> Result<String, AlertError> {
    match one_line(text, MAX_TEXT) {
        None => Err(AlertError::LongText),
        Some(text) if text.is_empty() => Err(AlertError::NoText),
        Some(text) => Ok(text),
    }
}

impl Alerts {
    /// Whether nothing was ever written here: then the file is as it was before there were alerts.
    pub fn is_untouched(&self) -> bool {
        *self == Self::default()
    }

    pub fn notice(&self, id: u64) -> Option<&Notice> {
        self.notices.iter().find(|notice| notice.id == id)
    }

    /// Whether this notice is in the file: then the change that wrote it down got through.
    pub fn has(&self, told: &Told) -> bool {
        let written = self.notice(told.notice);
        written.is_some_and(|notice| notice.kind == told.kind && notice.at == told.at)
    }

    /// The ID of the recipient with this number.
    pub fn recipient_with(&self, number: &Number) -> Option<u32> {
        let mut all = self.recipients.iter();
        all.find_map(|(id, known)| (known.number == *number).then_some(*id))
    }

    /// The last message to this recipient, with what it was about and when.
    pub fn last_message(&self, recipient: u32) -> Option<(&Notice, &Message)> {
        self.notices.iter().rev().find_map(|notice| {
            let mut messages = notice.messages.iter();
            let message = messages.find(|message| message.to == recipient)?;
            Some((notice, message))
        })
    }

    pub fn add_recipient(
        &mut self,
        name: &str,
        number: &str,
        caller: &Caller,
        now: OffsetDateTime,
    ) -> Result<Added, AlertError> {
        let number: Number = number.parse()?;
        let name = one_line(name, MAX_RECIPIENT_NAME).filter(|name| !name.is_empty());
        let name = name.ok_or(AlertError::Name)?;
        if let Some(id) = self.recipient_with(&number) {
            return Ok(Added {
                outcome: AddOutcome::Already,
                id,
                name: self.recipients[&id].name.clone(),
            });
        }
        if self.recipients.len() >= MAX_RECIPIENTS {
            return Err(AlertError::ListFull);
        }
        self.last_recipient += 1;
        let id = self.last_recipient;
        let recipient = Recipient {
            name: name.clone(),
            number,
            added_by: caller.clone(),
            added_at: now,
        };
        self.recipients.insert(id, recipient);
        Ok(Added {
            outcome: AddOutcome::Added,
            id,
            name,
        })
    }

    /// Takes the recipient with this number off the list. Returns its ID, or nothing when it was not on it. What
    /// was not sent to it yet is not sent any more.
    pub fn remove_recipient(&mut self, number: &str) -> Result<Option<u32>, AlertError> {
        let number: Number = number.parse()?;
        let id = self.recipient_with(&number);
        if let Some(id) = id {
            self.recipients.remove(&id);
        }
        Ok(id)
    }

    /// How many notices of the last hour became this.
    fn recent(&self, sms: Queueing, now: OffsetDateTime) -> usize {
        let lately = |notice: &&Notice| notice.at + HOUR > now && notice.sms == sms;
        self.notices.iter().filter(lately).count()
    }

    /// What becomes of a notice now, with or without somebody to send it to.
    fn queueing(&self, rules: &Rules, has_recipients: bool, now: OffsetDateTime) -> Queueing {
        if !has_recipients {
            Queueing::NoRecipients
        } else if self.recent(Queueing::Queued, now) >= rules.max_per_hour {
            Queueing::Limit
        } else {
            Queueing::Queued
        }
    }

    /// Whether a notice to the list would be sent now.
    pub fn would_send(&self, rules: &Rules, now: OffsetDateTime) -> bool {
        self.queueing(rules, !self.recipients.is_empty(), now) == Queueing::Queued
    }

    /// Writes down that the list is to be told. Above the limit of the hour, and without anybody on the list,
    /// the notice is written down and nothing is sent.
    pub fn notify(
        &mut self,
        rules: &Rules,
        kind: NoticeKind,
        text: String,
        to: Audience,
        now: OffsetDateTime,
    ) -> Told {
        let recipients: Vec<u32> = match to {
            Audience::All => self.recipients.keys().copied().collect(),
            Audience::One(id) => {
                let known = self.recipients.contains_key(&id);
                known.then_some(id).into_iter().collect()
            }
        };
        let sms = self.queueing(rules, !recipients.is_empty(), now);
        let is_new_limit = sms == Queueing::Limit && self.recent(Queueing::Limit, now) == 0;
        let messages: Vec<Message> = if sms == Queueing::Queued {
            recipients.into_iter().map(Message::queued).collect()
        } else {
            Vec::new()
        };
        self.last_notice += 1;
        let told = Told {
            notice: self.last_notice,
            kind,
            at: now,
            sms,
            recipients: messages.len(),
            is_new_limit,
        };
        self.notices.push_back(Notice {
            id: told.notice,
            kind,
            text,
            at: now,
            sms,
            messages,
            alarmed: false,
        });
        // The oldest notices go, apart from those that count towards the limit of the hour and those with something
        // left to send: many calls in a row may neither make room under the limit nor drop a message.
        while self.notices.len() > MAX_NOTICES {
            let stays = |notice: &Notice| {
                let counts = notice.sms == Queueing::Queued && notice.at + HOUR > now;
                let mut messages = notice.messages.iter();
                counts || messages.any(|message| message.stage == Stage::Queued)
            };
            let Some(place) = self.notices.iter().position(|notice| !stays(notice)) else {
                break;
            };
            self.notices.remove(place);
        }
        told
    }

    /// Opens an alert and tells the list. An alert with this key that is open stays as it is: nobody is told twice.
    /// One nobody was told about, because of the limit or an empty list, is no obstacle: the new one takes its
    /// place. `sms` makes the text of the message from the text of the caller.
    pub fn open(
        &mut self,
        rules: &Rules,
        wish: Wish<'_>,
        sms: impl FnOnce(&str) -> String,
        caller: &Caller,
        now: OffsetDateTime,
    ) -> Result<Opened, AlertError> {
        let key = key(wish.key)?;
        let text = text(wish.text)?;
        let reason = bans::reason(wish.reason)?;
        let known = self.open.get(&key);
        if known.is_some_and(|alert| alert.sms == Queueing::Queued) {
            return Ok(Opened {
                key,
                outcome: OpenOutcome::AlreadyOpen,
                told: None,
            });
        }
        if known.is_none() && self.open.len() >= MAX_OPEN {
            return Err(AlertError::TooMany);
        }
        let told = self.notify(rules, NoticeKind::Alert, sms(&text), Audience::All, now);
        let alert = Alert {
            text,
            reason,
            by: caller.clone(),
            opened_at: now,
            notice: told.notice,
            sms: told.sms,
        };
        self.open.insert(key.clone(), alert);
        Ok(Opened {
            key,
            outcome: OpenOutcome::Opened,
            told: Some(told),
        })
    }

    /// Ends an alert and tells the list that it is over, unless it was never told about the alert. `sms` makes the
    /// text of the message from the key and the reason.
    pub fn end(
        &mut self,
        rules: &Rules,
        key_text: &str,
        reason: &str,
        sms: impl FnOnce(&str, &str) -> String,
        caller: &Caller,
        now: OffsetDateTime,
    ) -> Result<Ended, AlertError> {
        let key = key(key_text)?;
        let reason = bans::reason(reason)?;
        let Some(alert) = self.open.remove(&key) else {
            return Ok(Ended {
                key,
                outcome: EndOutcome::NotOpen,
                told: None,
            });
        };
        let was_told = alert.sms == Queueing::Queued;
        let told = was_told.then(|| {
            let text = sms(&key, &reason);
            self.notify(rules, NoticeKind::AlertEnded, text, Audience::All, now)
        });
        let past = PastAlert {
            key: key.clone(),
            alert,
            ended_at: now,
            ended_by: caller.clone(),
            end_reason: reason,
            end_notice: told.map(|told| told.notice),
        };
        keep(&mut self.past, past);
        Ok(Ended {
            key,
            outcome: EndOutcome::Ended,
            told,
        })
    }

    /// Whether a message waits to be sent.
    pub fn has_queued(&self) -> bool {
        let mut messages = self.notices.iter().flat_map(|notice| &notice.messages);
        messages.any(|message| message.stage == Stage::Queued)
    }

    /// Marks messages that are due as the ones of this instance, so that no other one sends them meanwhile; with
    /// those it has marked already, at most `most`. A message another instance marked is taken over when its time
    /// is over: that instance may have died. Returns what failed without being sent.
    pub fn claim(
        &mut self,
        me: &str,
        sending: Sending,
        most: usize,
        now: OffsetDateTime,
    ) -> Vec<Event> {
        let Self {
            recipients,
            notices,
            ..
        } = self;
        let is_live = |claim: &Claim| claim.until > now;
        let is_mine = |message: &&Message| {
            let claim = message.claim.as_ref();
            message.stage == Stage::Queued
                && claim.is_some_and(|claim| claim.by == me && is_live(claim))
        };
        let messages = notices.iter().flat_map(|notice| &notice.messages);
        let mut room = most.saturating_sub(messages.filter(is_mine).count());
        let mut events = Vec::new();
        for notice in notices {
            let is_old = notice.at + sending.fresh <= now;
            for place in 0..notice.messages.len() {
                let message = &mut notice.messages[place];
                let is_taken = message.claim.as_ref().is_some_and(is_live);
                if message.stage != Stage::Queued || is_taken {
                    continue;
                }
                let waits = message.retry_at.is_some_and(|at| at > now);
                let why = if !recipients.contains_key(&message.to) {
                    Why::Removed
                } else if is_old {
                    Why::Late
                } else if waits {
                    continue;
                } else if message.attempts >= sending.attempts {
                    // whoever set out for the last time did not write down what came of it
                    Why::NoAnswer
                } else {
                    if room > 0 {
                        room -= 1;
                        message.attempts += 1;
                        message.retry_at = None;
                        message.claim = Some(Claim {
                            by: me.to_owned(),
                            until: now + sending.claim,
                        });
                    }
                    continue;
                };
                events.push(fail(notice, place, why, None));
            }
        }
        events
    }

    /// The messages this instance marked and may still send at this time.
    pub fn claimed_by(&self, me: &str, at: OffsetDateTime) -> Vec<Outgoing> {
        let mut outgoing = Vec::new();
        for notice in &self.notices {
            for message in &notice.messages {
                let is_mine = |claim: &&Claim| claim.by == me && claim.until > at;
                let is_mine = message.claim.as_ref().filter(is_mine).is_some();
                let recipient = self.recipients.get(&message.to);
                let Some(recipient) =
                    recipient.filter(|_| is_mine && message.stage == Stage::Queued)
                else {
                    continue;
                };
                outgoing.push(Outgoing {
                    key: MessageKey {
                        notice: notice.id,
                        to: message.to,
                    },
                    number: recipient.number.clone(),
                    text: notice.text.clone(),
                });
            }
        }
        outgoing
    }

    /// The messages the provider took and that it is still asked about, with what it calls them.
    pub fn awaited(&self, sending: Sending, now: OffsetDateTime) -> Vec<(MessageKey, String)> {
        let mut awaited = Vec::new();
        for notice in &self.notices {
            for message in &notice.messages {
                let is_asked = message.stage == Stage::Sent
                    && message.sent_at.is_some_and(|at| at + sending.ask_for > now);
                if let Some(id) = message.id.as_ref().filter(|_| is_asked) {
                    let key = MessageKey {
                        notice: notice.id,
                        to: message.to,
                    };
                    awaited.push((key, id.clone()));
                }
            }
        }
        awaited
    }

    /// Writes down what the provider said to this instance. What another instance wrote down before stays, and a
    /// message another instance took over meanwhile is that one's: only that the provider took it is written down
    /// whoever sent it.
    pub fn record(
        &mut self,
        me: &str,
        results: &[(MessageKey, Outcome)],
        sending: Sending,
        now: OffsetDateTime,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        for (key, outcome) in results {
            let notices = self.notices.iter_mut();
            let Some(notice) = notices.into_iter().find(|notice| notice.id == key.notice) else {
                continue;
            };
            let messages = notice.messages.iter();
            let Some(place) = messages
                .into_iter()
                .position(|message| message.to == key.to)
            else {
                continue;
            };
            let message = &mut notice.messages[place];
            let is_mine = message.claim.as_ref().is_some_and(|claim| claim.by == me);
            let step = match (message.stage, outcome) {
                (Stage::Queued, Outcome::Accepted { id }) => {
                    message.stage = Stage::Sent;
                    message.id = Some(id.clone());
                    message.sent_at = Some(now);
                    message.claim = None;
                    message.retry_at = None;
                    Step::Accepted
                }
                (Stage::Queued, Outcome::Refused { code }) if is_mine => {
                    events.push(fail(notice, place, Why::Refused, *code));
                    continue;
                }
                (Stage::Queued, Outcome::Unanswered) if is_mine => {
                    if message.attempts >= sending.attempts {
                        events.push(fail(notice, place, Why::NoAnswer, None));
                        continue;
                    }
                    let doubled = 2_u32.saturating_pow(message.attempts.saturating_sub(1));
                    message.retry_at = Some(now + sending.retry.saturating_mul(doubled));
                    message.claim = None;
                    continue;
                }
                (Stage::Sent, Outcome::Delivered) => {
                    message.stage = Stage::Delivered;
                    message.id = None;
                    Step::Delivered
                }
                (Stage::Sent, Outcome::Undelivered { code }) => {
                    events.push(fail(notice, place, Why::Undelivered, *code));
                    continue;
                }
                _ => continue,
            };
            events.push(Event {
                key: *key,
                kind: notice.kind,
                step,
            });
        }
        events
    }

    /// The notices with a message that did not reach its recipient and that the log was not told about.
    pub fn unalarmed(&self) -> Vec<Failure> {
        let failure = |notice: &Notice| {
            // whoever was taken off the list was not to be reached
            let is_lost = |message: &&Message| {
                message.stage == Stage::Failed && message.why != Some(Why::Removed)
            };
            let message = notice.messages.iter().find(is_lost)?;
            Some(Failure {
                notice: notice.id,
                kind: notice.kind,
                why: message.why?,
                code: message.code,
            })
        };
        let open = self.notices.iter().filter(|notice| !notice.alarmed);
        open.filter_map(failure).collect()
    }

    /// Writes down that the log was told about these notices.
    pub fn note_alarmed(&mut self, notices: &[u64]) {
        for notice in &mut self.notices {
            notice.alarmed |= notices.contains(&notice.id);
        }
    }
}

/// A message has failed for good.
fn fail(notice: &mut Notice, place: usize, why: Why, code: Option<u32>) -> Event {
    let message = &mut notice.messages[place];
    message.fail(why, code);
    Event {
        key: MessageKey {
            notice: notice.id,
            to: message.to,
        },
        kind: notice.kind,
        step: Step::Failed { why, code },
    }
}

/// What a call asks for that opens an alert.
#[derive(Debug, Clone, Copy)]
pub struct Wish<'a> {
    pub key: &'a str,
    pub text: &'a str,
    pub reason: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{application, person};

    const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const MINUTE: Duration = Duration::from_secs(60);
    const SENDING: Sending = Sending {
        claim: MINUTE,
        retry: MINUTE,
        attempts: 3,
        ask_for: Duration::from_secs(30 * 60),
        takes: Duration::from_secs(15),
        fresh: HOUR,
    };
    const WAVE: usize = 8;
    const RULES: Rules = Rules { max_per_hour: 3 };
    const ADA: &str = "+447700900001";
    const BEN: &str = "+447700900002";

    fn listed(numbers: &[&str]) -> Alerts {
        let mut alerts = Alerts::default();
        for number in numbers {
            let added = alerts.add_recipient("Somebody", number, &person(), NOW);
            assert_eq!(added.expect("a recipient").outcome, AddOutcome::Added);
        }
        alerts
    }

    fn tell(alerts: &mut Alerts, now: OffsetDateTime) -> Told {
        alerts.notify(&RULES, NoticeKind::Stop, "stop".into(), Audience::All, now)
    }

    fn wish<'a>(key: &'a str, text: &'a str) -> Wish<'a> {
        Wish {
            key,
            text,
            reason: "an attack gets through",
        }
    }

    fn open(alerts: &mut Alerts, key: &str, text: &str) -> Result<Opened, AlertError> {
        let sms = |text: &str| format!("north: {text}");
        alerts.open(&RULES, wish(key, text), sms, &application(), NOW)
    }

    fn key_of(notice: u64, to: u32) -> MessageKey {
        MessageKey { notice, to }
    }

    fn stages(alerts: &Alerts, notice: u64) -> Vec<Stage> {
        let notice = alerts.notice(notice).expect("a notice");
        notice
            .messages
            .iter()
            .map(|message| message.stage)
            .collect()
    }

    #[test]
    fn a_number_is_written_in_the_international_form() {
        let read = |text: &str| text.parse::<Number>().map(String::from);
        assert_eq!(read("+447700900123").as_deref(), Ok("+447700900123"));
        assert_eq!(read("+44 7700 900 123").as_deref(), Ok("+447700900123"));
        for wrong in [
            "",
            "07700900123",
            "+0447700900123",
            "+4477",
            "+4477009001234567",
            "+44-7700-900123",
            "+44 7700 90012x",
            "++447700900123",
            "+44\u{a0}7700900123",
        ] {
            assert_eq!(read(wrong), Err(AlertError::Number), "{wrong}");
        }
        // it does not print itself
        let number: Number = ADA.parse().expect("a number");
        assert_eq!(format!("{number:?}"), "Number");
        // and a file that holds something else is not read
        assert!(serde_json::from_str::<Number>(r#""+44""#).is_err());
        assert!(serde_json::from_str::<Number>(&format!("\"{ADA}\"")).is_ok());
    }

    #[test]
    fn the_list_holds_every_number_once() {
        let mut alerts = Alerts::default();
        let ada = alerts.add_recipient(" Ada\nExample ", ADA, &person(), NOW);
        let ada = ada.expect("a recipient");
        assert_eq!((ada.outcome, ada.id), (AddOutcome::Added, 1));
        assert_eq!(ada.name, "Ada Example");
        // the same number, written with spaces and under another name
        let again = alerts.add_recipient("Somebody else", "+44 7700 900001", &person(), NOW);
        let again = again.expect("an answer");
        assert_eq!((again.outcome, again.id), (AddOutcome::Already, 1));
        assert_eq!(again.name, "Ada Example");
        assert_eq!(alerts.recipients.len(), 1);
        for (name, number, expected) in [
            ("", BEN, AlertError::Name),
            ("\u{200b}", BEN, AlertError::Name),
            ("Ben", "0770", AlertError::Number),
        ] {
            let refused = alerts.add_recipient(name, number, &person(), NOW);
            assert_eq!(refused, Err(expected));
        }
        assert_eq!(alerts.remove_recipient(BEN), Ok(None));
        assert_eq!(alerts.remove_recipient(ADA), Ok(Some(1)));
        assert_eq!(
            alerts.remove_recipient("no number"),
            Err(AlertError::Number)
        );
        // an ID is not given twice
        let ben = alerts.add_recipient("Ben", BEN, &person(), NOW);
        assert_eq!(ben.expect("a recipient").id, 2);
    }

    #[test]
    fn the_list_has_room_for_so_many() {
        let mut alerts = Alerts::default();
        for place in 0..MAX_RECIPIENTS {
            let number = format!("+4477009001{place:02}");
            assert!(
                alerts
                    .add_recipient("Somebody", &number, &person(), NOW)
                    .is_ok()
            );
        }
        let one_more = alerts.add_recipient("Somebody", "+447700900999", &person(), NOW);
        assert_eq!(one_more, Err(AlertError::ListFull));
    }

    #[test]
    fn a_notice_has_a_message_for_everybody_on_the_list() {
        let mut alerts = listed(&[ADA, BEN]);
        let told = tell(&mut alerts, NOW);
        assert_eq!(
            (told.notice, told.sms, told.recipients),
            (1, Queueing::Queued, 2)
        );
        assert_eq!(stages(&alerts, 1), [Stage::Queued, Stage::Queued]);
        let only = alerts.notify(
            &RULES,
            NoticeKind::Test,
            "test".into(),
            Audience::One(2),
            NOW,
        );
        assert_eq!((only.notice, only.recipients), (2, 1));
        assert_eq!(alerts.notice(2).expect("a notice").messages[0].to, 2);
        let nobody = alerts.notify(
            &RULES,
            NoticeKind::Test,
            "test".into(),
            Audience::One(9),
            NOW,
        );
        assert_eq!(nobody.sms, Queueing::NoRecipients);
    }

    #[test]
    fn without_anybody_on_the_list_nothing_is_sent_and_that_is_said() {
        let mut alerts = Alerts::default();
        let told = tell(&mut alerts, NOW);
        assert_eq!((told.sms, told.recipients), (Queueing::NoRecipients, 0));
        assert!(!alerts.has_queued());
    }

    #[test]
    fn an_hour_has_a_limit() {
        let mut alerts = listed(&[ADA]);
        for _ in 0..RULES.max_per_hour {
            assert_eq!(tell(&mut alerts, NOW).sms, Queueing::Queued);
        }
        assert!(!alerts.would_send(&RULES, NOW + MINUTE));
        let over = tell(&mut alerts, NOW + MINUTE);
        assert_eq!((over.sms, over.recipients), (Queueing::Limit, 0));
        assert!(over.is_new_limit);
        // the log is told once, not with every notice
        assert!(!tell(&mut alerts, NOW + 2 * MINUTE).is_new_limit);
        // an hour after the first ones there is room again
        assert!(alerts.would_send(&RULES, NOW + 60 * MINUTE));
        let later = tell(&mut alerts, NOW + 60 * MINUTE);
        assert_eq!(later.sms, Queueing::Queued);
        // what was not sent does not count
        assert_eq!(tell(&mut alerts, NOW + 60 * MINUTE).sms, Queueing::Queued);
    }

    #[test]
    fn only_the_latest_notices_are_kept() {
        let mut alerts = Alerts::default();
        for _ in 0..MAX_NOTICES + 3 {
            tell(&mut alerts, NOW);
        }
        assert_eq!(alerts.notices.len(), MAX_NOTICES);
        assert_eq!(alerts.notices.front().map(|notice| notice.id), Some(4));
    }

    #[test]
    fn many_calls_make_no_room_under_the_limit() {
        let mut alerts = listed(&[ADA]);
        for _ in 0..RULES.max_per_hour {
            assert_eq!(tell(&mut alerts, NOW).sms, Queueing::Queued);
        }
        // far more calls than notices are kept: what counts towards the limit stays, and so does what is to be sent
        for _ in 0..2 * MAX_NOTICES {
            assert_eq!(tell(&mut alerts, NOW + MINUTE).sms, Queueing::Limit);
        }
        assert_eq!(alerts.notices.len(), MAX_NOTICES);
        let queued = |notice: &&Notice| notice.sms == Queueing::Queued;
        assert_eq!(
            alerts.notices.iter().filter(queued).count(),
            RULES.max_per_hour
        );
        assert!(alerts.has_queued());
        // after the hour they go like the others
        for _ in 0..MAX_NOTICES {
            tell(&mut alerts, NOW + 61 * MINUTE);
        }
        // what was not sent in all that time is given up
        let late = alerts.claim("me", SENDING, WAVE, NOW + 61 * MINUTE);
        assert_eq!(late.len(), RULES.max_per_hour);
        for _ in 0..MAX_NOTICES {
            tell(&mut alerts, NOW + 122 * MINUTE);
        }
        let old = |notice: &&Notice| notice.at == NOW;
        assert_eq!(alerts.notices.iter().filter(old).count(), 0);
        assert_eq!(alerts.notices.len(), MAX_NOTICES);
    }

    #[test]
    fn the_open_alerts_have_a_bound() {
        let mut alerts = listed(&[ADA]);
        for case in 0..MAX_OPEN {
            let opened = open(&mut alerts, &format!("case-{case}"), "text");
            assert_eq!(opened.expect("an alert").outcome, OpenOutcome::Opened);
        }
        assert_eq!(
            open(&mut alerts, "one-more", "text"),
            Err(AlertError::TooMany)
        );
        // one that is open is still found, and ending one makes room
        let again = open(&mut alerts, "case-1", "text").expect("an answer");
        assert_eq!(again.outcome, OpenOutcome::AlreadyOpen);
        let sms = |key: &str, reason: &str| format!("{key} {reason}");
        let ended = alerts.end(&RULES, "case-1", "over", sms, &person(), NOW);
        assert_eq!(ended.expect("an answer").outcome, EndOutcome::Ended);
        assert!(open(&mut alerts, "one-more", "text").is_ok());
    }

    #[test]
    fn an_open_alert_is_not_told_twice() {
        let mut alerts = listed(&[ADA]);
        let opened =
            open(&mut alerts, " A-7 ", "Attack on the shop,\ncannot stop it").expect("an alert");
        assert_eq!(
            (opened.key.as_str(), opened.outcome),
            ("A-7", OpenOutcome::Opened)
        );
        let alert = &alerts.open["A-7"];
        assert_eq!(alert.text, "Attack on the shop, cannot stop it");
        let notice = alerts.notice(alert.notice).expect("a notice");
        assert_eq!(notice.text, "north: Attack on the shop, cannot stop it");
        let again = open(&mut alerts, "A-7", "Another text").expect("an answer");
        assert_eq!(
            (again.outcome, again.told),
            (OpenOutcome::AlreadyOpen, None)
        );
        assert_eq!(alerts.notices.len(), 1);
        assert_eq!(
            alerts.open["A-7"].text,
            "Attack on the shop, cannot stop it"
        );
    }

    #[test]
    fn an_alert_nobody_was_told_about_does_not_keep_its_key() {
        let sms = |key: &str, reason: &str| format!("{key} is over: {reason}");
        // nobody is on the list
        let mut alerts = Alerts::default();
        let unheard = open(&mut alerts, "A-7", "Come").expect("an alert");
        let told = unheard.told.expect("a notice");
        assert_eq!(
            (unheard.outcome, told.sms),
            (OpenOutcome::Opened, Queueing::NoRecipients)
        );
        alerts
            .add_recipient("Ada", ADA, &person(), NOW)
            .expect("a recipient");
        let heard = open(&mut alerts, "A-7", "Come now").expect("an alert");
        let told = heard.told.expect("a notice");
        assert_eq!(
            (heard.outcome, told.sms, told.recipients),
            (OpenOutcome::Opened, Queueing::Queued, 1)
        );
        assert_eq!(
            (alerts.open.len(), alerts.open["A-7"].text.as_str()),
            (1, "Come now")
        );
        // now it is as any alert
        let again = open(&mut alerts, "A-7", "Come").expect("an answer");
        assert_eq!(again.outcome, OpenOutcome::AlreadyOpen);

        // over the limit of the hour
        let mut alerts = listed(&[ADA]);
        for _ in 0..RULES.max_per_hour {
            tell(&mut alerts, NOW);
        }
        let unheard = open(&mut alerts, "B-1", "Come").expect("an alert");
        assert_eq!(unheard.told.map(|told| told.sms), Some(Queueing::Limit));
        let still = open(&mut alerts, "B-1", "Come").expect("an alert");
        assert_eq!(
            (still.outcome, still.told.map(|told| told.sms)),
            (OpenOutcome::Opened, Some(Queueing::Limit))
        );
        // nobody learns that something is over they never heard of
        let notices = alerts.notices.len();
        let ended = alerts.end(&RULES, "B-1", "over", sms, &person(), NOW);
        let ended = ended.expect("an answer");
        assert_eq!((ended.outcome, ended.told), (EndOutcome::Ended, None));
        assert_eq!(alerts.notices.len(), notices);
        assert_eq!(alerts.past.back().map(|past| past.end_notice), Some(None));
        // and it takes no place among the open ones
        let mut alerts = Alerts::default();
        for case in 0..MAX_OPEN {
            open(&mut alerts, &format!("case-{case}"), "text").expect("an alert");
        }
        assert!(open(&mut alerts, "case-1", "text").is_ok());
        assert_eq!(
            open(&mut alerts, "one-more", "text"),
            Err(AlertError::TooMany)
        );
    }

    #[test]
    fn an_alert_needs_a_key_a_text_and_a_reason() {
        let mut alerts = listed(&[ADA]);
        let long = "x".repeat(MAX_TEXT + 1);
        let long_key = "k".repeat(MAX_KEY + 1);
        for (key, text, expected) in [
            ("", "text", AlertError::Key),
            ("two words", "text", AlertError::Key),
            ("k\u{202e}", "text", AlertError::Key),
            (long_key.as_str(), "text", AlertError::Key),
            ("A-7", " \n", AlertError::NoText),
            ("A-7", long.as_str(), AlertError::LongText),
        ] {
            assert_eq!(open(&mut alerts, key, text), Err(expected), "{key}");
        }
        let no_reason = Wish {
            reason: " ",
            ..wish("A-7", "text")
        };
        let refused = alerts.open(&RULES, no_reason, str::to_owned, &person(), NOW);
        assert_eq!(refused, Err(AlertError::Reason(CallError::NoReason)));
        assert!(alerts.open.is_empty() && alerts.notices.is_empty());
        assert!(open(&mut alerts, "CASE_1.2:#3/a", &"x".repeat(MAX_TEXT)).is_ok());
    }

    #[test]
    fn ending_an_alert_tells_the_list_and_keeps_who_did_it() {
        let mut alerts = listed(&[ADA]);
        open(&mut alerts, "A-7", "Come").expect("an alert");
        let sms = |key: &str, reason: &str| format!("{key} is over: {reason}");
        let later = NOW + MINUTE;
        let ended = alerts.end(&RULES, "A-7", "held\nnow", sms, &person(), later);
        let ended = ended.expect("an answer");
        assert_eq!(ended.outcome, EndOutcome::Ended);
        assert!(alerts.open.is_empty());
        let past = alerts.past.back().expect("a past alert");
        assert_eq!(
            (past.key.as_str(), past.end_reason.as_str(), past.ended_at),
            ("A-7", "held now", later)
        );
        assert_eq!(
            (past.alert.by.name.as_str(), past.ended_by.name.as_str()),
            ("Orchestrator", "Ada")
        );
        let end_notice = past.end_notice.expect("a notice");
        let notice = alerts.notice(end_notice).expect("a notice");
        assert_eq!(
            (notice.kind, notice.text.as_str()),
            (NoticeKind::AlertEnded, "A-7 is over: held now")
        );
        // what is not open is not ended, and nobody is told
        let again = alerts.end(&RULES, "A-7", "over", sms, &person(), later);
        let again = again.expect("an answer");
        assert_eq!((again.outcome, again.told), (EndOutcome::NotOpen, None));
        assert_eq!(alerts.notices.len(), 2);
        // the key is free again
        assert_eq!(
            open(&mut alerts, "A-7", "Again").expect("an alert").outcome,
            OpenOutcome::Opened
        );
    }

    #[test]
    fn a_message_is_sent_by_the_instance_that_marked_it() {
        let mut alerts = listed(&[ADA, BEN]);
        tell(&mut alerts, NOW);
        assert!(alerts.claim("one", SENDING, WAVE, NOW).is_empty());
        let mine = alerts.claimed_by("one", NOW);
        assert_eq!(mine.len(), 2);
        assert_eq!(
            (mine[0].key, mine[0].number.as_str(), mine[0].text.as_str()),
            (key_of(1, 1), ADA, "stop")
        );
        // another instance finds nothing to do while the mark holds
        alerts.claim("two", SENDING, WAVE, NOW + MINUTE / 2);
        assert!(alerts.claimed_by("two", NOW + MINUTE / 2).is_empty());
        let accepted = Outcome::Accepted { id: "m1".into() };
        let events = alerts.record("one", &[(key_of(1, 1), accepted.clone())], SENDING, NOW);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].step, Step::Accepted);
        assert_eq!(stages(&alerts, 1), [Stage::Sent, Stage::Queued]);
        // what is written down is not written down again
        let again = alerts.record("one", &[(key_of(1, 1), accepted)], SENDING, NOW);
        assert!(again.is_empty());
        // the instance died before it sent the second one: after the mark another one sends
        let later = NOW + MINUTE;
        assert!(alerts.claimed_by("one", later).is_empty());
        alerts.claim("two", SENDING, WAVE, later);
        let taken_over = alerts.claimed_by("two", later);
        assert_eq!(taken_over.len(), 1);
        assert_eq!(taken_over[0].key, key_of(1, 2));
    }

    #[test]
    fn so_many_messages_are_marked_at_once_and_no_more() {
        let mut alerts = listed(&[ADA, BEN]);
        for _ in 0..RULES.max_per_hour {
            tell(&mut alerts, NOW);
        }
        alerts.claim("one", SENDING, 4, NOW);
        assert_eq!(alerts.claimed_by("one", NOW).len(), 4);
        // a change that is made twice marks nothing more
        alerts.claim("one", SENDING, 4, NOW);
        assert_eq!(alerts.claimed_by("one", NOW).len(), 4);
        // what is written down makes room for the next ones
        let accepted = |message: Outgoing| (message.key, Outcome::Accepted { id: "id".into() });
        let sent: Vec<_> = alerts
            .claimed_by("one", NOW)
            .into_iter()
            .map(accepted)
            .collect();
        alerts.record("one", &sent, SENDING, NOW);
        alerts.claim("one", SENDING, 4, NOW);
        let rest = alerts.claimed_by("one", NOW);
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].key, key_of(3, 1));
        // a message whose mark is about to run out is not begun
        assert!(alerts.claimed_by("one", NOW + SENDING.claim).is_empty());
    }

    #[test]
    fn what_another_instance_took_over_is_that_ones() {
        let mut alerts = listed(&[ADA, BEN]);
        tell(&mut alerts, NOW);
        alerts.claim("one", SENDING, WAVE, NOW);
        // the first instance is slow: its marks run out, and another one sets out
        let later = NOW + SENDING.claim;
        alerts.claim("two", SENDING, WAVE, later);
        assert_eq!(alerts.claimed_by("two", later).len(), 2);
        // what the first one learns now does not undo that
        let late = [
            (key_of(1, 1), Outcome::Unanswered),
            (key_of(1, 2), Outcome::Refused { code: Some(21614) }),
        ];
        assert!(alerts.record("one", &late, SENDING, later).is_empty());
        assert_eq!(alerts.claimed_by("two", later).len(), 2);
        // but that the provider took a message counts whoever sent it: it is not sent again
        let taken = [(key_of(1, 1), Outcome::Accepted { id: "m1".into() })];
        assert_eq!(alerts.record("one", &taken, SENDING, later).len(), 1);
        assert_eq!(stages(&alerts, 1), [Stage::Sent, Stage::Queued]);
        let refused = [(key_of(1, 2), Outcome::Refused { code: Some(21614) })];
        assert_eq!(alerts.record("two", &refused, SENDING, later).len(), 1);
        assert_eq!(stages(&alerts, 1), [Stage::Sent, Stage::Failed]);
    }

    #[test]
    fn a_message_without_an_answer_is_tried_again_and_then_given_up() {
        let mut alerts = listed(&[ADA]);
        tell(&mut alerts, NOW);
        let key = key_of(1, 1);
        let unanswered = [(key, Outcome::Unanswered)];
        let mut now = NOW;
        for attempt in 1..SENDING.attempts {
            assert!(
                alerts.claim("one", SENDING, WAVE, now).is_empty(),
                "attempt {attempt}"
            );
            assert_eq!(alerts.claimed_by("one", now).len(), 1, "attempt {attempt}");
            assert!(alerts.record("one", &unanswered, SENDING, now).is_empty());
            // it waits, and longer every time
            let pause = MINUTE * 2_u32.pow(attempt - 1);
            alerts.claim("one", SENDING, WAVE, now + pause - Duration::from_secs(1));
            assert!(
                alerts.claimed_by("one", now + pause).is_empty(),
                "attempt {attempt}"
            );
            now += pause;
        }
        // the last attempt ends it at once
        alerts.claim("one", SENDING, WAVE, now);
        assert_eq!(alerts.claimed_by("one", now).len(), 1);
        let events = alerts.record("one", &unanswered, SENDING, now);
        let gave_up = Step::Failed {
            why: Why::NoAnswer,
            code: None,
        };
        assert_eq!(
            events.iter().map(|event| event.step).collect::<Vec<_>>(),
            [gave_up]
        );
        assert_eq!(stages(&alerts, 1), [Stage::Failed]);
        assert!(!alerts.has_queued());
    }

    #[test]
    fn an_instance_that_died_at_the_last_attempt_ends_it_too() {
        let mut alerts = listed(&[ADA]);
        tell(&mut alerts, NOW);
        let mut now = NOW;
        for _ in 0..SENDING.attempts {
            assert!(alerts.claim("one", SENDING, WAVE, now).is_empty());
            now += SENDING.claim;
        }
        let events = alerts.claim("two", SENDING, WAVE, now);
        let gave_up = Step::Failed {
            why: Why::NoAnswer,
            code: None,
        };
        assert_eq!(
            events.iter().map(|event| event.step).collect::<Vec<_>>(),
            [gave_up]
        );
    }

    #[test]
    fn a_message_that_waited_too_long_is_not_sent() {
        let mut alerts = listed(&[ADA, BEN]);
        tell(&mut alerts, NOW);
        // one of them waits for its next attempt
        alerts.claim("one", SENDING, 1, NOW);
        alerts.record("one", &[(key_of(1, 1), Outcome::Unanswered)], SENDING, NOW);
        let almost = NOW + SENDING.fresh - Duration::from_secs(1);
        assert!(alerts.claim("one", SENDING, 0, almost).is_empty());
        let events = alerts.claim("one", SENDING, WAVE, NOW + SENDING.fresh);
        let late = Step::Failed {
            why: Why::Late,
            code: None,
        };
        assert_eq!(
            events.iter().map(|event| event.step).collect::<Vec<_>>(),
            [late, late]
        );
        assert!(alerts.claimed_by("one", NOW + SENDING.fresh).is_empty());
        assert_eq!(alerts.unalarmed().len(), 1);
    }

    #[test]
    fn the_log_is_told_about_a_notice_that_did_not_arrive_until_that_is_written_down() {
        let mut alerts = listed(&[ADA, BEN]);
        tell(&mut alerts, NOW);
        alerts.claim("one", SENDING, WAVE, NOW);
        let refused = Outcome::Refused { code: Some(21614) };
        let results = [
            (key_of(1, 1), refused),
            (key_of(1, 2), Outcome::Accepted { id: "m2".into() }),
        ];
        let events = alerts.record("one", &results, SENDING, NOW);
        let failed = Step::Failed {
            why: Why::Refused,
            code: Some(21614),
        };
        assert_eq!(events[0].step, failed);
        assert_eq!(
            alerts.awaited(SENDING, NOW),
            [(key_of(1, 2), "m2".to_owned())]
        );
        let failure = Failure {
            notice: 1,
            kind: NoticeKind::Stop,
            why: Why::Refused,
            code: Some(21614),
        };
        // an instance that dies before it wrote that down leaves it to the next one
        assert_eq!(alerts.unalarmed(), [failure]);
        assert_eq!(alerts.unalarmed(), [failure]);
        alerts.note_alarmed(&[1]);
        assert!(alerts.unalarmed().is_empty());
        // once for a notice, however many of its messages fail
        let undelivered = [(key_of(1, 2), Outcome::Undelivered { code: Some(30003) })];
        assert_eq!(alerts.record("one", &undelivered, SENDING, NOW).len(), 1);
        assert!(alerts.unalarmed().is_empty());
        let tally = alerts.notice(1).expect("a notice").tally();
        assert_eq!((tally.recipients, tally.failed, tally.pending), (2, 2, 0));
        assert!(alerts.awaited(SENDING, NOW).is_empty());
    }

    #[test]
    fn whoever_is_taken_off_the_list_gets_nothing_more() {
        let mut alerts = listed(&[ADA, BEN]);
        tell(&mut alerts, NOW);
        // one of them after an instance set out to send to it
        alerts.claim("one", SENDING, 1, NOW);
        assert_eq!(alerts.remove_recipient(ADA), Ok(Some(1)));
        assert!(alerts.claimed_by("one", NOW).is_empty());
        let events = alerts.claim("one", SENDING, WAVE, NOW + SENDING.claim);
        let removed = Step::Failed {
            why: Why::Removed,
            code: None,
        };
        assert_eq!(
            events.iter().map(|event| event.step).collect::<Vec<_>>(),
            [removed]
        );
        // nobody has to be woken for that
        assert!(alerts.unalarmed().is_empty());
        let mine = alerts.claimed_by("one", NOW + SENDING.claim);
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].number.as_str(), BEN);
    }

    #[test]
    fn the_provider_is_asked_about_a_message_for_a_while() {
        let mut alerts = listed(&[ADA]);
        tell(&mut alerts, NOW);
        alerts.claim("one", SENDING, WAVE, NOW);
        let key = key_of(1, 1);
        let accepted = [(key, Outcome::Accepted { id: "m1".into() })];
        alerts.record("one", &accepted, SENDING, NOW);
        assert_eq!(alerts.awaited(SENDING, NOW + MINUTE).len(), 1);
        assert!(alerts.awaited(SENDING, NOW + SENDING.ask_for).is_empty());
        // whichever instance asks
        let delivered = [(key, Outcome::Delivered)];
        let events = alerts.record("two", &delivered, SENDING, NOW + MINUTE);
        assert_eq!(events[0].step, Step::Delivered);
        let tally = alerts.notice(1).expect("a notice").tally();
        assert_eq!((tally.delivered, tally.sent), (1, 0));
        let (notice, message) = alerts.last_message(1).expect("a message");
        assert_eq!(
            (notice.kind, message.stage, &message.id),
            (NoticeKind::Stop, Stage::Delivered, &None)
        );
    }

    #[test]
    fn the_alerts_survive_being_written() {
        let mut alerts = listed(&[ADA]);
        open(&mut alerts, "A-7", "Come").expect("an alert");
        alerts.claim("one", SENDING, WAVE, NOW);
        let text = serde_json::to_string(&alerts).expect("JSON");
        let read: Alerts = serde_json::from_str(&text).expect("alerts");
        assert_eq!(read, alerts);
        assert!(!alerts.is_untouched());
        assert!(Alerts::default().is_untouched());
    }
}
