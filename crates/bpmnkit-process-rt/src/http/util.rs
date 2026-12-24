//! Shared plumbing of the route modules: ProblemDetail errors, body and key parsing, dates.

use axum::body::Bytes;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use bpmnkit_c8_types::problem::ProblemDetail;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::vars::Vars;

pub(super) const TENANT: &str = "<default>";

/// Upper bound for client-given durations (job timeout, retry back-off, long-poll wait,
/// message TTL): 30 days.
/// Larger values would overflow `Instant + Duration` and the epoch-ms deadline.
const MAX_DURATION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A client-given millisecond count, clamped to `0..=MAX_DURATION_MS`.
pub(super) fn bounded_ms(ms: i64) -> u64 {
    ms.clamp(0, MAX_DURATION_MS) as u64
}

/// Every error of the API is an RFC 9457 `ProblemDetail`.
#[derive(Debug)]
pub(super) struct ApiError(pub ProblemDetail);

pub(super) type Res<T> = Result<T, ApiError>;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = serde_json::to_vec(&self.0).unwrap_or_default();
        (
            status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            body,
        )
            .into_response()
    }
}

pub(super) fn problem(status: StatusCode, title: &str, detail: impl Into<String>) -> ApiError {
    ApiError(ProblemDetail::new(status.as_u16(), title, detail))
}

pub(super) fn bad_request(detail: impl Into<String>) -> ApiError {
    problem(StatusCode::BAD_REQUEST, "INVALID_ARGUMENT", detail)
}

pub(super) fn not_found(detail: impl Into<String>) -> ApiError {
    problem(StatusCode::NOT_FOUND, "NOT_FOUND", detail)
}

/// The request body as JSON; an empty body counts as `{}` so optional-only requests need none.
pub(super) fn body<T: DeserializeOwned>(b: &Bytes) -> Res<T> {
    let raw: &[u8] = if b.iter().all(u8::is_ascii_whitespace) {
        b"{}"
    } else {
        b
    };
    serde_json::from_slice(raw).map_err(|e| bad_request(format!("invalid request body: {e}")))
}

pub(super) fn parse_key(s: &str) -> Res<i64> {
    s.parse()
        .map_err(|_| bad_request(format!("invalid key {s:?}")))
}

pub(super) fn vars_of(v: Option<Value>) -> Res<Vars> {
    match v {
        None | Some(Value::Null) => Ok(Vars::new()),
        Some(Value::Object(m)) => Ok(m),
        Some(_) => Err(bad_request("variables must be a JSON object")),
    }
}

/// Epoch milliseconds as an ISO 8601 UTC timestamp (civil-from-days, so no date dependency).
pub(super) fn iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_785_000_123_456), "2026-07-25T17:22:03.456Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }
}
