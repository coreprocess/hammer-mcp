//! Telling people by SMS, against a stand-in for the provider.

use std::{collections::BTreeSet, sync::Arc};

use hammer::{config::Pace, stops::Patience};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::{
    A_WHILE, Console, Log, PACE, SHOP, Server, Shop, ban,
    cloud::{
        Cloud, Sort, seven,
        texts::{ACCOUNT, API_KEY, API_SECRET, SENDER},
    },
    column, in_time, send, texts, until,
};

/// The mobile numbers of the people on the list.
const NIGHT: &str = "+447700900001";
const DAY: &str = "+447700900002";
const ALL_ROLES: [&str; 4] = [
    "Hammer.Ban",
    "Hammer.Stop",
    "Hammer.Alert",
    "Hammer.Recipients",
];
const ALERT_TOOLS: [&str; 7] = [
    "alert",
    "end_alert",
    "list_alerts",
    "list_recipients",
    "add_recipient",
    "remove_recipient",
    "test_recipient",
];
const FLOODED: &str = "The shop is flooded with orders, somebody has to stop it";

/// Changes the roles of a token.
fn with_roles(roles: &[&str]) -> impl FnOnce(&mut Value) {
    move |claims| claims["roles"] = json!(roles)
}

/// The variables of a Hammer that tells people through the stand-in, and whatever else it is to have.
pub fn telling<'a>(cloud: &'a Cloud, more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut variables = more.to_vec();
    variables.extend([
        ("ALERT_SMS", "twilio"),
        ("ALERT_NAME", "North"),
        ("ALERT_SENDER", SENDER),
        ("TWILIO_ENDPOINT", cloud.address.as_str()),
        ("TWILIO_ACCOUNT_SID", ACCOUNT),
        ("TWILIO_API_KEY", API_KEY),
        ("TWILIO_API_SECRET", API_SECRET),
    ]);
    variables
}

/// The variables of a Hammer that tells people through the stand-in for seven.
fn through_seven<'a>(cloud: &'a Cloud, key: &'a str) -> [(&'a str, &'a str); 5] {
    [
        ("ALERT_SMS", "seven"),
        ("ALERT_NAME", "North"),
        ("ALERT_SENDER", SENDER),
        ("SEVEN_ENDPOINT", cloud.address.as_str()),
        ("SEVEN_API_KEY", key),
    ]
}

/// A Hammer that tells people, and the token of a person who may do everything at it.
fn start(cloud: &Arc<Cloud>, more: &[(&str, &str)]) -> (Server, String) {
    let server = Server::beside(cloud, &telling(cloud, more));
    (server, cloud.person(with_roles(&ALL_ROLES)))
}

async fn call(server: &Server, token: &str, name: &str, arguments: Value) -> Value {
    let result = server.call_as(token, name, arguments).await;
    result.unwrap_or_else(|error| panic!("{name} failed: {error}"))
}

/// Puts these numbers on the list.
async fn enlist(server: &Server, keeper: &str, numbers: &[&str]) {
    for number in numbers {
        let name = if *number == NIGHT {
            "Night Shift"
        } else {
            "Day Shift"
        };
        let added = json!({"name": name, "number": number});
        let added = call(server, keeper, "add_recipient", added).await;
        assert_eq!(added["outcome"], "added", "{added}");
    }
}

fn alert(key: &str, text: &str) -> Value {
    json!({"key": key, "text": text, "reason": "I may not stop it myself"})
}

/// So many messages has the provider taken.
async fn until_taken(cloud: &Cloud, count: usize) {
    until("the messages are taken", async || {
        cloud.texts().taken.len() >= count
    })
    .await;
}

/// Every message that was to be sent has arrived, so the loop that sends has nothing to write.
async fn until_all_arrived(cloud: &Cloud) {
    until("all arrived", async || {
        let state = cloud.state();
        let notices = state["alerts"]["notices"].as_array();
        let mut messages = notices
            .into_iter()
            .flatten()
            .filter_map(|notice| notice["messages"].as_array())
            .flatten();
        messages.all(|message| message["stage"] == "delivered")
    })
    .await;
}

/// How many messages the provider took, and how often it was asked to take one.
fn taken_of(cloud: &Cloud) -> (usize, usize) {
    let texts = cloud.texts();
    (texts.taken.len(), texts.requests)
}

/// Hammer stopped these, and Azure says that they stand.
async fn until_they_stand(server: &Server, names: &[&str]) {
    until("they stand", async || {
        let stopped = server.stopped().await;
        let stands = |name: &&str| {
            let mut all = stopped.iter();
            all.any(|(known, phase, azure)| {
                known == name && phase == "stopped" && azure == "stopped"
            })
        };
        names.iter().all(stands)
    })
    .await;
}

/// Nothing about the people on the list, nothing that was sent to them and no secret is in the log.
fn assert_discreet(log: &Log, cloud: &Cloud) {
    let text = log.text();
    let sent = cloud.texts().bodies().join("\n");
    let hidden = [
        "+4477",
        "447700900",
        "Night Shift",
        "Day Shift",
        API_SECRET,
        seven::API_KEY,
        FLOODED,
    ];
    for hidden in hidden.into_iter().chain(sent.lines()) {
        assert!(!text.contains(hidden), "the log holds '{hidden}'");
    }
}

#[tokio::test]
async fn a_hammer_that_tells_nobody_is_as_it_was() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let shop = Shop::open(&cloud);
    let server = Server::beside(&cloud, &[]);
    let person = cloud.person(with_roles(&ALL_ROLES));
    let ask = async |body: Value| {
        let headers = [("mcp-protocol-version", "2025-11-25")];
        send(&server.app, Some(&person), "POST", "/mcp", &headers, &body).await
    };

    // it has the tools it had, and says nothing about alerts
    let (_, listed) = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await;
    assert_eq!(column(&listed["result"]["tools"], "name").len(), 7);
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}});
    let (_, greeting) = ask(initialize).await;
    let instructions = greeting["result"]["instructions"].as_str().expect("a text");
    assert!(!instructions.contains("SMS") && !instructions.contains("alert"));
    // a tool for alerts is to it what any unknown tool is
    let unknown = async |name: &str| {
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": {}}});
        ask(call).await
    };
    let never_heard = unknown("restart").await;
    assert_eq!(never_heard.1["error"]["message"], "Unknown tool");
    for tool in ALERT_TOOLS {
        assert_eq!(unknown(tool).await, never_heard, "{tool}");
    }
    // the roles for alerts are no roles here
    let only_alerts = cloud.person(with_roles(&["Hammer.Alert", "Hammer.Recipients"]));
    assert_eq!(server.status_with(Some(&only_alerts)).await.0, 403);

    // stopping and starting answer as before and tell nobody
    let resources = json!([shop.app, shop.web]);
    let stopped = server
        .call("stop", json!({"resources": resources, "reason": "attack"}))
        .await;
    assert_eq!(stopped["accepted"].as_array().expect("a list").len(), 2);
    assert_eq!(stopped.get("sms"), None);
    until_they_stand(&server, &["app", "web"]).await;
    let started = server
        .call("start", json!({"all": true, "reason": "over"}))
        .await;
    assert_eq!(texts(&started["accepted"]).len(), 2);
    assert_eq!(started.get("sms"), None);
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().requests, 0);
    assert!(log.audit("notify").is_empty());
    // the file is the one a Hammer before the alerts wrote, and that one still reads it
    let state = cloud.state();
    assert_eq!(
        (state["version"].as_u64(), state.get("alerts")),
        (Some(2), None)
    );
    assert!(!state.to_string().contains("said"));
}

#[tokio::test]
async fn a_hammer_that_tells_people_says_so_to_its_clients() {
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    let ask = async |body: Value| {
        let headers = [("mcp-protocol-version", "2025-11-25")];
        send(&server.app, Some(&keeper), "POST", "/mcp", &headers, &body).await
    };
    let (_, listed) = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).await;
    let tools = &listed["result"]["tools"];
    assert_eq!(column(tools, "name")[7..], ALERT_TOOLS);
    for tool in tools.as_array().expect("tools") {
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{tool}");
    }
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}});
    let (_, greeting) = ask(initialize).await;
    let instructions = greeting["result"]["instructions"].as_str().expect("a text");
    assert!(
        instructions.contains("list_recipients") && instructions.contains("alert is for one case")
    );
    // what a tool does not know is refused, as with every tool
    let surplus = json!({"key": "case-1", "text": "x", "reason": "y", "to": NIGHT});
    let refused = server.call_as(&keeper, "alert", surplus).await;
    assert!(
        refused
            .expect_err("it is refused")
            .contains("unknown field")
    );
    let refused = server
        .call_as(&keeper, "list_recipients", json!({"page": 1}))
        .await;
    assert!(
        refused
            .expect_err("it is refused")
            .contains("unknown field")
    );
}

#[tokio::test]
async fn stopping_and_starting_tell_the_list_once() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let shop = Shop::open(&cloud);
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT, DAY]).await;
    // an agent that may stop needs no role for alerts: the people are told by Hammer
    let agent = cloud.application(|_| {});
    let stop = json!({"resources": [shop.app, shop.web], "reason": "an attack gets through"});
    let stopped = call(&server, &agent, "stop", stop.clone()).await;
    assert_eq!(stopped["sms"], "queued");
    until_taken(&cloud, 2).await;
    let said =
        "North: STOP ordered by Orchestrator for 2: app, web. Reason: an attack gets through";
    assert_eq!(cloud.texts().to(NIGHT), [said]);
    assert_eq!(cloud.texts().to(DAY), [said]);
    assert!(cloud.texts().taken.iter().all(|text| text.from == SENDER));
    assert!(!stopped.to_string().contains("+44"));

    // a call that changes nothing tells nobody
    let again = call(&server, &agent, "stop", stop).await;
    assert_eq!(texts(&again["already"]).len(), 2);
    assert_eq!(again.get("sms"), None);
    until_they_stand(&server, &["app", "web"]).await;

    let started = call(
        &server,
        &keeper,
        "start",
        json!({"all": true, "reason": "it is over"}),
    )
    .await;
    assert_eq!(started["sms"], "queued");
    until_taken(&cloud, 4).await;
    let said = "North: START ordered by Ada for 2: app, web. Reason: it is over";
    assert_eq!(cloud.texts().to(NIGHT)[1], said);
    assert_eq!(cloud.texts().to(DAY)[1], said);
    let nothing_left = call(
        &server,
        &keeper,
        "start",
        json!({"all": true, "reason": "once more"}),
    )
    .await;
    assert_eq!(nothing_left.get("sms"), None);

    // every message is asked about until it arrived
    until("all arrived", async || {
        log.audit("sms_delivered").len() == 4
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 4);
    let notices = log.audit("notify");
    assert_eq!(column(&json!(notices), "kind"), ["stop", "start"]);
    assert_eq!(column(&json!(notices), "sms"), ["queued", "queued"]);
    assert_eq!(notices[0]["recipients"], 2);
    assert_eq!(log.audit("sms_accepted").len(), 4);
    assert!(log.lines("alarm", "sms_failed").is_empty());
    // whoever keeps the list sees what became of the last message to each
    let listed = call(&server, &keeper, "list_recipients", json!({})).await;
    let last = &listed["recipients"][0]["last"];
    assert_eq!(
        (&last["kind"], &last["stage"]),
        (&json!("start"), &json!("delivered"))
    );
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn an_alert_reaches_the_list_once() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT, DAY]).await;
    // people and agents open alerts alike; whoever may alert need not be able to stop
    let reviewer = cloud.application(with_roles(&["Hammer.Alert"]));
    let person = cloud.person(with_roles(&["Hammer.Alert"]));
    let reader = cloud.person(with_roles(&["Hammer.Ban"]));

    let opened = call(&server, &reviewer, "alert", alert("case-7", FLOODED)).await;
    let expected = json!({"key": "case-7", "outcome": "opened", "sms": "queued", "recipients": 2});
    assert_eq!(opened, expected);
    until_taken(&cloud, 2).await;
    let said = format!("North: {FLOODED}");
    assert_eq!(cloud.texts().to(NIGHT), [said.as_str()]);
    assert_eq!(cloud.texts().to(DAY), [said.as_str()]);

    // one case alerts once, whoever calls and whatever the text
    for token in [&reviewer, &person] {
        let again = call(&server, token, "alert", alert(" case-7 ", "It got worse")).await;
        assert_eq!(again, json!({"key": "case-7", "outcome": "already_open"}));
    }
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 2);

    // everybody who may read sees the alert and how far its messages got, and nobody's number
    until("both arrived", async || {
        let listed = call(&server, &reader, "list_alerts", json!({})).await;
        listed["entries"][0]["sms"]["delivered"] == 2
    })
    .await;
    let listed = call(&server, &reader, "list_alerts", json!({})).await;
    assert_eq!(
        (&listed["total"], &listed["recipients"]),
        (&json!(1), &json!(2))
    );
    let entry = &listed["entries"][0];
    assert_eq!(
        (&entry["key"], &entry["text"]),
        (&json!("case-7"), &json!(FLOODED))
    );
    assert_eq!(
        entry["by"],
        json!({"name": "Orchestrator", "kind": "application"})
    );
    let tally = json!({"sms": "queued", "recipients": 2, "pending": 0, "sent": 0, "delivered": 2, "failed": 0});
    assert_eq!(entry["sms"], tally);
    assert!(!listed.to_string().contains("+44") && !listed.to_string().contains("Shift"));

    // ending it tells the list that it is over
    let end = json!({"key": "case-7", "reason": "it is dealt with"});
    let ended = call(&server, &person, "end_alert", end.clone()).await;
    let expected = json!({"key": "case-7", "outcome": "ended", "sms": "queued", "recipients": 2});
    assert_eq!(ended, expected);
    until_taken(&cloud, 4).await;
    let said = "North: Alert case-7 ended by Ada: it is dealt with";
    assert_eq!(cloud.texts().to(NIGHT)[1], said);
    let again = call(&server, &reviewer, "end_alert", end).await;
    assert_eq!(again, json!({"key": "case-7", "outcome": "not_open"}));
    let open = call(&server, &reader, "list_alerts", json!({})).await;
    assert_eq!(open["total"], 0);
    let past = call(&server, &reader, "list_alerts", json!({"ended": true})).await;
    let entry = &past["entries"][0];
    assert_eq!(entry["ended_by"], json!({"name": "Ada", "kind": "person"}));
    assert_eq!(entry["end_reason"], "it is dealt with");
    assert_eq!(entry["end_sms"]["recipients"], 2);
    // the case can come back
    let reopened = call(&server, &reviewer, "alert", alert("case-7", "It is back")).await;
    assert_eq!(reopened["outcome"], "opened");
    until_taken(&cloud, 6).await;

    // what cannot be an alert is refused as a whole
    let long = "x".repeat(301);
    let refused = [
        (alert("case 8", "text"), "A key is"),
        (alert("", "text"), "A key is"),
        (alert("case-8", " \n "), "a text is required"),
        (alert("case-8", &long), "longer than 300"),
        (
            json!({"key": "case-8", "text": "text", "reason": " "}),
            "reason",
        ),
    ];
    for (wish, expected) in refused {
        let said = server.call_as(&reviewer, "alert", wish.clone()).await;
        let said = said.expect_err("it is refused");
        assert!(said.contains(expected), "{wish}: {said}");
    }
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 6);

    assert_eq!(
        column(&json!(log.audit("open_alert")), "key"),
        ["case-7", "case-7"]
    );
    assert_eq!(log.audit("open_alert")[0]["by"], "Orchestrator");
    assert_eq!(log.audit("end_alert").len(), 1);
    let refusals = log.audit("refuse_alert");
    assert_eq!(
        column(&json!(refusals), "code"),
        ["already_open", "already_open", "not_open"]
    );
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn the_list_is_kept_by_whoever_may() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    let add = |name: &str, number: &str| json!({"name": name, "number": number});

    let added = call(
        &server,
        &keeper,
        "add_recipient",
        add(" Night\nShift ", NIGHT),
    )
    .await;
    assert_eq!(
        added,
        json!({"outcome": "added", "id": 1, "name": "Night Shift"})
    );
    // a number is on the list once, however it is written
    let again = call(
        &server,
        &keeper,
        "add_recipient",
        add("Somebody else", "+44 7700 900001"),
    )
    .await;
    assert_eq!(
        again,
        json!({"outcome": "already", "id": 1, "name": "Night Shift"})
    );
    let added = call(
        &server,
        &keeper,
        "add_recipient",
        add("Day Shift", "+44 7700 900002"),
    )
    .await;
    assert_eq!(added["id"], 2);
    for (wish, expected) in [
        (add("Somebody", "07700 900003"), "international form"),
        (add("Somebody", "+44"), "international form"),
        (add(" ", "+447700900003"), "A name is required"),
    ] {
        let said = server.call_as(&keeper, "add_recipient", wish).await;
        assert!(said.expect_err("it is refused").contains(expected));
    }

    let listed = call(&server, &keeper, "list_recipients", json!({})).await;
    assert_eq!(listed["capacity"], 20);
    assert_eq!(column(&listed["recipients"], "number"), [DAY, NIGHT]);
    assert_eq!(
        column(&listed["recipients"], "name"),
        ["Day Shift", "Night Shift"]
    );
    let night = &listed["recipients"][1];
    assert_eq!(night["added_by"], json!({"name": "Ada", "kind": "person"}));
    assert_eq!(night.get("last"), None);

    // a test goes to one number alone
    let number = |number: &str| json!({"number": number});
    let tested = call(
        &server,
        &keeper,
        "test_recipient",
        number("+44 7700 900001"),
    )
    .await;
    assert_eq!(tested, json!({"outcome": "queued"}));
    until_taken(&cloud, 1).await;
    let said = "North: Test. The alerts of this Hammer reach this number.";
    assert_eq!(cloud.texts().to(NIGHT), [said]);
    let nobody = call(&server, &keeper, "test_recipient", number("+447700900009")).await;
    assert_eq!(nobody, json!({"outcome": "not_listed"}));
    until("it arrived", async || {
        let listed = call(&server, &keeper, "list_recipients", json!({})).await;
        listed["recipients"][1]["last"]["stage"] == "delivered"
    })
    .await;
    let listed = call(&server, &keeper, "list_recipients", json!({})).await;
    assert_eq!(listed["recipients"][1]["last"]["kind"], "test");

    // whoever is taken off the list gets nothing any more
    let removed = call(&server, &keeper, "remove_recipient", number(DAY)).await;
    assert_eq!(removed, json!({"outcome": "removed"}));
    let again = call(&server, &keeper, "remove_recipient", number(DAY)).await;
    assert_eq!(again, json!({"outcome": "not_listed"}));
    let opened = call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    assert_eq!(opened["recipients"], 1);
    until_taken(&cloud, 2).await;
    tokio::time::sleep(A_WHILE).await;
    assert!(cloud.texts().to(DAY).is_empty());
    assert_eq!(cloud.texts().taken.len(), 2);

    // the log names the people by the IDs of the list
    assert_eq!(log.audit("add_recipient").len(), 2);
    assert_eq!(log.audit("add_recipient")[1]["recipient"], 2);
    assert_eq!(log.audit("remove_recipient")[0]["recipient"], 2);
    assert_eq!(log.audit("test_recipient").len(), 1);
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn a_message_that_does_not_arrive_is_told_once() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT, DAY]).await;
    let last_of_day = async || {
        let listed = call(&server, &keeper, "list_recipients", json!({})).await;
        listed["recipients"][0]["last"].clone()
    };
    let failures = || log.lines("alarm", "sms_failed");

    // the provider refuses a number: that is final, and it says so with the number in its words
    cloud.texts().unreachable.insert(DAY.into(), (400, 21614));
    call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    until("it is told", async || failures().len() == 1).await;
    let alarm = &failures()[0];
    assert_eq!(
        (&alarm["why"], &alarm["code"], &alarm["kind"]),
        (&json!("refused"), &json!(21614), &json!("alert"))
    );
    let failed = log.audit("sms_failed");
    assert_eq!(
        (&failed[0]["recipient"], &failed[0]["why"]),
        (&json!(2), &json!("refused"))
    );
    let last = last_of_day().await;
    assert_eq!(
        (&last["stage"], &last["why"], &last["code"]),
        (&json!("failed"), &json!("refused"), &json!(21614))
    );
    // the others get theirs, and nothing is tried again
    until_taken(&cloud, 1).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (1, 2));

    // the provider takes a message and cannot deliver it
    cloud.texts().unreachable.clear();
    cloud
        .texts()
        .fates
        .insert(DAY.into(), ("undelivered", Some(30003)));
    call(
        &server,
        &keeper,
        "alert",
        alert("case-2", "The second case"),
    )
    .await;
    until("it is told", async || failures().len() == 2).await;
    let alarm = &failures()[1];
    assert_eq!(
        (&alarm["why"], &alarm["code"]),
        (&json!("undelivered"), &json!(30003))
    );
    assert_eq!(last_of_day().await["why"], "undelivered");
    // it is not sent again: the provider would bill it again and deliver it as little
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().to(DAY).len(), 1);

    // a carrier that never says more than that it took the message: that is no failure
    cloud.texts().fates.insert(DAY.into(), ("sent", None));
    call(&server, &keeper, "alert", alert("case-3", "The third case")).await;
    until_taken(&cloud, 5).await;
    until("the provider was asked", async || {
        let listed = call(&server, &keeper, "list_alerts", json!({})).await;
        let tally = &listed["entries"][0]["sms"];
        (&tally["delivered"], &tally["sent"]) == (&json!(1), &json!(1))
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(last_of_day().await["stage"], "sent");
    assert_eq!(failures().len(), 2);
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn a_provider_that_does_not_answer_is_asked_again() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;

    // it is busy, then it fails: neither time it took the message
    cloud.texts().refusals.extend([(429, 20429), (503, 20500)]);
    call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    until_taken(&cloud, 1).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (1, 3));
    assert!(log.lines("alarm", "sms_failed").is_empty());

    // it fails every time: after the last attempt the message has failed, and somebody is told
    let attempts = PACE.sending.attempts as usize;
    cloud
        .texts()
        .refusals
        .extend(vec![(503, 20500); attempts + 2]);
    call(
        &server,
        &keeper,
        "alert",
        alert("case-2", "The second case"),
    )
    .await;
    until("it is given up", async || {
        log.lines("alarm", "sms_failed").len() == 1
    })
    .await;
    assert_eq!(log.lines("alarm", "sms_failed")[0]["why"], "no_answer");
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (1, 3 + attempts));
    cloud.texts().refusals.clear();

    // It takes the message and the answer comes too late: nobody knows whether it is on its way. Rather twice
    // than never: it is sent once more.
    cloud.texts().hangs = 1;
    call(&server, &keeper, "alert", alert("case-3", "The third case")).await;
    until_taken(&cloud, 3).await;
    tokio::time::sleep(A_WHILE).await;
    let third = "North: The third case";
    assert_eq!(cloud.texts().to(NIGHT)[1..], [third, third]);
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn a_hammer_sends_through_seven_as_well() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let server = Server::beside(&cloud, &through_seven(&cloud, seven::API_KEY));
    let keeper = cloud.person(with_roles(&ALL_ROLES));
    enlist(&server, &keeper, &[NIGHT, DAY]).await;
    let failures = || log.lines("alarm", "sms_failed");
    let last_of_day = async || {
        let listed = call(&server, &keeper, "list_recipients", json!({})).await;
        listed["recipients"][0]["last"].clone()
    };

    // everybody on the list gets the text, from the sender, and seven is asked whether it arrived
    let called = call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    assert_eq!(called["sms"], "queued", "{called}");
    until_taken(&cloud, 2).await;
    until_all_arrived(&cloud).await;
    let told = format!("North: {FLOODED}");
    for number in [NIGHT, DAY] {
        assert_eq!(cloud.texts().to(number), [told.as_str()]);
    }
    assert!(cloud.texts().taken.iter().all(|text| text.from == SENDER));
    assert!(cloud.texts().asked >= 2);
    assert_eq!(last_of_day().await["stage"], "delivered");

    // "an error has occurred during sending": nobody knows whether it is on its way, so it is sent once more
    cloud.texts().refusals.push_back((200, 600));
    call(
        &server,
        &keeper,
        "alert",
        alert("case-2", "The second case"),
    )
    .await;
    until_taken(&cloud, 4).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (4, 5));
    assert!(failures().is_empty());

    // seven refuses a number: that is final, and its code says why
    cloud.texts().unreachable.insert(DAY.into(), (200, 202));
    call(&server, &keeper, "alert", alert("case-3", "The third case")).await;
    until("it is told", async || failures().len() == 1).await;
    assert_eq!(
        (&failures()[0]["why"], &failures()[0]["code"]),
        (&json!("refused"), &json!(202))
    );
    until_taken(&cloud, 5).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (5, 7));

    // seven takes a message and cannot deliver it: it gives that no number
    cloud.texts().unreachable.clear();
    let not_delivered = ("NOTDELIVERED", None);
    cloud.texts().fates.insert(DAY.into(), not_delivered);
    call(
        &server,
        &keeper,
        "alert",
        alert("case-4", "The fourth case"),
    )
    .await;
    until("it is told", async || failures().len() == 2).await;
    assert_eq!(failures()[1]["why"], "undelivered");
    assert_eq!(failures()[1].get("code"), None);
    assert_eq!(last_of_day().await["why"], "undelivered");

    // a carrier that never says more than that it took the message: that is no failure
    cloud
        .texts()
        .fates
        .insert(DAY.into(), ("TRANSMITTED", None));
    call(&server, &keeper, "alert", alert("case-5", "The fifth case")).await;
    until_taken(&cloud, 9).await;
    until("seven was asked", async || {
        let listed = call(&server, &keeper, "list_alerts", json!({})).await;
        let tally = &listed["entries"][0]["sms"];
        (&tally["delivered"], &tally["sent"]) == (&json!(1), &json!(1))
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(last_of_day().await["stage"], "sent");

    // seven takes a message and its answer comes too late: rather twice than never
    cloud.texts().hangs = 1;
    call(&server, &keeper, "alert", alert("case-6", "The sixth case")).await;
    until_taken(&cloud, 12).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 12);
    assert_eq!(failures().len(), 2);
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn a_key_seven_does_not_know_is_told() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let server = Server::beside(&cloud, &through_seven(&cloud, "another-key"));
    let keeper = cloud.person(with_roles(&ALL_ROLES));
    enlist(&server, &keeper, &[NIGHT]).await;

    call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    until("it is told", async || {
        log.lines("alarm", "sms_failed").len() == 1
    })
    .await;
    let alarm = &log.lines("alarm", "sms_failed")[0];
    assert_eq!(
        (&alarm["why"], &alarm["code"]),
        (&json!("refused"), &json!(900))
    );
    // nothing was taken, nothing is tried again, and the key is in no line
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(taken_of(&cloud), (0, 0));
    assert!(!log.text().contains("another-key"));
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn two_instances_send_every_message_once() {
    let cloud = Cloud::start().await;
    let more = [("ALERT_MAX_PER_HOUR", "100")];
    let (one, keeper) = start(&cloud, &more);
    let (two, _) = start(&cloud, &more);
    enlist(&one, &keeper, &[NIGHT, DAY]).await;
    let third = json!({"name": "Day Shift", "number": "+447700900003"});
    call(&two, &keeper, "add_recipient", third).await;

    let mut calls = JoinSet::new();
    for number in 0..12 {
        let server = if number % 2 == 0 { &one } else { &two };
        let (app, token) = (server.app.clone(), keeper.clone());
        calls.spawn(async move {
            let arguments = alert(&format!("case-{number}"), &format!("Case {number}"));
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "alert", "arguments": arguments}});
            let (status, answer) = send(&app, Some(&token), "POST", "/mcp", &[], &body).await;
            assert_eq!(status, 200, "{answer}");
            assert_eq!(
                answer["result"]["structuredContent"]["sms"], "queued",
                "{answer}"
            );
        });
    }
    while let Some(called) = calls.join_next().await {
        called.expect("no panic");
    }
    until_taken(&cloud, 36).await;
    until("all arrived", async || {
        let listed = call(&one, &keeper, "list_alerts", json!({})).await;
        let entries = listed["entries"].as_array().expect("entries").iter();
        entries
            .filter(|entry| entry["sms"]["delivered"] == 3)
            .count()
            == 12
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    // nothing is lost and nothing is sent twice, although both saw every message
    let taken = cloud.texts().taken.clone();
    assert_eq!(taken.len(), 36);
    let different: BTreeSet<(&str, &str)> = taken
        .iter()
        .map(|text| (text.to.as_str(), text.body.as_str()))
        .collect();
    assert_eq!(different.len(), 36);
    assert!(cloud.blob().conflicts > 0, "they never met");
}

#[tokio::test]
async fn what_an_instance_left_behind_is_sent_by_another() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    call(&server, &keeper, "test_recipient", json!({"number": NIGHT})).await;
    until_taken(&cloud, 1).await;
    // another instance marked a message as its own and died before it sent it
    let leave = |state: &mut Value| {
        let alerts = &mut state["alerts"];
        let claim =
            json!({"by": "the one that died", "until": in_time(time::Duration::milliseconds(700))});
        let message = json!({"to": 1, "stage": "queued", "attempts": 1, "claim": claim});
        let notice = json!({"id": 2, "kind": "alert", "text": "North: left behind", "sms": "queued",
            "at": in_time(time::Duration::ZERO), "messages": [message], "alarmed": false});
        // and it wrote down that a message failed, and died before it told the log
        let failed =
            json!({"to": 1, "stage": "failed", "attempts": 1, "why": "refused", "code": 21614});
        let unheard = json!({"id": 3, "kind": "stop", "text": "North: unheard", "sms": "queued",
            "at": in_time(time::Duration::ZERO), "messages": [failed], "alarmed": false});
        let notices = alerts["notices"].as_array_mut().expect("notices");
        notices.extend([notice, unheard]);
        alerts["last_notice"] = 3.into();
    };
    cloud.blob().rewrite(leave);
    // for as long as the mark holds, nobody else sends
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 1);
    until_taken(&cloud, 2).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().to(NIGHT)[1..], ["North: left behind"]);
    let message = cloud.state()["alerts"]["notices"][1]["messages"][0].clone();
    assert_eq!(
        (&message["attempts"], message.get("claim")),
        (&json!(2), None)
    );
    // the log is told by whoever finds the failure, once
    let alarms = log.lines("alarm", "sms_failed");
    assert_eq!(alarms.len(), 1);
    assert_eq!(
        (&alarms[0]["notice"], &alarms[0]["why"], &alarms[0]["code"]),
        (&json!(3), &json!("refused"), &json!(21614))
    );
    assert_eq!(cloud.state()["alerts"]["notices"][2]["alarmed"], true);
}

#[tokio::test]
async fn what_the_provider_took_is_not_sent_again_while_the_file_cannot_be_written() {
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    // the provider takes its time, and meanwhile the storage goes down
    cloud.texts().slow = Some(PACE.sending.takes / 2);
    call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    until_taken(&cloud, 1).await;
    cloud.blob().is_down = true;
    // The mark of the instance runs out, and nothing says in the file that the message is sent. The instance knows
    // it, and writes it down before it sends anything.
    tokio::time::sleep(PACE.sending.claim + A_WHILE).await;
    cloud.blob().is_down = false;
    until("it arrived", async || {
        cloud.state()["alerts"]["notices"][0]["messages"][0]["stage"] == "delivered"
    })
    .await;
    assert_eq!(taken_of(&cloud), (1, 1));
    assert_eq!(
        cloud.state()["alerts"]["notices"][0]["messages"][0]["attempts"],
        1
    );
}

#[tokio::test]
async fn a_few_messages_are_under_way_at_once() {
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    for place in 1..=20 {
        let added = json!({"name": "Somebody", "number": format!("+4477009001{place:02}")});
        call(&server, &keeper, "add_recipient", added).await;
    }
    let marked = |state: &Value| {
        let messages = state["alerts"]["notices"][0]["messages"].as_array();
        let messages = messages.map(Vec::as_slice).unwrap_or_default().iter();
        messages
            .filter(|message| message.get("claim").is_some())
            .count()
    };
    cloud.texts().slow = Some(PACE.sending.takes / 2);
    call(&server, &keeper, "alert", alert("case-1", FLOODED)).await;
    // what became of the first ones is written down before the next ones are marked
    until("some are marked", async || marked(&cloud.state()) > 0).await;
    let mut most = 0;
    while cloud.texts().taken.len() < 20 {
        most = most.max(marked(&cloud.state()));
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(most, 8);
    until("all arrived", async || {
        let listed = call(&server, &keeper, "list_alerts", json!({})).await;
        listed["entries"][0]["sms"]["delivered"] == 20
    })
    .await;
    assert_eq!(taken_of(&cloud), (20, 20));
}

#[tokio::test]
async fn the_limit_of_the_hour_and_an_empty_list_are_told() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let (server, keeper) = start(&cloud, &[("ALERT_MAX_PER_HOUR", "2")]);

    // nobody is on the list: the alert is open all the same, and the caller and the operator learn it
    let opened = call(&server, &keeper, "alert", alert("case-0", FLOODED)).await;
    let expected =
        json!({"key": "case-0", "outcome": "opened", "sms": "no_recipients", "recipients": 0});
    assert_eq!(opened, expected);
    assert_eq!(log.lines("alarm", "sms_nobody").len(), 1);

    // An alert nobody heard of does not keep its key: once somebody is on the list, the next call tells them.
    enlist(&server, &keeper, &[NIGHT]).await;
    for case in 0..=1 {
        let wish = alert(&format!("case-{case}"), "A case");
        let opened = call(&server, &keeper, "alert", wish).await;
        assert_eq!(
            (&opened["outcome"], &opened["sms"]),
            (&json!("opened"), &json!("queued"))
        );
    }
    let open = call(&server, &keeper, "list_alerts", json!({})).await;
    assert_eq!(open["total"], 2);
    // a loop of calls costs no more than the limit
    for case in [3, 4, 3] {
        let wish = alert(&format!("case-{case}"), "A case");
        let opened = call(&server, &keeper, "alert", wish).await;
        assert_eq!(
            (&opened["outcome"], &opened["sms"]),
            (&json!("opened"), &json!("limit"))
        );
    }
    let open = call(&server, &keeper, "list_alerts", json!({})).await;
    assert_eq!(open["total"], 4);
    let unheard = json!({"sms": "limit", "recipients": 0, "pending": 0, "sent": 0, "delivered": 0, "failed": 0});
    assert_eq!(open["entries"][0]["sms"], unheard);
    // nobody is told that something is over they never heard of
    let end = json!({"key": "case-3", "reason": "it is dealt with"});
    let ended = call(&server, &keeper, "end_alert", end).await;
    assert_eq!(ended, json!({"key": "case-3", "outcome": "ended"}));
    let past = call(&server, &keeper, "list_alerts", json!({"ended": true})).await;
    assert_eq!(past["entries"][0].get("end_sms"), None);
    let tested = call(&server, &keeper, "test_recipient", json!({"number": NIGHT})).await;
    assert_eq!(tested, json!({"outcome": "limit"}));
    // a stop is carried out whether or not anybody is told
    let stopped = call(
        &server,
        &keeper,
        "stop",
        json!({"resources": [web], "reason": "attack"}),
    )
    .await;
    assert_eq!(stopped["sms"], "limit");
    until_they_stand(&server, &["web"]).await;
    until_taken(&cloud, 2).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().taken.len(), 2);
    // the operator is told once, not with every call
    assert_eq!(log.lines("alarm", "sms_limit").len(), 1);
    let limited = log.audit("notify");
    let limited = limited.iter().filter(|line| line["sms"] == "limit");
    assert_eq!(limited.count(), 5);
    assert_discreet(&log, &cloud);
}

#[tokio::test]
async fn a_call_whose_write_got_no_answer_tells_once() {
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    // the storage writes, but its answer is a failure: the file tells that the change is made
    cloud.blob().loses_answers = 1;
    let opened = call(&server, &keeper, "alert", alert("case-1", "The first case")).await;
    assert_eq!(
        (&opened["outcome"], &opened["sms"]),
        (&json!("opened"), &json!("queued"))
    );
    // the write that gets no answer is the one of the call, not one of the loop that sends
    until_all_arrived(&cloud).await;
    cloud.blob().loses_answers = 1;
    let tested = call(&server, &keeper, "test_recipient", json!({"number": NIGHT})).await;
    assert_eq!(tested, json!({"outcome": "queued"}));
    until_taken(&cloud, 2).await;

    // its answer is late and a failure, and another instance writes in between: the change is made again and
    // finds itself done
    for (tool, arguments) in [
        ("alert", alert("case-2", "The second case")),
        ("test_recipient", json!({"number": NIGHT})),
    ] {
        until_all_arrived(&cloud).await;
        let written = {
            let mut blob = cloud.blob();
            blob.loses_answers = 1;
            blob.slow_answers = Some(A_WHILE);
            blob.writes
        };
        let another_instance = async {
            until("the write arrives", async || cloud.blob().writes > written).await;
            let mut blob = cloud.blob();
            blob.slow_answers = None;
            blob.rewrite(|state| state["alerts"]["recipients"]["1"]["name"] = "Night".into());
        };
        let (answer, ()) = tokio::join!(call(&server, &keeper, tool, arguments), another_instance);
        let outcome = if tool == "alert" { "opened" } else { "queued" };
        assert_eq!(answer["outcome"], outcome, "{tool}");
    }
    until_taken(&cloud, 4).await;
    tokio::time::sleep(A_WHILE).await;
    let test = "North: Test. The alerts of this Hammer reach this number.";
    assert_eq!(
        cloud.texts().to(NIGHT),
        [
            "North: The first case",
            test,
            "North: The second case",
            test
        ]
    );
    assert_eq!(cloud.state()["alerts"]["last_notice"], 4);
}

#[tokio::test]
async fn a_stop_whose_write_got_no_answer_tells_once() {
    let cloud = Cloud::start().await;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    let stop = |reason: &str| json!({"resources": [web], "reason": reason});
    call(&server, &keeper, "stop", stop("attack")).await;
    until_they_stand(&server, &["web"]).await;
    until_all_arrived(&cloud).await;

    // Somebody starts it, and it is stopped again. The answer of that write is late and a failure, and meanwhile
    // another instance carries the order out: the call looks as if it had still to be made.
    cloud.things().get(&web).is_running = true;
    let written = {
        let mut blob = cloud.blob();
        blob.loses_answers = 1;
        blob.slow_answers = Some(A_WHILE);
        blob.writes
    };
    let another_instance = async {
        until("the write arrives", async || cloud.blob().writes > written).await;
        cloud.things().get(&web).is_running = false;
        let mut blob = cloud.blob();
        blob.slow_answers = None;
        blob.rewrite(|state| state["stopped"][&web]["phase"] = "stopped".into());
    };
    let call = call(&server, &keeper, "stop", stop("it is back"));
    let (stopped, ()) = tokio::join!(call, another_instance);
    // the caller learns what the call did, and the people are told once
    assert_eq!(stopped["accepted"][0]["again"], true, "{stopped}");
    assert_eq!(stopped["sms"], "queued");
    until_taken(&cloud, 2).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(
        later(&cloud, 1),
        ["North: STOP ordered by Ada for 1: web. Reason: it is back"]
    );
}

#[tokio::test]
async fn the_limit_is_told_although_the_write_got_no_answer() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[("ALERT_MAX_PER_HOUR", "1")]);
    enlist(&server, &keeper, &[NIGHT]).await;
    call(&server, &keeper, "alert", alert("case-1", "The first case")).await;
    until_all_arrived(&cloud).await;
    let written = {
        let mut blob = cloud.blob();
        blob.loses_answers = 1;
        blob.slow_answers = Some(A_WHILE);
        blob.writes
    };
    let another_instance = async {
        until("the write arrives", async || cloud.blob().writes > written).await;
        let mut blob = cloud.blob();
        blob.slow_answers = None;
        blob.rewrite(|state| state["alerts"]["recipients"]["1"]["name"] = "Night".into());
    };
    let call = call(
        &server,
        &keeper,
        "alert",
        alert("case-2", "The second case"),
    );
    let (opened, ()) = tokio::join!(call, another_instance);
    assert_eq!(
        (&opened["outcome"], &opened["sms"]),
        (&json!("opened"), &json!("limit"))
    );
    // one notice, and the operator learns that nobody is told
    assert_eq!(cloud.state()["alerts"]["last_notice"], 2);
    assert_eq!(log.lines("alarm", "sms_limit").len(), 1);
    assert_eq!(log.audit("notify").len(), 2);
}

/// The texts that were sent to the night shift after the first so many.
fn later(cloud: &Cloud, after: usize) -> Vec<String> {
    let texts = cloud.texts();
    let sent = texts.to(NIGHT).into_iter().skip(after);
    sent.map(str::to_owned).collect()
}

#[tokio::test]
async fn trouble_is_told_once_whoever_looks() {
    let cloud = Cloud::start().await;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let app = cloud.things().add(SHOP, Sort::App, "app");
    let pace = Pace {
        stuck: A_WHILE,
        ..PACE
    };
    let variables = telling(&cloud, &[]);
    let server = Server::paced(&cloud, &variables, pace);
    let keeper = cloud.person(with_roles(&ALL_ROLES));
    enlist(&server, &keeper, &[NIGHT]).await;

    cloud.things().get(&app).is_stubborn = true;
    let stop = json!({"resources": [app, web], "reason": "attack"});
    call(&server, &keeper, "stop", stop).await;
    until_they_stand(&server, &["web"]).await;
    // the app does not stop
    until("it is told", async || later(&cloud, 1).len() == 1).await;
    assert_eq!(
        later(&cloud, 1),
        ["North: STUCK, does not stop or start: app"]
    );
    // somebody starts the web app
    cloud.things().get(&web).is_running = true;
    until("it is told", async || later(&cloud, 2).len() == 1).await;
    assert_eq!(
        later(&cloud, 2),
        ["North: RUNS AGAIN, somebody started what Hammer stopped: web"]
    );

    // Another instance and a restart see the same. They tell the log, and the people are not told again.
    let (log, _collecting) = Log::collect();
    let second = Server::paced(&cloud, &variables, pace);
    until("the second one saw it", async || {
        !log.lines("alarm", "stuck").is_empty() && !log.lines("alarm", "runs_again").is_empty()
    })
    .await;
    drop(server);
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(later(&cloud, 3), [] as [&str; 0]);
    let state = cloud.state();
    assert_eq!(
        state["stopped"][&app]["said"],
        json!({"stuck": "yes", "runs_again": "no"})
    );
    assert_eq!(state["stopped"][&web]["said"]["runs_again"], "yes");

    // a new call is a new matter: it is told, and what comes of it is told again
    let stop = json!({"resources": [web], "reason": "it is back"});
    let again = call(&second, &keeper, "stop", stop).await;
    assert_eq!(again["sms"], "queued");
    until_they_stand(&second, &["web"]).await;
    until("it is told", async || later(&cloud, 3).len() == 1).await;
    assert_eq!(cloud.state()["stopped"][&web].get("said"), None);
    cloud.things().get(&web).is_running = true;
    until("it is told", async || later(&cloud, 4).len() == 1).await;
    assert!(later(&cloud, 4)[0].contains("RUNS AGAIN"));
}

#[tokio::test]
async fn trouble_nobody_could_be_told_is_told_when_somebody_can() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let app = cloud.things().add(SHOP, Sort::App, "app");
    let pace = Pace {
        stuck: A_WHILE,
        ..PACE
    };
    let server = Server::paced(&cloud, &telling(&cloud, &[]), pace);
    let keeper = cloud.person(with_roles(&ALL_ROLES));
    let about_stuck = || -> Vec<String> {
        let notices = log.audit("notify");
        let stuck = notices.iter().filter(|line| line["kind"] == "stuck");
        let sms = stuck.filter_map(|line| line["sms"].as_str());
        sms.map(str::to_owned).collect()
    };

    // the app and the web app do not stop, and nobody is on the list
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    cloud.things().get(&app).is_stubborn = true;
    cloud.things().get(&web).is_stubborn = true;
    let stop = json!({"resources": [app, web], "reason": "attack"});
    let stopped = call(&server, &keeper, "stop", stop).await;
    assert_eq!(stopped["sms"], "no_recipients");
    until("it is written down", async || !about_stuck().is_empty()).await;
    assert_eq!(cloud.state()["stopped"][&app]["said"]["stuck"], "owed");
    assert_eq!(cloud.state()["stopped"][&web]["said"]["stuck"], "owed");
    // that is written down once, not with every look
    tokio::time::sleep(2 * A_WHILE).await;
    assert_eq!(about_stuck(), ["no_recipients"]);
    assert_eq!(cloud.texts().requests, 0);

    // The web app stops after all. Then somebody is put on the list: the app still does not stop, so they are told
    // about it, once, and not about what is over.
    cloud.things().get(&web).is_stubborn = false;
    until_they_stand(&server, &["web"]).await;
    enlist(&server, &keeper, &[NIGHT]).await;
    until_taken(&cloud, 1).await;
    tokio::time::sleep(2 * A_WHILE).await;
    assert_eq!(
        cloud.texts().to(NIGHT),
        ["North: STUCK, does not stop or start: app"]
    );
    assert_eq!(about_stuck(), ["no_recipients", "queued"]);
    assert_eq!(cloud.state()["stopped"][&app]["said"]["stuck"], "yes");
}

#[tokio::test]
async fn what_waited_too_long_is_not_sent() {
    let (log, _collecting) = Log::collect();
    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    call(&server, &keeper, "test_recipient", json!({"number": NIGHT})).await;
    until_taken(&cloud, 1).await;
    drop(server);
    // while no Hammer sent, two notices waited: one for hours, one for a moment
    let leave = |state: &mut Value| {
        let alerts = &mut state["alerts"];
        let notice = |id: u64, text: &str, at: time::Duration| {
            let message = json!({"to": 1, "stage": "queued", "attempts": 0});
            json!({"id": id, "kind": "alert", "text": text, "sms": "queued", "at": in_time(at),
                "messages": [message], "alarmed": false})
        };
        let notices = alerts["notices"].as_array_mut().expect("notices");
        notices.push(notice(2, "North: long ago", -time::Duration::hours(2)));
        notices.push(notice(3, "North: just now", time::Duration::ZERO));
        alerts["last_notice"] = 3.into();
    };
    cloud.blob().rewrite(leave);

    // a Hammer that tells nobody leaves all of it as it is
    let silent = Server::beside(&cloud, &[]);
    assert_eq!(silent.list().await, [] as [&str; 0]);
    silent.call("ban_ips", ban(&["198.18.5.1"])).await;
    tokio::time::sleep(A_WHILE).await;
    let state = cloud.state();
    assert_eq!(state["version"], 3);
    let stage = |state: &Value, place: usize| {
        state["alerts"]["notices"][place]["messages"][0]["stage"].clone()
    };
    assert_eq!(
        (stage(&state, 1), stage(&state, 2)),
        (json!("queued"), json!("queued"))
    );
    assert_eq!(cloud.texts().taken.len(), 1);
    drop(silent);

    // one that tells people sends what is new and gives up what is old, and the operator learns that
    let (server, _) = start(&cloud, &[]);
    until_taken(&cloud, 2).await;
    until("it is told", async || {
        log.lines("alarm", "sms_failed").len() == 1
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.texts().to(NIGHT)[1..], ["North: just now"]);
    let alarm = &log.lines("alarm", "sms_failed")[0];
    assert_eq!(
        (&alarm["notice"], &alarm["why"]),
        (&json!(2), &json!("late"))
    );
    assert_eq!(log.lines("alarm", "sms_failed").len(), 1);
    let state = cloud.state();
    assert_eq!(state["alerts"]["notices"][1]["alarmed"], true);
    assert_eq!(state["alerts"]["notices"][1]["messages"][0]["why"], "late");
    drop(server);
}

#[tokio::test]
async fn a_call_that_waits_tells_when_it_is_settled() {
    let cloud = Cloud::start().await;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let (server, keeper) = start(&cloud, &[]);
    enlist(&server, &keeper, &[NIGHT]).await;
    let stop = |reason: &str| json!({"resources": [web], "reason": reason});
    let hide = |runs: bool, is_hidden: bool| {
        let mut things = cloud.things();
        let thing = things.get(&web);
        thing.is_running = runs;
        thing.is_hidden = is_hidden;
    };
    call(&server, &keeper, "stop", stop("attack")).await;
    until_they_stand(&server, &["web"]).await;
    until_taken(&cloud, 1).await;

    // somebody starts it, and nobody can see that: the call is noted, and nobody is told yet
    hide(true, true);
    let noted = call(&server, &keeper, "stop", stop("it is back")).await;
    assert_eq!(texts(&noted["unseen"]), [web.as_str()]);
    assert_eq!(noted.get("sms"), None);
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(later(&cloud, 1), [] as [&str; 0]);
    // it is seen running: the call becomes the order, and that is when the people are told
    hide(true, false);
    until("it is told", async || later(&cloud, 1).len() == 1).await;
    assert_eq!(
        later(&cloud, 1),
        ["North: STOP ordered by Ada for 1: web. Reason: it is back"]
    );
    until_they_stand(&server, &["web"]).await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(later(&cloud, 2), [] as [&str; 0]);
}

#[tokio::test]
async fn a_call_nobody_could_check_is_told_when_it_lapses() {
    let cloud = Cloud::start().await;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let patience = Patience {
        insist: A_WHILE,
        ..PACE.patience
    };
    let variables = telling(&cloud, &[]);
    let server = Server::paced(&cloud, &variables, Pace { patience, ..PACE });
    let keeper = cloud.person(with_roles(&ALL_ROLES));
    enlist(&server, &keeper, &[NIGHT]).await;
    let stop = json!({"resources": [web], "reason": "attack"});
    call(&server, &keeper, "stop", stop.clone()).await;
    until_they_stand(&server, &["web"]).await;
    until_taken(&cloud, 1).await;
    {
        let mut things = cloud.things();
        let thing = things.get(&web);
        thing.is_running = true;
        thing.is_hidden = true;
    }
    let noted = call(&server, &keeper, "stop", stop).await;
    assert_eq!(texts(&noted["unseen"]), [web.as_str()]);
    // nobody saw it in time: it may run on, and the people have to know
    until("it is told", async || later(&cloud, 1).len() == 1).await;
    let said = "North: NOT STOPPED AGAIN, nobody could see whether it runs: web";
    assert_eq!(later(&cloud, 1), [said]);
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(later(&cloud, 2), [] as [&str; 0]);
}

#[tokio::test]
async fn the_console_serves_hammers_with_alerts_and_without() {
    // a Hammer that tells nobody, or an older one: the console says that it lacks the tool, and nothing looks
    // like a failure of the Hammer
    let without = Console::start(&[]).await;
    let person = without.hammer.cloud.person(with_roles(&ALL_ROLES));
    for tool in ALERT_TOOLS {
        let (status, body) = without.call(Some(&person), "one", tool, json!({})).await;
        assert_eq!(status, 501, "{tool}: {body}");
        assert_eq!(
            body["error"]["message"],
            "This Hammer does not have this tool."
        );
    }
    assert_eq!(
        without
            .call(Some(&person), "one", "list_bans", json!({}))
            .await
            .0,
        200
    );

    let cloud = Cloud::start().await;
    let (server, keeper) = start(&cloud, &[]);
    let with = Console::before(server, &[]).await;
    let added = json!({"name": "Night Shift", "number": NIGHT});
    let (status, added) = with
        .call(Some(&keeper), "one", "add_recipient", added)
        .await;
    assert_eq!((status, &added["outcome"]), (200, &json!("added")));
    let (status, listed) = with
        .call(Some(&keeper), "one", "list_recipients", json!({}))
        .await;
    assert_eq!(
        (status, column(&listed["recipients"], "number")),
        (200, vec![NIGHT])
    );
    let (status, opened) = with
        .call(Some(&keeper), "one", "alert", alert("case-1", FLOODED))
        .await;
    assert_eq!((status, &opened["sms"]), (200, &json!("queued")));
    let (status, listed) = with
        .call(Some(&keeper), "one", "list_alerts", json!({}))
        .await;
    assert_eq!((status, &listed["total"]), (200, &json!(1)));
    // the Hammer decides who may see the list, not the console
    let reader = cloud.person(with_roles(&["Hammer.Ban"]));
    let (status, body) = with
        .call(Some(&reader), "one", "list_recipients", json!({}))
        .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["message"],
        "Your sign-in lacks the role Hammer.Recipients."
    );
    assert_eq!(
        with.call(Some(&reader), "one", "list_alerts", json!({}))
            .await
            .0,
        200
    );
}
