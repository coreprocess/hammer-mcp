//! What can be stopped and started in the tenant: through the Azure Resource Manager, or in a file for development.

use std::{path::PathBuf, time::Duration};

use reqwest::{RequestBuilder, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{
    stops::{Condition, Kind, Resource, subscription_of},
    tokens::Credential,
};

pub const ENDPOINT: &str = "https://management.azure.com";
const GRAPH: &str = "/providers/Microsoft.ResourceGraph/resources";
const GRAPH_VERSION: &str = "2024-04-01";
/// The most the graph gives at once.
const PAGE: usize = 1_000;
/// More than any tenant has; it ends a token that leads in a circle.
const MAX_PAGES: usize = 20;
const MAX_ERROR: usize = 300;
/// So many pages of the executions of a job are read. A job with more counts as one that still runs something.
const MAX_EXECUTION_PAGES: usize = 20;

/// Everything of the kinds Hammer can stop. Logic apps look like function apps and are left alone.
///
/// `kind` is a word of the query language (`join kind=…`): as the name of a column that is given a value it stands
/// in brackets, or the graph refuses the whole query. The tests cannot tell what the graph understands; `tests/azure.rs`
/// asks it.
const QUERY: &str = "resources
| where type in~ ('microsoft.app/containerapps', 'microsoft.app/jobs', 'microsoft.containerservice/managedclusters')
    or (type =~ 'microsoft.web/sites' and kind !contains 'workflowapp')
| join kind=leftouter (resourcecontainers
    | where type =~ 'microsoft.resources/subscriptions'
    | project subscriptionId, subscription = name) on subscriptionId
| project id = tolower(id), type = tolower(type), ['kind'] = tolower(kind),
    subscription = iff(isempty(subscription), subscriptionId, subscription)
| order by id asc";

#[derive(Debug, thiserror::Error)]
pub enum ArmError {
    #[error("it does not exist any more")]
    Gone,
    /// Another change of the same resource is under way.
    #[error("Azure is busy with another change")]
    Conflict,
    #[error("Azure takes no more requests for now")]
    Busy { retry_after: Option<Duration> },
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Start,
    Stop,
    /// End what a job has started. A job that is stopped gets this order too; alone it is for one that only
    /// drains.
    EndExecutions,
}

impl Act {
    /// For the log.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::EndExecutions => "end_executions",
        }
    }
}

pub enum Arm {
    Azure {
        endpoint: String,
        credential: Box<Credential>,
        http: reqwest::Client,
    },
    /// For development. One order at a time changes the file, so that none is lost; one server uses it.
    File { path: PathBuf, turn: Mutex<()> },
}

/// A resource in the file for development.
#[derive(Serialize, Deserialize)]
struct Pretended {
    #[serde(flatten)]
    resource: Resource,
    is_running: bool,
}

/// The version of the API for a kind. Azure answers a version only once it is rolled out, which can be long after
/// its description is published, and it refuses one it does not know yet with `400`. So a version stands here only
/// after Azure answered it (`tests/azure.rs`), never because it is the newest one described.
const fn version(kind: Kind) -> &'static str {
    match kind {
        Kind::ContainerApp | Kind::Job => "2026-07-01",
        Kind::FunctionApp | Kind::WebApp => "2025-03-01",
        Kind::Cluster => "2026-10-01",
    }
}

/// `site_kind` is what Azure calls the kind of a site, such as `functionapp,linux`.
fn kind_of(resource_type: &str, site_kind: &str) -> Option<Kind> {
    match resource_type {
        "microsoft.app/containerapps" => Some(Kind::ContainerApp),
        "microsoft.app/jobs" => Some(Kind::Job),
        "microsoft.web/sites" if site_kind.contains("workflowapp") => None,
        "microsoft.web/sites" if site_kind.contains("functionapp") => Some(Kind::FunctionApp),
        "microsoft.web/sites" => Some(Kind::WebApp),
        "microsoft.containerservice/managedclusters" => Some(Kind::Cluster),
        _ => None,
    }
}

/// What Azure says about a resource. An accepted order says nothing, only this does.
fn condition_of(kind: Kind, resource: &Value) -> Condition {
    let properties = &resource["properties"];
    let state = match kind {
        Kind::ContainerApp => &properties["runningStatus"],
        Kind::Job => &properties["runningState"],
        Kind::FunctionApp | Kind::WebApp => &properties["state"],
        Kind::Cluster => {
            // while a cluster stops or starts, its power state is still the old one
            let is_settled = matches!(
                properties["provisioningState"].as_str(),
                Some("Succeeded" | "Failed" | "Canceled")
            );
            if !is_settled {
                return Condition::Changing;
            }
            &properties["powerState"]["code"]
        }
    };
    match state.as_str() {
        Some("Running" | "Ready") => Condition::Running,
        Some("Stopped" | "Suspended") => Condition::Stopped,
        _ => Condition::Changing,
    }
}

/// What there is in some subscriptions.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Found {
    /// What can be stopped.
    pub resources: Vec<Resource>,
    /// What is of a kind that can be stopped, but has an ID Hammer does not put into an address: a resource group
    /// may be named with letters of every script, for example.
    pub skipped: Vec<Resource>,
}

impl Found {
    /// `all` is everything of a kind that can be stopped.
    fn of(all: Vec<Resource>, subscriptions: &[String]) -> Self {
        let is_asked = |resource: &Resource| {
            let own = resource.subscription_id();
            subscriptions.is_empty() || subscriptions.iter().any(|one| one == own)
        };
        let asked = all.into_iter().filter(is_asked);
        let (resources, skipped) = asked.partition(|resource| is_resource_id(&resource.id));
        Self { resources, skipped }
    }
}

impl Arm {
    pub fn file(path: PathBuf) -> Self {
        Self::File {
            path,
            turn: Mutex::new(()),
        }
    }

    /// Everything that can be stopped in these subscriptions, or in all the identity can see when none is named.
    /// The graph lags behind, so it does not tell what runs.
    pub async fn list(&self, subscriptions: &[String]) -> Result<Found, ArmError> {
        let (endpoint, http) = match self {
            Self::Azure { endpoint, http, .. } => (endpoint, http),
            Self::File { path, .. } => {
                let pretended = read(path).await?;
                let resources = pretended.into_iter().map(|one| one.resource);
                return Ok(Found::of(resources.collect(), subscriptions));
            }
        };
        let mut found = Vec::new();
        let mut options = json!({"$top": PAGE, "resultFormat": "objectArray"});
        for _ in 0..MAX_PAGES {
            let mut body = json!({"query": QUERY, "options": options});
            if !subscriptions.is_empty() {
                body["subscriptions"] = json!(subscriptions);
            }
            let request = http.post(format!("{endpoint}{GRAPH}")).json(&body);
            let answer = self.send(request, Some(GRAPH_VERSION)).await?;
            let Some(rows) = answer["data"].as_array() else {
                return Err(ArmError::Other("Azure sent no resources".into()));
            };
            for row in rows {
                let text = |name: &str| row[name].as_str().unwrap_or_default().to_owned();
                let id = text("id");
                let kind = kind_of(&text("type"), &text("kind"));
                if let Some(kind) = kind {
                    found.push(Resource {
                        id,
                        kind,
                        subscription: text("subscription"),
                    });
                }
            }
            match answer["$skipToken"].as_str() {
                Some(token) if !token.is_empty() => options["$skipToken"] = token.into(),
                // the graph is asked for these subscriptions only, but nothing depends on that it listens
                _ => return Ok(Found::of(found, subscriptions)),
            }
        }
        Err(ArmError::Other("the list of Azure has no end".into()))
    }

    pub async fn look(&self, id: &str, kind: Kind) -> Result<Condition, ArmError> {
        match self {
            Self::Azure { endpoint, http, .. } => {
                let request = http.get(format!("{endpoint}{id}"));
                let resource = self.send(request, Some(version(kind))).await?;
                let condition = condition_of(kind, &resource);
                // a suspended job starts nothing new, but what it started runs on
                if kind == Kind::Job && condition == Condition::Stopped && self.drains(id).await? {
                    return Ok(Condition::Draining);
                }
                Ok(condition)
            }
            Self::File { path, .. } => {
                let pretended = read(path).await?;
                let found = pretended.iter().find(|one| one.resource.id == id);
                Ok(if found.ok_or(ArmError::Gone)?.is_running {
                    Condition::Running
                } else {
                    Condition::Stopped
                })
            }
        }
    }

    /// Whether something a job started still runs.
    async fn drains(&self, id: &str) -> Result<bool, ArmError> {
        let Self::Azure { endpoint, http, .. } = self else {
            unreachable!("a file has no executions");
        };
        let mut request = http.get(format!("{endpoint}{id}/executions"));
        let mut version = Some(version(Kind::Job));
        for _ in 0..MAX_EXECUTION_PAGES {
            let page = self.send(request, version).await?;
            let Some(executions) = page["value"].as_array() else {
                return Err(ArmError::Other("Azure sent no executions".into()));
            };
            let runs = |execution: &Value| {
                let status = execution["properties"]["status"].as_str();
                matches!(status, Some("Running" | "Processing" | "Degraded"))
            };
            if executions.iter().any(runs) {
                return Ok(true);
            }
            let next = page["nextLink"].as_str().unwrap_or_default();
            if next.is_empty() {
                return Ok(false);
            }
            // The token for Azure goes nowhere else, wherever the link leads. So nobody knows what the rest of
            // the list holds, and what is not known to have ended counts as running.
            if !next.starts_with(&format!("{endpoint}/")) {
                tracing::warn!(
                    resource = id,
                    "the list of what a job started leads away from Azure"
                );
                return Ok(true);
            }
            // the link names the version itself
            (request, version) = (http.get(next), None);
        }
        Ok(true)
    }

    /// Returns as soon as Azure has accepted the order.
    pub async fn act(&self, id: &str, kind: Kind, act: Act) -> Result<(), ArmError> {
        match self {
            Self::Azure { .. } => {
                // A suspended job starts nothing new; what it started before runs on until it is stopped too.
                let verbs: &[&str] = match (kind, act) {
                    (Kind::Job, Act::Stop) => &["suspend", "stop"],
                    (Kind::Job, Act::Start) => &["resume"],
                    (_, Act::Stop | Act::EndExecutions) => &["stop"],
                    (_, Act::Start) => &["start"],
                };
                for verb in verbs {
                    self.order(id, kind, verb).await?;
                }
                Ok(())
            }
            Self::File { path, turn } => {
                let _turn = turn.lock().await;
                let mut pretended = read(path).await?;
                let found = pretended.iter_mut().find(|one| one.resource.id == id);
                found.ok_or(ArmError::Gone)?.is_running = act == Act::Start;
                let text = serde_json::to_string_pretty(&pretended).map_err(unusable)?;
                tokio::fs::write(path, text).await.map_err(unusable)
            }
        }
    }

    async fn order(&self, id: &str, kind: Kind, verb: &str) -> Result<(), ArmError> {
        let Self::Azure { endpoint, http, .. } = self else {
            unreachable!("a file takes no orders");
        };
        let request = http
            .post(format!("{endpoint}{id}/{verb}"))
            .header(header::CONTENT_LENGTH, 0);
        self.send(request, Some(version(kind))).await.map(drop)
    }

    /// `version` is nothing when the address names it already.
    async fn send(
        &self,
        request: RequestBuilder,
        version: Option<&str>,
    ) -> Result<Value, ArmError> {
        let Self::Azure { credential, .. } = self else {
            unreachable!("a file needs no request");
        };
        let unreachable = |error: reqwest::Error| {
            ArmError::Other(format!("cannot reach Azure: {}", error.without_url()))
        };
        let token = credential.token().await.map_err(unusable)?;
        let version: Vec<(&str, &str)> = version.into_iter().map(|v| ("api-version", v)).collect();
        let response = request
            .query(&version)
            .bearer_auth(token)
            .send()
            .await
            .map_err(unreachable)?;
        let status = response.status();
        let seconds = response.headers().get(header::RETRY_AFTER);
        let seconds = seconds.and_then(|value| value.to_str().ok()?.parse().ok());
        match status {
            StatusCode::NOT_FOUND => return Err(ArmError::Gone),
            StatusCode::CONFLICT => return Err(ArmError::Conflict),
            StatusCode::TOO_MANY_REQUESTS => {
                return Err(ArmError::Busy {
                    retry_after: seconds.map(Duration::from_secs),
                });
            }
            _ => {}
        }
        let body = response.bytes().await.map_err(unreachable)?;
        // an accepted order has no body
        let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
        if status.is_success() {
            return Ok(answer);
        }
        let text = |name: &str| answer["error"][name].as_str().unwrap_or_default();
        let why: String = text("message").chars().take(MAX_ERROR).collect();
        let code = text("code");
        Err(ArmError::Other(format!(
            "Azure answered {status}: {code} {why}"
        )))
    }
}

/// The ID of a subscription as Azure writes it: 32 hexadecimal digits in five groups.
pub fn is_subscription_id(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    groups.len() == lengths.len()
        && groups.iter().zip(lengths).all(|(group, length)| {
            group.len() == length && group.chars().all(|c| c.is_ascii_hexdigit())
        })
}

/// The ID of a resource in a resource group, in lower case. It becomes part of an address, so it has nothing in it
/// that leads elsewhere.
pub fn is_resource_id(text: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.()".contains(c);
    let parts: Vec<&str> = text.split('/').collect();
    let is_named =
        |part: &&str| !part.is_empty() && !part.contains("..") && part.chars().all(is_plain);
    parts.len() == 9
        && parts[0].is_empty()
        && parts[1] == "subscriptions"
        && is_subscription_id(subscription_of(text))
        && parts[3] == "resourcegroups"
        && parts[5] == "providers"
        && parts[2..].iter().all(is_named)
}

fn unusable(error: impl std::fmt::Display) -> ArmError {
    ArmError::Other(error.to_string())
}

async fn read(path: &PathBuf) -> Result<Vec<Pretended>, ArmError> {
    let body = tokio::fs::read(path).await.map_err(unusable)?;
    serde_json::from_slice(&body).map_err(unusable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_azure_says_counts() {
        let app = |state: &str| json!({"properties": {"runningStatus": state}});
        let site = |state: &str| json!({"properties": {"state": state}});
        let job = |state: &str| json!({"properties": {"runningState": state}});
        let cluster = |power: &str, provisioning: &str| json!({"properties": {"powerState": {"code": power}, "provisioningState": provisioning}});
        for (kind, resource, expected) in [
            (Kind::ContainerApp, app("Running"), Condition::Running),
            (Kind::ContainerApp, app("Stopped"), Condition::Stopped),
            (Kind::ContainerApp, app("Progressing"), Condition::Changing),
            // an unknown answer is no proof of anything
            (Kind::ContainerApp, json!({}), Condition::Changing),
            (Kind::Job, job("Suspended"), Condition::Stopped),
            (Kind::Job, job("Ready"), Condition::Running),
            (Kind::FunctionApp, site("Stopped"), Condition::Stopped),
            (Kind::WebApp, site("Running"), Condition::Running),
            (
                Kind::Cluster,
                cluster("Running", "Stopping"),
                Condition::Changing,
            ),
            (
                Kind::Cluster,
                cluster("Stopped", "Succeeded"),
                Condition::Stopped,
            ),
            // a start that failed is tried again
            (
                Kind::Cluster,
                cluster("Stopped", "Failed"),
                Condition::Stopped,
            ),
        ] {
            assert_eq!(
                condition_of(kind, &resource),
                expected,
                "{kind:?} {resource}"
            );
        }
    }

    #[test]
    fn the_query_names_the_column_kind_in_brackets() {
        // the graph refuses `kind = …`: "kind" is a word of its language, to be read or to stand in brackets
        assert!(QUERY.contains("['kind'] = tolower(kind)"));
        assert!(!QUERY.contains(" kind = "));
    }

    #[test]
    fn a_site_is_a_function_app_a_web_app_or_left_alone() {
        let site = |kind: &str| kind_of("microsoft.web/sites", kind);
        assert_eq!(site("functionapp,linux"), Some(Kind::FunctionApp));
        assert_eq!(site("app,linux,container"), Some(Kind::WebApp));
        assert_eq!(site(""), Some(Kind::WebApp));
        assert_eq!(site("functionapp,workflowapp"), None);
        assert_eq!(kind_of("microsoft.app/jobs", ""), Some(Kind::Job));
        assert_eq!(kind_of("microsoft.compute/virtualmachines", ""), None);
    }

    #[test]
    fn an_id_cannot_lead_elsewhere() {
        let subscription = "00000000-0000-0000-0000-00000000000a";
        assert!(is_subscription_id(subscription));
        for wrong in [
            "",
            "0",
            "00000000-0000-0000-0000-00000000000g",
            "00000000000000000000000000000000",
        ] {
            assert!(!is_subscription_id(wrong), "{wrong}");
        }
        let id = |rest: &str| format!("/subscriptions/{subscription}/{rest}");
        assert!(is_resource_id(&id(
            "resourcegroups/rg-a_(b)/providers/microsoft.app/jobs/c.d"
        )));
        for wrong in [
            String::new(),
            "https://example.com".into(),
            id("resourcegroups/rg/providers/microsoft.app/jobs/../x"),
            id("resourcegroups/rg/providers/microsoft.app/jobs/a?b"),
            id("resourcegroups/rg/providers/microsoft.app/jobs/a#b"),
            id("resourcegroups/rg/providers/microsoft.app/jobs/A"),
            id("resourcegroups/rg/providers/microsoft.app/jobs/a/b"),
            id("resourcegroups/rg/providers/microsoft.app/jobs"),
            id("resourcegroups/rg"),
            "/subscriptions/1/resourcegroups/rg/providers/microsoft.app/jobs/a".into(),
        ] {
            assert!(!is_resource_id(&wrong), "{wrong}");
        }
    }
}
