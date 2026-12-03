#![cfg(feature = "http")]
#[macro_use]
mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use bpmnkit_process_rt::http::router;
use bpmnkit_process_rt::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

nodes!(Node {
    Start,
    Fork,
    Review,
    Msg,
    Join,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[JoinDef::Parallel { arity: 2 }],
};

/// A user task and a message wait in parallel.
struct Flow;

impl Process for Flow {
    type Node = Node;
    const ID: &'static str = "flow";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, _cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Fork),
            Node::Fork => Step::Fork(&[Node::Review, Node::Msg]),
            Node::Review => Step::Wait(Wait::UserTask { name: "review" }, Node::Join),
            Node::Msg => Step::Wait(
                Wait::Message {
                    name: Arg::Lit("go"),
                    key: Some(Arg::Lit("k1")),
                },
                Node::Join,
            ),
            Node::Join => Step::Join(JoinId(0), Node::End),
            Node::End => Step::End,
        })
    }
}

async fn call(app: &axum::Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn user_task_round_trip() {
    let app = router(Arc::new(Flow), None);
    let (s, v) = call(
        &app,
        "POST",
        "/instances",
        json!({"id": "a", "vars": {"x": 1}}),
    )
    .await;
    assert_eq!((s, v["status"].clone()), (StatusCode::OK, json!("waiting")));
    assert_eq!(v["id"], "a");

    let (_, tasks) = call(&app, "GET", "/tasks", json!(null)).await;
    let t = &tasks.as_array().unwrap()[0];
    assert_eq!(
        (t["instance"].clone(), t["element"].clone()),
        (json!("a"), json!("Review"))
    );

    let uri = format!("/tasks/{}/complete", t["id"]);
    let (s, _) = call(
        &app,
        "POST",
        &uri,
        json!({"instance": "a", "vars": {"ok": true}}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = call(&app, "POST", &uri, json!({"instance": "a"})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (_, n) = call(
        &app,
        "POST",
        "/messages",
        json!({"name": "go", "key": "k1", "vars": {"m": 2}}),
    )
    .await;
    assert_eq!(n["matched"], 1);
    let (s, v) = call(&app, "GET", "/instances/a", json!(null)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "completed");
    assert_eq!(v["vars"], json!({"x": 1, "ok": true, "m": 2}));
}

#[tokio::test]
async fn messages_correlate_across_instances_by_key() {
    let app = router(Arc::new(Flow), None);
    call(&app, "POST", "/instances", json!({"id": "a"})).await;
    call(&app, "POST", "/instances", json!({"id": "b"})).await;
    let (_, n) = call(
        &app,
        "POST",
        "/messages",
        json!({"name": "go", "key": "other"}),
    )
    .await;
    assert_eq!(n["matched"], 0);
    let (_, n) = call(
        &app,
        "POST",
        "/messages",
        json!({"name": "go", "key": "k1"}),
    )
    .await;
    assert_eq!(n["matched"], 2);
}

#[tokio::test]
async fn unknown_instance_is_404() {
    let app = router(Arc::new(Flow), None);
    let (s, _) = call(&app, "GET", "/instances/nope", json!(null)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &app,
        "POST",
        "/tasks/1/complete",
        json!({"instance": "nope"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn duplicate_id_conflicts_and_state_is_persisted() {
    let d = std::env::temp_dir().join(format!("rt-http-{}", std::process::id()));
    let app = router(Arc::new(Flow), Some(d.clone()));
    call(&app, "POST", "/instances", json!({"id": "a"})).await;
    let (s, _) = call(&app, "POST", "/instances", json!({"id": "a"})).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(JsonFileStore::new(&d).load("a").unwrap().is_some());
    let _ = std::fs::remove_dir_all(d);
}

nodes!(TNode { Start, Done, End });
static TTABLES: Tables<TNode> = Tables {
    element_id: TNode::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

struct Timed;

impl Process for Timed {
    type Node = TNode;
    const ID: &'static str = "timed";
    fn start(&self) -> &'static [TNode] {
        &[TNode::Start]
    }
    fn tables(&self) -> &'static Tables<TNode> {
        &TTABLES
    }
    async fn step(&self, node: TNode, _cx: &mut Cx<'_>) -> Result<Step<TNode>, Fault> {
        Ok(match node {
            TNode::Start => Step::Wait(Wait::Timer(Timer::Duration(Arg::Lit("PT5S"))), TNode::Done),
            TNode::Done => Step::To(TNode::End),
            TNode::End => Step::End,
        })
    }
}

#[tokio::test(start_paused = true)]
async fn timers_fire_without_requests() {
    let app = router(Arc::new(Timed), None);
    let (_, v) = call(&app, "POST", "/instances", json!({"id": "t"})).await;
    assert_eq!(v["status"], "waiting");
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    let (_, v) = call(&app, "GET", "/instances/t", json!(null)).await;
    assert_eq!(v["status"], "completed");
}
