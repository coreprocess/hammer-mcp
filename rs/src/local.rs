//! The fence around a server without a sign-in. It listens on this machine alone, but a browser on this machine
//! reaches it, too: a page of any site could call it, and so could a name that points to `127.0.0.1`. So it answers
//! only what was sent to a name of this machine and, if a page sent it, by a page of this machine.

use axum::{
    extract::Request,
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use url::Url;

use crate::{config::is_local, error::ApiError};

fn is_from_here(host: Option<&str>, origin: Option<&str>) -> bool {
    let is_here = |address: &str| Url::parse(address).is_ok_and(|url| is_local(&url));
    let is_sent_here = host.is_some_and(|host| is_here(&format!("http://{host}")));
    is_sent_here && origin.is_none_or(is_here)
}

pub async fn only_from_here(request: Request, next: Next) -> Response {
    let headers = request.headers();
    let text = |name| {
        let value = headers.get(name);
        // what cannot be read is no name of this machine
        value.map(|value| value.to_str().unwrap_or_default())
    };
    let host = text(header::HOST).or_else(|| request.uri().host());
    if is_from_here(host, text(header::ORIGIN)) {
        return next.run(request).await;
    }
    let message = "Without a sign-in this server answers only this machine.";
    ApiError::new(StatusCode::FORBIDDEN, message).into_response()
}

#[cfg(test)]
mod tests {
    use super::is_from_here;

    #[test]
    fn only_this_machine_is_answered() {
        assert!(is_from_here(Some("127.0.0.1:8080"), None));
        assert!(is_from_here(
            Some("localhost:8080"),
            Some("http://localhost:5190")
        ));
        assert!(is_from_here(Some("[::1]:8080"), Some("http://127.0.0.1")));
        // a page of another site, a name that only points here, and what says nothing
        assert!(!is_from_here(
            Some("127.0.0.1:8080"),
            Some("https://example.com")
        ));
        assert!(!is_from_here(Some("127.0.0.1:8080"), Some("null")));
        assert!(!is_from_here(Some("example.com:8080"), None));
        assert!(!is_from_here(Some("127.0.0.1.example.com"), None));
        assert!(!is_from_here(None, None));
    }
}
