//! Hammer bans IP addresses for a time and stops applications in Azure.
//!
//! One program runs in two ways. As the Hammer of a tenant it is an MCP server, the same for people and agents:
//! `bans` says who is banned and `stops` what was stopped, `store` keeps both in one file, `worker` carries out what
//! was ordered through `arm`, and `list` gives the banned addresses to the gateway that refuses them. If it is set up
//! to, it tells people by SMS: `alerts` says whom and about what, and `outbox` sends through `sms`. As the console
//! it serves the web app and passes the calls of the people who signed in on to the Hammers (`console`).

pub mod actions;
pub mod alerting;
pub mod alerts;
pub mod arm;
pub mod audit;
pub mod bans;
pub mod config;
pub mod console;
pub mod deadline;
pub mod error;
pub mod identity;
pub mod keys;
pub mod list;
pub mod listen;
pub mod local;
pub mod mcp;
pub mod net;
pub mod outbox;
pub mod serve;
pub mod seven;
pub mod sms;
pub mod state;
pub mod stops;
pub mod store;
pub mod tokens;
pub mod twilio;
pub mod web;
pub mod wording;
pub mod worker;

use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, StatusCode, header},
    middleware,
    routing::get,
};
use tower_http::{set_header::SetResponseHeaderLayer, trace::TraceLayer};

use crate::{
    arm::Arm,
    config::{ConsoleSignIn, SignIn, Tenant},
    console::ConsoleState,
    identity::Authenticator,
    sms::Sms,
    store::Keeper,
    worker::Worker,
};

/// The largest request names 500 addresses.
const MAX_BODY: usize = 64 * 1024;

/// The Hammer of a tenant.
pub struct AppState {
    pub config: Tenant,
    pub authenticator: Authenticator,
    pub keeper: Keeper,
    pub arm: Arm,
    pub worker: Worker,
    /// What sends the SMS, at a Hammer that tells people.
    pub sms: Option<Sms>,
}

/// What both ways of running have. `/healthz` tells whether the process answers: what is wrong with the storage or
/// with Azure is not mended by a restart, the alarms tell about it.
fn common(routes: Router, is_open: bool) -> Router {
    let routes = routes.route("/healthz", get(|| async { StatusCode::OK }));
    let routes = if is_open {
        routes.layer(middleware::from_fn(local::only_from_here))
    } else {
        routes
    };
    // no answer is anything else than what it says it is
    let as_it_says = SetResponseHeaderLayer::overriding(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    routes
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(deadline::keep))
        .layer(as_it_says)
        .layer(TraceLayer::new_for_http())
}

pub fn tenant(state: Arc<AppState>) -> Router {
    let is_open = state.config.sign_in == SignIn::Open;
    let routes = Router::new()
        .merge(mcp::routes())
        .route("/list", get(list::list))
        .fallback(web::not_found)
        .with_state(state);
    common(routes, is_open)
}

pub fn console(state: Arc<ConsoleState>) -> Router {
    let is_open = state.config.sign_in == ConsoleSignIn::Open;
    common(console::routes(state), is_open)
}
