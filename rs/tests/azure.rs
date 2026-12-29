//! Asks the real Azure what no test of this repository can know: whether it understands the query, the versions
//! of its API and the fields Hammer reads. Nothing is changed; the account needs to read only.
//!
//! It runs only when it is asked for, with a token for the Azure Resource Manager of an account that sees at least
//! one resource of every kind Hammer stops:
//!
//! ```text
//! LIVE_AZURE_TOKEN="$(az account get-access-token --resource https://management.azure.com \
//!     --query accessToken --output tsv)" cargo test --test azure -- --ignored --nocapture
//! ```
//!
//! `AZURE_MANAGEMENT_ENDPOINT` names another cloud. The orders (`stop`, `start`, `suspend`, `resume`) are not given
//! here: they use the same versions, and only a deployment that stops something shows that Azure takes them.

use std::{
    env,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{Json, Router, routing::get};
use hammer::{
    arm::{Arm, ENDPOINT},
    stops::{Condition, Kind},
    tokens::{Credential, Identity},
};
use serde_json::json;
use tokio::net::TcpListener;

const KINDS: [Kind; 5] = [
    Kind::ContainerApp,
    Kind::Job,
    Kind::FunctionApp,
    Kind::WebApp,
    Kind::Cluster,
];

/// Hammer gets its tokens from the endpoint of a managed identity. This one hands out the token of the test.
async fn identity_with(token: String) -> Identity {
    let end = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
        + 3600;
    let granted = json!({"access_token": token, "expires_on": end.to_string()});
    let app = Router::new().route("/", get(move || async move { Json(granted) }));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    Identity::Managed {
        endpoint: format!("http://{address}/"),
        header: "test".into(),
        client_id: "test".into(),
    }
}

/// Finds what can be stopped and looks at one resource of every kind. Returns the kinds it found none of.
async fn check(endpoint: &str, token: String) -> Vec<Kind> {
    let http = reqwest::Client::new();
    let credential = Credential::new(identity_with(token).await, endpoint, http.clone());
    let arm = Arm::Azure {
        endpoint: endpoint.to_owned(),
        credential: Box::new(credential),
        http,
    };
    let found = arm.list(&[]).await;
    let found = found.unwrap_or_else(|error| panic!("Azure refuses the query: {error}"));
    let mut missing = Vec::new();
    for kind in KINDS {
        let Some(resource) = found.resources.iter().find(|one| one.kind == kind) else {
            missing.push(kind);
            continue;
        };
        let condition = arm.look(&resource.id, kind).await;
        let condition =
            condition.unwrap_or_else(|error| panic!("Azure does not show a {kind:?}: {error}"));
        // a state Hammer does not know reads like a change under way
        assert_ne!(
            condition,
            Condition::Changing,
            "Azure does not say whether a {kind:?} runs: is it being changed right now, or is the field another one?"
        );
        println!("{kind:?}: found and seen, {condition:?}");
    }
    missing
}

#[tokio::test]
#[ignore = "asks the real Azure: set LIVE_AZURE_TOKEN, see the head of this file"]
async fn azure_understands_what_hammer_asks() {
    let token = env::var("LIVE_AZURE_TOKEN").expect("LIVE_AZURE_TOKEN is set");
    let endpoint = env::var("AZURE_MANAGEMENT_ENDPOINT").unwrap_or_else(|_| ENDPOINT.to_owned());
    let missing = check(endpoint.trim_end_matches('/'), token).await;
    assert!(
        missing.is_empty(),
        "the account sees no resource of these kinds, so nothing is known about them: {missing:?}"
    );
}
