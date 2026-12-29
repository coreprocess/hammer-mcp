use std::{io::IsTerminal, process::ExitCode};

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    start_log();
    match hammer::serve::run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "Hammer stopped");
            ExitCode::FAILURE
        }
    }
}

/// `LOG_LEVEL` takes a tracing filter, for example `debug` or `info,hammer=debug`. A terminal gets readable lines,
/// a log collector JSON.
fn start_log() {
    let filter = std::env::var("LOG_LEVEL").unwrap_or_else(|_| "info".to_owned());
    let log = tracing_subscriber::fmt().with_env_filter(EnvFilter::new(filter));
    if std::io::stdout().is_terminal() {
        log.init();
    } else {
        log.json().flatten_event(true).init();
    }
}
