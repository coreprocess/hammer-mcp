//! Asks the real seven what no test of this repository can know: whether it takes what Hammer sends, and whether
//! it answers what Hammer reads. It sends three real SMS to a number of yours and one to a number that is none,
//! which cost what SMS cost.
//!
//! It runs only when it is asked for:
//!
//! ```text
//! LIVE_SEVEN_API_KEY=… LIVE_SEVEN_SENDER=Hammer LIVE_SEVEN_TO=+… \
//!     cargo test --test seven -- --ignored --nocapture
//! ```
//!
//! `LIVE_SEVEN_ENDPOINT` names another address than `https://gateway.seven.io`. The key and the number are printed
//! nowhere.

use std::{env, time::Duration};

use hammer::{
    alerts::Number,
    config::Secret,
    seven::{Account, ENDPOINT, Seven},
    sms::{Delivery, SmsError},
};

const TAKES: Duration = Duration::from_secs(15);
/// So long the test waits for the phone to get the message.
const ARRIVES_IN: Duration = Duration::from_secs(90);

fn variable(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set"))
}

fn account() -> Account {
    let endpoint = env::var("LIVE_SEVEN_ENDPOINT").unwrap_or_else(|_| ENDPOINT.to_owned());
    let account = Account {
        endpoint: endpoint.trim_end_matches('/').to_owned(),
        api_key: Secret::new(variable("LIVE_SEVEN_API_KEY")),
        sender: variable("LIVE_SEVEN_SENDER"),
    };
    // what Hammer refuses at its start is no question for seven
    account.check().expect("an account as Hammer takes it");
    account
}

fn seven(account: Account) -> Seven {
    Seven::new(account, reqwest::Client::new(), TAKES)
}

fn recipient() -> Number {
    variable("LIVE_SEVEN_TO").parse().expect("a number")
}

/// Asks what became of a message until seven says more than that it took it, as long as a phone may take.
async fn fate_of(sender: &Seven, id: &str) -> Delivery {
    let start = tokio::time::Instant::now();
    let mut last = Delivery::Pending;
    while last == Delivery::Pending && start.elapsed() < ARRIVES_IN {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let asked = sender.delivery(id).await;
        last =
            asked.unwrap_or_else(|error| panic!("seven does not say what became of it: {error}"));
        println!("{id} after {} s: {last:?}", start.elapsed().as_secs());
    }
    last
}

#[tokio::test]
#[ignore = "sends a real SMS through seven: set the LIVE_SEVEN_ variables, see the head of this file"]
async fn seven_takes_what_hammer_sends() {
    let sender = seven(account());

    // one message, with a character outside the alphabet of an SMS and long enough for several parts
    let text = "Hammer: test of the connection to seven. If you read this, the alerts of a Hammer can reach this \
        number. Nothing has happened and nothing is to be done. Zoë says hello.";
    let id = sender.send(&recipient(), text).await;
    let id = id.unwrap_or_else(|error| {
        panic!(
            "seven does not take the message: {error}. Code 305 is a text of more parts than the account allows, \
             500 too little credit, 201 a sender it does not take."
        )
    });
    println!("taken as {id}");
    assert!(
        !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()),
        "a name Hammer cannot ask about"
    );

    match fate_of(&sender, &id).await {
        Delivery::Delivered => {}
        Delivery::Failed { .. } => panic!("seven could not deliver it"),
        // a carrier may never say more than that it took the message
        Delivery::Pending => println!(
            "seven does not say that it arrived. Did it? Then this carrier reports no delivery, or seven no longer \
             answers the status request, and Hammer shows such messages as sent."
        ),
    }
}

#[tokio::test]
#[ignore = "sends two real SMS through seven: set the LIVE_SEVEN_ variables, see the head of this file"]
async fn seven_takes_the_same_text_twice() {
    // A second stop, a second test of a recipient: Hammer means to send the same text again. An account refuses
    // that for 180 seconds with the code 402 unless the setting is switched off.
    let sender = seven(account());
    let text = "Hammer: the same text twice. Nothing has happened.";
    for attempt in 1..=2 {
        let taken = sender.send(&recipient(), text).await;
        println!("attempt {attempt}: {taken:?}");
        if let Err(SmsError::Refused {
            code: Some(402), ..
        }) = taken
        {
            panic!(
                "The account refuses the same text to the same number within 180 seconds. Switch that off in the \
                 settings for SMS of the account: Hammer sends the same text again when the same thing happens \
                 again."
            );
        }
        assert!(taken.is_ok(), "seven does not take the message");
    }
}

#[tokio::test]
#[ignore = "asks the real seven: set the LIVE_SEVEN_ variables, see the head of this file"]
async fn seven_refuses_as_hammer_reads_it() {
    // A number that is none: refused for good with a code, or taken and reported as not delivered. seven takes
    // such a message, as this test showed on 2026-12-31.
    let nobody: Number = "+4900000000".parse().expect("a number as Hammer takes it");
    let sender = seven(account());
    let taken = sender.send(&nobody, "Hammer: this reaches nobody").await;
    println!("a number that is none: {taken:?}");
    match taken {
        Err(SmsError::Refused { code, .. }) => {
            assert!(code.is_some(), "a refusal without a reason")
        }
        Err(unanswered) => panic!("Hammer would try this again: {unanswered}"),
        Ok(id) => match fate_of(&sender, &id).await {
            Delivery::Delivered => panic!("Hammer would take it for delivered"),
            Delivery::Failed { .. } => {}
            Delivery::Pending => println!(
                "seven has not said within {} s that it did not arrive. Hammer asks for 30 minutes and shows the \
                 message as sent until then.",
                ARRIVES_IN.as_secs()
            ),
        },
    }

    // a message that is none: nothing Hammer would take for a delivery or a failure
    let asked = seven(account()).delivery("1").await;
    println!("a message that is none: {asked:?}");
    assert!(!matches!(
        asked,
        Ok(Delivery::Delivered | Delivery::Failed { .. })
    ));

    // a wrong key: refused, and not taken for a provider that does not answer
    let wrong = Account {
        api_key: Secret::new("wrong"),
        ..account()
    };
    let refused = seven(wrong)
        .send(&nobody, "Hammer: this reaches nobody")
        .await;
    println!("a wrong key: {refused:?}");
    assert!(matches!(refused, Err(SmsError::Refused { .. })));
}
