//! Twilio's Programmable Messaging, as far as Hammer uses it: hand over one SMS, and ask what became of it.
//!
//! What goes to Twilio and what is read from its answers is taken from its documentation, never guessed:
//!
//! - `POST {endpoint}/2010-04-01/Accounts/{AccountSid}/Messages.json` with the form fields `To`, `From` and `Body`
//!   answers `201` with the `sid` of the message; `GET …/Messages/{Sid}.json` answers its `status` and `error_code`.
//! - HTTP Basic with the SID of an API key as the user and its secret as the password.
//! - A failure is `{"status", "message", "code"}`. The `message` may repeat the number of the recipient, so only
//!   the two numbers are read.
//! - Only `429` is documented as never processed. After a timeout or a `5xx` nobody knows, and Twilio offers nothing
//!   that would tell it a request is a repetition.
//!
//! The tests pretend Twilio and accept what Hammer sends; `tests/twilio.rs` asks the real one. It ran on 2026-12-31
//! in the region United States, with a restricted API key that may create and read messages.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};
use serde_json::Value;

use crate::{
    alerts::Number,
    config::Secret,
    sms::{Delivery, SmsError},
};

/// The region United States. Another region has its own address, such as `https://api.dublin.ie1.twilio.com` for
/// Ireland, and its own API keys.
pub const ENDPOINT: &str = "https://api.twilio.com";
const API: &str = "2010-04-01";

/// How Hammer reaches Twilio. Only `api_secret` is a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Where the API of the region is, without a slash at the end. Every request goes to this one host.
    pub endpoint: String,
    pub account_sid: String,
    /// The SID of an API key of the region of `endpoint`.
    pub api_key: String,
    pub api_secret: Secret,
    /// Who the SMS come from: a number of the account, or a name of letters, digits and spaces.
    pub sender: String,
}

/// Whether this is a SID with these two letters in front: 32 hexadecimal digits follow.
fn is_sid(prefix: &str, text: &str) -> bool {
    let digits = text.strip_prefix(prefix);
    digits.is_some_and(|digits| digits.len() == 32 && digits.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Whether this names who an SMS comes from: a number, or at most eleven letters, digits and spaces with a letter
/// among them. Twilio's pages differ on further characters, so none of them is taken.
fn is_sender(text: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == ' ';
    let is_name = (1..=11).contains(&text.len())
        && text.chars().all(is_plain)
        && text.chars().any(|c| c.is_ascii_alphabetic());
    // a number as it is sent: `Number` reads one with spaces, too, and `From` would carry them
    let is_number = |number: Number| number.as_str() == text;
    is_name || text.parse().is_ok_and(is_number)
}

/// What Twilio calls a message. It becomes part of an address, so nothing else is asked about.
fn is_message_sid(text: &str) -> bool {
    is_sid("SM", text) || is_sid("MM", text)
}

impl Account {
    /// What is wrong with the configuration, if anything. It never repeats the secret.
    pub fn check(&self) -> Result<(), String> {
        if !is_sid("AC", &self.account_sid) {
            return Err("TWILIO_ACCOUNT_SID is 'AC' and 32 hexadecimal digits".into());
        }
        if !is_sid("SK", &self.api_key) {
            return Err(
                "TWILIO_API_KEY is the SID of an API key: 'SK' and 32 hexadecimal digits".into(),
            );
        }
        let secret = self.api_secret.expose();
        if secret.is_empty() || !secret.chars().all(|c| c.is_ascii_graphic()) {
            return Err("TWILIO_API_SECRET is the secret of the API key, one word".into());
        }
        if !is_sender(&self.sender) {
            return Err(
                "ALERT_SENDER is a number (+ and digits), or a name of at most 11 letters, digits and \
                 spaces with a letter among them"
                    .into(),
            );
        }
        Ok(())
    }
}

pub struct Twilio {
    account: Account,
    http: reqwest::Client,
    /// So long a request may take.
    takes: Duration,
}

impl Twilio {
    pub const fn new(account: Account, http: reqwest::Client, takes: Duration) -> Self {
        Self {
            account,
            http,
            takes,
        }
    }

    fn messages(&self) -> String {
        let Account {
            endpoint,
            account_sid,
            ..
        } = &self.account;
        format!("{endpoint}/{API}/Accounts/{account_sid}/Messages")
    }

    /// Sends a request and reads the answer. What Twilio says in words stays here.
    async fn ask(&self, request: RequestBuilder) -> Result<Value, SmsError> {
        let Account {
            api_key,
            api_secret,
            ..
        } = &self.account;
        let request = request
            .timeout(self.takes)
            .basic_auth(api_key, Some(api_secret.expose()));
        let unanswered =
            |error: reqwest::Error| SmsError::Unanswered(error.without_url().to_string());
        let response = request.send().await.map_err(unanswered)?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(SmsError::Unanswered(format!("it answered {status}")));
        }
        let body = response.bytes().await.map_err(unanswered)?;
        let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
        if status.is_success() {
            return Ok(answer);
        }
        let code = answer["code"]
            .as_u64()
            .and_then(|code| u32::try_from(code).ok());
        Err(SmsError::Refused {
            status: status.as_u16(),
            code,
        })
    }

    pub async fn send(&self, to: &Number, text: &str) -> Result<String, SmsError> {
        let form = [
            ("To", to.as_str()),
            ("From", self.account.sender.as_str()),
            ("Body", text),
        ];
        let request = self.http.post(format!("{}.json", self.messages()));
        let message = self.ask(request.form(&form)).await?;
        // Twilio took the message whatever it calls it; a name that cannot be used only means nobody asks later
        Ok(message["sid"].as_str().unwrap_or_default().to_owned())
    }

    pub async fn delivery(&self, sid: &str) -> Result<Delivery, SmsError> {
        if !is_message_sid(sid) {
            let why = "it gave the message no name that can be asked about";
            return Err(SmsError::Unanswered(why.into()));
        }
        let request = self.http.get(format!("{}/{sid}.json", self.messages()));
        let message = self.ask(request).await?;
        let code = message["error_code"].as_u64();
        let code = code.and_then(|code| u32::try_from(code).ok());
        Ok(match message["status"].as_str() {
            Some("delivered") => Delivery::Delivered,
            Some("undelivered" | "failed") => Delivery::Failed { code },
            // queued, sending, sent: a carrier may never say more than that it took the message
            _ => Delivery::Pending,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        Account {
            endpoint: ENDPOINT.into(),
            account_sid: format!("AC{}", "0".repeat(32)),
            api_key: format!("SK{}", "a".repeat(32)),
            api_secret: Secret::new("hidden-word"),
            sender: "Hammer".into(),
        }
    }

    #[test]
    fn an_account_is_checked_at_the_start() {
        assert_eq!(account().check(), Ok(()));
        let wrong = [
            (
                Account {
                    account_sid: "AC123".into(),
                    ..account()
                },
                "TWILIO_ACCOUNT_SID",
            ),
            (
                Account {
                    api_key: format!("AC{}", "0".repeat(32)),
                    ..account()
                },
                "TWILIO_API_KEY",
            ),
            (
                Account {
                    api_secret: Secret::new("two words"),
                    ..account()
                },
                "TWILIO_API_SECRET",
            ),
            (
                Account {
                    sender: "A name too long".into(),
                    ..account()
                },
                "ALERT_SENDER",
            ),
        ];
        for (account, expected) in wrong {
            let said = account.check().expect_err("it is refused");
            assert!(said.starts_with(expected), "{said}");
            assert!(!said.contains("two words"));
        }
        // the secret does not print itself
        assert!(!format!("{:?}", account()).contains("hidden-word"));
    }

    #[test]
    fn a_sender_is_a_number_or_a_short_name() {
        for sender in ["Hammer", "Hammer 24", "A", "+447700900123"] {
            assert!(is_sender(sender), "{sender}");
        }
        let no_senders = [
            "",
            "12345",
            "Hammer-24",
            "Hammer North",
            "Hämmer",
            "+44",
            "+44 7700 900123",
        ];
        for sender in no_senders {
            assert!(!is_sender(sender), "{sender}");
        }
    }

    #[test]
    fn a_name_of_a_message_cannot_lead_elsewhere() {
        assert!(is_message_sid(&format!("SM{}", "0a".repeat(16))));
        assert!(is_message_sid(&format!("MM{}", "F".repeat(32))));
        for sid in ["", "SM1", "../Accounts", &format!("SM{}/x", "0".repeat(30))] {
            assert!(!is_message_sid(sid), "{sid}");
        }
    }
}
