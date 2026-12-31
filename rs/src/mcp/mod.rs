//! The MCP server: the one way in for people and agents.

pub mod protocol;
pub mod tools;

use std::sync::Arc;

use axum::{
    Extension, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};

use crate::{AppState, deadline::Deadline};

pub fn routes() -> Router<Arc<AppState>> {
    // there are no sessions to end and no streams to listen to
    let refuse = || async { StatusCode::METHOD_NOT_ALLOWED };
    Router::new().route("/mcp", post(answer).get(refuse).delete(refuse))
}

async fn answer(
    State(app): State<Arc<AppState>>,
    Extension(deadline): Extension<Deadline>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match app.authenticator.identify(&headers).await {
        Ok(who) => protocol::answer(&app, &who, deadline, &headers, &body).await,
        Err(error) => error.into_response(),
    }
}
