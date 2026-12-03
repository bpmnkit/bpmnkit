//! Gateway against stub axum backends on ephemeral ports.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use bpmnkit_gateway::{init, router, Config};
use serde_json::{json, Value};

const P1: u64 = 1 << 51;
const P2: u64 = 2 << 51;

#[derive(Clone)]
struct Stub {
    name: &'static str,
    partition: u64,
    process: &'static str,
    job: &'static str,
    msg: &'static str,
}

async fn spawn(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    url
}

async fn stub(s: Stub) -> String {
    let app = Router::new()
        .route(
            "/_bpmnkit/meta",
            get(|State(s): State<Stub>| async move {
                Json(json!({"processIds":[s.process],"jobTypes":[s.job],"messageNames":[s.msg],"partitionId":s.partition >> 51}))
            }),
        )
        .route(
            "/v2/process-instances",
            post(|State(s): State<Stub>| async move {
                Json(json!({"backend":s.name,"processInstanceKey":(s.partition + 7).to_string()}))
            }),
        )
        .route(
            "/v2/process-instances/{key}",
            get(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .route(
            "/v2/deployments",
            post(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .route(
            "/v2/jobs/activation",
            post(|State(s): State<Stub>| async move {
                Json(json!({"jobs":[{"jobKey":s.name},{"jobKey":format!("{}2", s.name)}]}))
            }),
        )
        .route(
            "/v2/messages/publication",
            post(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .route(
            "/v2/user-tasks/search",
            post(|State(s): State<Stub>| async move {
                Json(json!({"items":[{"from":s.name}],"page":{"totalItems":1}}))
            }),
        )
        .route(
            "/v2/topology",
            get(|State(s): State<Stub>| async move {
                Json(json!({"brokers":[{"nodeId":s.partition >> 51,"partitions":[{"partitionId":s.partition >> 51}]}]}))
            }),
        )
        .with_state(s);
    spawn(app).await
}

struct Rig {
    http: reqwest_lite::C,
}

// Tiny client over hyper-util would bloat the test; tower::oneshot hits the router directly.
mod reqwest_lite {
    use axum::body::Body;
    use axum::http::Request;
    use axum::Router;
    use serde_json::Value;
    use tower::ServiceExt;

    pub struct C(pub Router);
    impl C {
        pub async fn call(&self, method: &str, path: &str, body: &str) -> (u16, Value) {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let resp = self.0.clone().oneshot(req).await.unwrap();
            let status = resp.status().as_u16();
            let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap();
            (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
        }
    }
}

async fn rig(backends: Vec<String>) -> Rig {
    let cfg = Config {
        backends,
        ..Config::default()
    };
    let st = init(&cfg).await;
    Rig {
        http: reqwest_lite::C(router(st)),
    }
}

async fn two() -> Rig {
    let a = stub(Stub {
        name: "a",
        partition: P1,
        process: "order",
        job: "pay",
        msg: "paid",
    })
    .await;
    let b = stub(Stub {
        name: "b",
        partition: P2,
        process: "ship",
        job: "send",
        msg: "sent",
    })
    .await;
    rig(vec![a, b]).await
}

#[tokio::test]
async fn routes_creation_by_process_id() {
    let r = two().await;
    let (s, v) = r
        .http
        .call(
            "POST",
            "/v2/process-instances",
            r#"{"processDefinitionId":"ship"}"#,
        )
        .await;
    assert_eq!((s, v["backend"].as_str()), (200, Some("b")));
    let (s, v) = r
        .http
        .call(
            "POST",
            "/v2/process-instances",
            r#"{"bpmnProcessId":"order"}"#,
        )
        .await;
    assert_eq!((s, v["backend"].as_str()), (200, Some("a")));
    let (s, v) = r
        .http
        .call(
            "POST",
            "/v2/process-instances",
            r#"{"processDefinitionId":"nope"}"#,
        )
        .await;
    assert_eq!(s, 404);
    assert_eq!(v["title"], "NOT_FOUND");
    assert_eq!(v["status"], 404);
}

#[tokio::test]
async fn round_robins_partitions_of_one_process() {
    let a = stub(Stub {
        name: "a",
        partition: P1,
        process: "order",
        job: "pay",
        msg: "paid",
    })
    .await;
    let b = stub(Stub {
        name: "b",
        partition: P2,
        process: "order",
        job: "pay",
        msg: "paid",
    })
    .await;
    let r = rig(vec![a, b]).await;
    let mut seen = vec![];
    for _ in 0..4 {
        let (_, v) = r
            .http
            .call(
                "POST",
                "/v2/process-instances",
                r#"{"processDefinitionId":"order"}"#,
            )
            .await;
        seen.push(v["backend"].as_str().unwrap().to_string());
    }
    assert_eq!(seen.iter().filter(|s| *s == "a").count(), 2);
    assert_eq!(seen.iter().filter(|s| *s == "b").count(), 2);
}

#[tokio::test]
async fn routes_by_key_partition() {
    let r = two().await;
    let (s, v) = r
        .http
        .call("GET", &format!("/v2/process-instances/{}", P2 + 5), "")
        .await;
    assert_eq!((s, v["backend"].as_str()), (200, Some("b")));
    let (s, _) = r
        .http
        .call("GET", &format!("/v2/process-instances/{}", 9u64 << 51), "")
        .await;
    assert_eq!(s, 404);
    let (s, _) = r.http.call("GET", "/v2/process-instances/abc", "").await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn deployment_routes_by_process_id_in_body() {
    let r = two().await;
    let body = r#"--x
Content-Disposition: form-data; name="resources"; filename="s.bpmn"

<bpmn:process id="ship" isExecutable="true"></bpmn:process>
--x--"#;
    let (s, v) = r.http.call("POST", "/v2/deployments", body).await;
    assert_eq!((s, v["backend"].as_str()), (200, Some("b")));
    let (s, _) = r
        .http
        .call("POST", "/v2/deployments", "<process id=\"zzz\">")
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn activation_merges_and_caps() {
    let r = two().await;
    let (s, v) = r
        .http
        .call(
            "POST",
            "/v2/jobs/activation",
            r#"{"type":"pay","maxJobsToActivate":5}"#,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["jobs"].as_array().unwrap().len(), 2); // only backend a advertises "pay"
    let a = stub(Stub {
        name: "a",
        partition: P1,
        process: "p",
        job: "t",
        msg: "m",
    })
    .await;
    let b = stub(Stub {
        name: "b",
        partition: P2,
        process: "p",
        job: "t",
        msg: "m",
    })
    .await;
    let r = rig(vec![a, b]).await;
    let (_, v) = r
        .http
        .call(
            "POST",
            "/v2/jobs/activation",
            r#"{"type":"t","maxJobsToActivate":3}"#,
        )
        .await;
    assert_eq!(v["jobs"].as_array().unwrap().len(), 3);
    let (s, _) = r
        .http
        .call("POST", "/v2/jobs/activation", r#"{"type":"none"}"#)
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn messages_search_topology_health() {
    let r = two().await;
    let (s, v) = r
        .http
        .call(
            "POST",
            "/v2/messages/publication",
            r#"{"name":"sent","correlationKey":"k"}"#,
        )
        .await;
    assert_eq!((s, v["backend"].as_str()), (200, Some("b")));
    let (s, _) = r
        .http
        .call("POST", "/v2/messages/publication", r#"{"name":"x"}"#)
        .await;
    assert_eq!(s, 404);
    let (_, v) = r.http.call("POST", "/v2/user-tasks/search", "{}").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert_eq!(v["page"]["totalItems"], 2);
    let (_, v) = r.http.call("GET", "/v2/topology", "").await;
    assert_eq!(
        (v["clusterSize"].clone(), v["partitionsCount"].clone()),
        (json!(2), json!(2))
    );
    let (s, v) = r.http.call("GET", "/actuator/health", "").await;
    assert_eq!((s, v["status"].as_str()), (200, Some("UP")));
}

#[tokio::test]
async fn no_backend_reachable() {
    let r = rig(vec!["http://127.0.0.1:1".into()]).await;
    let (s, _) = r.http.call("GET", "/actuator/health", "").await;
    assert_eq!(s, 503);
    let (s, v): (u16, Value) = r
        .http
        .call(
            "POST",
            "/v2/process-instances",
            r#"{"processDefinitionId":"x"}"#,
        )
        .await;
    assert_eq!((s, v["title"].as_str()), (404, Some("NOT_FOUND")));
    let (s, _) = r.http.call("GET", "/nothing", "").await;
    assert_eq!(s, 404);
}
