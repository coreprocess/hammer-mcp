//! The console: the web app for people, and the way from it to the Hammers of the tenants.
//!
//! The console may do nothing by itself. It has no identity at any Hammer and none in Azure: the browser gets a
//! token of the person for each Hammer, the console passes it on with the call, and the Hammer checks it. It passes
//! on only calls of the known tools, and only to the Hammers of its configuration.

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::{
    config::{self, Console, ConsoleSignIn, Hammer},
    error::{ApiError, ApiResult},
    identity::bearer,
    mcp::{
        protocol::{UNKNOWN_TOOL, UNKNOWN_TOOL_CODE},
        tools,
    },
    web,
};

/// The revision of the protocol the console speaks. A call stands for itself; there is no handshake to keep.
const PROTOCOL: &str = "2025-11-25";
/// A call writes one file and asks Azure one question at most.
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MESSAGE: usize = 500;
/// A Hammer's longest answer is a page of a list, or everything that can be stopped in a tenant.
const MAX_ANSWER: usize = 4 * 1024 * 1024;

pub struct ConsoleState {
    pub config: Console,
    pub http: reqwest::Client,
}

pub fn routes(state: Arc<ConsoleState>) -> Router {
    let authority = match &state.config.sign_in {
        ConsoleSignIn::Entra { authority, .. } => Some(authority.as_str()),
        ConsoleSignIn::Open => None,
    };
    let pages = web::app(state.config.web_dir.as_deref());
    // what the console says changes with its configuration and with every call
    let fresh = HeaderValue::from_static("no-store");
    let answers = Router::new()
        .route("/config.json", get(settings))
        .route("/api/hammers/{name}/tools/{tool}", post(call))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            fresh,
        ))
        .with_state(Arc::clone(&state));
    web::protect(answers.fallback_service(pages), authority)
}

/// What the web app has to know before anybody signs in.
async fn settings(State(state): State<Arc<ConsoleState>>) -> Json<Value> {
    let sign_in = match &state.config.sign_in {
        ConsoleSignIn::Entra {
            authority,
            tenant_id,
            client_id,
        } => json!({"authority": authority, "tenant_id": tenant_id, "client_id": client_id}),
        ConsoleSignIn::Open => Value::Null,
    };
    let hammer = |hammer: &Hammer| json!({"name": hammer.name, "label": hammer.label, "scope": hammer.scope});
    let hammers: Vec<Value> = state.config.hammers.iter().map(hammer).collect();
    Json(json!({"version": config::version(), "sign_in": sign_in, "hammers": hammers}))
}

/// What a Hammer answers to a call, as far as the console reads it.
#[derive(Deserialize)]
struct Answer {
    result: Option<ToolResult>,
    error: Option<Failure>,
}

/// How a Hammer says that it does not carry a call out at all.
#[derive(Deserialize)]
struct Failure {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

impl Failure {
    /// A Hammer does not have every tool the console knows: an older one, or one that tells nobody by SMS.
    fn is_unknown_tool(&self) -> bool {
        self.code == UNKNOWN_TOOL_CODE && self.message == UNKNOWN_TOOL
    }
}

#[derive(Deserialize)]
struct ToolResult {
    #[serde(default, rename = "isError")]
    is_error: bool,
    #[serde(default, rename = "structuredContent")]
    structured: Option<Value>,
    #[serde(default)]
    content: Vec<Content>,
}

#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    text: String,
}

/// How a Hammer says that it refuses a request.
#[derive(Deserialize)]
struct Refused {
    error: RefusedBody,
}

#[derive(Deserialize)]
struct RefusedBody {
    #[serde(default)]
    message: String,
}

fn shortened(text: &str) -> String {
    text.chars().take(MAX_MESSAGE).collect()
}

/// The answer of a Hammer, unless it is longer than any answer of a Hammer: the console keeps it in memory.
async fn read(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let chunk = response.chunk().await;
        let chunk = chunk.map_err(|error| error.without_url().to_string())?;
        let Some(chunk) = chunk else {
            return Ok(body);
        };
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err("its answer is too long".into());
        }
        body.extend_from_slice(&chunk);
    }
}

async fn call(
    State(state): State<Arc<ConsoleState>>,
    Path((name, tool)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "There is nothing at this address.");
    let hammers = &state.config.hammers;
    let hammer = hammers
        .iter()
        .find(|hammer| hammer.name == name)
        .ok_or_else(not_found)?;
    if !tools::is_known(&tool) {
        return Err(not_found());
    }
    let arguments: Map<String, Value> = serde_json::from_slice(&body)
        .map_err(|_| ApiError::invalid("Send the arguments as a JSON object."))?;
    let token = bearer(&headers);
    if token.is_none() && state.config.sign_in != ConsoleSignIn::Open {
        return Err(ApiError::unauthenticated("Sign in first."));
    }
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": tool, "arguments": arguments},
    });
    let mut request = state
        .http
        .post(hammer.url.clone())
        .timeout(TIMEOUT)
        .header("MCP-Protocol-Version", PROTOCOL)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let unreachable = |why: String| {
        tracing::warn!(hammer = hammer.name, tool, why, "a Hammer did not answer");
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "This Hammer cannot be reached at the moment.",
        )
    };
    let response = request
        .send()
        .await
        .map_err(|error| unreachable(error.without_url().to_string()))?;
    let status = response.status();
    let body = read(response).await.map_err(unreachable)?;
    tracing::info!(
        hammer = hammer.name,
        tool,
        status = status.as_u16(),
        "a call was passed on"
    );
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        // what the Hammer says about the sign-in is for the person
        let message = serde_json::from_slice::<Refused>(&body)
            .map(|refused| shortened(&refused.error.message))
            .unwrap_or_default();
        return Err(ApiError::new(status, message));
    }
    if !status.is_success() {
        return Err(unreachable(format!("it answered {status}")));
    }
    let answer: Answer = serde_json::from_slice(&body)
        .map_err(|_| unreachable("it sent no answer to the call".into()))?;
    let Some(result) = answer.result else {
        if answer
            .error
            .is_some_and(|failure| failure.is_unknown_tool())
        {
            let message = "This Hammer does not have this tool.";
            return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, message));
        }
        return Err(unreachable("it refused the call".into()));
    };
    if result.is_error {
        let text = result
            .content
            .first()
            .map(|content| shortened(&content.text));
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        return Err(ApiError::new(status, text.unwrap_or_default()));
    }
    let structured = result
        .structured
        .ok_or_else(|| unreachable("it sent no result".into()))?;
    Ok(Json(structured).into_response())
}
