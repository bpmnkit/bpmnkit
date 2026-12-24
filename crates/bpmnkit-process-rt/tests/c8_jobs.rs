#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use bpmnkit_process_rt::http::router;
use bpmnkit_process_rt::{
    Boundary, Cx, Fault, Job, JobError, Process, ScopeDef, Step, Tables, Trigger,
};
use c8_common::*;
use serde_json::{json, Value};

nodes!(Node {
    Start,
    Pay,
    Caught,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Pay,
        trigger: Trigger::Error(Some("DECLINED")),
        interrupting: true,
        target: Node::Caught,
    }],
    joins: &[],
};

/// Start -> service task `pay` (external job, 3 attempts) -> End; `DECLINED` is caught.
struct Svc;

impl Process for Svc {
    type Node = Node;
    const ID: &'static str = "svc";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Pay),
            Node::Pay => {
                let out = cx.job("pay", 3).external().await?;
                cx.merge(out);
                Step::To(Node::End)
            }
            Node::Caught => {
                cx.set("declined", json!(true));
                Step::End
            }
            Node::End => Step::End,
        })
    }
}

async fn activate(app: &axum::Router, timeout: u64, request_timeout: u64) -> Vec<Value> {
    let (s, v) = call(
        app,
        "POST",
        "/v2/jobs/activation",
        json!({"type": "pay", "timeout": timeout, "maxJobsToActivate": 5,
               "worker": "w1", "requestTimeout": request_timeout}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["jobs"].as_array().unwrap().clone()
}

async fn next_job(app: &axum::Router) -> Value {
    eventually("a job", || async {
        let mut jobs = activate(app, 60_000, 0).await;
        (!jobs.is_empty()).then(|| jobs.remove(0))
    })
    .await
}

#[tokio::test]
async fn activate_and_complete_resumes_the_instance() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({"amount": 5})).await;
    let job = next_job(&app).await;
    assert_eq!(job["type"], "pay");
    assert_eq!(job["elementId"], "Pay");
    assert_eq!(job["processInstanceKey"], key);
    assert_eq!(job["processDefinitionId"], "svc");
    assert_eq!(job["worker"], "w1");
    assert_eq!(job["retries"], 3);
    assert_eq!(job["variables"]["amount"], 5);
    assert_eq!(instance_state(&app, &key).await["state"], "ACTIVE");

    let uri = format!("/v2/jobs/{}/completion", job["jobKey"].as_str().unwrap());
    let (s, _) = call(&app, "POST", &uri, json!({"variables": {"paid": true}})).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"], json!({"amount": 5, "paid": true}));
    // The job is gone.
    let (s, _) = call(&app, "POST", &uri, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, meta) = call(&app, "GET", "/_bpmnkit/meta", json!(null)).await;
    assert_eq!(meta["jobTypes"], json!(["pay"]));
}

#[tokio::test]
async fn unknown_job_is_a_404_problem() {
    let app = router(Arc::new(Svc), None);
    for what in ["completion", "failure", "error"] {
        let r = send(
            &app,
            "POST",
            &format!("/v2/jobs/777/{what}"),
            json!({"retries": 1, "errorCode": "X"}),
        )
        .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{what}");
        assert_eq!(r.content_type, "application/problem+json");
    }
}

#[tokio::test]
async fn failure_is_retried_with_a_new_job() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let first = next_job(&app).await;
    let uri = format!("/v2/jobs/{}/failure", first["jobKey"].as_str().unwrap());
    let (s, _) = call(
        &app,
        "POST",
        &uri,
        json!({"retries": 2, "errorMessage": "card down", "retryBackOff": 0}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let second = next_job(&app).await;
    assert_ne!(second["jobKey"], first["jobKey"]);
    assert_eq!(second["retries"], 2, "one attempt used");
    let uri = format!("/v2/jobs/{}/completion", second["jobKey"].as_str().unwrap());
    call(&app, "POST", &uri, json!({})).await;
    wait_state(&app, &key, "COMPLETED").await;
}

#[tokio::test]
async fn failure_without_retries_left_is_an_incident() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    for _ in 0..3 {
        let job = next_job(&app).await;
        let uri = format!("/v2/jobs/{}/failure", job["jobKey"].as_str().unwrap());
        call(
            &app,
            "POST",
            &uri,
            json!({"retries": 0, "errorMessage": "nope", "retryBackOff": 0}),
        )
        .await;
    }
    let v = eventually("incident", || async {
        let v = instance_state(&app, &key).await;
        (v["hasIncident"] == true).then_some(v)
    })
    .await;
    assert_eq!(v["state"], "ACTIVE");
    assert!(v["errorMessage"].as_str().unwrap().contains("nope"));
}

#[tokio::test]
async fn bpmn_error_is_caught_by_the_boundary() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let job = next_job(&app).await;
    let uri = format!("/v2/jobs/{}/error", job["jobKey"].as_str().unwrap());
    let (s, _) = call(
        &app,
        "POST",
        &uri,
        json!({"errorCode": "DECLINED", "errorMessage": "no funds"}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let done = wait_state(&app, &key, "COMPLETED").await;
    assert_eq!(done["variables"]["declined"], true);
}

#[tokio::test]
async fn uncaught_bpmn_error_is_an_incident() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let job = next_job(&app).await;
    let uri = format!("/v2/jobs/{}/error", job["jobKey"].as_str().unwrap());
    call(&app, "POST", &uri, json!({"errorCode": "OTHER"})).await;
    let v = eventually("incident", || async {
        let v = instance_state(&app, &key).await;
        (v["hasIncident"] == true).then_some(v)
    })
    .await;
    assert!(v["errorMessage"].as_str().unwrap().contains("OTHER"));
}

#[tokio::test]
async fn activation_timeout_returns_the_job_under_a_new_key() {
    let app = router(Arc::new(Svc), None);
    create(&app, "svc", json!({})).await;
    let first = eventually("a job", || async {
        let mut j = activate(&app, 50, 0).await;
        (!j.is_empty()).then(|| j.remove(0))
    })
    .await;
    assert!(activate(&app, 50, 0).await.is_empty(), "still held");
    tokio::time::sleep(Duration::from_millis(80)).await;
    let again = activate(&app, 60_000, 0).await;
    assert_eq!(again.len(), 1);
    assert_ne!(again[0]["jobKey"], first["jobKey"]);
    let stale = format!("/v2/jobs/{}/completion", first["jobKey"].as_str().unwrap());
    let (s, _) = call(&app, "POST", &stale, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn long_poll_wakes_when_a_job_arrives() {
    let app = router(Arc::new(Svc), None);
    let poll = {
        let app = app.clone();
        tokio::spawn(async move {
            let t = std::time::Instant::now();
            (activate(&app, 60_000, 5_000).await, t.elapsed())
        })
    };
    tokio::time::sleep(Duration::from_millis(80)).await;
    create(&app, "svc", json!({})).await;
    let (jobs, took) = poll.await.unwrap();
    assert_eq!(jobs.len(), 1);
    assert!(
        took >= Duration::from_millis(60) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[tokio::test]
async fn empty_long_poll_returns_after_the_request_timeout() {
    let app = router(Arc::new(Svc), None);
    let t = std::time::Instant::now();
    assert!(activate(&app, 1000, 100).await.is_empty());
    assert!(t.elapsed() >= Duration::from_millis(90));
}

#[tokio::test]
async fn cancel_withdraws_the_parked_job() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let job = next_job(&app).await;
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/process-instances/{key}/cancellation"),
        json!(null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let uri = format!("/v2/jobs/{}/completion", job["jobKey"].as_str().unwrap());
    let (s, _) = call(&app, "POST", &uri, json!({})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(activate(&app, 1000, 0).await.is_empty());
}

#[tokio::test]
async fn bad_activation_requests_are_400() {
    let app = router(Arc::new(Svc), None);
    let (s, _) = call(
        &app,
        "POST",
        "/v2/jobs/activation",
        json!({"type": "pay", "timeout": 1000, "maxJobsToActivate": 0}),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn external_outside_an_engine_fails() {
    let job = Job {
        job_type: "pay",
        element_id: "Pay",
        attempt: 1,
        retries: 1,
        vars: Default::default(),
        headers: &[],
    };
    match job.external().await {
        Err(JobError::Fail { message, backoff }) => {
            assert!(message.contains("no external job queue"), "{message}");
            assert_eq!(backoff, None);
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn huge_timeouts_are_clamped_not_overflowed() {
    // i64::MAX ms used to overflow the deadline (a debug panic after the job left the queue).
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let job = eventually("a job", || async {
        let mut jobs = activate(&app, i64::MAX as u64, 0).await;
        (!jobs.is_empty()).then(|| jobs.remove(0))
    })
    .await;
    let uri = format!("/v2/jobs/{}/completion", job["jobKey"].as_str().unwrap());
    let (s, _) = call(&app, "POST", &uri, json!({})).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    wait_state(&app, &key, "COMPLETED").await;
    let (s, _) = call(
        &app,
        "POST",
        "/v2/messages/publication",
        json!({"name": "m", "correlationKey": "k", "timeToLive": i64::MAX}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn an_oversized_retry_back_off_is_bounded() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let job = next_job(&app).await;
    let uri = format!("/v2/jobs/{}/failure", job["jobKey"].as_str().unwrap());
    let (s, _) = call(
        &app,
        "POST",
        &uri,
        json!({"retries": 2, "retryBackOff": i64::MAX}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(instance_state(&app, &key).await["state"], "ACTIVE");
    // The instance still runs: a cancel reaches it.
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/process-instances/{key}/cancellation"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    wait_state(&app, &key, "TERMINATED").await;
}
