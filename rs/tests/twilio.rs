//! Asks the real Twilio what no test of this repository can know: whether it takes what Hammer sends, and whether
//! it answers what Hammer reads. It sends one real SMS to a number of yours, which costs what an SMS costs.
//!
//! It runs only when it is asked for, with an API key of the region of the endpoint:
//!
//! ```text
//! LIVE_TWILIO_ACCOUNT_SID=AC… LIVE_TWILIO_API_KEY=SK… LIVE_TWILIO_API_SECRET=… \
//!     LIVE_TWILIO_SENDER=Hammer LIVE_TWILIO_TO=+… \
//!     cargo test --test twilio -- --ignored --nocapture
//! ```
//!
//! `LIVE_TWILIO_ENDPOINT` names another region than the United States, such as
//! `https://api.dublin.ie1.twilio.com`. The secret and the number are printed nowhere.

use std::{env, time::Duration};

use hammer::{
    alerts::Number,
    config::Secret,
    sms::{Delivery, SmsError},
    twilio::{Account, ENDPOINT, Twilio},
};

const TAKES: Duration = Duration::from_secs(15);
/// So long the test waits for the phone to get the message.
const ARRIVES_IN: Duration = Duration::from_secs(90);

fn variable(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set"))
}

fn account() -> Account {
    let endpoint = env::var("LIVE_TWILIO_ENDPOINT").unwrap_or_else(|_| ENDPOINT.to_owned());
    let account = Account {
        endpoint: endpoint.trim_end_matches('/').to_owned(),
        account_sid: variable("LIVE_TWILIO_ACCOUNT_SID"),
        api_key: variable("LIVE_TWILIO_API_KEY"),
        api_secret: Secret::new(variable("LIVE_TWILIO_API_SECRET")),
        sender: variable("LIVE_TWILIO_SENDER"),
    };
    // what Hammer refuses at its start is no question for Twilio
    account.check().expect("an account as Hammer takes it");
    account
}

fn twilio(account: Account) -> Twilio {
    Twilio::new(account, reqwest::Client::new(), TAKES)
}

#[tokio::test]
#[ignore = "sends a real SMS through Twilio: set the LIVE_TWILIO_ variables, see the head of this file"]
async fn twilio_takes_what_hammer_sends() {
    let to: Number = variable("LIVE_TWILIO_TO").parse().expect("a number");
    let sender = twilio(account());

    // one message, with a character outside the alphabet of an SMS and long enough for two parts
    let text = "Hammer: test of the connection to Twilio. If you read this, the alerts of a Hammer can reach this \
        number. Nothing has happened and nothing is to be done. Zoë says hello.";
    let sid = sender.send(&to, text).await;
    let sid = sid.unwrap_or_else(|error| panic!("Twilio does not take the message: {error}"));
    println!("taken as {sid}");
    assert!(
        sid.starts_with("SM") || sid.starts_with("MM"),
        "a name Hammer cannot ask about"
    );

    // what became of it
    let start = tokio::time::Instant::now();
    let mut last = Delivery::Pending;
    while last == Delivery::Pending && start.elapsed() < ARRIVES_IN {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let asked = sender.delivery(&sid).await;
        last =
            asked.unwrap_or_else(|error| panic!("Twilio does not say what became of it: {error}"));
        println!("after {} s: {last:?}", start.elapsed().as_secs());
    }
    match last {
        Delivery::Delivered => {}
        Delivery::Failed { code } => panic!("Twilio could not deliver it: code {code:?}"),
        // a carrier may never say more than that it took the message
        Delivery::Pending => println!(
            "Twilio does not say that it arrived. Did it? Then this carrier reports no delivery, and Hammer shows \
             such messages as sent."
        ),
    }
}

#[tokio::test]
#[ignore = "asks the real Twilio: set the LIVE_TWILIO_ variables, see the head of this file"]
async fn twilio_refuses_as_hammer_reads_it() {
    // a number that is none: refused for good, with a code
    let nobody: Number = "+4900000000".parse().expect("a number as Hammer takes it");
    let refused = twilio(account())
        .send(&nobody, "Hammer: this reaches nobody")
        .await;
    println!("a number that is none: {refused:?}");
    let Err(SmsError::Refused { status, code }) = refused else {
        panic!("Hammer would try this again, or take it for sent");
    };
    assert!((400..500).contains(&status) && code.is_some());

    // a message that is none
    let unknown = format!("SM{}", "0".repeat(32));
    let asked = twilio(account()).delivery(&unknown).await;
    println!("a message that is none: {asked:?}");
    assert!(matches!(asked, Err(SmsError::Refused { status: 404, .. })));

    // a wrong secret: refused, and not taken for a provider that does not answer
    let wrong = Account {
        api_secret: Secret::new("wrong"),
        ..account()
    };
    let refused = twilio(wrong)
        .send(&nobody, "Hammer: this reaches nobody")
        .await;
    println!("a wrong secret: {refused:?}");
    assert!(matches!(
        refused,
        Err(SmsError::Refused { status: 401, .. })
    ));
}
