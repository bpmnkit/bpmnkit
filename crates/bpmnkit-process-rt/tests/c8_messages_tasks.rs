#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::sync::Arc;

use axum::http::StatusCode;
use bpmnkit_process_rt::http::router;
use bpmnkit_process_rt::{Arg, Cx, Fault, Process, ScopeDef, Step, Tables, Wait};
use c8_common::*;
use serde_json::json;

nodes!(Node {
    Start,
    Msg,
    Review,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

/// Start -> message `go` (key k1) -> End.
struct Catch;

impl Process for Catch {
    type Node = Node;
    const ID: &'static str = "catch";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, _cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Msg),
            Node::Msg => Step::Wait(
                Wait::Message {
                    name: Arg::Lit("go"),
                    key: Some(Arg::Lit("k1")),
                },
                Node::End,
            ),
            _ => Step::End,
        })
    }
}

/// Start -> user task -> End.
struct Review;

impl Process for Review {
    type Node = Node;
    const ID: &'static str = "review";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, _cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Review),
            Node::Review => Step::Wait(Wait::UserTask { name: "review" }, Node::End),
            _ => Step::End,
        })
    }
}

async fn publish(app: &axum::Router, key: &str, ttl: i64, vars: serde_json::Value) {
    let (s, v) = call(
        app,
        "POST",
        "/v2/messages/publication",
        json!({"name": "go", "correlationKey": key, "timeToLive": ttl, "variables": vars}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["messageKey"].is_string());
}

#[tokio::test]
async fn buffered_message_reaches_an_instance_created_later() {
    let app = router(Arc::new(Catch), None);
    publish(&app, "k1", 60_000, json!({"m": 7})).await;
    let key = create(&app, "catch", json!({})).await;
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"]["m"], 7);
    // Consumed once: the next instance waits.
    let second = create(&app, "catch", json!({})).await;
    let _ = eventually("second waits", || async {
        (instance_state(&app, &second).await["state"] == "ACTIVE").then_some(())
    })
    .await;
}

#[tokio::test]
async fn message_without_ttl_or_with_another_key_is_not_kept() {
    let app = router(Arc::new(Catch), None);
    publish(&app, "k1", 0, json!({})).await;
    publish(&app, "other", 60_000, json!({})).await;
    let key = create(&app, "catch", json!({})).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(instance_state(&app, &key).await["state"], "ACTIVE");
}

#[tokio::test(start_paused = true)]
async fn buffered_message_expires() {
    let app = router(Arc::new(Catch), None);
    publish(&app, "k1", 1_000, json!({})).await;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let key = create(&app, "catch", json!({})).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(instance_state(&app, &key).await["state"], "ACTIVE");
}

#[tokio::test]
async fn publication_reaches_a_waiting_instance() {
    let app = router(Arc::new(Catch), None);
    let key = create(&app, "catch", json!({})).await;
    // Give the driver time to arm the wait; an early message with ttl is buffered anyway.
    publish(&app, "k1", 60_000, json!({"m": 1})).await;
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"]["m"], 1);
}

#[tokio::test]
async fn correlation_needs_a_waiter() {
    let app = router(Arc::new(Catch), None);
    let r = send(
        &app,
        "POST",
        "/v2/messages/correlation",
        json!({"name": "go", "correlationKey": "k1"}),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.content_type, "application/problem+json");

    let key = create(&app, "catch", json!({})).await;
    // Retry until the instance has armed its wait.
    let hit = eventually("correlation", || async {
        let (s, v) = call(
            &app,
            "POST",
            "/v2/messages/correlation",
            json!({"messageName": "go", "correlationKey": "k1", "variables": {"c": 1}}),
        )
        .await;
        (s == StatusCode::OK).then_some(v)
    })
    .await;
    assert_eq!(hit["processInstanceKey"], key);
    assert!(hit["messageKey"].is_string());
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"]["c"], 1);
    // Wrong key never matches.
    let key2 = create(&app, "catch", json!({})).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let (s, _) = call(
        &app,
        "POST",
        "/v2/messages/correlation",
        json!({"name": "go", "correlationKey": "zzz"}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(instance_state(&app, &key2).await["state"], "ACTIVE");
}

#[tokio::test]
async fn user_task_search_complete_assign() {
    let app = router(Arc::new(Review), None);
    let key = create(&app, "review", json!({"a": 1})).await;
    let task = eventually("a user task", || async {
        let (_, v) = call(&app, "POST", "/v2/user-tasks/search", json!({})).await;
        v["items"].as_array().and_then(|i| i.first().cloned())
    })
    .await;
    assert_eq!(task["processInstanceKey"], key);
    assert_eq!(task["elementId"], "Review");
    assert_eq!(task["state"], "CREATED");
    assert_eq!(task["bpmnProcessId"], "review");
    let tk = task["userTaskKey"].as_str().unwrap().to_owned();

    let (_, page) = call(
        &app,
        "POST",
        "/v2/user-tasks/search",
        json!({"filter": {"processInstanceKey": key}}),
    )
    .await;
    assert_eq!(page["page"]["totalItems"], 1);
    let (_, none) = call(
        &app,
        "POST",
        "/v2/user-tasks/search",
        json!({"filter": {"assignee": "bob"}}),
    )
    .await;
    assert_eq!(none["items"], json!([]));

    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/user-tasks/{tk}/assignment"),
        json!({"assignee": "bob"}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, bob) = call(
        &app,
        "POST",
        "/v2/user-tasks/search",
        json!({"filter": {"assignee": "bob"}}),
    )
    .await;
    assert_eq!(bob["items"][0]["assignee"], "bob");
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/user-tasks/{tk}/assignment"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/user-tasks/{tk}/completion"),
        json!({"variables": {"ok": true}}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"], json!({"a": 1, "ok": true}));
    let (_, completed) = call(
        &app,
        "POST",
        "/v2/user-tasks/search",
        json!({"filter": {"state": "COMPLETED"}}),
    )
    .await;
    assert_eq!(completed["items"][0]["userTaskKey"], tk);
    assert!(completed["items"][0]["completedAt"].is_string());
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/user-tasks/{tk}/completion"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = call(&app, "POST", "/v2/user-tasks/99/completion", json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn cancel_marks_tasks_canceled() {
    let app = router(Arc::new(Review), None);
    let key = create(&app, "review", json!({})).await;
    eventually("a user task", || async {
        let (_, v) = call(&app, "POST", "/v2/user-tasks/search", json!({})).await;
        (v["page"]["totalItems"] == 1).then_some(())
    })
    .await;
    call(
        &app,
        "POST",
        &format!("/v2/process-instances/{key}/cancellation"),
        json!(null),
    )
    .await;
    let (_, v) = call(
        &app,
        "POST",
        "/v2/user-tasks/search",
        json!({"filter": {"state": "CANCELED"}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 1);
}
