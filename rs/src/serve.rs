//! The server from start to end.

use std::{sync::Arc, time::Duration};

use axum::Router;
use tokio::{net::TcpListener, task::JoinSet};

use crate::{
    AppState,
    arm::Arm,
    config::{self, Config, Console, ConsoleSignIn, Mode, Place, Resources, SignIn, Tenant},
    console::ConsoleState,
    identity::Authenticator,
    listen,
    sms::Sms,
    store::{Keeper, Store},
    tokens::Credential,
    worker::{self, Worker},
};

type Failure = Box<dyn std::error::Error + Send + Sync>;

const TIMEOUT: Duration = Duration::from_secs(30);
/// For this long after the signal to stop, requests are still answered.
const FAREWELL: Duration = Duration::from_secs(10);
/// So long a client may take to send the head of a request, and so long a connection waits for the next one.
pub const HEAD_TAKES: Duration = Duration::from_secs(30);
const STORAGE: &str = "https://storage.azure.com";

fn http() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

pub fn tenant_state(config: Tenant) -> Result<AppState, Failure> {
    let http = http()?;
    let credential = |resource: &str| match &config.identity {
        Some(identity) => Ok(Box::new(Credential::new(
            identity.clone(),
            resource,
            http.clone(),
        ))),
        None => Err("Azure needs a managed identity"),
    };
    let arm = match &config.resources {
        Resources::File(path) => Arm::file(path.clone()),
        Resources::Azure(endpoint) => Arm::Azure {
            endpoint: endpoint.clone(),
            credential: credential(endpoint)?,
            http: http.clone(),
        },
    };
    let store = match &config.place {
        Place::Blob(url) => Store::Blob {
            url: url.clone(),
            credential: credential(STORAGE)?,
            http: http.clone(),
        },
        Place::File(path) => Store::File(path.clone()),
    };
    let sms = config.alerting.as_ref();
    let takes = config.pace.sending.takes;
    let sms = sms.map(|alerting| Sms::new(&alerting.provider, http.clone(), takes));
    Ok(AppState {
        sms,
        authenticator: Authenticator::new(&config.sign_in, http),
        keeper: Keeper::new(store),
        arm,
        worker: Worker::default(),
        config,
    })
}

pub fn console_state(config: Console) -> Result<ConsoleState, Failure> {
    Ok(ConsoleState {
        config,
        http: http()?,
    })
}

/// Builds the server and starts what works in the background. The tasks never end, unless one panics.
fn build(mode: Mode) -> Result<(Router, JoinSet<()>), Failure> {
    let mut tasks = JoinSet::new();
    let app = match mode {
        Mode::Tenant(config) => {
            if config.sign_in == SignIn::Open {
                tracing::warn!("SIGN_IN=open: whoever reaches this server may do everything");
            }
            if let Some(gap) = config.guard.gap() {
                tracing::warn!("{gap}");
            }
            match &config.alerting {
                Some(alerting) => tracing::info!(
                    provider = alerting.provider.name(),
                    max_per_hour = alerting.rules.max_per_hour,
                    "alerts are on: this Hammer tells the people on its list by SMS"
                ),
                None => tracing::info!("alerts are off: this Hammer sends no SMS"),
            }
            let state = Arc::new(tenant_state(*config)?);
            tasks.spawn(worker::run(Arc::clone(&state)));
            crate::tenant(state)
        }
        Mode::Console(config) => {
            if config.sign_in == ConsoleSignIn::Open {
                tracing::warn!("SIGN_IN=open: calls are passed on without a sign-in");
            }
            crate::console(Arc::new(console_state(*config)?))
        }
    };
    Ok((app, tasks))
}

/// Runs until the process is told to stop.
pub async fn run() -> Result<(), Failure> {
    let Config { listen, mode } = Config::from_env()?;
    let name = match mode {
        Mode::Tenant(_) => "tenant",
        Mode::Console(_) => "console",
    };
    let listener = TcpListener::bind(listen).await?;
    tracing::info!(version = config::version(), mode = name, address = %listen, "listening");
    let (app, mut tasks) = build(mode)?;
    let server = listen::serve(listener, app, HEAD_TAKES, told_to_stop());
    let mut server = Box::pin(server);
    let is_over = async {
        told_to_stop().await;
        tokio::time::sleep(FAREWELL).await;
    };
    tokio::select! {
        () = &mut server => {}
        () = is_over => {}
        // the container starts again
        Some(ended) = tasks.join_next() => return Err(match ended {
            Ok(()) => "the worker ended".into(),
            Err(error) => error.into(),
        }),
    }
    tracing::info!("stopping");
    Ok(())
}

/// Resolves on Ctrl-C and on the signal a container gets before it is removed.
async fn told_to_stop() {
    let interrupted = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let terminated = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        () = interrupted => {}
        () = terminated => {}
    }
}
