//! A stand-in for the SMS gateway of seven, as far as Hammer uses it.
//!
//! It answers as the documentation shows: the return code in `success` and one entry in `messages` for a message
//! it took, and a list of `{"id", "status", "status_time"}` for a message it is asked about. The documentation
//! does not say with which HTTP status a refusal comes or what surrounds its code, so this one answers several
//! ways: the code in `success` alone, and the code of the one recipient in an answer that says "sending to at
//! least one recipient failed". A key it does not know it answers as the real one did when it was asked: `200` and
//! the code alone.

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use super::{
    App, Fields,
    texts::{HANGS_FOR, SENDER, Text},
};

/// The API key Hammer sends with.
pub const API_KEY: &str = "the-key-nobody-may-see";
/// The return codes of seven this one gives.
const ACCEPTED: u32 = 100;
const ONE_FAILED: u32 = 101;
const RECIPIENT_INVALID: u32 = 202;
const NOT_AUTHENTICATED: u32 = 900;

pub fn routes() -> Router<super::Shared> {
    Router::new()
        .route("/api/sms", post(take))
        .route("/api/status", get(tell))
}

/// A refusal that is the return code and nothing else.
fn refusal(status: u16, code: u32) -> Response {
    let status = StatusCode::from_u16(status).expect("a status");
    (status, Json(json!({"success": code.to_string()}))).into_response()
}

/// What a caller without the key gets.
fn not_authenticated() -> Response {
    Json(json!(NOT_AUTHENTICATED.to_string())).into_response()
}

fn is_known(headers: &HeaderMap) -> bool {
    let wants_json = headers
        .get("accept")
        .is_some_and(|accept| *accept == "application/json");
    wants_json && headers.get("x-api-key").is_some_and(|key| *key == API_KEY)
}

/// What seven answers about one recipient. It repeats the number and the text.
fn answer(code: u32, text: &Text, error: Option<u32>) -> Value {
    let (id, price) = match error {
        None => (json!(text.sid), 0.075),
        Some(_) => (Value::Null, 0.0),
    };
    json!({
        "success": code.to_string(),
        "total_price": price,
        "balance": 12.5,
        "debug": "false",
        "sms_type": "direct",
        "messages": [{
            "id": id,
            "sender": text.from,
            "recipient": text.to.trim_start_matches('+'),
            "text": text.body,
            "encoding": "gsm",
            "label": null,
            "parts": 1,
            "udh": null,
            "is_binary": false,
            "price": price,
            "success": error.is_none(),
            "error": error.map(|code| code.to_string()),
            "error_text": error.map(|_| format!("{} cannot be reached", text.to)),
        }],
    })
}

fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('+').unwrap_or_default();
    (8..=15).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

async fn take(State(cloud): App, headers: HeaderMap, Form(form): Form<Fields>) -> Response {
    let field = |name: &str| form.get(name).cloned().unwrap_or_default();
    let (to, from, body) = (field("to"), field("from"), field("text"));
    let (text, wait) = {
        let mut texts = cloud.texts();
        texts.requests += 1;
        if !is_known(&headers) {
            return not_authenticated();
        }
        if let Some((status, code)) = texts.refusals.pop_front() {
            return refusal(status, code);
        }
        if !is_number(&to) || from != SENDER || body.is_empty() || form.len() != 3 {
            return refusal(200, RECIPIENT_INVALID);
        }
        let mut text = Text {
            sid: String::new(),
            to,
            from,
            body,
        };
        if let Some((_, code)) = texts.unreachable.get(&text.to) {
            return Json(answer(ONE_FAILED, &text, Some(*code))).into_response();
        }
        text.sid = (77_000_000_001 + texts.taken.len()).to_string();
        texts.taken.push(text.clone());
        let hangs = texts.hangs > 0;
        texts.hangs -= u32::from(hangs);
        (text, if hangs { Some(HANGS_FOR) } else { texts.slow })
    };
    if let Some(wait) = wait {
        tokio::time::sleep(wait).await;
    }
    Json(answer(ACCEPTED, &text, None)).into_response()
}

async fn tell(State(cloud): App, headers: HeaderMap, Query(query): Query<Fields>) -> Response {
    if !is_known(&headers) {
        return not_authenticated();
    }
    let mut texts = cloud.texts();
    texts.asked += 1;
    let id = query.get("msg_id").cloned().unwrap_or_default();
    let Some(text) = texts.taken.iter().find(|text| text.sid == id) else {
        return Json(json!([])).into_response();
    };
    let fates = &texts.fates;
    let (status, _) = fates.get(&text.to).copied().unwrap_or(("DELIVERED", None));
    let report =
        json!({"id": text.sid, "status": status, "status_time": "2026-01-01 00:00:00.000"});
    Json(json!([report])).into_response()
}
