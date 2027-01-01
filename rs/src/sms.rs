//! Sends an SMS and asks whether it arrived: through a provider, or into a file for development.
//!
//! This is the one place the rest of Hammer sends through. It knows no provider: `twilio` and `seven` do.
//!
//! A number and a text go to the provider and nowhere else. Nothing here logs them, and no error carries what the
//! provider answered in words: providers like to repeat the number there.

use std::{path::PathBuf, time::Duration};

use serde_json::json;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{fs::OpenOptions, io::AsyncWriteExt, sync::Mutex};

use crate::{alerts::Number, config::Provider, seven::Seven, twilio::Twilio};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SmsError {
    /// Nobody knows whether the message is on its way: the provider did not answer, or failed itself, or takes
    /// no more requests for now. Trying again later may help.
    #[error("the provider did not answer: {0}")]
    Unanswered(String),
    /// The provider does not take this, and will not take it later. `code` is the number it gives the reason.
    #[error("the provider answered {status}, code {code:?}")]
    Refused { status: u16, code: Option<u32> },
}

/// Whether a message arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// It is on its way, or the provider does not know.
    Pending,
    Delivered,
    Failed {
        code: Option<u32>,
    },
}

pub enum Sms {
    Twilio(Twilio),
    Seven(Seven),
    /// For development. One message at a time is added to the file.
    File {
        path: PathBuf,
        turn: Mutex<u64>,
    },
}

impl Sms {
    /// `takes` is how long a request to the provider may take.
    pub fn new(provider: &Provider, http: reqwest::Client, takes: Duration) -> Self {
        match provider {
            Provider::Twilio(account) => Self::Twilio(Twilio::new(account.clone(), http, takes)),
            Provider::Seven(account) => Self::Seven(Seven::new(account.clone(), http, takes)),
            Provider::File(path) => Self::File {
                path: path.clone(),
                turn: Mutex::new(0),
            },
        }
    }

    /// Hands a message to the provider. Returns what the provider calls it.
    pub async fn send(&self, to: &Number, text: &str) -> Result<String, SmsError> {
        match self {
            Self::Twilio(twilio) => twilio.send(to, text).await,
            Self::Seven(seven) => seven.send(to, text).await,
            Self::File { path, turn } => {
                let mut sent = turn.lock().await;
                let at = OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .unwrap_or_default();
                let line = json!({"at": at, "to": to.as_str(), "text": text});
                let unwritten = |error: std::io::Error| SmsError::Unanswered(error.to_string());
                let opened = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .await;
                let mut file = opened.map_err(unwritten)?;
                let written = file.write_all(format!("{line}\n").as_bytes()).await;
                written.map_err(unwritten)?;
                // only then the line is in the file, and only then a failure to write it is known
                file.flush().await.map_err(unwritten)?;
                *sent += 1;
                Ok(format!("file-{sent}"))
            }
        }
    }

    /// Asks the provider whether the message it calls so arrived.
    pub async fn delivery(&self, id: &str) -> Result<Delivery, SmsError> {
        match self {
            Self::Twilio(twilio) => twilio.delivery(id).await,
            Self::Seven(seven) => seven.delivery(id).await,
            // what is in the file has arrived where it was to go
            Self::File { .. } => Ok(Delivery::Delivered),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[tokio::test]
    async fn for_development_every_message_is_a_line_in_a_file() {
        let name = format!("hammer-sms-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        let provider = Provider::File(path.clone());
        let sms = Sms::new(&provider, reqwest::Client::new(), Duration::from_secs(1));
        let number: Number = "+447700900001".parse().expect("a number");
        let first = sms.send(&number, "North: one").await;
        let second = sms.send(&number, "North: two").await;
        assert_eq!(
            (first.as_deref(), second.as_deref()),
            (Ok("file-1"), Ok("file-2"))
        );
        assert_eq!(sms.delivery("file-1").await, Ok(Delivery::Delivered));
        let written = tokio::fs::read_to_string(&path).await.expect("a file");
        tokio::fs::remove_file(&path).await.expect("it is removed");
        let lines: Vec<Value> = written
            .lines()
            .map(|line| serde_json::from_str(line).expect("JSON"))
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["to"], "+447700900001");
        assert_eq!(lines[1]["text"], "North: two");
        // a file that cannot be written is said, and the message is tried again
        let nowhere = Provider::File(std::env::temp_dir().join("no-such-folder/sms.jsonl"));
        let sms = Sms::new(&nowhere, reqwest::Client::new(), Duration::from_secs(1));
        let failed = sms.send(&number, "North: three").await;
        assert!(matches!(failed, Err(SmsError::Unanswered(_))));
    }
}
