#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::sync::Arc;

use axum::http::StatusCode;
use bpmnkit_c8_types::key;
use bpmnkit_process_rt::http::{router, router_with};
use bpmnkit_process_rt::{Cx, Engine, Fault, Process, ScopeDef, Step, Tables, Wait};
use c8_common::*;
use serde_json::json;
use tower::ServiceExt;

nodes!(Node { Start, Review, End });

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

/// Start -> user task -> End.
struct Slow;

impl Process for Slow {
    type Node = Node;
    const ID: &'static str = "slow";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => {
                cx.set("seen", json!(true));
                Step::To(Node::Review)
            }
            Node::Review => Step::Wait(Wait::UserTask { name: "review" }, Node::End),
            Node::End => Step::End,
        })
    }
}

/// Start -> End, no waiting.
struct Quick;

impl Process for Quick {
    type Node = Node;
    const ID: &'static str = "quick";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => {
                let x = cx.get("x").and_then(|v| v.as_i64()).unwrap_or(0);
                cx.set("y", json!(x + 1));
                Step::To(Node::End)
            }
            _ => Step::End,
        })
    }
}

#[tokio::test]
async fn create_and_get() {
    let app = router(Arc::new(Slow), None);
    let (s, v) = call(
        &app,
        "POST",
        "/v2/process-instances",
        json!({"processDefinitionId": "slow", "variables": {"a": 1}}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["bpmnProcessId"], "slow");
    assert_eq!(v["version"], 1);
    let key = v["processInstanceKey"].as_str().unwrap();
    assert_eq!(key::partition_of(key.parse().unwrap()), 1);
    assert_eq!(
        key::partition_of(v["processDefinitionKey"].as_str().unwrap().parse().unwrap()),
        1
    );
    let got = eventually("seen variable", || async {
        let g = instance_state(&app, key).await;
        (g["variables"]["seen"] == true).then_some(g)
    })
    .await;
    assert_eq!(got["state"], "ACTIVE");
    assert_eq!(got["processDefinitionId"], "slow");
    assert_eq!(got["hasIncident"], false);
    assert_eq!(got["variables"]["a"], 1);
    assert!(got["startDate"].as_str().unwrap().ends_with('Z'));
    assert!(got["endDate"].is_null());
}

#[tokio::test]
async fn await_completion_returns_variables() {
    let app = router(Arc::new(Quick), None);
    let (s, v) = call(
        &app,
        "POST",
        "/v2/process-instances",
        json!({"bpmnProcessId": "quick", "variables": {"x": 41}, "awaitCompletion": true}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["variables"], json!({"x": 41, "y": 42}));
    let done = wait_state(&app, v["processInstanceKey"].as_str().unwrap(), "COMPLETED").await;
    assert!(done["endDate"].is_string());
}

#[tokio::test(start_paused = true)]
async fn await_completion_times_out_with_504() {
    let app = router(Arc::new(Slow), None);
    let r = send(
        &app,
        "POST",
        "/v2/process-instances",
        json!({"processDefinitionId": "slow", "awaitCompletion": true, "requestTimeout": 50}),
    )
    .await;
    assert_eq!(r.status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(r.body["status"], 504);
}

#[tokio::test]
async fn unknown_process_is_a_404_problem() {
    let app = router(Arc::new(Slow), None);
    let r = send(
        &app,
        "POST",
        "/v2/process-instances",
        json!({"processDefinitionId": "other"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.content_type, "application/problem+json");
    assert_eq!(r.body["status"], 404);
    assert!(r.body["detail"].as_str().unwrap().contains("slow"));
    let (s, _) = call(&app, "POST", "/v2/process-instances", json!({})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, "GET", "/v2/process-instances/abc", json!(null)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&app, "GET", "/v2/process-instances/12345", json!(null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn cancel_terminates_once() {
    let app = router(Arc::new(Slow), None);
    let key = create(&app, "slow", json!({})).await;
    let uri = format!("/v2/process-instances/{key}/cancellation");
    let (s, _) = call(&app, "POST", &uri, json!(null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = wait_state(&app, &key, "TERMINATED").await;
    assert!(v["endDate"].is_string());
    let (s, _) = call(&app, "POST", &uri, json!(null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &app,
        "POST",
        "/v2/process-instances/9/cancellation",
        json!(null),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unknown_routes_and_methods_are_problems() {
    let app = router(Arc::new(Slow), None);
    let r = send(&app, "GET", "/instances", json!(null)).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.content_type, "application/problem+json");
    assert_eq!(r.body["status"], 404);
    let r = send(&app, "DELETE", "/v2/process-instances", json!(null)).await;
    assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(r.content_type, "application/problem+json");
}

#[tokio::test]
async fn topology_health_status_meta() {
    let engine = Engine::start(Arc::new(Slow), 3, None);
    let app = router_with(engine);
    let (s, v) = call(&app, "GET", "/v2/topology", json!(null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["clusterSize"], 1);
    assert_eq!(v["brokers"][0]["partitions"][0]["partitionId"], 3);
    let (s, v) = call(&app, "GET", "/actuator/health", json!(null)).await;
    assert_eq!((s, v["status"].clone()), (StatusCode::OK, json!("UP")));
    let (s, _) = call(&app, "GET", "/v2/status", json!(null)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = call(&app, "GET", "/_bpmnkit/meta", json!(null)).await;
    let hash = v["definitionHash"].as_str().unwrap().to_owned();
    assert_eq!(
        v,
        json!({"processIds": ["slow"], "jobTypes": [], "messageNames": [], "partitionId": 3,
               "activeInstances": 0, "nextTimerAt": null, "definitionHash": hash})
    );
    let key = create(&app, "slow", json!({})).await;
    assert_eq!(key::partition_of(key.parse().unwrap()), 3);
}

fn multipart(name: &str, xml: &str) -> String {
    format!(
        "--b\r\nContent-Disposition: form-data; name=\"resources\"; filename=\"{name}\"\r\nContent-Type: text/xml\r\n\r\n{xml}\r\n--b--\r\n"
    )
}

async fn deploy(app: &axum::Router, body: String) -> c8_common::Reply {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let req = Request::builder()
        .method("POST")
        .uri("/v2/deployments")
        .header("content-type", "multipart/form-data; boundary=b")
        .body(Body::from(body))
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
    c8_common::Reply {
        status,
        content_type,
        body: serde_json::from_slice(&bytes).unwrap_or_default(),
    }
}

#[tokio::test]
async fn deployments_verify_the_process_id() {
    let app = router(Arc::new(Slow), None);
    let ok = deploy(
        &app,
        multipart(
            "slow.bpmn",
            r#"<bpmn:definitions><bpmn:process id="slow"/></bpmn:definitions>"#,
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.body["deployments"][0]["bpmnProcessId"], "slow");
    assert_eq!(ok.body["deployments"][0]["resourceName"], "slow.bpmn");
    assert_eq!(ok.body["deployments"][0]["version"], 1);
    let bad = deploy(
        &app,
        multipart(
            "o.bpmn",
            r#"<definitions><process id="other"/></definitions>"#,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.content_type, "application/problem+json");
    assert!(bad.body["detail"].as_str().unwrap().contains("recompile"));
}

/// The status of a `text/plain` request, which a web page may send without asking first.
async fn status_with(app: &axum::Router, method: &str, headers: &[(&str, &str)]) -> StatusCode {
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri("/v2/process-instances")
        .header("content-type", "text/plain");
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    let body = json!({"processDefinitionId": "quick"}).to_string();
    let req = req.body(axum::body::Body::from(body)).unwrap();
    app.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn a_page_of_another_origin_cannot_start_an_instance() {
    let app = router(Arc::new(Quick), None);
    let host = ("host", "localhost:8080");
    for headers in [
        &[host, ("origin", "https://evil.example")][..],
        &[host, ("origin", "http://localhost:3000")],
        &[host, ("origin", "null")],
        &[host, ("sec-fetch-site", "cross-site")],
        &[("origin", "https://evil.example")],
    ] {
        let status = status_with(&app, "POST", headers).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{headers:?}");
    }
    let (_, found) = call(&app, "POST", "/v2/process-instances/search", json!({})).await;
    assert_eq!(found["items"], json!([]));

    // Programs send no `Origin`; a page served from this address sends its own.
    for headers in [
        &[host][..],
        &[],
        &[host, ("origin", "http://LOCALHOST:8080")],
        &[
            host,
            ("origin", "http://localhost:8080"),
            ("sec-fetch-site", "same-origin"),
        ],
    ] {
        let status = status_with(&app, "POST", headers).await;
        assert_eq!(status, StatusCode::OK, "{headers:?}");
    }
    // Reading is left to the browser, which keeps the answer from the page. This path only
    // takes POST.
    let headers = [host, ("origin", "https://evil.example")];
    let status = status_with(&app, "GET", &headers).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}
