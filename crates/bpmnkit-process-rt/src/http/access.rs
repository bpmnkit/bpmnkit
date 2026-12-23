//! Refuses state-changing requests that a browser sends for a page of another origin.

use axum::extract::Request;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::util::problem;

/// Middleware: refuse with 403 before any route runs.
pub(super) async fn guard(req: Request, next: Next) -> Response {
    match check(req.method(), req.headers()) {
        Ok(()) => next.run(req).await,
        Err(reason) => problem(StatusCode::FORBIDDEN, "FORBIDDEN", reason).into_response(),
    }
}

/// `Err(reason)` when the request must be refused.
fn check(method: &Method, headers: &HeaderMap) -> Result<(), String> {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return Ok(());
    }
    let text = |v: &header::HeaderValue| v.to_str().unwrap_or("").to_owned();
    if headers
        .get("sec-fetch-site")
        .is_some_and(|v| text(v).trim().eq_ignore_ascii_case("cross-site"))
    {
        return Err("Cross-site browser requests are refused.".to_owned());
    }
    let Some(origin) = headers.get(header::ORIGIN).map(text) else {
        return Ok(());
    };
    let host = headers.get(header::HOST).map(text).unwrap_or_default();
    if same_host(&origin, &host) {
        return Ok(());
    }
    Err(format!(
        "The origin {origin:?} may not use this server ({host:?})."
    ))
}

/// Whether an `Origin` names the host and port of a `Host` header. The schemes are not
/// compared: a proxy in front of this server may end TLS.
fn same_host(origin: &str, host: &str) -> bool {
    let origin = origin.trim().trim_end_matches('/').to_ascii_lowercase();
    let host = host.trim().to_ascii_lowercase();
    // An opaque origin is `null`.
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    let default_port = match scheme {
        "http" => "80",
        "https" => "443",
        _ => return false,
    };
    !host.is_empty() && split_port(authority, default_port) == split_port(&host, default_port)
}

/// The name, without trailing dot, and the port of `host[:port]`.
fn split_port<'a>(authority: &'a str, default_port: &'a str) -> (&'a str, &'a str) {
    let (name, port) = match authority.rsplit_once(':') {
        // The colons of `[::1]` are part of the name.
        Some((name, port)) if !port.contains(']') => (name, port),
        _ => (authority, default_port),
    };
    (name.trim_end_matches('.'), port)
}

#[cfg(test)]
mod tests {
    use super::same_host;

    #[test]
    fn origins_are_compared_with_the_host() {
        for (origin, host) in [
            ("http://localhost:8080", "localhost:8080"),
            ("http://LocalHost:8080", "LOCALHOST:8080"),
            ("http://app.example", "app.example"),
            ("http://app.example", "app.example:80"),
            ("https://app.example", "app.example"),
            ("https://app.example:443", "app.example"),
            ("http://[::1]:8080", "[::1]:8080"),
            ("http://[::1]", "[::1]:80"),
        ] {
            assert!(same_host(origin, host), "{origin} {host}");
        }
        for (origin, host) in [
            ("https://evil.example", "localhost:8080"),
            ("http://localhost:3000", "localhost:8080"),
            ("http://localhost", "localhost:8080"),
            ("http://localhost:8080.evil.example", "localhost:8080"),
            ("http://evil.example/localhost:8080", "localhost:8080"),
            ("http://[::2]:8080", "[::1]:8080"),
            ("null", "null"),
            ("null", "localhost:8080"),
            ("", ""),
            ("http://", ""),
        ] {
            assert!(!same_host(origin, host), "{origin} {host}");
        }
    }
}
