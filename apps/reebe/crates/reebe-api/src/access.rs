//! Which browsers may use the REST API. The rules of `@bpmnkit/proxy`
//! (`apps/proxy/src/access.ts`): requests from programs, which send no `Origin`,
//! are not restricted here; authentication is a separate layer.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, Any, CorsLayer};

use crate::error::ProblemDetail;

/// bpmnkit.com, hosted Studio, and the desktop app's webview.
const FIRST_PARTY_ORIGINS: [&str; 5] = [
    "https://bpmnkit.com",
    "https://bpmnkit-studio.pages.dev",
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

const LOOPBACK_HOSTNAMES: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

#[derive(Clone, Debug)]
pub struct AccessPolicy {
    any_origin: bool,
    origins: Vec<String>,
    /// `None` answers requests for any `Host`.
    hosts: Option<Vec<String>>,
}

impl AccessPolicy {
    /// The policy of a server that listens on `listen_host`. `origins` are allowed besides
    /// first-party and loopback ones, and `*` allows all. On a loopback address only
    /// loopback names and `hosts` are answered, so that another name pointed at this
    /// machine does not reach it; elsewhere the names are unknown, so `hosts` is only
    /// enforced when it is set.
    pub fn new(listen_host: &str, origins: &[String], hosts: &[String]) -> Self {
        let names = LOOPBACK_HOSTNAMES
            .iter()
            .map(|h| h.to_string())
            .chain(hosts.iter().map(|h| hostname(h)))
            .collect();
        Self {
            any_origin: origins.iter().any(|o| o.trim() == "*"),
            origins: FIRST_PARTY_ORIGINS
                .iter()
                .map(|o| o.to_string())
                .chain(origins.iter().map(|o| normalise_origin(o)))
                .collect(),
            hosts: (is_loopback_host(listen_host) || !hosts.is_empty()).then_some(names),
        }
    }

    fn origin_allowed(&self, origin: &str) -> bool {
        if self.any_origin {
            return true;
        }
        let origin = normalise_origin(origin);
        if origin == "null" {
            return false;
        }
        self.origins.contains(&origin)
            || ["http://", "https://"].iter().any(|scheme| {
                origin
                    .strip_prefix(scheme)
                    .is_some_and(|rest| !rest.contains('/') && is_loopback_host(rest))
            })
    }

    /// `Err(reason)` when the request must be refused.
    fn check(&self, method: &Method, headers: &HeaderMap) -> Result<(), String> {
        if let Some(hosts) = &self.hosts {
            let host = text(headers, header::HOST.as_str()).unwrap_or("");
            if !hosts.contains(&hostname(host)) {
                return Err(format!(
                    "This server does not answer requests for the host \"{host}\". Allow it with REEBE_ALLOWED_HOSTS."
                ));
            }
        }
        if let Some(origin) = headers.get(header::ORIGIN) {
            let origin = origin.to_str().unwrap_or("null");
            if self.origin_allowed(origin) {
                return Ok(());
            }
            return Err(format!(
                "The origin \"{origin}\" may not use this server. Allow it with REEBE_ALLOWED_ORIGINS."
            ));
        }
        match text(headers, "sec-fetch-site") {
            Some("cross-site" | "same-site") if !self.any_origin => {
                // Following a link, to the API reference for example, shows the page to the
                // user and not to the site the link is on.
                if method == Method::GET && text(headers, "sec-fetch-mode") == Some("navigate") {
                    return Ok(());
                }
                Err("Cross-site browser requests without an Origin are refused.".into())
            }
            _ => Ok(()),
        }
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn normalise_origin(origin: &str) -> String {
    origin.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// The host name of a `Host` header value, without port or trailing dot.
fn hostname(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let end = if host.starts_with('[') {
        host.find(']').map_or(host.len(), |i| i + 1)
    } else {
        host.find(':').unwrap_or(host.len())
    };
    host[..end].trim_end_matches('.').to_string()
}

/// True for `localhost`, `127.0.0.1` and `::1`, with or without a port or brackets.
pub fn is_loopback_host(host: &str) -> bool {
    host.trim() == "::1" || LOOPBACK_HOSTNAMES.contains(&hostname(host).as_str())
}

/// Middleware: refuse with 403 before the CORS layer or any route runs.
pub(crate) async fn guard(
    State(policy): State<Arc<AccessPolicy>>,
    request: Request,
    next: Next,
) -> Response {
    match policy.check(request.method(), request.headers()) {
        Ok(()) => next.run(request).await,
        Err(reason) => {
            tracing::warn!(method = %request.method(), path = request.uri().path(), reason, "Request refused");
            forbidden(reason)
        }
    }
}

/// CORS answers for the origins that [`guard`] lets through.
pub(crate) fn cors(policy: Arc<AccessPolicy>) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            origin.to_str().is_ok_and(|o| policy.origin_allowed(o))
        }))
        .allow_methods(AllowMethods::mirror_request())
        .allow_headers(AllowHeaders::mirror_request())
        .expose_headers(Any)
}

fn forbidden(detail: String) -> Response {
    let problem = ProblemDetail {
        problem_type: "about:blank".to_string(),
        title: "FORBIDDEN".to_string(),
        status: 403,
        detail,
        instance: String::new(),
    };
    (StatusCode::FORBIDDEN, Json(problem)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(policy: &AccessPolicy, method: Method, pairs: &[(&'static str, &str)]) -> bool {
        let headers = pairs
            .iter()
            .map(|(k, v)| (k.parse().unwrap(), v.parse().unwrap()))
            .collect();
        policy.check(&method, &headers).is_ok()
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn default_policy_serves_programs_and_known_origins() {
        let p = AccessPolicy::new("127.0.0.1", &[], &[]);
        for host in [
            "localhost:8080",
            "127.0.0.1:8080",
            "[::1]:8080",
            "LOCALHOST.",
        ] {
            assert!(check(&p, Method::POST, &[("host", host)]), "{host}");
        }
        for origin in FIRST_PARTY_ORIGINS
            .into_iter()
            .chain(["http://localhost:5173", "https://127.0.0.1"])
        {
            let headers = [("host", "localhost:8080"), ("origin", origin)];
            assert!(check(&p, Method::POST, &headers), "{origin}");
        }
    }

    #[test]
    fn default_policy_refuses_other_origins_and_hosts() {
        let p = AccessPolicy::new("127.0.0.1", &[], &[]);
        for origin in [
            "https://other.example",
            "null",
            "http://localhost.other.example",
            "https://bpmnkit.com.other.example",
        ] {
            let headers = [("host", "localhost:8080"), ("origin", origin)];
            assert!(!check(&p, Method::POST, &headers), "{origin}");
        }
        assert!(!check(&p, Method::GET, &[("host", "other.example:8080")]));
        assert!(!check(&p, Method::GET, &[]));
        let cross_site = [("host", "localhost"), ("sec-fetch-site", "cross-site")];
        assert!(!check(&p, Method::GET, &cross_site));
        let link = [cross_site[0], cross_site[1], ("sec-fetch-mode", "navigate")];
        assert!(check(&p, Method::GET, &link));
        assert!(!check(&p, Method::POST, &link));
    }

    #[test]
    fn settings_open_the_policy() {
        let p = AccessPolicy::new(
            "127.0.0.1",
            &list(&["https://App.example/"]),
            &list(&["dev.lan"]),
        );
        let headers = [("host", "dev.lan:8080"), ("origin", "https://app.example")];
        assert!(check(&p, Method::POST, &headers));

        // Listening on every address: any name, still only known origins.
        let p = AccessPolicy::new("0.0.0.0", &[], &[]);
        assert!(check(&p, Method::POST, &[("host", "reebe:8080")]));
        let headers = [("host", "reebe:8080"), ("origin", "https://other.example")];
        assert!(!check(&p, Method::POST, &headers));
        let p = AccessPolicy::new("0.0.0.0", &[], &list(&["reebe"]));
        assert!(!check(&p, Method::POST, &[("host", "other:8080")]));

        let p = AccessPolicy::new("127.0.0.1", &list(&["*"]), &[]);
        let headers = [("host", "localhost"), ("origin", "https://other.example")];
        assert!(check(&p, Method::POST, &headers));
    }
}
