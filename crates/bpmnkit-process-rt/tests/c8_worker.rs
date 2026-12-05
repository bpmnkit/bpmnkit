//! End to end over a real socket: a C8 job worker (`bpmnkit-worker`, REST) serves the external
//! jobs of a compiled process, unchanged.
#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::http::router;
use bpmnkit_process_rt::{Cx, Fault, Process, ScopeDef, Step, Tables};
use bpmnkit_worker::{
    ActivatedJob, ClientConfig, Complete, JobError, RestClient, Runtime, WorkerConfig,
};
use c8_common::*;
use serde_json::json;

nodes!(Node { Start, Charge, End });

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

struct Order;

impl Process for Order {
    type Node = Node;
    const ID: &'static str = "order";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Charge),
            Node::Charge => {
                let out = cx.job("charge", 3).external().await?;
                cx.merge(out);
                Step::To(Node::End)
            }
            Node::End => Step::End,
        })
    }
}

async fn charge(job: ActivatedJob) -> Result<Complete, JobError> {
    let amount = job.variables["amount"].as_i64().unwrap_or(0);
    Ok(Complete::new().var("charged", amount * 2))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_c8_worker_completes_a_job_over_http() {
    let app = router(Arc::new(Order), None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let served = app.clone();
    tokio::spawn(async move { axum::serve(listener, served).await });

    let config = ClientConfig {
        rest_address: format!("http://{addr}"),
        ..ClientConfig::default()
    };
    let client = Arc::new(RestClient::new(config).unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let worker = tokio::spawn(
        Runtime::new(client)
            .register(
                WorkerConfig::new("charge")
                    .worker_name("rust-worker")
                    .request_timeout(Duration::from_secs(2))
                    .poll_interval(Duration::from_millis(20)),
                charge,
            )
            .run_until(async {
                let _ = stopped.await;
            }),
    );

    let (status, v) = call(
        &app,
        "POST",
        "/v2/process-instances",
        json!({"processDefinitionId": "order", "variables": {"amount": 21},
               "awaitCompletion": true, "requestTimeout": 10_000}),
    )
    .await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["variables"], json!({"amount": 21, "charged": 42}));

    let _ = stop.send(());
    let reports = tokio::time::timeout(Duration::from_secs(5), worker)
        .await
        .expect("worker drains")
        .unwrap();
    assert!(reports.iter().all(|r| r.abandoned.is_empty()));
}
