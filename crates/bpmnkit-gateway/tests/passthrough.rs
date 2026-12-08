//! `/_bpmnkit/backends/{app}`: authenticated pass-through to per-process Flycast apps.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::any;
use axum::{Json, Router};
use bpmnkit_gateway::{init, router_with_token, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

/// Echoes what it received, under the `/_flycast/{app}` prefix the test template points at.
async fn fake() -> String {
    let app = Router::new().route(
        "/_flycast/{app}/{*rest}",
        any(|req: Request| async move {
            let (p, b) = req.into_parts();
            let h: &HeaderMap = &p.headers;
            let body = axum::body::to_bytes(b, 1 << 20).await.unwrap();
            (
                StatusCode::CREATED,
                [("connection", "close"), ("x-upstream", "yes")],
                Json(json!({
                    "method": p.method.as_str(),
                    "uri": p.uri.to_string(),
                    "body": String::from_utf8_lossy(&body),
                    "auth": h.get("authorization").is_some(),
                    "accept": h.get("accept").and_then(|v| v.to_str().ok()),
                    "lastEventId": h.get("last-event-id").and_then(|v| v.to_str().ok()),
                    "cookie": h.get("cookie").is_some(),
                })),
            )
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    url
}

async fn gw(base: &str, token: Option<&str>) -> Router {
    let cfg = Config {
        backends_url: Some("http://127.0.0.1:1/none".into()),
        flycast_template: format!("{base}/_flycast/{{app}}/"),
        ..Config::default()
    };
    // The pass-through exists only behind a token; `None` here means the default test token.
    router_with_token(init(&cfg).await, Some(token.unwrap_or(TOKEN).to_string()))
}

const TOKEN: &str = "t";

async fn call(
    r: &Router,
    method: &str,
    uri: &str,
    hdrs: &[(&str, &str)],
    body: &str,
) -> (StatusCode, HeaderMap, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    if !hdrs.iter().any(|(k, _)| *k == "authorization") {
        b = b.header("authorization", format!("Bearer {TOKEN}"));
    }
    for (k, v) in hdrs {
        b = b.header(*k, *v);
    }
    let resp = r
        .clone()
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let (p, body) = resp.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    (
        p.status,
        p.headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn get_with_query_reaches_upstream_path() {
    let r = gw(&fake().await, None).await;
    let (s, h, v) = call(
        &r,
        "GET",
        "/_bpmnkit/backends/order-app/_bpmnkit/meta?x=1&y=2",
        &[
            ("accept", "text/event-stream"),
            ("last-event-id", "7"),
            ("cookie", "a=b"),
        ],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["uri"], "/_flycast/order-app/_bpmnkit/meta?x=1&y=2");
    assert_eq!(v["accept"], "text/event-stream");
    assert_eq!(v["lastEventId"], "7");
    assert_eq!(v["cookie"], false);
    assert_eq!(h.get("x-upstream").unwrap(), "yes");
    assert!(h.get("connection").is_none(), "hop-by-hop header leaked");
}

#[tokio::test]
async fn post_body_is_forwarded() {
    let r = gw(&fake().await, None).await;
    let (_, _, v) = call(
        &r,
        "POST",
        "/_bpmnkit/backends/order-app/v2/process-instances",
        &[("content-type", "application/json")],
        r#"{"a":1}"#,
    )
    .await;
    assert_eq!(v["method"], "POST");
    assert_eq!(v["uri"], "/_flycast/order-app/v2/process-instances");
    assert_eq!(v["body"], r#"{"a":1}"#);
}

#[tokio::test]
async fn gateway_token_is_not_forwarded() {
    let r = gw(&fake().await, Some("s3")).await;
    let (s, _, v) = call(
        &r,
        "GET",
        "/_bpmnkit/backends/a/x",
        &[("authorization", "Bearer s3")],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["auth"], false);
}

#[tokio::test]
async fn requires_token_when_configured() {
    let r = gw(&fake().await, Some("s3")).await;
    let (s, _, _) = call(&r, "GET", "/_bpmnkit/backends/a/x", &[], "").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn bad_app_name_is_400() {
    let r = gw(&fake().await, None).await;
    for app in ["Bad_App", "-a", "a.b"] {
        let (s, _, _) = call(&r, "GET", &format!("/_bpmnkit/backends/{app}/x"), &[], "").await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{app}");
    }
    let long = format!("/_bpmnkit/backends/{}", "a".repeat(64));
    let (s, _, _) = call(&r, "GET", &long, &[], "").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn app_without_rest_forwards_to_root() {
    let r = gw(&fake().await, None).await;
    // The fake only serves `/{app}/{*rest}`, so the root is a 404 from upstream, passed through.
    let (s, _, _) = call(&r, "GET", "/_bpmnkit/backends/order-app", &[], "").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn upstream_down_is_502() {
    let r = gw("http://127.0.0.1:1", None).await;
    let (s, _, _) = call(&r, "GET", "/_bpmnkit/backends/a/x", &[], "").await;
    assert_eq!(s, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn no_pass_through_without_a_token() {
    let cfg = Config {
        flycast_template: format!("{}/_flycast/{{app}}/", fake().await),
        ..Config::default()
    };
    let r = router_with_token(init(&cfg).await, None);
    let (s, _, _) = call(&r, "GET", "/_bpmnkit/backends/a/x", &[], "").await;
    assert_ne!(
        s,
        StatusCode::CREATED,
        "an open gateway must not reach arbitrary Flycast apps"
    );
}
