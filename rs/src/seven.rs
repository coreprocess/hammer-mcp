//! The SMS gateway of seven, as far as Hammer uses it: hand over one SMS, and ask what became of it.
//!
//! What goes to seven and what is read from its answers is taken from its documentation (docs.seven.io, read on
//! 2026-12-31), never guessed:
//!
//! - `POST {endpoint}/api/sms` with the form fields `to`, `from` and `text`, the API key in the header `X-Api-Key`
//!   and `Accept: application/json`. The answer has the return code in `success` (`"100"`: accepted) and one entry
//!   in `messages` for the recipient, with its `id`, its own `success` and its `error`. Its `debug` is `"true"`
//!   where seven only looked at the message and sent nothing.
//! - `GET {endpoint}/api/status` with `msg_id` answers a list of `{"id", "status", "status_time"}`. seven calls
//!   this request deprecated in favour of its logbook, whose values it does not list; so this one is asked for as
//!   long as it answers. When it does not, a message stays as taken and nothing else changes.
//! - The documentation does not say with which HTTP status a refusal comes, so the return code decides wherever
//!   there is one, and the HTTP status only where there is none. Some answers are the return code alone: asked on
//!   2026-12-31 with a key that is none, the gateway answered both requests with `200` and `"900"`.
//! - seven takes a message to a number that cannot exist (`tests/seven.rs`, 2026-12-31): such a message fails at
//!   the delivery and not at the request.
//! - Return code `600` is "an error has occurred during sending": nobody knows whether the message is on its way.
//!   seven offers nothing that would tell it a request is a repetition. Its account setting that refuses the same
//!   text to the same number within 180 seconds (`402`) would also refuse what Hammer means to send twice, a second
//!   stop or a second test: it has to be switched off in the account.
//!
//! The tests pretend seven and accept what Hammer sends; `tests/seven.rs` asks the real one.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode, header};
use serde_json::Value;

use crate::{
    alerts::Number,
    config::Secret,
    sms::{Delivery, SmsError},
};

pub const ENDPOINT: &str = "https://gateway.seven.io";
/// The return code for a message seven took.
const ACCEPTED: u32 = 100;
/// The return code for "an error has occurred during sending".
const ERROR_WHILE_SENDING: u32 = 600;

/// How Hammer reaches seven. Only `api_key` is a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Where the API is, without a slash at the end. Every request goes to this one host.
    pub endpoint: String,
    pub api_key: Secret,
    /// Who the SMS come from: a number, or a name of letters and digits.
    pub sender: String,
}

/// Whether this names who an SMS comes from: a number, or at most eleven letters and digits with a letter among
/// them. seven advises against spaces and other characters, which do not arrive everywhere.
fn is_sender(text: &str) -> bool {
    let is_name = (1..=11).contains(&text.len())
        && text.chars().all(|c| c.is_ascii_alphanumeric())
        && text.chars().any(|c| c.is_ascii_alphabetic());
    // a number as it is sent: `Number` reads one with spaces, too, and `from` would carry them
    let is_number = |number: Number| number.as_str() == text;
    is_name || text.parse().is_ok_and(is_number)
}

/// What seven calls a message: a number. It becomes part of a request, so nothing else is asked about.
fn is_message_id(text: &str) -> bool {
    (1..=32).contains(&text.len()) && text.chars().all(|c| c.is_ascii_digit())
}

impl Account {
    /// What is wrong with the configuration, if anything. It never repeats the key.
    pub fn check(&self) -> Result<(), String> {
        let key = self.api_key.expose();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("SEVEN_API_KEY is the API key of the account, one word".into());
        }
        if !is_sender(&self.sender) {
            return Err(
                "ALERT_SENDER is a number (+ and digits), or a name of at most 11 letters and digits with a \
                 letter among them"
                    .into(),
            );
        }
        Ok(())
    }
}

/// A number seven wrote as a number or as a text.
fn number(value: &Value) -> Option<u32> {
    let written = value.as_str().and_then(|text| text.trim().parse().ok());
    written.or_else(|| value.as_u64().and_then(|code| u32::try_from(code).ok()))
}

/// What seven calls a message, written as a text or as a number.
fn id_of(value: &Value) -> Option<String> {
    let written = value.as_str().map(str::to_owned);
    written.or_else(|| value.as_u64().map(|id| id.to_string()))
}

/// The return code of an answer: the field `success`, or the whole answer where it is the code alone.
fn return_code(answer: &Value) -> Option<u32> {
    match answer {
        Value::Object(fields) => fields.get("success").and_then(number),
        code => number(code),
    }
}

/// What an answer to a message handed over means: what seven calls the message, or why it did not take it. What
/// seven says in words is not read.
fn taken(status: StatusCode, answer: &Value) -> Result<String, SmsError> {
    let refused = |code: Option<u32>| SmsError::Refused {
        status: status.as_u16(),
        code,
    };
    let message = &answer["messages"][0];
    let Some(code) = return_code(answer) else {
        // a busy or failing gateway, and an answer nobody can read: the message may be on its way
        let is_open = status == StatusCode::TOO_MANY_REQUESTS
            || status.is_server_error()
            || status.is_success();
        if is_open {
            let said = format!("it answered {status} without a code");
            return Err(SmsError::Unanswered(said));
        }
        return Err(refused(None));
    };
    // the code of the one recipient says more than "sending to at least one recipient failed"
    let own = number(&message["error"]);
    let is_taken = code == ACCEPTED && message["success"] != Value::Bool(false);
    if !is_taken {
        return match own.unwrap_or(code) {
            ERROR_WHILE_SENDING => Err(SmsError::Unanswered(format!(
                "it answered the code {ERROR_WHILE_SENDING}"
            ))),
            // accepted, and the recipient failed without a reason
            ACCEPTED => Err(refused(None)),
            code => Err(refused(Some(code))),
        };
    }
    // seven looked at the message and sent nothing: an account or a key for trying things out
    if matches!(&answer["debug"], Value::Bool(true)) || answer["debug"] == "true" {
        return Err(refused(None));
    }
    // seven took the message whatever it calls it; a name that cannot be used only means nobody asks later
    Ok(id_of(&message["id"]).unwrap_or_default())
}

/// What became of the message with this ID, from what seven answers when it is asked: a list of reports.
fn fate(status: StatusCode, id: &str, answer: &Value) -> Result<Delivery, SmsError> {
    if !status.is_success() {
        return Err(SmsError::Unanswered(format!("it answered {status}")));
    }
    let Some(reports) = answer.as_array() else {
        // no list, such as the return code alone for a key seven does not know
        let (status, code) = (status.as_u16(), return_code(answer));
        return Err(SmsError::Refused { status, code });
    };
    let is_own = |report: &&Value| id_of(&report["id"]).as_deref() == Some(id);
    let report = reports.iter().find(is_own);
    Ok(match report.and_then(|report| report["status"].as_str()) {
        Some("DELIVERED" | "READ") => Delivery::Delivered,
        // seven gives a failed delivery no number
        Some("NOTDELIVERED" | "EXPIRED" | "REJECTED" | "FAILED") => Delivery::Failed { code: None },
        // accepted, transmitted, buffered: a carrier may never say more than that it took the message
        _ => Delivery::Pending,
    })
}

pub struct Seven {
    account: Account,
    http: reqwest::Client,
    /// So long a request may take.
    takes: Duration,
}

impl Seven {
    pub const fn new(account: Account, http: reqwest::Client, takes: Duration) -> Self {
        Self {
            account,
            http,
            takes,
        }
    }

    /// Sends a request and reads the answer, whatever its status.
    async fn ask(&self, request: RequestBuilder) -> Result<(StatusCode, Value), SmsError> {
        let mut key = header::HeaderValue::from_str(self.account.api_key.expose())
            .map_err(|_| SmsError::Unanswered("the API key cannot be sent".into()))?;
        key.set_sensitive(true);
        let request = request
            .timeout(self.takes)
            .header("X-Api-Key", key)
            .header(header::ACCEPT, "application/json");
        let unanswered =
            |error: reqwest::Error| SmsError::Unanswered(error.without_url().to_string());
        let response = request.send().await.map_err(unanswered)?;
        let status = response.status();
        let body = response.bytes().await.map_err(unanswered)?;
        Ok((status, serde_json::from_slice(&body).unwrap_or_default()))
    }

    pub async fn send(&self, to: &Number, text: &str) -> Result<String, SmsError> {
        let form = [
            ("to", to.as_str()),
            ("from", self.account.sender.as_str()),
            ("text", text),
        ];
        let request = self.http.post(format!("{}/api/sms", self.account.endpoint));
        let (status, answer) = self.ask(request.form(&form)).await?;
        taken(status, &answer)
    }

    pub async fn delivery(&self, id: &str) -> Result<Delivery, SmsError> {
        if !is_message_id(id) {
            let why = "it gave the message no name that can be asked about";
            return Err(SmsError::Unanswered(why.into()));
        }
        let request = self
            .http
            .get(format!("{}/api/status", self.account.endpoint));
        let (status, answer) = self.ask(request.query(&[("msg_id", id)])).await?;
        fate(status, id, &answer)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn account() -> Account {
        Account {
            endpoint: ENDPOINT.into(),
            api_key: Secret::new("hidden-word"),
            sender: "Hammer".into(),
        }
    }

    /// The answer the documentation shows for a message to one recipient.
    fn accepted() -> Value {
        json!({
            "success": "100",
            "total_price": 0.075,
            "balance": 593.994,
            "debug": "false",
            "sms_type": "direct",
            "messages": [{
                "id": "77229318510",
                "sender": "sender",
                "recipient": "49123456789",
                "text": "Hello World",
                "encoding": "gsm",
                "label": null,
                "parts": 1,
                "udh": null,
                "is_binary": false,
                "price": 0.075,
                "success": true,
                "error": null,
                "error_text": null
            }]
        })
    }

    fn refused(status: u16, code: Option<u32>) -> Result<String, SmsError> {
        Err(SmsError::Refused { status, code })
    }

    #[test]
    fn an_account_is_checked_at_the_start() {
        assert_eq!(account().check(), Ok(()));
        let no_key = Account {
            api_key: Secret::new("two words"),
            ..account()
        };
        let said = no_key.check().expect_err("it is refused");
        assert!(said.starts_with("SEVEN_API_KEY") && !said.contains("two words"));
        let no_senders = [
            "",
            "Hammer North",
            "Hammer 24",
            "Hämmer",
            "12345",
            "+44",
            "+44 7700 900123",
        ];
        for sender in no_senders {
            let account = Account {
                sender: sender.into(),
                ..account()
            };
            let said = account.check().expect_err("it is refused");
            assert!(said.starts_with("ALERT_SENDER"), "{sender}");
        }
        for sender in ["Hammer", "Hammer24", "A", "+447700900123"] {
            assert!(is_sender(sender), "{sender}");
        }
        // the key does not print itself
        assert!(!format!("{:?}", account()).contains("hidden-word"));
    }

    #[test]
    fn a_message_seven_took_has_its_id() {
        assert_eq!(
            taken(StatusCode::OK, &accepted()).as_deref(),
            Ok("77229318510")
        );
        // however it writes the numbers
        let mut written = accepted();
        written["success"] = 100.into();
        written["messages"][0]["id"] = 77_229_318_510_u64.into();
        assert_eq!(
            taken(StatusCode::OK, &written).as_deref(),
            Ok("77229318510")
        );
        // a message without an ID is taken all the same: nobody asks about it later
        written["messages"][0]["id"] = Value::Null;
        assert_eq!(taken(StatusCode::CREATED, &written).as_deref(), Ok(""));
    }

    #[test]
    fn a_return_code_says_why_a_message_is_not_taken() {
        let ok = StatusCode::OK;
        // whatever the HTTP status, and whether the code comes alone or in an answer
        for answer in [json!({"success": "900"}), json!("900"), json!(900)] {
            assert_eq!(taken(ok, &answer), refused(200, Some(900)));
            let unauthorized = StatusCode::UNAUTHORIZED;
            assert_eq!(taken(unauthorized, &answer), refused(401, Some(900)));
        }
        // the recipient was refused although the request was accepted
        let mut one_failed = accepted();
        one_failed["messages"][0]["success"] = false.into();
        one_failed["messages"][0]["error"] = "202".into();
        assert_eq!(taken(ok, &one_failed), refused(200, Some(202)));
        one_failed["success"] = "101".into();
        assert_eq!(taken(ok, &one_failed), refused(200, Some(202)));
        one_failed["messages"][0]["error"] = Value::Null;
        assert_eq!(taken(ok, &one_failed), refused(200, Some(101)));
        one_failed["success"] = "100".into();
        assert_eq!(taken(ok, &one_failed), refused(200, None));
        // seven only looked at the message: nothing is on its way
        for debug in [json!("true"), json!(true)] {
            let mut tried = accepted();
            tried["debug"] = debug;
            assert_eq!(taken(ok, &tried), refused(200, None));
        }
        // too little credit: trying again for some minutes does not help, and somebody has to know
        assert_eq!(
            taken(ok, &json!({"success": "500"})),
            refused(200, Some(500))
        );
        // what seven says in words is not read
        let wordy = json!({"success": "202", "error_text": "+447700900001 is invalid"});
        let said = taken(ok, &wordy).expect_err("it is refused").to_string();
        assert!(!said.contains("4477"), "{said}");
    }

    #[test]
    fn where_nobody_knows_the_message_is_tried_again() {
        let unanswered = |status: StatusCode, answer: Value| {
            matches!(taken(status, &answer), Err(SmsError::Unanswered(_)))
        };
        assert!(unanswered(StatusCode::OK, json!({"success": "600"})));
        // also where it is the code of the one recipient
        let mut one_open = accepted();
        one_open["success"] = "101".into();
        one_open["messages"][0]["success"] = false.into();
        one_open["messages"][0]["error"] = "600".into();
        assert!(unanswered(StatusCode::OK, one_open));
        assert!(unanswered(StatusCode::BAD_GATEWAY, Value::Null));
        assert!(unanswered(StatusCode::TOO_MANY_REQUESTS, Value::Null));
        // an answer nobody can read: the message may be on its way
        assert!(unanswered(StatusCode::OK, Value::Null));
        assert!(unanswered(StatusCode::OK, json!({"messages": []})));
        // a refusal without a code is a refusal
        assert_eq!(
            taken(StatusCode::FORBIDDEN, &Value::Null),
            refused(403, None)
        );
    }

    #[test]
    fn a_status_says_whether_a_message_arrived() {
        let reports = |status: &str| {
            json!([
                {"id": "77232007195", "status": "DELIVERED", "status_time": "2024-02-16 15:42:19.989"},
                {"id": "77232007287", "status": status, "status_time": "2024-02-16 15:43:16.905"}
            ])
        };
        let id = "77232007287";
        let fate = |id: &str, answer: &Value| fate(StatusCode::OK, id, answer);
        for arrived in ["DELIVERED", "READ"] {
            let fate = fate(id, &reports(arrived));
            assert_eq!(fate, Ok(Delivery::Delivered), "{arrived}");
        }
        for failed in ["NOTDELIVERED", "EXPIRED", "REJECTED", "FAILED"] {
            let fate = fate(id, &reports(failed));
            assert_eq!(fate, Ok(Delivery::Failed { code: None }), "{failed}");
        }
        for open in ["ACCEPTED", "TRANSMITTED", "BUFFERED", "SOMETHING_NEW"] {
            assert_eq!(fate(id, &reports(open)), Ok(Delivery::Pending), "{open}");
        }
        // an ID written as a number, and a message seven does not know
        let numbered = json!([{"id": 77_232_007_287_u64, "status": "DELIVERED"}]);
        assert_eq!(fate(id, &numbered), Ok(Delivery::Delivered));
        assert_eq!(fate("1", &reports("DELIVERED")), Ok(Delivery::Pending));
        assert_eq!(fate(id, &json!([])), Ok(Delivery::Pending));
        // an answer that is no list says nothing about the message, as little as a failure of the gateway
        let refused = |code| Err(SmsError::Refused { status: 200, code });
        assert_eq!(fate(id, &json!("900")), refused(Some(900)));
        assert_eq!(fate(id, &Value::Null), refused(None));
        let failing = super::fate(StatusCode::BAD_GATEWAY, id, &reports("DELIVERED"));
        assert!(matches!(failing, Err(SmsError::Unanswered(_))));
    }

    #[test]
    fn a_name_of_a_message_cannot_lead_elsewhere() {
        assert!(is_message_id("77229318510"));
        for id in ["", "SM1", "1&p=x", "../status", &"1".repeat(33)] {
            assert!(!is_message_id(id), "{id}");
        }
    }
}
