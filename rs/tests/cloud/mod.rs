//! A stand-in for what Hammer talks to in Azure: the tokens, one blob and everything that can be stopped. `texts`
//! and `seven` stand in for the providers of the SMS.
//!
//! It is as strict as the documentation says: the storage refuses a stale ETag, and Azure accepts an order long
//! before it is carried out.

pub mod seven;
pub mod texts;

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use aws_lc_rs::{
    rsa::{KeyPair, KeySize},
    signature::KeyPair as _,
};
use axum::{
    Form, Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};
use texts::Texts;

pub const TENANT: &str = "tenant";
/// What tokens for this Hammer are for.
pub const AUDIENCE: &str = "hammer";
/// The object IDs of the callers.
pub const PERSON: &str = "person-id";
pub const APPLICATION: &str = "application-id";
/// What Kubernetes gives a pod to vouch for its identity.
pub const VOUCHING: &str = "from the cluster";
/// How long Azure takes to carry out an order.
const UPDATE: Duration = Duration::from_millis(30);

type Fields = HashMap<String, String>;

/// What can be stopped, and one thing that looks as if.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    App,
    Job,
    Function,
    Web,
    Cluster,
    /// A logic app is a site, too; Hammer leaves it alone.
    Workflow,
    /// Nothing Hammer stops.
    Machine,
}

impl Sort {
    const fn resource_type(self) -> &'static str {
        match self {
            Self::App => "microsoft.app/containerapps",
            Self::Job => "microsoft.app/jobs",
            Self::Function | Self::Web | Self::Workflow => "microsoft.web/sites",
            Self::Cluster => "microsoft.containerservice/managedclusters",
            Self::Machine => "microsoft.compute/virtualmachines",
        }
    }

    /// What Azure calls the kind of a site.
    const fn site_kind(self) -> &'static str {
        match self {
            Self::Function => "functionapp,linux",
            Self::Web => "app,linux",
            Self::Workflow => "functionapp,workflowapp",
            _ => "",
        }
    }
}

/// Something in a subscription.
pub struct Thing {
    sort: Sort,
    pub is_running: bool,
    changes_until: Option<Instant>,
    /// What the next orders are answered with.
    pub refusals: Vec<u16>,
    /// It accepts orders and does nothing.
    pub is_stubborn: bool,
    /// What a job has started and what runs still.
    pub executions: u32,
    /// What the next orders to end the executions of a job are answered with.
    pub stop_refusals: Vec<u16>,
    /// So many of the next looks do not find it, although it is there.
    pub missing: u32,
    /// Azure fails at every look at it.
    pub is_hidden: bool,
    /// The list of what a job started goes on at an address that is not of Azure.
    pub leads_away: bool,
    /// After an order to start it says for so long that it stands, as if nobody had asked. Then it runs.
    pub starts_late: Option<Duration>,
    starts_at: Option<Instant>,
}

impl Thing {
    /// Whether it runs by now, also when an order to start took its time.
    fn runs(&self) -> bool {
        self.is_running || self.starts_at.is_some_and(|at| at <= Instant::now())
    }
}

#[derive(Default)]
pub struct Things {
    pub all: BTreeMap<String, Thing>,
    /// Every accepted order, such as `stop /subscriptions/…`.
    pub orders: Vec<String>,
    /// So many of the next requests are refused with 429.
    pub throttled: u32,
    /// Only looks and orders are refused, not the question what there is.
    pub spares_the_graph: bool,
    /// The subscription in which every look and every order is refused with 429.
    pub busy: Option<String>,
    /// How often that was done.
    pub refused: usize,
    /// How often something was looked at.
    pub looks: usize,
    /// A look at the resource whose ID ends so takes so long.
    pub slow: Option<(String, Duration)>,
    /// How many of these looks have begun, and how many are over.
    pub slow_begun: usize,
    pub slow_over: usize,
}

impl Things {
    pub fn add(&mut self, subscription: &str, sort: Sort, name: &str) -> String {
        self.add_in(subscription, "rg", sort, name)
    }

    /// Adds something in the resource group of this name.
    pub fn add_in(&mut self, subscription: &str, group: &str, sort: Sort, name: &str) -> String {
        let kind = sort.resource_type();
        let id =
            format!("/subscriptions/{subscription}/resourcegroups/{group}/providers/{kind}/{name}");
        let thing = Thing {
            sort,
            is_running: true,
            changes_until: None,
            refusals: Vec::new(),
            is_stubborn: false,
            executions: 0,
            stop_refusals: Vec::new(),
            missing: 0,
            is_hidden: false,
            leads_away: false,
            starts_late: None,
            starts_at: None,
        };
        self.all.insert(id.clone(), thing);
        id
    }

    pub fn get(&mut self, id: &str) -> &mut Thing {
        self.all.get_mut(id).expect("a resource")
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.all[id].runs()
    }

    /// How often this was ordered.
    pub fn count(&self, order: &str) -> usize {
        self.orders.iter().filter(|known| *known == order).count()
    }
}

#[derive(Default)]
pub struct Blob {
    pub content: Option<Vec<u8>>,
    version: u32,
    pub is_down: bool,
    /// How often it was written.
    pub writes: u32,
    /// How often a write came too late.
    pub conflicts: u32,
    /// So many of the next writes are carried out and answered with a failure.
    pub loses_answers: u32,
    /// After such a write the storage is down.
    pub goes_down_then: bool,
    /// The answer to a write comes so much later than the write.
    pub slow_answers: Option<Duration>,
}

impl Blob {
    /// Another instance writes the file.
    pub fn rewrite(&mut self, change: impl FnOnce(&mut Value)) {
        let content = self.content.as_deref().expect("a state");
        let mut state = serde_json::from_slice(content).expect("JSON");
        change(&mut state);
        self.content = Some(state.to_string().into_bytes());
        self.version += 1;
    }
}

pub struct Cloud {
    pub address: String,
    things: Mutex<Things>,
    blob: Mutex<Blob>,
    texts: Mutex<Texts>,
    key: KeyPair,
}

impl Cloud {
    pub async fn start() -> Arc<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let cloud = Arc::new(Self {
            address: format!("http://{}", listener.local_addr().expect("an address")),
            things: Mutex::default(),
            blob: Mutex::default(),
            texts: Mutex::default(),
            key: KeyPair::generate(KeySize::Rsa2048).expect("a key"),
        });
        let app = Router::new()
            .route("/identity", get(identity))
            .route("/{tenant}/oauth2/v2.0/token", post(exchange))
            .route(
                "/{tenant}/v2.0/.well-known/openid-configuration",
                get(metadata),
            )
            .route("/keys", get(keys))
            .route(
                "/providers/Microsoft.ResourceGraph/resources",
                post(find_things),
            )
            .route("/subscriptions/{*id}", get(read_thing).post(order))
            .route("/state/hammer.json", get(read_blob).put(write_blob))
            .merge(texts::routes())
            .merge(seven::routes())
            .with_state(Arc::clone(&cloud));
        tokio::spawn(axum::serve(listener, app).into_future());
        cloud
    }

    pub fn things(&self) -> MutexGuard<'_, Things> {
        self.things.lock().expect("no panic")
    }

    pub fn blob(&self) -> MutexGuard<'_, Blob> {
        self.blob.lock().expect("no panic")
    }

    /// What the provider of the SMS took, and how it answers.
    pub fn texts(&self) -> MutexGuard<'_, Texts> {
        self.texts.lock().expect("no panic")
    }

    /// The state as it is in the blob.
    pub fn state(&self) -> Value {
        let blob = self.blob();
        let content = blob.content.as_deref().expect("a state");
        serde_json::from_slice(content).expect("JSON")
    }

    /// An access token of a person with both roles, or whatever `change` makes of it.
    pub fn person(&self, change: impl FnOnce(&mut Value)) -> String {
        let special = json!({"oid": PERSON, "sub": "person-here", "scp": "access", "acct": 0, "name": "Ada", "azp": "console"});
        self.token(change, special)
    }

    /// An access token of an application with both roles, or whatever `change` makes of it.
    pub fn application(&self, change: impl FnOnce(&mut Value)) -> String {
        self.token(change, json!({"oid": APPLICATION, "sub": APPLICATION}))
    }

    fn token(&self, change: impl FnOnce(&mut Value), special: Value) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after 1970")
            .as_secs();
        let mut claims = json!({"tid": TENANT, "aud": AUDIENCE, "nbf": now - 5, "exp": now + 600,
            "iss": format!("{}/{TENANT}/v2.0", self.address), "roles": ["Hammer.Ban", "Hammer.Stop"]});
        let all = claims.as_object_mut().expect("an object");
        all.extend(special.as_object().expect("an object").clone());
        change(&mut claims);
        sign(&claims, &self.key)
    }
}

pub fn sign(claims: &Value, key: &KeyPair) -> String {
    use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("k1".into());
    let der: Pkcs8V1Der = key.as_der().expect("a key");
    // jsonwebtoken reads the inner form of the key only from PEM
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        base64::prelude::BASE64_STANDARD.encode(der.as_ref())
    );
    let key = EncodingKey::from_rsa_pem(pem.as_bytes()).expect("a key");
    encode(&header, claims, &key).expect("a token")
}

/// A token as somebody without the key would make it: any header, any claims, any signature.
pub fn forged(header: &Value, claims: &Value, signature: &str) -> String {
    let part = |value: &Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
    format!("{}.{}.{signature}", part(header), part(claims))
}

/// The claims and the signature of a token.
pub fn parts(token: &str) -> (Value, &str) {
    let mut parts = token.split('.').skip(1);
    let claims = parts.next().expect("claims");
    let claims = BASE64_URL_SAFE_NO_PAD.decode(claims).expect("base64");
    let claims = serde_json::from_slice(&claims).expect("JSON");
    (claims, parts.next().expect("a signature"))
}

type Shared = Arc<Cloud>;
type App = State<Shared>;

/// The token for a service, by what Hammer says it is for.
fn token_for(cloud: &Cloud, resource: &str) -> Option<&'static str> {
    match resource {
        "https://storage.azure.com" => Some("for the storage"),
        _ if resource == cloud.address => Some("for Azure"),
        _ => None,
    }
}

/// The endpoint a container app has for its managed identity.
async fn identity(State(cloud): App, Query(query): Query<Fields>, headers: HeaderMap) -> Response {
    if headers["x-identity-header"] != "secret" || query["client_id"] != "identity" {
        return StatusCode::FORBIDDEN.into_response();
    }
    let resource = query["resource"].strip_suffix('/');
    let Some(token) = resource.and_then(|resource| token_for(&cloud, resource)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let end = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
        + 3600;
    Json(json!({"access_token": token, "expires_on": end.to_string()})).into_response()
}

/// Microsoft Entra ID, asked by a pod of a cluster.
async fn exchange(
    State(cloud): App,
    Path(tenant): Path<String>,
    Form(form): Form<Fields>,
) -> Response {
    let scope = form["scope"].strip_suffix("/.default");
    let token = scope.and_then(|resource| token_for(&cloud, resource));
    let is_complete = tenant == TENANT
        && form["grant_type"] == "client_credentials"
        && form["client_id"] == "identity"
        && form["client_assertion"] == VOUCHING
        && form["client_assertion_type"]
            == "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
    let Some(token) = token.filter(|_| is_complete) else {
        let error = json!({"error": "invalid_client", "error_description": "AADSTS7: no\r\nTrace"});
        return (StatusCode::UNAUTHORIZED, Json(error)).into_response();
    };
    Json(json!({"access_token": token, "expires_in": 3600})).into_response()
}

async fn metadata(State(cloud): App) -> Json<Value> {
    Json(json!({"jwks_uri": format!("{}/keys", cloud.address)}))
}

async fn keys(State(cloud): App) -> Json<Value> {
    let public = cloud.key.public_key();
    let encode = |bytes: &[u8]| BASE64_URL_SAFE_NO_PAD.encode(bytes);
    Json(json!({"keys": [{
        "kid": "k1", "kty": "RSA",
        "n": encode(public.modulus().big_endian_without_leading_zero()),
        "e": encode(public.exponent().big_endian_without_leading_zero()),
    }]}))
}

/// Whether the request may reach Azure now; its answer if not.
fn enter<'a>(
    cloud: &'a Cloud,
    headers: &HeaderMap,
    query: &Fields,
    is_graph: bool,
) -> Result<MutexGuard<'a, Things>, Response> {
    let mut things = cloud.things();
    if headers[header::AUTHORIZATION] != "Bearer for Azure" || !query.contains_key("api-version") {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if things.throttled > 0 && !(is_graph && things.spares_the_graph) {
        things.throttled -= 1;
        let answer = (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "0")]);
        return Err(answer.into_response());
    }
    Ok(things)
}

/// The second part of an ID.
fn subscription_of(id: &str) -> &str {
    id.split('/').nth(2).unwrap_or_default()
}

/// The answer of a subscription that takes no more requests for a long time.
fn busy(things: &mut Things, subscription: &str) -> Option<Response> {
    if things.busy.as_deref() != Some(subscription) {
        return None;
    }
    things.refused += 1;
    let answer = (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, "600")],
    );
    Some(answer.into_response())
}

/// Gives two at a time.
async fn find_things(
    State(cloud): App,
    Query(query): Query<Fields>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let things = match enter(&cloud, &headers, &query, true) {
        Ok(things) => things,
        Err(answer) => return answer,
    };
    assert!(
        body["query"]
            .as_str()
            .is_some_and(|query| query.contains("tolower(id)"))
    );
    let start: usize = body["options"]["$skipToken"]
        .as_str()
        .map_or(0, |token| token.parse().expect("a token of ours"));
    let asked = body["subscriptions"].as_array();
    let is_asked =
        |id: &str| asked.is_none_or(|asked| asked.iter().any(|one| one == subscription_of(id)));
    let rows: Vec<Value> = things
        .all
        .iter()
        .filter(|(id, thing)| is_asked(id) && thing.sort != Sort::Machine)
        .map(|(id, thing)| {
            json!({
                "id": id,
                "type": thing.sort.resource_type(),
                "kind": thing.sort.site_kind(),
                "subscription": format!("name of {}", subscription_of(id)),
            })
        })
        .collect();
    let end = rows.len().min(start + 2);
    let mut answer = json!({"data": rows[start..end]});
    if end < rows.len() {
        answer["$skipToken"] = end.to_string().into();
    }
    Json(answer).into_response()
}

/// What a job has started: on the first page what is over, on the second one what runs.
fn executions(cloud: &Cloud, job: &str, thing: &Thing, is_second_page: bool) -> Response {
    let execution = |status: &str| json!({"name": "execution", "properties": {"status": status}});
    if is_second_page {
        let running = (0..thing.executions).map(|_| execution("Running"));
        let running: Vec<Value> = running.collect();
        return Json(json!({"value": running, "nextLink": null})).into_response();
    }
    let host = if thing.leads_away {
        "https://elsewhere.example.com"
    } else {
        cloud.address.as_str()
    };
    let next = format!("{host}/subscriptions/{job}/executions?api-version=2026-07-01&page=2");
    let over = [execution("Succeeded"), execution("Stopped")];
    Json(json!({"value": over, "nextLink": next})).into_response()
}

async fn read_thing(
    State(cloud): App,
    Path(id): Path<String>,
    Query(query): Query<Fields>,
    headers: HeaderMap,
) -> Response {
    let wait = {
        let mut things = cloud.things();
        let slow = things.slow.as_ref();
        let wait = slow.and_then(|(name, wait)| id.ends_with(name.as_str()).then_some(*wait));
        things.slow_begun += usize::from(wait.is_some());
        wait
    };
    if let Some(wait) = wait {
        tokio::time::sleep(wait).await;
        cloud.things().slow_over += 1;
    }
    let mut things = match enter(&cloud, &headers, &query, false) {
        Ok(things) => things,
        Err(answer) => return answer,
    };
    let subscription = id.split('/').next().unwrap_or_default();
    if let Some(answer) = busy(&mut things, subscription) {
        return answer;
    }
    if let Some(job) = id.strip_suffix("/executions") {
        let Some(thing) = things.all.get(&format!("/subscriptions/{job}")) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return executions(&cloud, job, thing, query.contains_key("page"));
    }
    things.looks += 1;
    let Some(thing) = things.all.get_mut(&format!("/subscriptions/{id}")) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if thing.missing > 0 {
        thing.missing -= 1;
        return StatusCode::NOT_FOUND.into_response();
    }
    if thing.is_hidden {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let is_changing = thing
        .changes_until
        .is_some_and(|until| until > Instant::now());
    let runs = thing.runs();
    let state = match (thing.sort, is_changing, runs) {
        (Sort::Job, false, true) => "Ready",
        (Sort::Job, false, false) => "Suspended",
        (_, true, _) => "Progressing",
        (_, false, true) => "Running",
        (_, false, false) => "Stopped",
    };
    let properties = match thing.sort {
        Sort::App => json!({"runningStatus": state}),
        Sort::Job => json!({"runningState": state}),
        Sort::Function | Sort::Web | Sort::Workflow => json!({"state": state}),
        // the power state is still the old one while it changes
        _ if is_changing => {
            let old = if runs { "Stopped" } else { "Running" };
            json!({"powerState": {"code": old}, "provisioningState": "Updating"})
        }
        _ => json!({"powerState": {"code": state}, "provisioningState": "Succeeded"}),
    };
    Json(json!({"properties": properties})).into_response()
}

async fn order(
    State(cloud): App,
    Path(path): Path<String>,
    Query(query): Query<Fields>,
    headers: HeaderMap,
) -> Response {
    let mut things = match enter(&cloud, &headers, &query, false) {
        Ok(things) => things,
        Err(answer) => return answer,
    };
    let (id, verb) = path.rsplit_once('/').expect("a verb");
    let id = format!("/subscriptions/{id}");
    if let Some(answer) = busy(&mut things, subscription_of(&id)) {
        return answer;
    }
    let Some(thing) = things.all.get_mut(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let is_job = thing.sort == Sort::Job;
    let is_start = match verb {
        "start" if is_job => return StatusCode::NOT_FOUND.into_response(),
        "suspend" | "resume" if !is_job => return StatusCode::NOT_FOUND.into_response(),
        // a job that is asked to stop ends what it has started, and nothing else
        "stop" if is_job => {
            if let Some(status) = thing.stop_refusals.pop() {
                return StatusCode::from_u16(status)
                    .expect("a status")
                    .into_response();
            }
            thing.executions = 0;
            things.orders.push(format!("{verb} {id}"));
            return StatusCode::ACCEPTED.into_response();
        }
        "start" | "resume" => true,
        "stop" | "suspend" => false,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if let Some(status) = thing.refusals.pop() {
        return StatusCode::from_u16(status)
            .expect("a status")
            .into_response();
    }
    if !thing.is_stubborn {
        let now = Instant::now();
        match thing.starts_late.filter(|_| is_start && !thing.runs()) {
            // a second order does not make it later
            Some(late) => {
                thing.starts_at.get_or_insert(now + late);
            }
            None => {
                thing.starts_at = None;
                thing.is_running = is_start;
                thing.changes_until = Some(now + UPDATE);
            }
        }
    }
    things.orders.push(format!("{verb} {id}"));
    StatusCode::ACCEPTED.into_response()
}

fn is_reader(headers: &HeaderMap) -> bool {
    headers[header::AUTHORIZATION] == "Bearer for the storage"
        && headers.contains_key("x-ms-version")
}

async fn read_blob(State(cloud): App, headers: HeaderMap) -> Response {
    let blob = cloud.blob();
    if !is_reader(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if blob.is_down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let etag = format!("\"{}\"", blob.version);
    match &blob.content {
        None => (StatusCode::NOT_FOUND, [("x-ms-error-code", "BlobNotFound")]).into_response(),
        Some(_)
            if headers
                .get(header::IF_NONE_MATCH)
                .is_some_and(|known| *known == *etag) =>
        {
            StatusCode::NOT_MODIFIED.into_response()
        }
        Some(content) => ([(header::ETAG, etag)], content.clone()).into_response(),
    }
}

async fn write_blob(State(cloud): App, headers: HeaderMap, body: Bytes) -> Response {
    let answer = write_blob_now(&cloud, &headers, body);
    let wait = cloud.blob().slow_answers;
    if let Some(wait) = wait {
        tokio::time::sleep(wait).await;
    }
    answer
}

fn write_blob_now(cloud: &Cloud, headers: &HeaderMap, body: Bytes) -> Response {
    let mut blob = cloud.blob();
    if !is_reader(headers) || headers["x-ms-blob-type"] != "BlockBlob" {
        return StatusCode::FORBIDDEN.into_response();
    }
    if blob.is_down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let is_allowed = if blob.content.is_some() {
        let etag = format!("\"{}\"", blob.version);
        headers
            .get(header::IF_MATCH)
            .is_some_and(|known| *known == *etag)
    } else {
        headers
            .get(header::IF_NONE_MATCH)
            .is_some_and(|known| known == "*")
    };
    if !is_allowed {
        blob.conflicts += 1;
        return StatusCode::PRECONDITION_FAILED.into_response();
    }
    blob.version += 1;
    blob.writes += 1;
    blob.content = Some(body.into());
    if blob.loses_answers > 0 {
        blob.loses_answers -= 1;
        blob.is_down = blob.goes_down_then;
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    (
        StatusCode::CREATED,
        [(header::ETAG, format!("\"{}\"", blob.version))],
    )
        .into_response()
}
