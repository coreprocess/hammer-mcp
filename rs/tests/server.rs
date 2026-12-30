//! The whole server against a stand-in for Azure and for Microsoft Entra ID.

mod alerts;
mod cloud;

use std::{
    cell::RefCell,
    io,
    sync::{Arc, Mutex, Once},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, header},
};
use cloud::{APPLICATION, AUDIENCE, Cloud, Sort, TENANT, VOUCHING, forged, parts};
use hammer::{
    AppState,
    alerts::Sending,
    config::{Config, Mode, Pace, Place},
    console::ConsoleState,
    deadline::Deadline,
    mcp::tools,
    serve::{console_state, tenant_state},
    stops::Patience,
    worker,
};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{task::JoinSet, time::Instant};
use tower::ServiceExt;
use url::Url;

/// So long a test waits for something to happen.
const PATIENCE: Duration = Duration::from_secs(5);
/// Long enough for several rounds.
const A_WHILE: Duration = Duration::from_millis(400);

/// Where things can be stopped, where Hammer runs itself, and what the operator excluded.
const SHOP: &str = "00000000-0000-0000-0000-00000000000a";
const OTHER: &str = "00000000-0000-0000-0000-00000000000b";
const OWN: &str = "00000000-0000-0000-0000-0000000000f1";
const EXCLUDED: &str = "00000000-0000-0000-0000-0000000000f2";

const PACE: Pace = Pace {
    interval: Duration::from_millis(20),
    idle: Duration::from_millis(100),
    repeat: Duration::from_millis(60),
    stuck: PATIENCE,
    failing: PATIENCE,
    patience: Patience {
        rest: Duration::from_millis(400),
        others: PATIENCE,
        settle: Duration::from_millis(200),
        insist: PATIENCE,
    },
    sending: Sending {
        claim: Duration::from_secs(2),
        retry: Duration::from_millis(40),
        attempts: 3,
        ask_for: PATIENCE,
        takes: Duration::from_millis(300),
        fresh: Duration::from_secs(60 * 60),
    },
};

fn lookup<'a>(
    variables: &'a [(&'a str, &'a str)],
    base: &'a [(&'a str, &'a str)],
) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        let mut all = variables.iter().chain(base);
        let found = all.find(|(known, _)| *known == name);
        found.map(|(_, value)| (*value).to_owned())
    }
}

struct Server {
    cloud: Arc<Cloud>,
    state: Arc<AppState>,
    app: Router,
    /// Ends with the server.
    _tasks: JoinSet<()>,
}

/// The arguments of a ban of some addresses.
fn ban(addresses: &[&str]) -> Value {
    json!({"ips": addresses, "hours": 24, "reason": "scans"})
}

impl Server {
    async fn start() -> Self {
        Self::beside(&Cloud::start().await, &[])
    }

    /// A server with its own configuration, or a second instance beside another one.
    fn beside(cloud: &Arc<Cloud>, variables: &[(&str, &str)]) -> Self {
        Self::paced(cloud, variables, PACE)
    }

    /// A server that takes its time as it is told.
    fn paced(cloud: &Arc<Cloud>, variables: &[(&str, &str)], pace: Pace) -> Self {
        let identity = format!("{}/identity", cloud.address);
        // a Hammer takes only an encrypted address for its state; the stand-in has none
        let store = format!("{}/state/hammer.json", cloud.address);
        let store = Url::parse(&store).expect("an address");
        let base = [
            ("MODE", "tenant"),
            ("ENTRA_AUTHORITY", cloud.address.as_str()),
            ("ENTRA_TENANT_ID", TENANT),
            ("ENTRA_AUDIENCE", AUDIENCE),
            ("APPLICATION_NAMES", r#"{"application-id": "Orchestrator"}"#),
            ("IDENTITY_ENDPOINT", identity.as_str()),
            ("IDENTITY_HEADER", "secret"),
            ("AZURE_CLIENT_ID", "identity"),
            ("AZURE_MANAGEMENT_ENDPOINT", cloud.address.as_str()),
            ("STORE", "https://store.example.com/state/hammer.json"),
            ("PROTECTED_IPS", "198.18.0.0/24, 2001:2:0:a00::/56"),
            ("GUARDED_IPS", "198.18.1.0/24 2001:2:0:b00::7"),
            ("LIST_ACCESS", "open"),
            ("OWN_SUBSCRIPTION", OWN),
            ("EXCLUDED_SUBSCRIPTIONS", EXCLUDED),
        ];
        let config = Config::from_lookup(lookup(variables, &base)).expect("a configuration");
        let Mode::Tenant(mut config) = config.mode else {
            panic!("the Hammer of a tenant");
        };
        config.pace = pace;
        config.place = Place::Blob(store);
        let state = Arc::new(tenant_state(*config).expect("a server"));
        let mut tasks = JoinSet::new();
        tasks.spawn(worker::run(Arc::clone(&state)));
        Self {
            cloud: Arc::clone(cloud),
            app: hammer::tenant(Arc::clone(&state)),
            state,
            _tasks: tasks,
        }
    }

    /// Calls a tool as the MCP client of an agent platform does. Returns the result, or the error as a text.
    async fn call_as(&self, token: &str, name: &str, arguments: Value) -> Result<Value, String> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        let headers = [("mcp-protocol-version", "2025-11-25")];
        let (status, answer) = send(&self.app, Some(token), "POST", "/mcp", &headers, &body).await;
        assert_eq!(status, 200, "{answer}");
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().expect("a text");
        if result["isError"] == true {
            return Err(text.to_owned());
        }
        let structured = result["structuredContent"].clone();
        assert_eq!(
            serde_json::from_str::<Value>(text).expect("JSON"),
            structured
        );
        Ok(structured)
    }

    /// Calls a tool as a person and expects it to work.
    async fn call(&self, name: &str, arguments: Value) -> Value {
        let token = self.cloud.person(|_| {});
        let result = self.call_as(&token, name, arguments).await;
        result.unwrap_or_else(|error| panic!("{name} failed: {error}"))
    }

    /// The status a request to the MCP server gets with this token.
    async fn status_with(&self, token: Option<&str>) -> (u16, Value) {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "list_bans", "arguments": {}}});
        send(&self.app, token, "POST", "/mcp", &[], &body).await
    }

    /// The addresses the gateway gets, and after them the networks.
    async fn list(&self) -> Vec<String> {
        let (status, body) = send(&self.app, None, "GET", "/list", &[], &Value::Null).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["version"], 1);
        let addresses = body["addresses"].as_array().expect("addresses");
        let networks = body["networks"].as_array().expect("networks");
        // a gateway that knows IPv4 only finds nothing else among the addresses
        for address in addresses {
            let text = address.as_str().expect("a text");
            assert!(text.parse::<std::net::Ipv4Addr>().is_ok(), "{text}");
        }
        for network in networks {
            let text = network.as_str().expect("a text");
            assert!(text.ends_with("::/64"), "{text}");
        }
        let both = addresses.iter().chain(networks);
        both.map(|entry| entry.as_str().expect("a text").to_owned())
            .collect()
    }

    /// What Hammer stopped, by the names of the resources: the phase and what Azure says.
    async fn stopped(&self) -> Vec<(String, String, String)> {
        let listed = self.call("list_stopped", json!({})).await;
        let entries = listed["entries"].as_array().expect("entries");
        let text = |value: &Value| value.as_str().expect("a text").to_owned();
        entries
            .iter()
            .map(|entry| {
                (
                    text(&entry["name"]),
                    text(&entry["phase"]),
                    text(&entry["azure"]),
                )
            })
            .collect()
    }
}

/// What the server logs on the thread of a test, as a log collector gets it.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

thread_local! {
    /// Where the lines of this thread go while a test collects them.
    static COLLECTED: RefCell<Option<Log>> = const { RefCell::new(None) };
}

/// Passes every line on to the test that collects on this thread, if one does.
struct ToTheTest;

impl io::Write for ToTheTest {
    fn write(&mut self, part: &[u8]) -> io::Result<usize> {
        // a thread that is ending has nothing left to collect into
        let _ = COLLECTED.try_with(|collected| {
            if let Some(log) = collected.borrow().as_ref() {
                log.0.lock().expect("no panic").extend_from_slice(part);
            }
        });
        Ok(part.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Ends the collecting on its thread when it is dropped.
struct Collecting;

impl Drop for Collecting {
    fn drop(&mut self) {
        COLLECTED.set(None);
    }
}

impl Log {
    /// Collects what this thread logs for as long as the guard lives.
    ///
    /// One subscriber serves all tests and hands each line to the thread it came from. A subscriber per thread
    /// (`tracing::subscriber::set_default`) loses lines: `tracing` remembers per place in the code whether anybody
    /// listens, and it asks only the thread that gets there first. Is that a test that does not collect, the place
    /// stays silent for the test that does.
    fn collect() -> (Self, Collecting) {
        static FOR_ALL_TESTS: Once = Once::new();
        FOR_ALL_TESTS.call_once(|| {
            let subscriber = tracing_subscriber::fmt()
                .json()
                .flatten_event(true)
                .with_writer(|| ToTheTest)
                .finish();
            tracing::subscriber::set_global_default(subscriber)
                .expect("nothing else in the tests sets a subscriber");
            // a place another thread reached while the subscriber was being set may have been told that nobody
            // listens
            tracing::callsite::rebuild_interest_cache();
        });
        let log = Self::default();
        COLLECTED.set(Some(log.clone()));
        (log, Collecting)
    }

    /// The lines in which `field` has this value.
    fn lines(&self, field: &str, value: &str) -> Vec<Value> {
        let text = self.0.lock().expect("no panic").clone();
        let text = String::from_utf8(text).expect("a text");
        let lines = text
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("JSON"));
        lines.filter(|line| line[field] == value).collect()
    }

    /// Everything that was logged.
    fn text(&self) -> String {
        let text = self.0.lock().expect("no panic").clone();
        String::from_utf8(text).expect("a text")
    }

    /// What the audit says about one kind of action.
    fn audit(&self, action: &str) -> Vec<Value> {
        let mut lines = self.lines("action", action);
        lines.retain(|line| line["message"] == "audit");
        lines
    }
}

#[test]
fn a_test_collects_its_lines_whoever_logged_there_first() {
    fn log_it() {
        tracing::info!(action = "probe", "audit");
    }
    let (log, _collecting) = Log::collect();
    // a thread that does not collect is the first one at this place
    std::thread::spawn(log_it).join().expect("no panic");
    log_it();
    // only what the thread of the test logged is collected
    assert_eq!(log.audit("probe").len(), 1);
}

async fn send(
    app: &Router,
    token: Option<&str>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> (u16, Value) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let request = request
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("a request");
    let response = app.clone().oneshot(request).await.expect("an answer");
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

/// Waits until `check` holds.
async fn until(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let start = Instant::now();
    while !check().await {
        assert!(start.elapsed() < PATIENCE, "it took too long: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn texts(value: &Value) -> Vec<&str> {
    let all = value.as_array().expect("a list").iter();
    all.map(|one| one.as_str().expect("a text")).collect()
}

/// A field of every entry of a list.
fn column<'a>(list: &'a Value, field: &str) -> Vec<&'a str> {
    let all = list.as_array().expect("a list").iter();
    all.map(|one| one[field].as_str().expect("a text"))
        .collect()
}

#[tokio::test]
async fn people_and_agents_ban_and_unban_alike() {
    let server = Server::start().await;
    let person = server.cloud.person(|_| {});
    let agent = server.cloud.application(|_| {});

    let banned = server
        .call_as(&person, "ban_ips", ban(&["198.18.5.1", " 198.18.5.2 "]))
        .await;
    assert_eq!(
        texts(&banned.expect("a result")["banned"]),
        ["198.18.5.1", "198.18.5.2"]
    );
    let banned = server
        .call_as(&agent, "ban_ips", ban(&["198.18.5.3"]))
        .await;
    assert_eq!(texts(&banned.expect("a result")["banned"]), ["198.18.5.3"]);
    assert_eq!(
        server.list().await,
        ["198.18.5.1", "198.18.5.2", "198.18.5.3"]
    );

    let listed = server
        .call_as(&agent, "list_bans", json!({}))
        .await
        .expect("a list");
    assert_eq!(
        (listed["total"].clone(), listed["capacity"].clone()),
        (json!(3), json!(9500))
    );
    let entries = listed["entries"].as_array().expect("entries");
    // the last one first, and the name is the one the operator gave the application
    assert_eq!(entries[0]["ip"], "198.18.5.3");
    assert_eq!(
        entries[0]["by"],
        json!({"name": "Orchestrator", "kind": "application"})
    );
    assert_eq!(entries[1]["by"], json!({"name": "Ada", "kind": "person"}));
    assert_eq!(entries[1]["reason"], "scans");
    let found = server
        .call("list_bans", json!({"search": "orchest", "page_size": 1}))
        .await;
    assert_eq!(
        (found["total"].clone(), found["pages"].clone()),
        (json!(1), json!(1))
    );

    // an agent takes a ban back, as a person does; both say why
    let freed = server
        .call_as(
            &agent,
            "unban_ips",
            json!({"ips": ["198.18.5.1", "198.18.9.9", "x"], "reason": "an office"}),
        )
        .await
        .expect("a result");
    assert_eq!(texts(&freed["unbanned"]), ["198.18.5.1"]);
    assert_eq!(texts(&freed["not_banned"]), ["198.18.9.9", "x"]);
    let freed = server.call_as(
        &person,
        "unban_ips",
        json!({"ips": ["198.18.5.2"], "reason": "over"}),
    );
    assert_eq!(
        texts(&freed.await.expect("a result")["unbanned"]),
        ["198.18.5.2"]
    );
    assert_eq!(server.list().await, ["198.18.5.3"]);

    let ended = server.call("list_bans", json!({"ended": true})).await;
    let entries = ended["entries"].as_array().expect("entries");
    assert_eq!(
        column(&ended["entries"], "ip"),
        ["198.18.5.2", "198.18.5.1"]
    );
    assert_eq!(entries[1]["end"], "unbanned");
    assert_eq!(entries[1]["unbanned_by"]["name"], "Orchestrator");
    assert_eq!(entries[1]["unban_reason"], "an office");

    // the file says who it was, with the ID of the token
    let state = server.cloud.state();
    let by = &state["bans"]["198.18.5.3"]["by"];
    assert_eq!(
        by,
        &json!({"id": APPLICATION, "name": "Orchestrator", "kind": "application"})
    );
}

#[tokio::test]
async fn what_may_not_be_banned_is_refused_for_everybody() {
    let server = Server::start().await;
    for token in [
        server.cloud.person(|_| {}),
        server.cloud.application(|_| {}),
    ] {
        let addresses = [
            "198.18.0.7",
            "198.18.1.7",
            "10.0.0.1",
            "198.18.6.0/24",
            "2001:db8::1",
            "2001:2:0:aff::1",
            "2001:2:0:b00:ffff::/64",
            "::ffff:198.18.6.1",
            "2001:2:0:c00::/56",
            "2001:2:0:c00::1%eth0",
        ];
        let outcome = server
            .call_as(&token, "ban_ips", ban(&addresses))
            .await
            .expect("a result");
        assert_eq!(texts(&outcome["banned"]), [] as [&str; 0]);
        let codes = column(&outcome["refused"], "code");
        assert_eq!(
            codes,
            [
                "protected",
                "guarded",
                "not_public",
                "no_address",
                "not_public",
                "protected",
                "guarded",
                "not_public",
                "no_address",
                "no_address"
            ]
        );
        assert!(
            outcome["refused"][1]["message"]
                .as_str()
                .expect("a text")
                .contains("allow_guarded")
        );

        let wrong = [
            (
                json!({"ips": ["198.18.5.1"], "hours": 169, "reason": "scans"}),
                "between 1 and 168",
            ),
            (
                json!({"ips": ["198.18.5.1"], "hours": 0, "reason": "scans"}),
                "between 1 and 168",
            ),
            (json!({"ips": ["198.18.5.1"], "reason": "scans"}), "hours"),
            (
                json!({"ips": ["198.18.5.1"], "hours": 1, "reason": " "}),
                "reason",
            ),
            (
                json!({"ips": ["198.18.5.1"], "hours": 1, "reason": "x".repeat(201)}),
                "200",
            ),
            (
                json!({"ips": [], "hours": 1, "reason": "scans"}),
                "at least one",
            ),
            (
                json!({"ips": ["198.18.5.1"], "hours": 1, "reason": "scans", "by": "somebody"}),
                "unknown field",
            ),
        ];
        for (arguments, expected) in wrong {
            let error = server.call_as(&token, "ban_ips", arguments.clone()).await;
            let error = error.expect_err("it is refused");
            assert!(error.contains(expected), "{arguments}: {error}");
        }
        let error = server
            .call_as(&token, "unban_ips", json!({"ips": ["198.18.5.1"]}))
            .await;
        assert!(error.expect_err("it is refused").contains("reason"));
    }
    assert!(server.list().await.is_empty());
    assert!(server.cloud.blob().content.is_none(), "nothing was written");

    // a guarded address is banned by whoever says so expressly, an agent as well
    let agent = server.cloud.application(|_| {});
    let mut arguments = ban(&["198.18.1.7", "198.18.0.7"]);
    arguments["allow_guarded"] = true.into();
    let outcome = server
        .call_as(&agent, "ban_ips", arguments)
        .await
        .expect("a result");
    assert_eq!(texts(&outcome["banned"]), ["198.18.1.7"]);
    assert_eq!(column(&outcome["refused"], "code"), ["protected"]);
    assert_eq!(server.list().await, ["198.18.1.7"]);
    let listed = server.call("list_bans", json!({})).await;
    assert_eq!(listed["entries"][0]["guarded"], true);
}

#[tokio::test]
async fn the_sign_in_decides_who_may_do_what() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let (status, body) = server.status_with(None).await;
    assert_eq!(
        (status, body["error"]["message"].as_str()),
        (401, Some("Sign in first."))
    );
    assert_eq!(server.status_with(Some("no token")).await.0, 401);

    let now = OffsetDateTime::now_utc().unix_timestamp();
    let refused: [(&str, u16, String); 11] = [
        (
            "the token of another Hammer",
            401,
            cloud.person(|claims| claims["aud"] = "other".into()),
        ),
        (
            "another tenant",
            401,
            cloud.person(|claims| claims["tid"] = "other".into()),
        ),
        (
            "another issuer",
            401,
            cloud.person(|claims| claims["iss"] = "https://example.com/v2.0".into()),
        ),
        (
            "a token that ended",
            401,
            cloud.person(|claims| claims["exp"] = (now - 600).into()),
        ),
        (
            "another scope",
            401,
            cloud.person(|claims| claims["scp"] = "read".into()),
        ),
        (
            "an ID token",
            401,
            cloud.person(|claims| drop(claims.as_object_mut().expect("claims").remove("scp"))),
        ),
        (
            "a guest",
            403,
            cloud.person(|claims| claims["acct"] = 1.into()),
        ),
        (
            "an unknown kind of account",
            403,
            cloud.person(|claims| claims["acct"] = Value::Null),
        ),
        (
            "a person without a role",
            403,
            cloud.person(|claims| claims["roles"] = json!([])),
        ),
        (
            "a person with another role",
            403,
            cloud.person(|claims| claims["roles"] = json!(["Hammer.Admin"])),
        ),
        (
            "an application without a role",
            403,
            cloud.application(|claims| claims["roles"] = json!([])),
        ),
    ];
    for (who, expected, token) in &refused {
        let (status, body) = server.status_with(Some(token)).await;
        assert_eq!(status, *expected, "{who}: {body}");
    }
    let (_, body) = server.status_with(Some(&refused[6].2)).await;
    assert_eq!(body["error"]["message"], "Guests cannot use Hammer.");

    // a token signed by somebody else
    let stranger = Cloud::start().await;
    let forged =
        stranger.person(|claims| claims["iss"] = format!("{}/{TENANT}/v2.0", cloud.address).into());
    assert_eq!(server.status_with(Some(&forged)).await.0, 401);

    // each role allows its half, and reading comes with either
    for is_person in [true, false] {
        let with_role = |role: &str| {
            let change = |claims: &mut Value| claims["roles"] = json!([role]);
            if is_person {
                cloud.person(change)
            } else {
                cloud.application(change)
            }
        };
        let (only_ban, only_stop) = (with_role("Hammer.Ban"), with_role("Hammer.Stop"));
        for tool in ["list_bans", "list_stopped", "list_targets"] {
            assert!(
                server.call_as(&only_ban, tool, json!({})).await.is_ok(),
                "{tool}"
            );
            assert!(
                server.call_as(&only_stop, tool, json!({})).await.is_ok(),
                "{tool}"
            );
        }
        let stop = json!({"subscriptions": [SHOP], "reason": "attack"});
        let start = json!({"all": true, "reason": "over"});
        let unban = json!({"ips": ["198.18.5.1"], "reason": "over"});
        for (token, tool, arguments, role) in [
            (&only_ban, "stop", &stop, "Hammer.Stop"),
            (&only_ban, "start", &start, "Hammer.Stop"),
            (&only_stop, "ban_ips", &ban(&["198.18.5.1"]), "Hammer.Ban"),
            (&only_stop, "unban_ips", &unban, "Hammer.Ban"),
        ] {
            let error = server.call_as(token, tool, arguments.clone()).await;
            let error = error.expect_err("it is refused");
            assert_eq!(
                error,
                format!("Your sign-in lacks the role {role}."),
                "{tool}"
            );
        }
        assert!(
            server
                .call_as(&only_ban, "ban_ips", ban(&["198.18.5.1"]))
                .await
                .is_ok()
        );
        assert!(server.call_as(&only_stop, "start", start).await.is_ok());
    }
    assert!(server.cloud.things().orders.is_empty());

    // the operator may name the applications people come through; an application speaks for itself
    let strict = Server::beside(cloud, &[("ALLOWED_CLIENTS", "console other")]);
    assert_eq!(strict.status_with(Some(&cloud.person(|_| {}))).await.0, 200);
    let through_another = cloud.person(|claims| claims["azp"] = "mail-client".into());
    assert_eq!(strict.status_with(Some(&through_another)).await.0, 403);
    assert_eq!(server.status_with(Some(&through_another)).await.0, 200);
    let agent = cloud.application(|_| {});
    assert_eq!(strict.status_with(Some(&agent)).await.0, 200);
    // nothing else than the name of an allowed application lets a person through
    let unnamed = [
        cloud.person(|claims| drop(claims.as_object_mut().expect("claims").remove("azp"))),
        cloud.person(|claims| claims["azp"] = Value::Null),
        cloud.person(|claims| claims["azp"] = "Console".into()),
        cloud.person(|claims| claims["azp"] = json!(["console"])),
        cloud.person(|claims| {
            claims["azp"] = "mail-client".into();
            claims["appid"] = "console".into();
        }),
        cloud.person(|claims| {
            claims["azp"] = "mail-client".into();
            claims["scp"] = "".into();
        }),
        cloud.person(|claims| {
            claims["azp"] = "mail-client".into();
            claims["scp"] = Value::Null;
        }),
    ];
    for (case, token) in unnamed.iter().enumerate() {
        let (status, _) = strict.status_with(Some(token)).await;
        assert_ne!(status, 200, "case {case}");
    }

    // a Hammer that tells people by SMS has two more roles, the same for people and agents: one opens and ends
    // alerts, one keeps the list; reading the alerts comes with any role, reading the list only with its own
    let telling = Server::beside(cloud, &alerts::telling(cloud, &[]));
    let alert =
        json!({"key": "case-1", "text": "Somebody has to look", "reason": "I cannot stop it"});
    let end = json!({"key": "case-1", "reason": "over"});
    let person = json!({"name": "Night Shift", "number": "+447700900001"});
    let number = json!({"number": "+447700900001"});
    let nothing = json!({});
    for is_person in [true, false] {
        let with_role = |role: &str| {
            let change = |claims: &mut Value| claims["roles"] = json!([role]);
            if is_person {
                cloud.person(change)
            } else {
                cloud.application(change)
            }
        };
        let only_ban = with_role("Hammer.Ban");
        let (only_alert, only_list) = (with_role("Hammer.Alert"), with_role("Hammer.Recipients"));
        for token in [&only_ban, &only_alert, &only_list] {
            let listed = telling.call_as(token, "list_alerts", nothing.clone()).await;
            assert!(listed.is_ok(), "{listed:?}");
        }
        let (alerts, list) = ("Hammer.Alert", "Hammer.Recipients");
        for (token, tool, arguments, role) in [
            (&only_ban, "alert", &alert, alerts),
            (&only_ban, "end_alert", &end, alerts),
            (&only_ban, "list_recipients", &nothing, list),
            (&only_list, "alert", &alert, alerts),
            (&only_list, "end_alert", &end, alerts),
            (&only_list, "stop", &stop_shop(), "Hammer.Stop"),
            (&only_alert, "list_recipients", &nothing, list),
            (&only_alert, "add_recipient", &person, list),
            (&only_alert, "remove_recipient", &number, list),
            (&only_alert, "test_recipient", &number, list),
            (&only_alert, "ban_ips", &ban(&["198.18.5.2"]), "Hammer.Ban"),
        ] {
            let error = telling.call_as(token, tool, arguments.clone()).await;
            let error = error.expect_err("it is refused");
            assert_eq!(
                error,
                format!("Your sign-in lacks the role {role}."),
                "{tool}"
            );
        }
        for (token, tool, arguments) in [
            (&only_list, "add_recipient", &person),
            (&only_list, "list_recipients", &nothing),
            (&only_list, "test_recipient", &number),
            (&only_alert, "alert", &alert),
            (&only_alert, "end_alert", &end),
            (&only_list, "remove_recipient", &number),
        ] {
            let done = telling.call_as(token, tool, arguments.clone()).await;
            assert!(done.is_ok(), "{tool}: {done:?}");
        }
        // where nobody is told, these are no roles: such a sign-in has no right at all
        for token in [&only_alert, &only_list] {
            assert_eq!(server.status_with(Some(token)).await.0, 403);
        }
    }
    assert!(server.cloud.things().orders.is_empty());
}

/// The arguments of a stop of everything in the shop.
fn stop_shop() -> Value {
    json!({"subscriptions": [SHOP], "reason": "attack"})
}

#[tokio::test]
async fn a_token_nobody_signed_is_worth_nothing() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let good = cloud.person(|_| {});
    assert_eq!(server.status_with(Some(&good)).await.0, 200);
    let (claims, signature) = parts(&good);
    let header = |algorithm: &str| json!({"alg": algorithm, "typ": "JWT", "kid": "k1"});
    let without = |name: &str| {
        cloud.person(|claims| drop(claims.as_object_mut().expect("claims").remove(name)))
    };
    let mut more_roles = claims.clone();
    more_roles["roles"] = json!(["Hammer.Ban", "Hammer.Stop", "Hammer.Admin"]);
    let key_elsewhere = json!({"alg": "RS256", "kid": "k1", "jku": "https://example.com/keys"});
    let refused: Vec<(&str, u16, String)> = vec![
        (
            "no signature at all",
            401,
            forged(&header("none"), &claims, ""),
        ),
        (
            "no algorithm, an old signature",
            401,
            forged(&header("none"), &claims, signature),
        ),
        (
            "a shared secret",
            401,
            forged(&header("HS256"), &claims, signature),
        ),
        (
            "another algorithm",
            401,
            forged(&header("RS384"), &claims, signature),
        ),
        (
            "yet another algorithm",
            401,
            forged(&header("PS256"), &claims, signature),
        ),
        (
            "no key named",
            401,
            forged(&json!({"alg": "RS256"}), &claims, signature),
        ),
        (
            "an unknown key",
            401,
            forged(&json!({"alg": "RS256", "kid": "k2"}), &claims, signature),
        ),
        (
            "a key from elsewhere",
            401,
            forged(&key_elsewhere, &claims, "AAAA"),
        ),
        (
            "other claims under an old signature",
            401,
            forged(&header("RS256"), &more_roles, signature),
        ),
        (
            "not valid yet",
            401,
            cloud.person(|claims| claims["nbf"] = (now + 600).into()),
        ),
        (
            "ended more than a minute ago",
            401,
            cloud.person(|claims| claims["exp"] = (now - 90).into()),
        ),
        ("without an end", 401, without("exp")),
        ("without a tenant", 401, without("tid")),
        ("without an audience", 401, without("aud")),
        ("without an issuer", 401, without("iss")),
        ("without an object", 401, without("oid")),
        (
            "the issuer of version 1",
            401,
            cloud.person(|claims| {
                claims["iss"] = format!("https://sts.windows.net/{TENANT}/").into()
            }),
        ),
        (
            "the issuer of all tenants",
            401,
            cloud.person(|claims| claims["iss"] = format!("{}/common/v2.0", cloud.address).into()),
        ),
        (
            "the audience as an address",
            401,
            cloud.person(|claims| claims["aud"] = format!("api://{AUDIENCE}").into()),
        ),
        (
            "the scope as a part of others",
            401,
            cloud.person(|claims| claims["scp"] = "access.read xaccess".into()),
        ),
        (
            "roles as a text",
            401,
            cloud.person(|claims| claims["roles"] = "Hammer.Ban".into()),
        ),
        (
            "the kind of account as a text",
            401,
            cloud.person(|claims| claims["acct"] = "0".into()),
        ),
        (
            "a role in other letters",
            403,
            cloud.person(|claims| claims["roles"] = json!(["hammer.ban"])),
        ),
    ];
    for (what, expected, token) in &refused {
        let (status, body) = server.status_with(Some(token)).await;
        assert_eq!(status, *expected, "{what}: {body}");
    }
    assert!(server.cloud.blob().content.is_none(), "nothing was written");
}

#[tokio::test]
async fn nothing_of_the_protocol_answers_without_a_sign_in() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    for method in ["initialize", "tools/list", "ping", "server/discover"] {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method});
        let (status, _) = send(&server.app, None, "POST", "/mcp", &[], &body).await;
        assert_eq!(status, 401, "{method}");
    }
    let no_role = cloud.person(|claims| claims["roles"] = json!([]));
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let (status, _) = send(&server.app, Some(&no_role), "POST", "/mcp", &[], &body).await;
    assert_eq!(status, 403);

    // a call that wants no answer is no call, and several at once are not taken
    let person = cloud.person(|_| {});
    let call = json!({"jsonrpc": "2.0", "method": "tools/call",
        "params": {"name": "ban_ips", "arguments": ban(&["198.18.5.1"])}});
    let (status, _) = send(&server.app, Some(&person), "POST", "/mcp", &[], &call).await;
    assert_eq!(status, 202);
    let (status, _) = send(
        &server.app,
        Some(&person),
        "POST",
        "/mcp",
        &[],
        &json!([call]),
    )
    .await;
    assert_eq!(status, 400);
    assert!(server.list().await.is_empty());
}

#[tokio::test]
async fn an_ipv6_address_is_banned_as_its_network() {
    let (log, _collecting) = Log::collect();
    let server = Server::start().await;
    let cloud = &server.cloud;
    let agent = cloud.application(|_| {});

    // an address, another one of its network, the network itself in another writing, and an IPv4 address
    let asked = [
        "2001:2:0:1::7",
        "2001:2:0:1:FFFF:ffff:ffff:ffff",
        "2001:0002:0000:0001::/64",
        "198.18.5.1",
        "2001:2:0:2:1::",
    ];
    let banned = server
        .call_as(&agent, "ban_ips", ban(&asked))
        .await
        .expect("a result");
    assert_eq!(
        texts(&banned["banned"]),
        ["2001:2:0:1::/64", "198.18.5.1", "2001:2:0:2::/64"]
    );
    assert_eq!(banned["refused"], json!([]));
    let (_, list) = send(&server.app, None, "GET", "/list", &[], &Value::Null).await;
    let networks = ["2001:2:0:1::/64", "2001:2:0:2::/64"];
    assert_eq!(
        list,
        json!({"version": 1, "addresses": ["198.18.5.1"], "networks": networks})
    );
    assert_eq!(
        column(&json!(log.audit("ban")), "ip"),
        ["2001:2:0:1::/64", "198.18.5.1", "2001:2:0:2::/64"]
    );
    // the file names the network, and is of the version that knows networks
    let state = cloud.state();
    assert_eq!(state["version"], 2);
    assert_eq!(state["bans"]["2001:2:0:1::/64"]["by"]["id"], APPLICATION);

    // a ban of a network ends by itself: another instance banned one that ends soon
    cloud.blob().rewrite(|state| {
        let mut ending = state["bans"]["2001:2:0:2::/64"].clone();
        ending["until"] = json!(in_time(time::Duration::milliseconds(300)));
        state["bans"]["2001:2:0:9::/64"] = ending;
    });
    until("the file is tidied", async || {
        cloud.state()["past_bans"][0]["ip"] == "2001:2:0:9::/64"
    })
    .await;
    assert_eq!(
        cloud.state()["past_bans"][0]["end"],
        json!({"how": "expired"})
    );
    assert_eq!(server.list().await.len(), 3);
    // the worker writes its line once the file is written
    until("the end is in the log", async || {
        !log.audit("expire").is_empty()
    })
    .await;
    assert_eq!(
        column(&json!(log.audit("expire")), "ip"),
        ["2001:2:0:9::/64"]
    );

    // any address of a network finds its ban, and so does a part of what the list shows
    for search in [
        "2001:2:0:1:a:b:c:d",
        "2001:0002:0:1::",
        "2001:2:0:1::/64",
        "0:1::/",
    ] {
        let found = server.call("list_bans", json!({"search": search})).await;
        assert_eq!(
            column(&found["entries"], "ip"),
            ["2001:2:0:1::/64"],
            "{search}"
        );
    }
    let all = server.call("list_bans", json!({})).await;
    assert_eq!(
        (all["total"].clone(), all["capacity"].clone()),
        (json!(3), json!(9500))
    );

    // banning again for a shorter time keeps the ban, and any address of the network takes it back
    let mut again = ban(&["2001:2:0:1::99"]);
    again["hours"] = json!(1);
    let kept = server.call("ban_ips", again).await;
    assert_eq!(kept["banned"], json!([]));
    assert_eq!(column(&kept["kept"], "ip"), ["2001:2:0:1::/64"]);
    let freed = server
        .call(
            "unban_ips",
            json!({"ips": ["2001:2:0:1:5::", "2001:2:0:3::1", "2001:2::/48"], "reason": "over"}),
        )
        .await;
    assert_eq!(texts(&freed["unbanned"]), ["2001:2:0:1::/64"]);
    assert_eq!(
        texts(&freed["not_banned"]),
        ["2001:2:0:3::1", "2001:2::/48"]
    );
    assert_eq!(
        column(&json!(log.audit("unban")), "ip"),
        ["2001:2:0:1::/64"]
    );
    assert_eq!(server.list().await, ["198.18.5.1", "2001:2:0:2::/64"]);
    let ended = server.call("list_bans", json!({"ended": true})).await;
    assert_eq!(
        column(&ended["entries"], "ip"),
        ["2001:2:0:1::/64", "2001:2:0:9::/64"]
    );

    // a guarded address makes its network a guarded one: it is banned expressly, and marked
    let mut guarded = ban(&["2001:2:0:b00::1"]);
    guarded["allow_guarded"] = json!(true);
    let banned = server.call("ban_ips", guarded).await;
    assert_eq!(texts(&banned["banned"]), ["2001:2:0:b00::/64"]);
    let found = server.call("list_bans", json!({"search": "b00"})).await;
    assert_eq!(found["entries"][0]["guarded"], true);
    assert!(
        server
            .list()
            .await
            .contains(&"2001:2:0:b00::/64".to_owned())
    );
}

/// A point in time as the file has it.
fn in_time(from_now: time::Duration) -> String {
    let at = OffsetDateTime::now_utc() + from_now;
    at.format(&Rfc3339).expect("a time")
}

#[tokio::test]
async fn a_ban_ends_by_itself() {
    let cloud = Cloud::start().await;
    let by = json!({"id": "x", "name": "Ada", "kind": "person"});
    let ban = |until: String| json!({"reason": "scans", "by": by, "banned_at": in_time(-time::Duration::HOUR), "until": until});
    let state = json!({"version": 1, "bans": {
        "198.18.5.1": ban(in_time(time::Duration::milliseconds(300))),
        "198.18.5.2": ban(in_time(time::Duration::HOUR)),
    }});
    cloud.blob().content = Some(state.to_string().into_bytes());
    let server = Server::beside(&cloud, &[]);
    assert_eq!(server.list().await, ["198.18.5.1", "198.18.5.2"]);
    until("the ban ends", async || {
        server.list().await == ["198.18.5.2"]
    })
    .await;
    // it is past, and the file says so without anybody asking
    until("the file is tidied", async || {
        cloud.state()["past_bans"][0]["ip"] == "198.18.5.1"
    })
    .await;
    // the file was of the version before; what is written is of the current one
    assert_eq!(cloud.state()["version"], 2);
    assert_eq!(
        cloud.state()["past_bans"][0]["end"],
        json!({"how": "expired"})
    );
    let ended = server.call("list_bans", json!({"ended": true})).await;
    assert_eq!(ended["entries"][0]["end"], "expired");
    assert_eq!(server.call("list_bans", json!({})).await["total"], 1);
}

#[tokio::test]
async fn two_instances_write_one_file() {
    let cloud = Cloud::start().await;
    let (one, two) = (Server::beside(&cloud, &[]), Server::beside(&cloud, &[]));
    let mut calls = JoinSet::new();
    for number in 0..20 {
        let server = if number % 2 == 0 { &one } else { &two };
        let (app, token) = (server.app.clone(), cloud.person(|_| {}));
        calls.spawn(async move {
            let address = format!("198.18.7.{number}");
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "ban_ips", "arguments": ban(&[&address])}});
            let (status, answer) = send(&app, Some(&token), "POST", "/mcp", &[], &body).await;
            assert_eq!(status, 200, "{answer}");
            assert_eq!(answer["result"]["isError"], false, "{answer}");
        });
    }
    while let Some(called) = calls.join_next().await {
        called.expect("no panic");
    }
    // nothing of what was accepted is lost, although the two took turns
    let state = cloud.state();
    assert_eq!(state["bans"].as_object().expect("bans").len(), 20);
    assert!(cloud.blob().conflicts > 0, "they never met");
    // each one learns what the other wrote
    until("both know all", async || {
        one.list().await.len() == 20 && two.list().await.len() == 20
    })
    .await;
    let freed = two
        .call(
            "unban_ips",
            json!({"ips": ["198.18.7.0"], "reason": "over"}),
        )
        .await;
    assert_eq!(texts(&freed["unbanned"]), ["198.18.7.0"]);
    until("the other one learns it", async || {
        one.list().await.len() == 19
    })
    .await;
}

#[tokio::test]
async fn a_file_that_vanishes_is_no_empty_state() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    server.call("ban_ips", ban(&["198.18.5.1"])).await;
    let kept = cloud.blob().content.take();

    // nobody is unbanned by it, and nothing is written in its place
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(server.list().await, ["198.18.5.1"]);
    let token = cloud.person(|_| {});
    let refused = server.call_as(&token, "ban_ips", ban(&["198.18.5.2"]));
    let refused = refused.await.expect_err("no memory");
    assert!(refused.contains("Nothing was changed"), "{refused}");
    let listed = server.call_as(&token, "list_bans", json!({})).await;
    assert!(listed.is_err());
    assert!(cloud.blob().content.is_none());

    // with the file back it goes on
    cloud.blob().content = kept;
    server.call("ban_ips", ban(&["198.18.5.2"])).await;
    assert_eq!(server.list().await, ["198.18.5.1", "198.18.5.2"]);
    // an instance that starts without a file begins with an empty state
    let elsewhere = Cloud::start().await;
    let fresh = Server::beside(&elsewhere, &[]);
    until("it has read", async || {
        let (status, _) = send(&fresh.app, None, "GET", "/list", &[], &Value::Null).await;
        status == 200
    })
    .await;
    assert!(fresh.list().await.is_empty());
    fresh.call("ban_ips", ban(&["198.18.5.3"])).await;
    assert_eq!(elsewhere.state()["bans"]["198.18.5.3"]["reason"], "scans");
}

#[tokio::test]
async fn a_write_without_an_answer_is_brought_to_an_end() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    server.call("ban_ips", ban(&["198.18.5.1"])).await;

    // the storage writes, but its answer is a failure: the file tells that the change is made
    cloud.blob().loses_answers = 1;
    let banned = server.call("ban_ips", ban(&["198.18.5.2"])).await;
    assert_eq!(texts(&banned["banned"]), ["198.18.5.2"]);
    assert_eq!(cloud.blob().writes, 2);
    assert_eq!(server.list().await, ["198.18.5.1", "198.18.5.2"]);

    // when the file cannot be read either, the caller is told that nobody knows
    {
        let mut blob = cloud.blob();
        blob.loses_answers = 1;
        blob.goes_down_then = true;
    }
    let token = cloud.person(|_| {});
    let unclear = server.call_as(&token, "ban_ips", ban(&["198.18.5.3"]));
    let unclear = unclear.await.expect_err("nobody knows");
    assert!(unclear.contains("does not know whether"), "{unclear}");
    cloud.blob().is_down = false;
    until("the list has it", async || server.list().await.len() == 3).await;
}

#[tokio::test]
async fn a_call_is_brought_to_an_end_when_the_caller_leaves() {
    let (log, _collecting) = Log::collect();
    let server = Server::start().await;
    let cloud = &server.cloud;
    server.call("ban_ips", ban(&["198.18.5.1"])).await;
    cloud.blob().slow_answers = Some(2 * A_WHILE);
    let token = cloud.person(|_| {});
    let call = server.call_as(&token, "ban_ips", ban(&["198.18.5.2"]));
    let left = tokio::time::timeout(A_WHILE, call).await;
    assert!(left.is_err(), "the caller left before the answer");
    // the change is made, and the log tells who made it
    until("the log has the ban", async || log.audit("ban").len() == 2).await;
    let line = &log.audit("ban")[1];
    assert_eq!(
        (line["ip"].as_str(), line["by"].as_str()),
        (Some("198.18.5.2"), Some("Ada"))
    );
    cloud.blob().slow_answers = None;
    assert_eq!(server.list().await, ["198.18.5.1", "198.18.5.2"]);
}

#[tokio::test]
async fn a_change_that_is_found_done_still_tells_what_it_did() {
    let (log, _collecting) = Log::collect();
    let server = Server::start().await;
    let cloud = &server.cloud;
    server.call("ban_ips", ban(&["198.18.5.1"])).await;
    // the storage writes, its answer is late and a failure, and another instance writes in between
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
        blob.rewrite(|state| {
            let ban = state["bans"]["198.18.5.2"].clone();
            assert!(ban.is_object(), "the write got through");
            state["bans"]["198.18.5.9"] = ban;
        });
    };
    let call = server.call("ban_ips", ban(&["198.18.5.2"]));
    let (banned, ()) = tokio::join!(call, another_instance);
    // the caller and the log learn that this call banned it, not that it was banned already
    assert_eq!(texts(&banned["banned"]), ["198.18.5.2"]);
    assert_eq!(banned["kept"], json!([]));
    assert_eq!(column(&json!(log.audit("ban")), "ip")[1..], ["198.18.5.2"]);
    assert_eq!(
        server.list().await,
        ["198.18.5.1", "198.18.5.2", "198.18.5.9"]
    );
}

#[tokio::test]
async fn a_call_that_did_not_get_to_write_in_time_gives_up() {
    let (log, _collecting) = Log::collect();
    let server = Server::start().await;
    let cloud = &server.cloud;
    server.call("ban_ips", ban(&["198.18.5.1"])).await;
    // the storage is slow, and a second call waits behind the first one
    let written = {
        let mut blob = cloud.blob();
        blob.slow_answers = Some(A_WHILE);
        blob.writes
    };
    let first = server.call("ban_ips", ban(&["198.18.5.2"]));
    let second = async {
        until("the first one writes", async || {
            cloud.blob().writes > written
        })
        .await;
        let token = cloud.person(|_| {});
        let mut headers = HeaderMap::new();
        let token = format!("Bearer {token}").parse().expect("a header");
        headers.insert(header::AUTHORIZATION, token);
        let who = server.state.authenticator.identify(&headers).await;
        let who = who.expect("a person");
        let tool = tools::find("ban_ips").expect("a tool");
        // its caller is told that it failed long before the storage is free again
        let deadline = Deadline::after(A_WHILE / 4);
        let arguments = ban(&["198.18.5.3"]);
        tools::call(&server.state, &who, tool, arguments, deadline).await
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!(texts(&first["banned"]), ["198.18.5.2"]);
    let given_up = second.expect_err("it was too late");
    assert_eq!(given_up.status, 503);
    assert!(
        given_up.message.contains("Nothing was changed"),
        "{}",
        given_up.message
    );
    // nothing of it happens later, and nothing says that it did
    cloud.blob().slow_answers = None;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(server.list().await, ["198.18.5.1", "198.18.5.2"]);
    assert_eq!(cloud.blob().writes, written + 1);
    assert_eq!(log.audit("ban").len(), 2);
}

#[tokio::test]
async fn the_gateway_fetches_the_list() {
    let cloud = Cloud::start().await;
    let open = Server::beside(&cloud, &[]);
    open.call("ban_ips", ban(&["198.18.5.9", "198.18.5.10"]))
        .await;
    let mut guarded = ban(&["198.18.1.1"]);
    guarded["allow_guarded"] = true.into();
    open.call("ban_ips", guarded).await;
    // in the order of the numbers, not of the texts
    assert_eq!(
        open.list().await,
        ["198.18.1.1", "198.18.5.9", "198.18.5.10"]
    );

    // what the operator protects later leaves the list at once, whatever the file says
    let stricter = [("PROTECTED_IPS", "198.18.5.9"), ("GUARDED_IPS", "")];
    let stricter = Server::beside(&cloud, &stricter);
    assert_eq!(stricter.list().await, ["198.18.1.1", "198.18.5.10"]);
    // and the list of bans says which ban the gateway does not get, and why
    let bans = stricter.call("list_bans", json!({})).await;
    let entries = bans["entries"].as_array().expect("entries");
    let held_back: Vec<(&Value, &Value)> = entries
        .iter()
        .filter(|entry| !entry["not_in_list"].is_null())
        .map(|entry| (&entry["ip"], &entry["not_in_list"]))
        .collect();
    assert_eq!(held_back, [(&json!("198.18.5.9"), &json!("protected"))]);
    let bans = open.call("list_bans", json!({})).await;
    assert!(!bans.to_string().contains("not_in_list"));

    // without the storage the last list stays good, and nothing can be changed
    cloud.blob().is_down = true;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(open.list().await.len(), 3);
    let token = cloud.person(|_| {});
    let error = open.call_as(&token, "ban_ips", ban(&["198.18.5.11"])).await;
    assert!(
        error
            .expect_err("it is refused")
            .contains("Nothing was changed")
    );
    // a server that never read the file knows nothing
    let fresh = Server::beside(&cloud, &[]);
    let (status, _) = send(&fresh.app, None, "GET", "/list", &[], &Value::Null).await;
    assert_eq!(status, 503);
    cloud.blob().is_down = false;
    until("it reads the file", async || fresh.list().await.len() == 3).await;

    // with tokens only the applications the operator named get it
    let closed = [
        ("LIST_ACCESS", "token"),
        ("LIST_CALLERS", "gateway-id other-id"),
    ];
    let closed = Server::beside(&cloud, &closed);
    let fetch = async |token: Option<String>| {
        let (status, _) = send(
            &closed.app,
            token.as_deref(),
            "GET",
            "/list",
            &[],
            &Value::Null,
        )
        .await;
        status
    };
    let gateway = |claims: &mut Value| {
        claims["oid"] = "gateway-id".into();
        claims["sub"] = "gateway-id".into();
        // the gateway needs no role
        claims["roles"] = json!([]);
    };
    assert_eq!(fetch(Some(cloud.application(gateway))).await, 200);
    assert_eq!(fetch(None).await, 401);
    assert_eq!(fetch(Some(cloud.application(|_| {}))).await, 403);
    assert_eq!(
        fetch(Some(
            cloud.person(|claims| claims["oid"] = "gateway-id".into())
        ))
        .await,
        403
    );
    let elsewhere = |claims: &mut Value| {
        gateway(claims);
        claims["aud"] = "other".into();
    };
    assert_eq!(fetch(Some(cloud.application(elsewhere))).await, 401);
    let other_tenant = |claims: &mut Value| {
        gateway(claims);
        claims["tid"] = "other".into();
    };
    assert_eq!(fetch(Some(cloud.application(other_tenant))).await, 401);
    // an ID token of somebody names the object, but not as its own subject
    let id_token = |claims: &mut Value| {
        gateway(claims);
        claims["sub"] = "pairwise".into();
    };
    assert_eq!(fetch(Some(cloud.application(id_token))).await, 403);
}

/// Everything of one subscription: what can be stopped, and what only looks as if.
struct Shop {
    app: String,
    idle: String,
    job: String,
    function: String,
    web: String,
    cluster: String,
    workflow: String,
}

impl Shop {
    fn open(cloud: &Cloud) -> Self {
        let mut things = cloud.things();
        let shop = Self {
            app: things.add(SHOP, Sort::App, "app"),
            idle: things.add(SHOP, Sort::App, "idle"),
            job: things.add(SHOP, Sort::Job, "job"),
            function: things.add(SHOP, Sort::Function, "function"),
            web: things.add(SHOP, Sort::Web, "web"),
            cluster: things.add(SHOP, Sort::Cluster, "cluster"),
            workflow: things.add(SHOP, Sort::Workflow, "workflow"),
        };
        things.add(SHOP, Sort::Machine, "machine");
        // somebody stopped this one before
        things.get(&shop.idle).is_running = false;
        things.get(&shop.job).executions = 2;
        shop
    }

    fn stoppable(&self) -> [&String; 5] {
        [
            &self.app,
            &self.job,
            &self.function,
            &self.web,
            &self.cluster,
        ]
    }
}

#[tokio::test]
async fn what_can_be_stopped_is_listed() {
    let server = Server::start().await;
    let shop = Shop::open(&server.cloud);
    for subscription in [OTHER, OWN, EXCLUDED] {
        server.cloud.things().add(subscription, Sort::App, "app");
    }
    let listed = server.call("list_targets", json!({})).await;
    let subscriptions = listed["subscriptions"].as_array().expect("subscriptions");
    // neither Hammer's own subscription nor the excluded one
    assert_eq!(column(&listed["subscriptions"], "id"), [SHOP, OTHER]);
    assert_eq!(subscriptions[0]["name"], format!("name of {SHOP}"));
    let counts =
        json!({"container_app": 2, "function_app": 1, "web_app": 1, "cluster": 1, "job": 1});
    assert_eq!(subscriptions[0]["counts"], counts);
    assert!(subscriptions[0].get("resources").is_none());

    let listed = server
        .call("list_targets", json!({"subscription": SHOP.to_uppercase()}))
        .await;
    let resources = &listed["subscriptions"][0]["resources"];
    assert_eq!(resources.as_array().expect("resources").len(), 6);
    assert!(!column(resources, "id").contains(&shop.workflow.as_str()));
    let job = resources
        .as_array()
        .expect("resources")
        .iter()
        .find(|one| one["id"] == *shop.job);
    assert_eq!(
        job.expect("the job"),
        &json!({"id": shop.job, "name": "job", "kind": "job"})
    );

    // what Hammer cannot name in an address, it cannot stop: it says so instead of leaving it out
    assert_eq!(listed["skipped"], json!([]));
    let odd = server
        .cloud
        .things()
        .add_in(SHOP, "größe", Sort::App, "odd");
    let listed = server.call("list_targets", json!({})).await;
    assert_eq!(listed["subscriptions"][0]["skipped"], 1);
    assert_eq!(listed["subscriptions"][0]["counts"], counts);
    assert_eq!(listed["subscriptions"][1]["skipped"], 0);
    assert_eq!(listed["skipped"], json!([odd]));
    let stopped = server
        .call(
            "stop",
            json!({"subscriptions": [SHOP, OTHER], "reason": "attack"}),
        )
        .await;
    assert_eq!(stopped["skipped"], json!([odd]));
    assert_eq!(stopped["accepted"].as_array().expect("accepted").len(), 7);
    let alone = server
        .call(
            "stop",
            json!({"resources": [shop.idle], "reason": "attack"}),
        )
        .await;
    assert_eq!(alone["skipped"], json!([]));

    let token = server.cloud.person(|_| {});
    for (subscription, expected) in [
        (OWN, "Hammer runs in"),
        (EXCLUDED, "excluded"),
        ("all", "no ID"),
    ] {
        let error = server
            .call_as(
                &token,
                "list_targets",
                json!({"subscription": subscription}),
            )
            .await;
        assert!(
            error.expect_err("it is refused").contains(expected),
            "{subscription}"
        );
    }
}

#[tokio::test]
async fn an_agent_stops_and_a_person_starts() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let shop = Shop::open(cloud);
    let agent = cloud.application(|_| {});
    let elsewhere = cloud.things().add(OTHER, Sort::App, "app");

    let ordered = server.call_as(
        &agent,
        "stop",
        json!({"subscriptions": [SHOP], "reason": "attack"}),
    );
    let ordered = ordered.await.expect("a result");
    // also what does not run: whether it runs is found out afterwards
    assert_eq!(ordered["accepted"].as_array().expect("accepted").len(), 6);
    assert_eq!(ordered["refused"], json!([]));
    until("everything stands", async || {
        let things = cloud.things();
        shop.stoppable().iter().all(|id| !things.is_running(id))
    })
    .await;
    until("Hammer knows it", async || {
        let stopped = server.stopped().await;
        stopped.len() == 5
            && stopped
                .iter()
                .all(|(_, phase, azure)| phase == "stopped" && azure == "stopped")
    })
    .await;
    {
        let things = cloud.things();
        // a job starts nothing new, and what it had started is ended
        assert_eq!(things.count(&format!("suspend {}", shop.job)), 1);
        assert_eq!(things.count(&format!("stop {}", shop.job)), 1);
        assert_eq!(things.all[&shop.job].executions, 0);
        for id in [&shop.app, &shop.function, &shop.web, &shop.cluster] {
            assert_eq!(things.count(&format!("stop {id}")), 1, "{id}");
        }
        // what is no target is left alone
        assert!(things.is_running(&shop.workflow) && things.is_running(&elsewhere));
        assert_eq!(things.orders.len(), 6);
    }
    // what stood before is not Hammer's
    let names: Vec<String> = server
        .stopped()
        .await
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(names, ["app", "job", "cluster", "function", "web"]);
    let state = cloud.state();
    assert_eq!(
        state["stopped"][&shop.app]["stop"]["by"]["name"],
        "Orchestrator"
    );
    assert_eq!(state["past_stops"][0]["outcome"], "not_running");
    let listed = server.call("list_stopped", json!({})).await;
    let entry = &listed["entries"][0];
    assert_eq!(entry["stop"]["reason"], "attack");
    assert_eq!(
        entry["stop"]["by"],
        json!({"name": "Orchestrator", "kind": "application"})
    );
    assert_eq!(
        (
            entry["subscription_id"].as_str(),
            entry["runs_again"].as_bool()
        ),
        (Some(SHOP), Some(false))
    );

    // a second order changes nothing, whoever gives it
    let again = server
        .call(
            "stop",
            json!({"resources": [shop.app, shop.idle], "reason": "me too"}),
        )
        .await;
    assert_eq!(texts(&again["already"]), [shop.app.as_str()]);
    assert_eq!(column(&again["accepted"], "name"), ["idle"]);
    until("the idle one is past again", async || {
        server.stopped().await.len() == 5
    })
    .await;
    assert_eq!(
        cloud.state()["stopped"][&shop.app]["stop"]["reason"],
        "attack"
    );

    // somebody starts one in Azure: Hammer shows it and leaves it alone
    cloud.things().get(&shop.web).is_running = true;
    until("Hammer sees it", async || {
        let listed = server.call("list_stopped", json!({})).await;
        let entries = listed["entries"].as_array().expect("entries");
        let web = entries
            .iter()
            .find(|entry| entry["name"] == "web")
            .expect("the web app");
        web["runs_again"] == true && web["phase"] == "stopped" && web["azure"] == "running"
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert!(cloud.things().is_running(&shop.web));
    assert_eq!(cloud.things().count(&format!("stop {}", shop.web)), 1);

    // a person starts everything again
    let started = server
        .call("start", json!({"all": true, "reason": "over"}))
        .await;
    assert_eq!(started["accepted"].as_array().expect("accepted").len(), 5);
    until("everything runs", async || {
        let things = cloud.things();
        shop.stoppable().iter().all(|id| things.is_running(id))
    })
    .await;
    until("nothing is left", async || {
        server.stopped().await.is_empty()
    })
    .await;
    {
        let things = cloud.things();
        assert_eq!(things.count(&format!("resume {}", shop.job)), 1);
        // the one that ran already got no order
        assert_eq!(things.count(&format!("start {}", shop.web)), 0);
        assert!(
            !things.is_running(&shop.idle),
            "what Hammer did not stop stays as it was"
        );
        // the job comes after the others, and the cluster after its rest
        let place = |order: String| things.orders.iter().position(|known| *known == order);
        let job = place(format!("resume {}", shop.job)).expect("the job was started");
        for id in [&shop.app, &shop.function, &shop.cluster] {
            assert!(
                place(format!("start {id}")).expect("it was started") < job,
                "{id}"
            );
        }
    }
    let past = server
        .call("list_stopped", json!({"ended": true, "page_size": 3}))
        .await;
    assert_eq!(
        (past["total"].clone(), past["pages"].clone()),
        (json!(7), json!(3))
    );
    assert_eq!(past["entries"][0]["outcome"], "started");
    assert_eq!(
        past["entries"][0]["start"]["by"],
        json!({"name": "Ada", "kind": "person"})
    );
    let again = server
        .call("start", json!({"resources": [shop.app], "reason": "over"}))
        .await;
    assert_eq!(texts(&again["not_stopped"]), [shop.app.as_str()]);
}

#[tokio::test]
async fn a_new_call_stops_what_somebody_started_again() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let app = cloud.things().add(SHOP, Sort::App, "app");
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let all = json!({"subscriptions": [SHOP], "reason": "attack"});
    server.call("stop", all).await;
    let both_stand = async || {
        let stopped = server.stopped().await;
        let stand =
            |(_, phase, azure): &(String, String, String)| phase == "stopped" && azure == "stopped";
        stopped.len() == 2 && stopped.iter().all(stand)
    };
    until("both stand", both_stand).await;

    // by itself Hammer leaves alone what somebody starts
    cloud.things().get(&web).is_running = true;
    tokio::time::sleep(A_WHILE).await;
    assert!(cloud.things().is_running(&web));

    let agent = cloud.application(|_| {});
    let again = json!({"subscriptions": [SHOP], "reason": "it is back"});
    let again = server
        .call_as(&agent, "stop", again)
        .await
        .expect("a result");
    assert_eq!(column(&again["accepted"], "name"), ["web"]);
    assert_eq!(again["accepted"][0]["again"], true);
    assert_eq!(texts(&again["already"]), [app.as_str()]);
    until("both stand again", both_stand).await;
    assert!(!cloud.things().is_running(&web));
    assert_eq!(cloud.things().count(&format!("stop {web}")), 2);
    assert_eq!(cloud.things().count(&format!("stop {app}")), 1);
    // the new order is the one that counts for it, the first one for the other
    let state = cloud.state();
    let stop = &state["stopped"][&web]["stop"];
    assert_eq!(
        (stop["reason"].as_str(), stop["by"]["name"].as_str()),
        (Some("it is back"), Some("Orchestrator"))
    );
    assert_eq!(state["stopped"][&app]["stop"]["reason"], "attack");
}

#[tokio::test]
async fn what_hammer_just_told_to_start_is_not_taken_for_stopped() {
    // an order may take a good while, so that Azure has the time to be late
    let patience = Patience {
        settle: 4 * A_WHILE,
        ..PACE.patience
    };
    let patient = Pace { patience, ..PACE };
    let cloud = Cloud::start().await;
    let server = Server::paced(&cloud, &[], patient);
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let stop = json!({"resources": [web], "reason": "attack"});
    server.call("stop", stop.clone()).await;
    until_it_stands(&server, "web").await;
    // Azure accepts the order to start and says for a while yet that it stands
    cloud.things().get(&web).starts_late = Some(A_WHILE);
    let start = json!({"resources": [web], "reason": "over"});
    server.call("start", start).await;
    until("it is told to start", async || {
        cloud.things().count(&format!("start {web}")) > 0
    })
    .await;
    // a call stops it again before it runs: what Azure says now is not yet what becomes of it
    let again = server.call("stop", stop).await;
    assert_eq!(column(&again["accepted"], "name"), ["web"]);
    tokio::time::sleep(A_WHILE / 4).await;
    assert_eq!(
        server.stopped().await,
        [("web".into(), "stopping".into(), "stopped".into())]
    );
    // it runs after all, and Hammer stops it
    until("it is stopped again", async || {
        cloud.things().count(&format!("stop {web}")) == 2
    })
    .await;
    until_it_stands(&server, "web").await;
    assert!(!cloud.things().is_running(&web));
}

/// Waits until Hammer says that this resource stands, and nothing else is in its list.
async fn until_it_stands(server: &Server, name: &str) {
    until("it stands", async || {
        server.stopped().await == [(name.into(), "stopped".into(), "stopped".into())]
    })
    .await;
}

#[tokio::test]
async fn a_new_call_does_not_wait_for_the_pause_between_orders() {
    // as where Hammer really runs: an order is not given again for a minute
    let unhurried = Pace {
        repeat: Duration::from_secs(60),
        ..PACE
    };
    let cloud = Cloud::start().await;
    let server = Server::paced(&cloud, &[], unhurried);
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let stop = json!({"resources": [web], "reason": "attack"});
    server.call("stop", stop.clone()).await;
    until_it_stands(&server, "web").await;
    // somebody starts it, and a new call stops it: that is not the first order once more
    cloud.things().get(&web).is_running = true;
    let again = server.call("stop", stop).await;
    assert_eq!(again["accepted"][0]["again"], true);
    until("it is stopped again", async || {
        cloud.things().count(&format!("stop {web}")) == 2
    })
    .await;

    // the same when the first order never took effect
    let app = cloud.things().add(SHOP, Sort::App, "app");
    cloud.things().get(&app).is_stubborn = true;
    let stop = json!({"resources": [app], "reason": "attack"});
    server.call("stop", stop.clone()).await;
    let orders = async || cloud.things().count(&format!("stop {app}"));
    until("it is told to stop", async || orders().await == 1).await;
    let start = json!({"resources": [app], "reason": "a mistake"});
    server.call("start", start).await;
    let again = server.call("stop", stop).await;
    assert_eq!(column(&again["accepted"], "name"), ["app"]);
    until("it is told again", async || orders().await == 2).await;
}

#[tokio::test]
async fn a_look_from_before_a_call_does_not_decide_about_it() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    // the call arrives at another instance than the one whose round waits: no clock is shared between them
    let other = Server::beside(cloud, &[]);
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    cloud.things().add(SHOP, Sort::App, "slow");
    let all = json!({"subscriptions": [SHOP], "reason": "attack"});
    server.call("stop", all).await;
    let both_stand = async || {
        let stopped = server.stopped().await;
        let stand =
            |(_, phase, azure): &(String, String, String)| phase == "stopped" && azure == "stopped";
        stopped.len() == 2 && stopped.iter().all(stand)
    };
    until("both stand", both_stand).await;
    // Azure is slow with one of them now: the rounds of the workers wait for it and have seen the other one stand
    cloud.things().slow = Some(("/slow".into(), 4 * A_WHILE));
    let round_waits = || {
        let things = cloud.things();
        things.slow_begun > things.slow_over
    };
    until("a round waits for the slow look", async || round_waits()).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    // meanwhile somebody starts the other one, and a call stops it again
    cloud.things().get(&web).is_running = true;
    let again = json!({"resources": [web], "reason": "it is back"});
    let again = other.call("stop", again).await;
    assert_eq!(again["accepted"][0]["again"], true);
    assert!(round_waits());
    cloud.things().slow = None;
    // what those rounds saw is from before the call: they must not say that the order is carried out
    until("it is stopped again", async || {
        !cloud.things().is_running(&web)
    })
    .await;
    // each instance remembers by itself what it told Azure, so both may have given the new order
    assert!(cloud.things().count(&format!("stop {web}")) >= 2);
    until("both stand again", both_stand).await;
}

#[tokio::test]
async fn a_call_that_cannot_see_keeps_the_first_order_and_says_so() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let agent = cloud.application(|_| {});
    let stop = |reason: &str| json!({"resources": [web], "reason": reason});
    let hide = |is_hidden: bool| cloud.things().get(&web).is_hidden = is_hidden;
    let entry = || cloud.state()["stopped"][&web].clone();
    let orders = || cloud.things().count(&format!("stop {web}"));
    let stopped = server.call_as(&agent, "stop", stop("attack")).await;
    assert_eq!(stopped.expect("a result")["unseen"], json!([]));
    until_it_stands(&server, "web").await;
    let first = entry();

    // somebody starts it, and Azure fails at every look
    cloud.things().get(&web).is_running = true;
    hide(true);
    let again = server.call("stop", stop("it is back")).await;
    assert_eq!(texts(&again["unseen"]), [web.as_str()]);
    assert_eq!(
        (&again["accepted"], &again["already"]),
        (&json!([]), &json!([]))
    );
    // who stopped it first, why and when stays true; the call is noted beside it
    let noted = entry();
    for field in ["stop", "phase", "stopped_at"] {
        assert_eq!(noted[field], first[field], "{field}");
    }
    assert_eq!(noted["stop_again"]["reason"], "it is back");
    let listed = server.call("list_stopped", json!({})).await;
    assert_eq!(listed["entries"][0]["stop_again"]["by"]["name"], "Ada");
    assert_eq!(listed["entries"][0]["stop"]["by"]["name"], "Orchestrator");
    // nothing is stopped as long as nobody sees that it runs
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(orders(), 1);
    assert_eq!(entry(), noted);
    // it is seen running: now the call is the order
    hide(false);
    until("it is stopped again", async || orders() == 2).await;
    until_it_stands(&server, "web").await;
    let stopped_again = entry();
    let stop_now = &stopped_again["stop"];
    assert_eq!(
        (stop_now["reason"].as_str(), stop_now["by"]["name"].as_str()),
        (Some("it is back"), Some("Ada"))
    );
    assert_eq!(stopped_again["stop_again"], Value::Null);

    // when it is seen standing, everything stays as it was
    hide(true);
    let again = server.call("stop", stop("once more")).await;
    assert_eq!(texts(&again["unseen"]), [web.as_str()]);
    assert_eq!(entry()["stop_again"]["reason"], "once more");
    hide(false);
    until("the call is settled", async || entry() == stopped_again).await;
    assert_eq!(orders(), 2);
}

#[tokio::test]
async fn a_call_nobody_could_check_in_time_stops_nothing_later() {
    let (log, _collecting) = Log::collect();
    let patience = Patience {
        insist: A_WHILE,
        ..PACE.patience
    };
    let cloud = Cloud::start().await;
    let server = Server::paced(&cloud, &[], Pace { patience, ..PACE });
    let web = cloud.things().add(SHOP, Sort::Web, "web");
    let stop = json!({"resources": [web], "reason": "attack"});
    server.call("stop", stop.clone()).await;
    until_it_stands(&server, "web").await;
    let first = cloud.state()["stopped"][&web].clone();
    {
        let mut things = cloud.things();
        let thing = things.get(&web);
        thing.is_running = true;
        thing.is_hidden = true;
    }
    let again = server.call("stop", stop).await;
    assert_eq!(texts(&again["unseen"]), [web.as_str()]);
    until("the call has lapsed", async || {
        cloud.state()["stopped"][&web] == first
    })
    .await;
    // somebody has to know that it may run on; the worker writes the state first and the log then
    until("the log tells that it lapsed", async || {
        !log.audit("forget_stop_again").is_empty()
    })
    .await;
    assert_eq!(log.lines("alarm", "unseen").len(), 1);
    assert_eq!(log.audit("forget_stop_again")[0]["why"], "unseen");
    cloud.things().get(&web).is_hidden = false;
    until("it is seen running", async || {
        server.stopped().await == [("web".into(), "stopped".into(), "running".into())]
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.things().count(&format!("stop {web}")), 1);
    assert!(cloud.things().is_running(&web));
}

#[tokio::test]
async fn a_job_somebody_else_suspended_is_not_resumed() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let job = cloud.things().add(SHOP, Sort::Job, "export");
    {
        let mut things = cloud.things();
        let thing = things.get(&job);
        thing.is_running = false;
        thing.executions = 2;
    }
    let stop = json!({"resources": [job], "reason": "attack"});
    server.call("stop", stop).await;
    // Hammer ends what the job started before ...
    until("nothing of it runs", async || {
        cloud.things().all[&job].executions == 0
    })
    .await;
    // ... but it did not stop the job itself, so the entry ends and a start resumes nothing
    until("the entry is past", async || {
        server.stopped().await.is_empty()
    })
    .await;
    let past = server.call("list_stopped", json!({"ended": true})).await;
    assert_eq!(column(&past["entries"], "outcome"), ["not_running"]);
    let start = json!({"all": true, "reason": "over"});
    let started = server.call("start", start).await;
    assert_eq!(started["accepted"], json!([]));
    tokio::time::sleep(A_WHILE).await;
    let things = cloud.things();
    assert_eq!(things.orders, [format!("stop {job}")]);
    assert!(!things.is_running(&job));
}

#[tokio::test]
async fn a_list_of_executions_that_leads_away_is_no_end() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let job = cloud.things().add(SHOP, Sort::Job, "export");
    {
        let mut things = cloud.things();
        let thing = things.get(&job);
        thing.executions = 1;
        thing.leads_away = true;
    }
    let stop = json!({"resources": [job], "reason": "attack"});
    server.call("stop", stop).await;
    until("the job is suspended", async || {
        !cloud.things().is_running(&job)
    })
    .await;
    // Hammer does not follow the list to another host, so it cannot know that nothing runs any more
    tokio::time::sleep(A_WHILE).await;
    let stopped = server.stopped().await;
    assert_eq!(
        stopped,
        [("export".into(), "stopping".into(), "draining".into())]
    );
    cloud.things().get(&job).leads_away = false;
    until_it_stands(&server, "export").await;
}

#[tokio::test]
async fn what_is_refused_is_shown_without_what_nobody_sees() {
    let (log, _collecting) = Log::collect();
    let server = Server::start().await;
    let arguments = json!({
        "subscriptions": ["every\u{200b}thing\r\n"],
        "resources": ["/subscriptions/x\u{202e}\n{\"action\": \"stop\"}\u{7}y"],
        "reason": "attack",
    });
    let cleaned = ["everything", "/subscriptions/x {\"action\": \"stop\"} y"];
    let answer = server.call("stop", arguments).await;
    assert_eq!(column(&answer["refused"], "target"), cleaned);
    assert_eq!(column(&json!(log.audit("refuse_stop")), "asked"), cleaned);

    let answer = server.call("ban_ips", ban(&["no\u{202e}pe\nat all"])).await;
    assert_eq!(column(&answer["refused"], "ip"), ["nope at all"]);
    assert_eq!(
        column(&json!(log.audit("refuse_ban")), "ip"),
        ["nope at all"]
    );
}

#[tokio::test]
async fn a_job_stands_only_when_its_executions_have_ended() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let job = cloud.things().add(SHOP, Sort::Job, "export");
    {
        let mut things = cloud.things();
        let thing = things.get(&job);
        thing.executions = 3;
        // Azure suspends the job, but refuses twice to end what it started
        thing.stop_refusals = vec![500, 409];
    }
    let stop = json!({"resources": [job], "reason": "attack"});
    server.call("stop", stop).await;
    until("the job only drains", async || {
        let stopped = server.stopped().await;
        stopped == [("export".into(), "stopping".into(), "draining".into())]
    })
    .await;
    assert_eq!(cloud.things().all[&job].executions, 3);
    until("Hammer says that it stands", async || {
        let stopped = server.stopped().await;
        stopped == [("export".into(), "stopped".into(), "stopped".into())]
    })
    .await;
    let things = cloud.things();
    assert_eq!(things.all[&job].executions, 0);
    // the job was suspended once; only the order that was refused is given again
    assert_eq!(things.count(&format!("suspend {job}")), 1);
    assert_eq!(things.count(&format!("stop {job}")), 1);
}

#[tokio::test]
async fn every_target_is_checked_by_itself() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let shop = Shop::open(cloud);
    let own = cloud.things().add(OWN, Sort::App, "hammer");
    let excluded = cloud.things().add(EXCLUDED, Sort::Cluster, "platform");
    let machine = format!(
        "/subscriptions/{SHOP}/resourcegroups/rg/providers/microsoft.compute/virtualmachines/machine"
    );
    let missing =
        format!("/subscriptions/{SHOP}/resourcegroups/rg/providers/microsoft.app/jobs/missing");
    let empty = "00000000-0000-0000-0000-00000000000c";

    for token in [cloud.person(|_| {}), cloud.application(|_| {})] {
        let arguments = json!({
            "subscriptions": [OWN, EXCLUDED, empty, "everything"],
            "resources": [own, excluded, shop.workflow, machine, missing, "/subscriptions/x", shop.app.to_uppercase()],
            "reason": "attack",
        });
        let ordered = server
            .call_as(&token, "stop", arguments)
            .await
            .expect("a result");
        let codes = column(&ordered["refused"], "code");
        assert_eq!(
            codes,
            [
                "own_subscription",
                "excluded_subscription",
                "invalid",
                "own_subscription",
                "excluded_subscription",
                "invalid",
                "not_found",
                "not_found",
                "not_found",
                "not_found",
            ]
        );
        // what can be stopped is, whatever was refused beside it
        let both = [&ordered["accepted"], &ordered["already"]];
        let ids: Vec<&str> = both
            .iter()
            .flat_map(|list| list.as_array().expect("a list"))
            .map(|one| one.as_str().or_else(|| one["id"].as_str()).expect("an ID"))
            .collect();
        assert_eq!(ids, [shop.app.as_str()]);
    }
    until("the app stands", async || {
        !cloud.things().is_running(&shop.app)
    })
    .await;
    tokio::time::sleep(A_WHILE).await;
    {
        let things = cloud.things();
        assert_eq!(things.orders, [format!("stop {}", shop.app)]);
        assert!(things.is_running(&own) && things.is_running(&excluded));
    }

    let token = cloud.person(|_| {});
    let wrong = [
        (json!({"reason": "attack"}), "Name the subscriptions"),
        (json!({"subscriptions": [SHOP]}), "reason"),
        (json!({"subscriptions": [SHOP], "reason": ""}), "reason"),
        (
            json!({"subscriptions": vec![SHOP; 21], "reason": "attack"}),
            "at most 20",
        ),
    ];
    for (arguments, expected) in wrong {
        let error = server
            .call_as(&token, "stop", arguments.clone())
            .await
            .expect_err("it is refused");
        assert!(error.contains(expected), "{arguments}: {error}");
    }
    let wrong = [
        json!({"reason": "over"}),
        json!({"all": true, "subscriptions": [SHOP], "reason": "over"}),
        json!({"subscriptions": [SHOP], "resources": [shop.app], "reason": "over"}),
    ];
    for arguments in wrong {
        let error = server
            .call_as(&token, "start", arguments.clone())
            .await
            .expect_err("it is refused");
        assert!(error.contains("in one way"), "{arguments}: {error}");
    }
    // a start by subscription takes what is there, and nothing of another one
    let started = server
        .call("start", json!({"subscriptions": [OTHER], "reason": "over"}))
        .await;
    assert_eq!(started["accepted"], json!([]));
    let started = server
        .call("start", json!({"subscriptions": [SHOP], "reason": "over"}))
        .await;
    assert_eq!(texts(&started["accepted"]), [shop.app.as_str()]);
    until("the app runs", async || {
        cloud.things().is_running(&shop.app)
    })
    .await;
}

#[tokio::test]
async fn what_was_excluded_after_the_call_is_left_alone() {
    let cloud = Cloud::start().await;
    let app = cloud.things().add(EXCLUDED, Sort::App, "app");
    // an order from before the operator excluded the subscription
    let by = json!({"id": "x", "name": "Ada", "kind": "person"});
    let stop = json!({"by": by, "reason": "attack", "at": in_time(-time::Duration::MINUTE)});
    let entry = json!({"kind": "container_app", "subscription": "platform", "stop": stop, "phase": "pending"});
    let state = json!({"version": 1, "stopped": {app.as_str(): entry}});
    cloud.blob().content = Some(state.to_string().into_bytes());

    let server = Server::beside(&cloud, &[]);
    until("the entry has ended", async || {
        cloud.state()["past_stops"][0]["outcome"] == "excluded"
    })
    .await;
    assert!(server.stopped().await.is_empty());
    let past = server.call("list_stopped", json!({"ended": true})).await;
    assert_eq!(past["entries"][0]["outcome"], "excluded");
    // a Hammer that excludes nothing any more does not find the old order
    let _later = Server::beside(&cloud, &[("EXCLUDED_SUBSCRIPTIONS", "")]);
    tokio::time::sleep(A_WHILE).await;
    assert!(cloud.things().is_running(&app));
    assert!(cloud.things().orders.is_empty());
}

#[tokio::test]
async fn trouble_with_azure_is_outlasted() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let shop = Shop::open(cloud);
    {
        let mut things = cloud.things();
        // Azure is busy with the app, and fails once on the function
        things.get(&shop.app).refusals = vec![409, 409];
        things.get(&shop.function).refusals = vec![500];
        things.get(&shop.web).is_stubborn = true;
        things.spares_the_graph = true;
        things.throttled = 3;
    }
    let resources = [&shop.app, &shop.function, &shop.web, &shop.job];
    server
        .call("stop", json!({"resources": resources, "reason": "attack"}))
        .await;
    until("what can stand does", async || {
        let things = cloud.things();
        [&shop.app, &shop.function, &shop.job]
            .iter()
            .all(|id| !things.is_running(id))
    })
    .await;
    // the stubborn one is asked again and again, and it stays visible
    until("it is asked again", async || {
        cloud.things().count(&format!("stop {}", shop.web)) >= 3
    })
    .await;
    let stopped = server.stopped().await;
    let web = stopped
        .iter()
        .find(|(name, ..)| name == "web")
        .expect("the web app");
    assert_eq!((web.1.as_str(), web.2.as_str()), ("stopping", "running"));

    // what is deleted meanwhile ends by itself
    cloud.things().all.remove(&shop.job);
    until("the job is gone", async || {
        server.stopped().await.len() == 3
    })
    .await;
    let past = server.call("list_stopped", json!({"ended": true})).await;
    assert_eq!(
        (
            past["entries"][0]["name"].as_str(),
            past["entries"][0]["outcome"].as_str()
        ),
        (Some("job"), Some("gone"))
    );

    // a start of what never stood waits until it is clear what became of the order to stop
    let started = server
        .call(
            "start",
            json!({"resources": [shop.web], "reason": "it never stopped"}),
        )
        .await;
    assert_eq!(texts(&started["accepted"]), [shop.web.as_str()]);
    until("it is past", async || server.stopped().await.len() == 2).await;
    assert!(cloud.things().is_running(&shop.web));
    assert_eq!(cloud.things().count(&format!("start {}", shop.web)), 0);

    // an order that was not looked at yet is simply taken back
    let stuck_looks = cloud.things().looks;
    cloud.things().throttled = u32::MAX;
    server
        .call(
            "stop",
            json!({"resources": [shop.cluster], "reason": "attack"}),
        )
        .await;
    let started = server
        .call(
            "start",
            json!({"resources": [shop.cluster], "reason": "mistake"}),
        )
        .await;
    assert_eq!(texts(&started["cancelled"]), [shop.cluster.as_str()]);
    cloud.things().throttled = 0;
    tokio::time::sleep(A_WHILE).await;
    assert!(cloud.things().is_running(&shop.cluster));
    assert_eq!(cloud.things().count(&format!("stop {}", shop.cluster)), 0);
    assert!(cloud.things().looks > stuck_looks);
}

#[tokio::test]
async fn a_subscription_that_is_busy_does_not_hold_up_the_others() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let shop = Shop::open(cloud);
    let other = cloud.things().add(OTHER, Sort::App, "other");
    cloud.things().busy = Some(SHOP.into());
    server
        .call(
            "stop",
            json!({"resources": [shop.app, other], "reason": "attack"}),
        )
        .await;
    until("the other one stands", async || {
        !cloud.things().is_running(&other)
    })
    .await;
    // Azure asked for ten minutes of rest there: nothing is asked meanwhile, and the entry says why
    tokio::time::sleep(A_WHILE).await;
    assert_eq!(cloud.things().refused, 1);
    assert!(cloud.things().is_running(&shop.app));
    let list = server.call("list_stopped", json!({})).await;
    let app = &list["entries"].as_array().expect("entries")[0];
    assert_eq!(
        (&app["name"], &app["phase"]),
        (&json!("app"), &json!("pending"))
    );
    assert!(app["error"].as_str().is_some_and(|why| !why.is_empty()));
}

#[tokio::test]
async fn what_azure_misses_for_a_moment_is_not_gone() {
    let server = Server::start().await;
    let cloud = &server.cloud;
    let shop = Shop::open(cloud);
    cloud.things().get(&shop.app).missing = 2;
    server
        .call("stop", json!({"resources": [shop.app], "reason": "attack"}))
        .await;
    until("it stands", async || !cloud.things().is_running(&shop.app)).await;
    assert_eq!(server.stopped().await.len(), 1);
    let past = server.call("list_stopped", json!({"ended": true})).await;
    assert_eq!(past["entries"], json!([]));
}

#[tokio::test]
async fn a_second_instance_takes_over() {
    let cloud = Cloud::start().await;
    let shop = Shop::open(&cloud);
    let first = Server::beside(&cloud, &[]);
    cloud.things().get(&shop.app).is_stubborn = true;
    first
        .call(
            "stop",
            json!({"resources": [shop.app, shop.function], "reason": "attack"}),
        )
        .await;
    until("the function stands", async || {
        !cloud.things().is_running(&shop.function)
    })
    .await;
    drop(first);
    // the file says what is to be done, so whoever runs goes on
    cloud.things().get(&shop.app).is_stubborn = false;
    let second = Server::beside(&cloud, &[]);
    until("the app stands", async || {
        !cloud.things().is_running(&shop.app)
    })
    .await;
    until("it is known", async || {
        second
            .stopped()
            .await
            .iter()
            .all(|(_, phase, _)| phase == "stopped")
    })
    .await;
    assert_eq!(second.stopped().await.len(), 2);
}

#[tokio::test]
async fn a_pod_of_a_cluster_uses_its_service_account() {
    let cloud = Cloud::start().await;
    let shop = Shop::open(&cloud);
    let token_file = std::env::temp_dir().join(format!("hammer-test-{}", std::process::id()));
    std::fs::write(&token_file, format!("{VOUCHING}\n")).expect("a file");
    let variables = [
        ("IDENTITY_ENDPOINT", ""),
        ("IDENTITY_HEADER", ""),
        (
            "AZURE_FEDERATED_TOKEN_FILE",
            token_file.to_str().expect("a path"),
        ),
        ("AZURE_TENANT_ID", TENANT),
        ("AZURE_AUTHORITY_HOST", cloud.address.as_str()),
    ];
    let server = Server::beside(&cloud, &variables);
    server.call("ban_ips", ban(&["198.18.5.1"])).await;
    server
        .call("stop", json!({"resources": [shop.app], "reason": "attack"}))
        .await;
    until("the app stands", async || {
        !cloud.things().is_running(&shop.app)
    })
    .await;
    std::fs::remove_file(token_file).expect("the file is removed");
}

#[tokio::test]
async fn clients_of_every_revision_are_answered() {
    let server = Server::start().await;
    let token = server.cloud.application(|_| {});
    let ask = async |headers: &[(&str, &str)], body: Value| {
        send(&server.app, Some(&token), "POST", "/mcp", headers, &body).await
    };
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}});
    let (status, answer) = ask(&[], initialize).await;
    assert_eq!(status, 200);
    assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(answer["result"]["serverInfo"]["name"], "hammer");
    let notification = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(ask(&[], notification).await.0, 202);

    let (_, answer) = ask(
        &[],
        json!({"jsonrpc": "2.0", "id": "a", "method": "tools/list"}),
    )
    .await;
    let names = column(&answer["result"]["tools"], "name");
    assert_eq!(
        names,
        [
            "ban_ips",
            "unban_ips",
            "list_bans",
            "list_targets",
            "stop",
            "list_stopped",
            "start"
        ]
    );
    for tool in answer["result"]["tools"].as_array().expect("tools") {
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{tool}");
    }

    // the revision without a handshake
    let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}});
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "list_bans", "arguments": {}, "_meta": meta}});
    let headers = [
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", "tools/call"),
        ("mcp-name", "list_bans"),
    ];
    let (status, answer) = ask(&headers, call.clone()).await;
    assert_eq!(
        (status, answer["result"]["resultType"].as_str()),
        (200, Some("complete"))
    );
    assert_eq!(answer["result"]["structuredContent"]["total"], 0);
    assert_eq!(ask(&headers[..2], call).await.0, 400);

    let unknown =
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "restart"}});
    assert_eq!(
        ask(&[], unknown).await.1["error"]["message"],
        "Unknown tool"
    );
    for method in ["GET", "DELETE"] {
        assert_eq!(
            send(&server.app, Some(&token), method, "/mcp", &[], &Value::Null)
                .await
                .0,
            405
        );
    }
    assert_eq!(
        send(&server.app, None, "GET", "/healthz", &[], &Value::Null)
            .await
            .0,
        200
    );
    assert_eq!(
        send(&server.app, None, "GET", "/api/bans", &[], &Value::Null)
            .await
            .0,
        404
    );
}

/// A console in front of one Hammer that answers and one that does not.
struct Console {
    hammer: Server,
    app: Router,
}

impl Console {
    async fn start(variables: &[(&str, &str)]) -> Self {
        Self::before(Server::start().await, variables).await
    }

    /// A console in front of this Hammer.
    async fn before(hammer: Server, variables: &[(&str, &str)]) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let address = listener.local_addr().expect("an address");
        tokio::spawn(axum::serve(listener, hammer.app.clone()).into_future());
        // nothing listens where the second one should be
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let nowhere = closed.local_addr().expect("an address");
        drop(closed);
        let hammers = json!([
            {"name": "one", "label": "Tenant one", "url": format!("http://{address}/mcp"), "scope": "api://one/access"},
            {"name": "two", "label": "Tenant two", "url": format!("http://{nowhere}/mcp"), "scope": "api://two/access"},
        ])
        .to_string();
        let base = [
            ("MODE", "console"),
            ("ENTRA_TENANT_ID", TENANT),
            ("ENTRA_CLIENT_ID", "console"),
            ("HAMMERS", hammers.as_str()),
        ];
        let config = Config::from_lookup(lookup(variables, &base)).expect("a configuration");
        let Mode::Console(config) = config.mode else {
            panic!("a console");
        };
        let state: Arc<ConsoleState> = Arc::new(console_state(*config).expect("a console"));
        Self {
            hammer,
            app: hammer::console(state),
        }
    }

    async fn call(
        &self,
        token: Option<&str>,
        hammer: &str,
        tool: &str,
        arguments: Value,
    ) -> (u16, Value) {
        let path = format!("/api/hammers/{hammer}/tools/{tool}");
        send(&self.app, token, "POST", &path, &[], &arguments).await
    }
}

#[tokio::test]
async fn the_console_passes_the_sign_in_of_the_person_on() {
    let console = Console::start(&[]).await;
    let cloud = &console.hammer.cloud;
    let person = cloud.person(|_| {});

    let (status, settings) =
        send(&console.app, None, "GET", "/config.json", &[], &Value::Null).await;
    assert_eq!(status, 200);
    let sign_in = json!({"authority": "https://login.microsoftonline.com", "tenant_id": TENANT, "client_id": "console"});
    assert_eq!(settings["sign_in"], sign_in);
    assert_eq!(
        settings["hammers"][1],
        json!({"name": "two", "label": "Tenant two", "scope": "api://two/access"})
    );
    assert!(
        !settings.to_string().contains("/mcp"),
        "where the Hammers are is not for the browser"
    );

    let (status, banned) = console
        .call(Some(&person), "one", "ban_ips", ban(&["198.18.5.1"]))
        .await;
    assert_eq!(
        (status, texts(&banned["banned"])),
        (200, vec!["198.18.5.1"])
    );
    let (status, listed) = console
        .call(Some(&person), "one", "list_bans", json!({}))
        .await;
    assert_eq!((status, listed["total"].clone()), (200, json!(1)));
    // the Hammer saw the person, not the console
    assert_eq!(cloud.state()["bans"]["198.18.5.1"]["by"]["name"], "Ada");

    // the console has nothing of its own to show: without the person's token there is no call
    let (status, body) = console.call(None, "one", "list_bans", json!({})).await;
    assert_eq!(
        (status, body["error"]["message"].as_str()),
        (401, Some("Sign in first."))
    );
    // what the Hammer refuses stays refused, with its words
    let elsewhere = cloud.person(|claims| claims["aud"] = "other".into());
    assert_eq!(
        console
            .call(Some(&elsewhere), "one", "list_bans", json!({}))
            .await
            .0,
        401
    );
    let guest = cloud.person(|claims| claims["acct"] = 1.into());
    let (status, body) = console
        .call(Some(&guest), "one", "list_bans", json!({}))
        .await;
    assert_eq!(
        (status, body["error"]["message"].as_str()),
        (403, Some("Guests cannot use Hammer."))
    );
    let only_ban = cloud.person(|claims| claims["roles"] = json!(["Hammer.Ban"]));
    let stop = json!({"subscriptions": [SHOP], "reason": "attack"});
    let (status, body) = console.call(Some(&only_ban), "one", "stop", stop).await;
    assert_eq!(
        (status, body["error"]["message"].as_str()),
        (422, Some("Your sign-in lacks the role Hammer.Stop."))
    );
    let (status, body) = console
        .call(Some(&person), "one", "ban_ips", json!({"ips": []}))
        .await;
    assert_eq!(status, 422, "{body}");

    // one Hammer that does not answer does not hold the other one up
    let (status, body) = console
        .call(Some(&person), "two", "list_bans", json!({}))
        .await;
    assert_eq!(status, 502);
    assert_eq!(
        body["error"]["message"],
        "This Hammer cannot be reached at the moment."
    );
    assert_eq!(
        console
            .call(Some(&person), "one", "list_bans", json!({}))
            .await
            .0,
        200
    );

    // only the known tools, and only the Hammers of the configuration
    for (hammer, tool) in [
        ("three", "list_bans"),
        ("one", "initialize"),
        ("one", "tools"),
        ("one", "../list"),
    ] {
        let (status, _) = console.call(Some(&person), hammer, tool, json!({})).await;
        assert_eq!(status, 404, "{hammer} {tool}");
    }
    let path = "/api/hammers/one/tools/list_bans";
    assert_eq!(
        send(&console.app, Some(&person), "POST", path, &[], &json!([1]))
            .await
            .0,
        400
    );
    assert_eq!(
        send(&console.app, Some(&person), "GET", path, &[], &Value::Null)
            .await
            .0,
        405
    );
    assert_eq!(
        send(&console.app, None, "GET", "/api/other", &[], &Value::Null)
            .await
            .0,
        404
    );
    assert_eq!(
        send(&console.app, None, "POST", "/mcp", &[], &json!({}))
            .await
            .0,
        404
    );
    assert_eq!(
        send(&console.app, None, "GET", "/healthz", &[], &Value::Null)
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn a_server_without_a_sign_in_answers_only_this_machine() {
    let app = open_console("http://127.0.0.1:1/mcp");
    let status = async |headers: &[(&str, &str)]| {
        let (status, _) = send(&app, None, "GET", "/config.json", headers, &Value::Null).await;
        status
    };
    assert_eq!(status(&[("host", "127.0.0.1:8080")]).await, 200);
    let page = [
        ("host", "localhost:8080"),
        ("origin", "http://localhost:5190"),
    ];
    assert_eq!(status(&page).await, 200);
    // a page of another site in a browser on this machine, and a name that only points here
    let other = [
        ("host", "127.0.0.1:8080"),
        ("origin", "https://example.com"),
    ];
    assert_eq!(status(&other).await, 403);
    assert_eq!(status(&[("host", "example.com:8080")]).await, 403);
    assert_eq!(status(&[]).await, 403);
}

/// A console without a sign-in in front of one Hammer at this address.
fn open_console(hammer: &str) -> Router {
    let hammers = json!([{"name": "one", "label": "One", "url": hammer}]).to_string();
    let vars = [
        ("MODE", "console"),
        ("SIGN_IN", "open"),
        ("LISTEN", "127.0.0.1:8080"),
        ("HAMMERS", hammers.as_str()),
    ];
    let config = Config::from_lookup(lookup(&[], &vars)).expect("a configuration");
    let Mode::Console(config) = config.mode else {
        panic!("a console");
    };
    hammer::console(Arc::new(console_state(*config).expect("a console")))
}

#[tokio::test]
async fn the_console_keeps_no_answer_without_an_end() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let address = listener.local_addr().expect("an address");
    let endless = axum::routing::post(|| async { "x".repeat(5 * 1024 * 1024) });
    let hammer = Router::new().route("/mcp", endless);
    tokio::spawn(axum::serve(listener, hammer).into_future());
    let console = open_console(&format!("http://{address}/mcp"));
    let here = [("host", "127.0.0.1:8080")];
    let path = "/api/hammers/one/tools/list_bans";
    let (status, body) = send(&console, None, "POST", path, &here, &json!({})).await;
    assert_eq!(status, 502, "{body}");
}

#[tokio::test]
async fn every_answer_tells_the_browser_what_it_is() {
    let console = Console::start(&[]).await;
    let headers_of = async |app: &Router, method: &str, path: &str| {
        let request = Request::builder().method(method).uri(path);
        let request = request.body(Body::empty()).expect("a request");
        let response = app.clone().oneshot(request).await.expect("an answer");
        let text = |name: &str| {
            let value = response.headers().get(name);
            value.map(|value| value.to_str().expect("a text").to_owned())
        };
        (
            text("x-content-type-options"),
            text("content-security-policy"),
            text("cache-control"),
        )
    };
    let nosniff = Some("nosniff".to_owned());
    let fresh = Some("no-store".to_owned());
    // what the console says about itself, a call nobody may make, and what is not there
    for (method, path) in [
        ("GET", "/config.json"),
        ("POST", "/api/hammers/one/tools/list_bans"),
    ] {
        let (sniffing, policy, caching) = headers_of(&console.app, method, path).await;
        assert_eq!(
            (sniffing, caching),
            (nosniff.clone(), fresh.clone()),
            "{path}"
        );
        assert!(
            policy.is_some_and(|policy| policy.contains("default-src 'none'")),
            "{path}"
        );
    }
    let (sniffing, policy, _) = headers_of(&console.app, "GET", "/api/other").await;
    assert_eq!(sniffing, nosniff);
    assert!(policy.is_some());
    // a Hammer serves no pages, but its answers are not to be guessed at either
    let hammer = &console.hammer.app;
    for path in ["/list", "/healthz", "/mcp"] {
        assert_eq!(headers_of(hammer, "GET", path).await.0, nosniff, "{path}");
    }
}
