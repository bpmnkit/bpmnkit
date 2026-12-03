#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use axum::http::StatusCode;
use bpmnkit_process_rt::http::router_with;
use bpmnkit_process_rt::{Cx, Engine, Fault, Process, ScopeDef, Step, Tables, Wait};
use c8_common::*;
use serde_json::{json, Value};

nodes!(Node { Start, Review, End });

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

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
            Node::End => Step::End,
        })
    }
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rt-c8-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// One "process lifetime": a runtime that is dropped at the end, killing every task like a crash.
fn lifetime<F: Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let out = rt.block_on(f);
    drop(rt);
    out
}

async fn first_task(app: &axum::Router) -> Value {
    eventually("a user task", || async {
        let (_, v) = call(
            app,
            "POST",
            "/v2/user-tasks/search",
            json!({"filter": {"state": "CREATED"}}),
        )
        .await;
        v["items"].as_array().and_then(|i| i.first().cloned())
    })
    .await
}

#[test]
fn restart_resumes_waiting_instances_without_key_collisions() {
    let d = dir("resume");
    let (key1, task1) = lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        let key = create(&app, "review", json!({"a": 1})).await;
        let task = first_task(&app).await;
        // The snapshot is written after the first idle turn, which the task implies.
        (key, task["userTaskKey"].as_str().unwrap().to_owned())
    });
    assert!(d.join(".keys").exists());

    lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        let v = instance_state(&app, &key1).await;
        assert_eq!(v["state"], "ACTIVE");
        assert_eq!(v["variables"]["a"], 1);
        let task = first_task(&app).await;
        assert_eq!(task["processInstanceKey"], key1);
        assert_ne!(task["userTaskKey"], task1, "task keys are reallocated");

        let key2 = create(&app, "review", json!({})).await;
        assert_ne!(key2, key1);
        assert!(key2.parse::<i64>().unwrap() > key1.parse::<i64>().unwrap());

        let tk = task["userTaskKey"].as_str().unwrap();
        let (s, _) = call(
            &app,
            "POST",
            &format!("/v2/user-tasks/{tk}/completion"),
            json!({"variables": {"ok": 1}}),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        let done = wait_state(&app, &key1, "COMPLETED").await;
        assert_eq!(done["variables"], json!({"a": 1, "ok": 1}));
    });

    // A third life sees the finished instance as finished, and still no collisions.
    lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        assert_eq!(instance_state(&app, &key1).await["state"], "COMPLETED");
        let key3 = create(&app, "review", json!({})).await;
        assert!(key3.parse::<i64>().unwrap() > key1.parse::<i64>().unwrap());
    });
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn cancelled_instances_stay_cancelled_after_a_restart() {
    let d = dir("cancel");
    let key = lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        let key = create(&app, "review", json!({})).await;
        first_task(&app).await;
        let (s, _) = call(
            &app,
            "POST",
            &format!("/v2/process-instances/{key}/cancellation"),
            json!(null),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        wait_state(&app, &key, "TERMINATED").await;
        key
    });
    lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        assert_eq!(instance_state(&app, &key).await["state"], "TERMINATED");
        let (_, v) = call(
            &app,
            "POST",
            "/v2/user-tasks/search",
            json!({"filter": {"state": "CREATED"}}),
        )
        .await;
        assert_eq!(v["items"], json!([]));
    });
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn foreign_files_in_the_state_dir_are_skipped() {
    let d = dir("junk");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("notes.json"), "{}").unwrap();
    std::fs::write(d.join("123.json"), "not json").unwrap();
    lifetime(async {
        let app = router_with(Engine::start(Arc::new(Review), 1, Some(d.clone())));
        let (s, _) = call(&app, "GET", "/actuator/health", json!(null)).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(instance_state(&app, "123").await["status"], 404);
    });
    let _ = std::fs::remove_dir_all(d);
}
