//! The built web app: its files, and its first page for every address it knows itself.

use std::path::Path;

use axum::{
    Router,
    http::{HeaderName, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::any,
};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

use crate::error::ApiError;

/// The build puts a hash into the names of these files.
const HASHED: &str = "public, max-age=31536000, immutable";

/// Only this server's scripts run. Styles are written into the page by the component library; the sign-in library
/// talks to Microsoft Entra ID at `authority`.
fn content_policy(authority: Option<&str>) -> HeaderValue {
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         font-src 'self' data:; connect-src 'self' {}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        authority.unwrap_or_default()
    );
    // the configuration lets only addresses through
    HeaderValue::from_str(&policy)
        .unwrap_or_else(|_| HeaderValue::from_static("default-src 'none'"))
}

/// The pages of the web app. `protect` gives them their policy.
pub fn app(web_dir: Option<&Path>) -> Router {
    let Some(dir) = web_dir else {
        return Router::new().fallback(not_found);
    };
    let caching = |value: &'static str| {
        let value = HeaderValue::from_static(value);
        SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, value)
    };
    let assets = Router::new()
        .fallback_service(ServeDir::new(dir.join("assets")))
        .layer(caching(HASHED));
    let pages = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
    Router::new()
        .nest("/assets", assets)
        // programs that look for something here must not be answered with a page
        .route("/api/{*path}", any(not_found))
        .route("/.well-known/{*path}", any(not_found))
        .fallback_service(pages)
        .layer(caching("no-cache"))
}

/// What a browser has to know about every answer of the console, not only about its pages: an answer of the API
/// that a browser shows as a page is a page.
pub fn protect(routes: Router, authority: Option<&str>) -> Router {
    let fixed =
        |name: HeaderName, value: HeaderValue| SetResponseHeaderLayer::overriding(name, value);
    routes
        .layer(fixed(
            header::CONTENT_SECURITY_POLICY,
            content_policy(authority),
        ))
        .layer(fixed(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
}

pub async fn not_found(uri: Uri) -> Response {
    if uri.path() == "/" {
        return "Hammer runs; WEB_DIR names no web app.".into_response();
    }
    ApiError::new(StatusCode::NOT_FOUND, "There is nothing at this address.").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_talks_only_to_its_server_and_to_the_sign_in() {
        let policy = content_policy(Some("https://login.example.com"));
        let policy = policy.to_str().expect("a text");
        assert!(policy.contains("connect-src 'self' https://login.example.com;"));
        assert!(policy.contains("script-src 'self';"));
        let open = content_policy(None);
        assert!(
            open.to_str()
                .expect("a text")
                .contains("connect-src 'self' ;")
        );
    }
}
