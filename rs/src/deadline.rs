//! How long a request may take, and what that means for a call that changes something.

use std::time::Duration;

use axum::{
    extract::Request,
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use tokio::time::Instant;

use crate::error::ApiError;

/// No request takes longer from the end of its head on, however slowly its body is sent and whatever it waits for:
/// a call writes one file and asks Azure a few questions. The head has its own limit, `serve::HEAD_TAKES`.
pub const REQUEST_TAKES: Duration = Duration::from_secs(60);

/// When a request is answered at the latest. A call that changes something goes on after its caller left, so that a
/// change comes with its lines in the log. But what it has not begun to write by this time it gives up: nobody
/// expects a call to take effect minutes after it was answered with a failure.
#[derive(Debug, Clone, Copy)]
pub struct Deadline(Instant);

impl Deadline {
    pub fn after(time: Duration) -> Self {
        Self(Instant::now() + time)
    }

    pub fn is_over(self) -> bool {
        self.0 <= Instant::now()
    }
}

/// Answers a request that takes too long with `503`, and lets the request know its deadline.
pub async fn keep(request: Request, next: Next) -> Response {
    within(REQUEST_TAKES, request, next).await
}

async fn within(limit: Duration, mut request: Request, next: Next) -> Response {
    let deadline = Deadline::after(limit);
    request.extensions_mut().insert(deadline);
    let answered = tokio::time::timeout_at(deadline.0, next.run(request)).await;
    answered.unwrap_or_else(|_| {
        let message = "This took too long. A change may have been made all the same: look at the lists before you \
                       repeat it.";
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, message).into_response()
    })
}

#[cfg(test)]
mod tests {
    use axum::{
        Extension, Router,
        body::{Body, to_bytes},
        middleware,
        routing::get,
    };
    use tower::ServiceExt;

    use super::*;

    const LIMIT: Duration = Duration::from_millis(100);

    async fn ask(path: &str) -> (StatusCode, String) {
        let slow = get(|| tokio::time::sleep(4 * LIMIT));
        let quick = get(|Extension(deadline): Extension<Deadline>| async move {
            format!("over: {}", deadline.is_over())
        });
        let limited = |request, next| within(LIMIT, request, next);
        let app = Router::new()
            .route("/slow", slow)
            .route("/quick", quick)
            .layer(middleware::from_fn(limited));
        let request = Request::builder().uri(path).body(Body::empty());
        let response = app.oneshot(request.expect("a request")).await;
        let response = response.expect("an answer");
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await;
        let body = String::from_utf8(body.expect("a body").to_vec());
        (status, body.expect("a text"))
    }

    #[tokio::test]
    async fn a_request_that_takes_too_long_is_answered_and_knows_its_deadline() {
        let (status, body) = ask("/quick").await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "over: false"));
        let (status, body) = ask("/slow").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("look at the lists"), "{body}");
    }

    #[tokio::test]
    async fn a_deadline_is_over_when_its_time_has_passed() {
        let deadline = Deadline::after(LIMIT);
        assert!(!deadline.is_over());
        tokio::time::sleep(LIMIT).await;
        assert!(deadline.is_over());
    }
}
