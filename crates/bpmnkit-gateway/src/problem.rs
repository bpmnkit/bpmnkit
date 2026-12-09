//! RFC 7807 `ProblemDetail` responses, as the C8 REST API returns them.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

pub fn problem(status: StatusCode, title: &str, detail: impl Into<String>) -> Response {
    let body = serde_json::json!({
        "type": "about:blank",
        "title": title,
        "status": status.as_u16(),
        "detail": detail.into(),
    });
    (
        status,
        [(header::CONTENT_TYPE, "application/problem+json")],
        body.to_string(),
    )
        .into_response()
}

pub fn not_found(detail: impl Into<String>) -> Response {
    problem(StatusCode::NOT_FOUND, "NOT_FOUND", detail)
}

pub fn bad_request(detail: impl Into<String>) -> Response {
    problem(StatusCode::BAD_REQUEST, "INVALID_ARGUMENT", detail)
}

pub fn unavailable(detail: impl Into<String>) -> Response {
    problem(StatusCode::SERVICE_UNAVAILABLE, "UNAVAILABLE", detail)
}

pub fn bad_gateway(detail: impl Into<String>) -> Response {
    problem(StatusCode::BAD_GATEWAY, "BAD_GATEWAY", detail)
}

pub fn unauthorized() -> Response {
    problem(
        StatusCode::UNAUTHORIZED,
        "UNAUTHORIZED",
        "missing or invalid bearer token",
    )
}
