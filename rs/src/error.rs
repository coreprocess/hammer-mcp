//! How a failed request is answered.

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{arm::ArmError, bans::CallError, store::StoreError};

/// In seconds.
const RETRY_AFTER: &str = "5";

/// The message is for whoever sent the request.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn unauthenticated(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }
}

impl From<CallError> for ApiError {
    fn from(error: CallError) -> Self {
        Self::invalid(error.to_string())
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        tracing::error!(alarm = "store", %error, "the state was not read or written");
        let message = match error {
            StoreError::Unclear(_) => {
                "Hammer does not know whether this was saved: its memory did not answer. Look at the list before \
                 you repeat it."
            }
            StoreError::Late => {
                "Hammer's memory was too slow, and this call was given up before anything was written. Nothing \
                 was changed."
            }
            _ => "Hammer cannot reach its memory at the moment. Nothing was changed.",
        };
        Self::new(StatusCode::SERVICE_UNAVAILABLE, message)
    }
}

impl From<ArmError> for ApiError {
    fn from(error: ArmError) -> Self {
        tracing::warn!(%error, "Azure did not answer a question");
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("Azure did not say what there is: {error}. Nothing was changed."),
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(json!({"error": {"message": self.message}}));
        let mut response = (self.status, body).into_response();
        let headers = response.headers_mut();
        match self.status {
            StatusCode::SERVICE_UNAVAILABLE => {
                headers.insert(header::RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER));
            }
            StatusCode::UNAUTHORIZED => {
                headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            _ => {}
        }
        response
    }
}
