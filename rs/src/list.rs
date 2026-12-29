//! The list of banned addresses, for the gateway that refuses them.
//!
//! The answer is `{"version": 1, "addresses": ["198.51.100.7", …], "networks": ["2001:db8:1:2::/64", …]}`: the single
//! IPv4 addresses and the IPv6 networks of 64 bits to refuse right now, each sorted. A ban that has ended is not in
//! it, and neither is an address the operator protects.
//!
//! The networks have a field of their own, so that `addresses` stays what a gateway of the first hour expects:
//! IPv4 addresses and nothing else.

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use time::OffsetDateTime;

use crate::{
    AppState,
    config::ListAccess,
    error::{ApiError, ApiResult},
    net::Source,
};

const FORMAT: u32 = 1;

pub async fn list(State(app): State<Arc<AppState>>, headers: HeaderMap) -> ApiResult<Response> {
    if let ListAccess::Token { callers } = &app.config.list_access {
        let caller = app.authenticator.application(&headers).await?;
        if !callers.contains(&caller) {
            tracing::info!(action = "refuse_list", by_id = caller, "audit");
            return Err(ApiError::forbidden(
                "This application may not fetch the list.",
            ));
        }
    }
    // The worker reads the file every few seconds. Without the storage the list of the last read stays good: bans
    // end by the clock, and nothing can be changed meanwhile.
    let state = match app.keeper.known() {
        Some(state) => state,
        None => app.keeper.refresh().await?,
    };
    let banned = state.effective(&app.config.guard, OffsetDateTime::now_utc());
    tracing::debug!(count = banned.len(), "the list was fetched");
    let is_address = |source: &&Source| matches!(source, Source::Address(_));
    let (addresses, networks): (Vec<&Source>, Vec<&Source>) = banned.iter().partition(is_address);
    let list = json!({"version": FORMAT, "addresses": addresses, "networks": networks});
    let mut response = Json(list).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
