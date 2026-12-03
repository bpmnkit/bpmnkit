//! Helpers of the `c8_*` tests: JSON calls through the router and polling for eventual state.
#![allow(dead_code)]

use std::future::Future;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

pub struct Reply {
    pub status: StatusCode,
    pub content_type: String,
    pub body: Value,
}

pub async fn send(app: &axum::Router, method: &str, uri: &str, body: Value) -> Reply {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    Reply {
        status,
        content_type,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

pub async fn call(app: &axum::Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let r = send(app, method, uri, body).await;
    (r.status, r.body)
}

/// Creates an instance of `process` and returns its key.
pub async fn create(app: &axum::Router, process: &str, vars: Value) -> String {
    let (s, v) = call(
        app,
        "POST",
        "/v2/process-instances",
        json!({"processDefinitionId": process, "variables": vars}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["processInstanceKey"].as_str().unwrap().to_owned()
}

/// Polls `f` until it returns `Some`; the engine publishes state from background tasks.
pub async fn eventually<T, F, Fut>(what: &str, mut f: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    for _ in 0..400 {
        if let Some(v) = f().await {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

pub async fn instance_state(app: &axum::Router, key: &str) -> Value {
    call(
        app,
        "GET",
        &format!("/v2/process-instances/{key}"),
        json!(null),
    )
    .await
    .1
}

pub async fn wait_state(app: &axum::Router, key: &str, state: &str) -> Value {
    eventually(&format!("instance {key} {state}"), || async {
        let v = instance_state(app, key).await;
        (v["state"] == state).then_some(v)
    })
    .await
}
