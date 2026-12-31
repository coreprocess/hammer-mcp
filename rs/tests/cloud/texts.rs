//! A stand-in for Twilio's Programmable Messaging, as far as Hammer uses it.
//!
//! It answers as the documentation says: `201` with a `sid` for a message it took, a failure as
//! `{"code", "message", "more_info", "status"}` whose `message` repeats the number, and the `status` and
//! `error_code` of a message it is asked about.

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use axum::{
    Form, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};

use super::{App, Fields};

/// The account Hammer sends through, and its API key.
pub const ACCOUNT: &str = "AC000000000000000000000000000000aa";
pub const API_KEY: &str = "SK000000000000000000000000000000bb";
pub const API_SECRET: &str = "the-word-nobody-may-see";
pub const SENDER: &str = "Hammer";
/// An answer that takes so long comes too late for anybody.
pub const HANGS_FOR: Duration = Duration::from_secs(2);

/// A message a provider took. `sid` is what the provider calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub sid: String,
    pub to: String,
    pub from: String,
    pub body: String,
}

#[derive(Default)]
pub struct Texts {
    /// Every message it took, the first one first.
    pub taken: Vec<Text>,
    /// How often it was asked to take one.
    pub requests: usize,
    /// What the next requests to take one are answered with, without taking it: the status and the provider's code.
    pub refusals: VecDeque<(u16, u32)>,
    /// What every message to this number is refused with.
    pub unreachable: BTreeMap<String, (u16, u32)>,
    /// So many of the next messages are taken, and the answer comes too late.
    pub hangs: u32,
    /// Every message is taken, and the answer comes so much later, in time.
    pub slow: Option<Duration>,
    /// What became of the messages to a number: the status and the code of the error. The others are delivered.
    pub fates: BTreeMap<String, (&'static str, Option<u32>)>,
    /// How often it was asked what became of a message.
    pub asked: usize,
}

impl Texts {
    /// What was sent to this number, the first one first.
    pub fn to(&self, number: &str) -> Vec<&str> {
        let own = self.taken.iter().filter(|text| text.to == number);
        own.map(|text| text.body.as_str()).collect()
    }

    /// Every text that was sent to anybody, once.
    pub fn bodies(&self) -> Vec<&str> {
        let mut bodies: Vec<&str> = self.taken.iter().map(|text| text.body.as_str()).collect();
        bodies.sort_unstable();
        bodies.dedup();
        bodies
    }
}

pub fn routes() -> Router<super::Shared> {
    Router::new()
        .route("/2010-04-01/Accounts/{account}/Messages.json", post(take))
        .route("/2010-04-01/Accounts/{account}/Messages/{file}", get(tell))
}

/// How Twilio says that it does not do something. It likes to repeat what it was sent.
fn failure(status: u16, code: u32, message: String) -> Response {
    let more = format!("https://www.twilio.com/docs/errors/{code}");
    let body = json!({"code": code, "message": message, "more_info": more, "status": status});
    let status = StatusCode::from_u16(status).expect("a status");
    (status, Json(body)).into_response()
}

fn is_known(account: &str, headers: &HeaderMap) -> bool {
    let expected = BASE64_STANDARD.encode(format!("{API_KEY}:{API_SECRET}"));
    let given = headers.get(header::AUTHORIZATION);
    account == ACCOUNT && given.is_some_and(|given| *given == *format!("Basic {expected}"))
}

fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('+').unwrap_or_default();
    (8..=15).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

async fn take(
    State(cloud): App,
    Path(account): Path<String>,
    headers: HeaderMap,
    Form(form): Form<Fields>,
) -> Response {
    if !is_known(&account, &headers) {
        return failure(401, 20003, "Authenticate".into());
    }
    let field = |name: &str| form.get(name).cloned().unwrap_or_default();
    let (to, from, body) = (field("To"), field("From"), field("Body"));
    let (text, wait) = {
        let mut texts = cloud.texts();
        texts.requests += 1;
        if let Some((status, code)) = texts.refusals.pop_front() {
            return failure(status, code, format!("Request for {to} was not processed"));
        }
        if !is_number(&to) || from != SENDER || body.is_empty() || form.len() != 3 {
            let message = format!("The 'To' number {to} is not a valid phone number");
            return failure(400, 21211, message);
        }
        if body.chars().count() > 1600 {
            return failure(
                400,
                21617,
                "The concatenated message body exceeds the 1600 character limit".into(),
            );
        }
        if let Some((status, code)) = texts.unreachable.get(&to) {
            let message = format!("'To' number: {to}, is not a mobile number");
            return failure(*status, *code, message);
        }
        let sid = format!("SM{:032x}", texts.taken.len() + 1);
        let text = Text {
            sid,
            to,
            from,
            body,
        };
        texts.taken.push(text.clone());
        let hangs = texts.hangs > 0;
        texts.hangs -= u32::from(hangs);
        (text, if hangs { Some(HANGS_FOR) } else { texts.slow })
    };
    if let Some(wait) = wait {
        tokio::time::sleep(wait).await;
    }
    let message = json!({"sid": text.sid, "status": "queued", "error_code": null, "to": text.to,
        "from": text.from, "body": text.body, "num_segments": "1", "direction": "outbound-api"});
    (StatusCode::CREATED, Json(message)).into_response()
}

async fn tell(
    State(cloud): App,
    Path((account, file)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    if !is_known(&account, &headers) {
        return failure(401, 20003, "Authenticate".into());
    }
    let mut texts = cloud.texts();
    texts.asked += 1;
    let sid = file.strip_suffix(".json").unwrap_or_default();
    let Some(text) = texts.taken.iter().find(|text| text.sid == sid) else {
        return failure(
            404,
            20404,
            format!("The requested resource {file} was not found"),
        );
    };
    let (status, code) = texts
        .fates
        .get(&text.to)
        .copied()
        .unwrap_or(("delivered", None));
    let message: Value = json!({"sid": text.sid, "status": status, "error_code": code, "to": text.to,
        "from": text.from, "body": text.body});
    Json(message).into_response()
}
