#![cfg(feature = "http")]
#[macro_use]
mod common;
mod c8_common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use bpmnkit_process_rt::http::{router, router_with};
use bpmnkit_process_rt::*;
use c8_common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

nodes!(Node {
    Start,
    Review,
    Pay,
    After,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" id="Defs">
  <bpmn:process id="review" name="Review process" isExecutable="true">
    <bpmn:startEvent id="Start" />
    <bpmn:userTask id="Review" name="Please review" />
    <bpmn:endEvent id="End" />
  </bpmn:process>
  <bpmndi:BPMNDiagram id="D"><bpmndi:BPMNShape id="Review_di" bpmnElement="Review" /></bpmndi:BPMNDiagram>
</bpmn:definitions>
"#;

macro_rules! process {
    ($name:ident, $id:literal, $xml:expr, |$node:ident, $cx:ident| $body:expr) => {
        struct $name;
        impl Process for $name {
            type Node = Node;
            const ID: &'static str = $id;
            fn start(&self) -> &'static [Node] {
                &[Node::Start]
            }
            fn tables(&self) -> &'static Tables<Node> {
                &TABLES
            }
            fn bpmn_xml(&self) -> Option<&'static str> {
                $xml
            }
            async fn step(&self, $node: Node, $cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
                Ok($body)
            }
        }
    };
}

// Start -> user task -> End, with an embedded document.
process!(Review, "review", Some(XML), |node, cx| match node {
    Node::Start => {
        cx.set("who", json!("ann"));
        Step::To(Node::Review)
    }
    Node::Review => Step::Wait(Wait::UserTask { name: "review" }, Node::End),
    _ => Step::End,
});

// Start -> timer in 2099 -> End.
process!(Timed, "timed", None, |node, _cx| match node {
    Node::Start => Step::Wait(
        Wait::Timer(Timer::Date(Arg::Lit("2099-01-01T00:00:00Z"))),
        Node::End
    ),
    _ => Step::End,
});

// Start -> End.
process!(Quick, "quick", None, |node, cx| match node {
    Node::Start => {
        let n = cx.get("n").and_then(Value::as_i64).unwrap_or(0);
        cx.set("n", json!(n));
        Step::To(Node::End)
    }
    _ => Step::End,
});

// Start -> external job `pay` (one attempt) -> End.
process!(Svc, "svc", None, |node, cx| match node {
    Node::Start => Step::To(Node::Pay),
    Node::Pay => {
        let out = cx.job("pay", 1).external().await?;
        cx.merge(out);
        Step::To(Node::End)
    }
    _ => Step::End,
});

async fn search(app: &axum::Router, what: &str, body: Value) -> Value {
    let (s, v) = call(app, "POST", &format!("/v2/{what}/search"), body).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

async fn raw_get(app: &axum::Router, uri: &str) -> (StatusCode, String, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let ct = res.headers()["content-type"].to_str().unwrap().to_owned();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, ct, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn meta(app: &axum::Router) -> Value {
    call(app, "GET", "/_bpmnkit/meta", json!(null)).await.1
}

async fn complete_instances(app: &axum::Router, n: usize) -> Vec<String> {
    let mut keys = Vec::new();
    for i in 0..n {
        let (s, v) = call(
            app,
            "POST",
            "/v2/process-instances",
            json!({"processDefinitionId": "quick", "variables": {"n": i}, "awaitCompletion": true}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        keys.push(v["processInstanceKey"].as_str().unwrap().to_owned());
    }
    keys
}

#[tokio::test]
async fn meta_reports_active_instances_timer_and_hash() {
    let app = router(Arc::new(Timed), None);
    let m = meta(&app).await;
    assert_eq!(m["activeInstances"], 0);
    assert!(m["nextTimerAt"].is_null());
    assert!(!m["definitionHash"].as_str().unwrap().is_empty());
    assert_eq!(m["processIds"], json!(["timed"]));
    create(&app, "timed", json!({})).await;
    create(&app, "timed", json!({})).await;
    let m = eventually("timer", || async {
        let m = meta(&app).await;
        (!m["nextTimerAt"].is_null()).then_some(m)
    })
    .await;
    assert_eq!(m["activeInstances"], 2);
    // The scheduler's monotonic deadline converts back to wall time within clock-read noise.
    let at = m["nextTimerAt"].as_i64().unwrap();
    assert!((at - 4_070_908_800_000_i64).abs() <= 5, "{at}");
}

#[tokio::test]
async fn terminal_instances_are_evicted_oldest_first() {
    let dir = std::env::temp_dir().join(format!("rt-operate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = router_with(Engine::start_with(Arc::new(Quick), 1, Some(dir.clone()), 2));
    let keys = complete_instances(&app, 4).await;
    let v = eventually("eviction", || async {
        let v = search(&app, "process-instances", json!({})).await;
        (v["page"]["totalItems"] == 2).then_some(v)
    })
    .await;
    let kept: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["processInstanceKey"].as_str().unwrap())
        .collect();
    assert_eq!(kept, [keys[2].as_str(), keys[3].as_str()]);
    let (s, _) = call(
        &app,
        "GET",
        &format!("/v2/process-instances/{}", keys[0]),
        json!(null),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(!dir.join(format!("{}.json", keys[0])).exists());
    assert!(dir.join(format!("{}.json", keys[3])).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn instance_search_filters_pages_and_sorts() {
    let app = router(Arc::new(Quick), None);
    let keys = complete_instances(&app, 5).await;
    let v = search(
        &app,
        "process-instances",
        json!({"filter": {"state": "COMPLETED", "processDefinitionId": "quick"}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 5);
    assert_eq!(v["items"][0]["processInstanceKey"], keys[0]);
    assert_eq!(v["items"][0]["processDefinitionName"], "quick");
    assert_eq!(v["items"][0]["hasIncident"], false);

    let v = search(
        &app,
        "process-instances",
        json!({"sort": [{"field": "processInstanceKey", "order": "DESC"}],
               "page": {"from": 1, "limit": 2}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 5);
    let got: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["processInstanceKey"].as_str().unwrap())
        .collect();
    assert_eq!(got, [keys[3].as_str(), keys[2].as_str()]);
    let cursor = v["page"]["endCursor"].as_str().unwrap();
    let v = search(
        &app,
        "process-instances",
        json!({"sort": [{"field": "processInstanceKey", "order": "DESC"}],
               "page": {"limit": 2, "after": cursor}}),
    )
    .await;
    assert_eq!(v["items"][0]["processInstanceKey"], keys[1]);
    assert_eq!(v["items"].as_array().unwrap().len(), 2);

    let v = search(
        &app,
        "process-instances",
        json!({"filter": {"state": "ACTIVE"}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 0);
    let r = send(
        &app,
        "POST",
        "/v2/process-instances/search",
        json!({"filter": {"state": {"$bogus": 1}}}),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.content_type, "application/problem+json");
}

#[tokio::test]
async fn variable_search_returns_root_variables() {
    let app = router(Arc::new(Quick), None);
    let keys = complete_instances(&app, 2).await;
    let v = search(
        &app,
        "variables",
        json!({"filter": {"name": "n", "value": "1"}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 1);
    let item = &v["items"][0];
    assert_eq!(item["processInstanceKey"], keys[1]);
    assert_eq!(item["scopeKey"], keys[1]);
    assert_eq!(item["isTruncated"], false);
    let again = search(
        &app,
        "variables",
        json!({"filter": {"name": "n", "value": "1"}}),
    )
    .await;
    assert_eq!(again["items"][0]["variableKey"], item["variableKey"]);
}

#[tokio::test]
async fn element_instances_follow_a_user_task() {
    let app = router(Arc::new(Review), None);
    let key = create(&app, "review", json!({})).await;
    let by_id = |v: &Value, id: &str| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["elementId"] == id)
            .cloned()
    };
    let v = eventually("active review", || async {
        let v = search(
            &app,
            "element-instances",
            json!({"filter": {"processInstanceKey": key}}),
        )
        .await;
        by_id(&v, "Review")
            .filter(|r| r["state"] == "ACTIVE")
            .map(|_| v)
    })
    .await;
    let review = by_id(&v, "Review").unwrap();
    assert_eq!(review["elementType"], "USER_TASK");
    assert_eq!(review["type"], "USER_TASK");
    assert_eq!(review["elementName"], "Please review");
    assert!(review["endDate"].is_null() || review.get("endDate").is_none());
    assert_eq!(by_id(&v, "Start").unwrap()["state"], "COMPLETED");
    assert_eq!(by_id(&v, "Start").unwrap()["elementType"], "START_EVENT");
    let process = by_id(&v, "review").unwrap();
    assert_eq!(process["elementType"], "PROCESS");
    assert_eq!(process["elementInstanceKey"], key);
    assert_eq!(process["state"], "ACTIVE");

    let tasks = search(&app, "user-tasks", json!({})).await;
    let tk = tasks["items"][0]["userTaskKey"].as_str().unwrap();
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/user-tasks/{tk}/completion"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = eventually("completed", || async {
        let v = search(
            &app,
            "element-instances",
            json!({"filter": {"processInstanceKey": key}}),
        )
        .await;
        let all = v["items"].as_array().unwrap();
        all.iter().all(|i| i["state"] == "COMPLETED").then_some(v)
    })
    .await;
    assert!(by_id(&v, "Review").unwrap()["endDate"].is_string());
    assert!(by_id(&v, "End").is_some());
    let v = search(
        &app,
        "element-instances",
        json!({"filter": {"elementId": "Review", "state": "COMPLETED"}}),
    )
    .await;
    assert_eq!(v["page"]["totalItems"], 1);
}

#[tokio::test]
async fn cancelled_instance_terminates_its_elements() {
    let app = router(Arc::new(Review), None);
    let key = create(&app, "review", json!({})).await;
    eventually("review active", || async {
        let v = search(
            &app,
            "element-instances",
            json!({"filter": {"elementId": "Review"}}),
        )
        .await;
        (v["page"]["totalItems"] == 1).then_some(())
    })
    .await;
    let (s, _) = call(
        &app,
        "POST",
        &format!("/v2/process-instances/{key}/cancellation"),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let v = search(
        &app,
        "element-instances",
        json!({"filter": {"processInstanceKey": key}}),
    )
    .await;
    for i in v["items"].as_array().unwrap() {
        let open_before = i["elementId"] == "Review" || i["elementId"] == "review";
        assert_eq!(i["state"] == "TERMINATED", open_before, "{i}");
    }
}

#[tokio::test]
async fn jobs_and_incidents_are_searchable() {
    let app = router(Arc::new(Svc), None);
    let key = create(&app, "svc", json!({})).await;
    let v = eventually("pending job", || async {
        let v = search(&app, "jobs", json!({"filter": {"type": "pay"}})).await;
        (v["page"]["totalItems"] == 1).then_some(v)
    })
    .await;
    let job = &v["items"][0];
    assert_eq!(job["state"], "CREATED");
    assert_eq!(job["processInstanceKey"], key);
    assert_eq!(job["elementId"], "Pay");
    assert_eq!(job["retries"], 1);
    assert!(job.get("worker").is_none());

    let (_, act) = call(
        &app,
        "POST",
        "/v2/jobs/activation",
        json!({"type": "pay", "timeout": 60000, "maxJobsToActivate": 1, "worker": "w1"}),
    )
    .await;
    let jk = act["jobs"][0]["jobKey"].as_str().unwrap().to_owned();
    let v = search(&app, "jobs", json!({"filter": {"worker": "w1"}})).await;
    assert_eq!(v["items"][0]["jobKey"], jk);
    assert!(v["items"][0]["deadline"].is_string());

    let none = search(&app, "incidents", json!({})).await;
    assert_eq!(none["page"]["totalItems"], 0);
    call(
        &app,
        "POST",
        &format!("/v2/jobs/{jk}/failure"),
        json!({"retries": 0, "errorMessage": "card down"}),
    )
    .await;
    let v = eventually("incident", || async {
        let v = search(
            &app,
            "incidents",
            json!({"filter": {"processInstanceKey": key}}),
        )
        .await;
        (v["page"]["totalItems"] == 1).then_some(v)
    })
    .await;
    let inc = &v["items"][0];
    assert_eq!(inc["errorType"], "JOB_NO_RETRIES");
    assert_eq!(inc["elementId"], "Pay");
    assert_eq!(inc["state"], "ACTIVE");
    assert!(inc["errorMessage"].as_str().unwrap().contains("card down"));
    let again = search(&app, "incidents", json!({})).await;
    assert_eq!(
        again["items"][0]["incidentKey"], inc["incidentKey"],
        "key is stable"
    );
    let els = search(
        &app,
        "element-instances",
        json!({"filter": {"hasIncident": true}}),
    )
    .await;
    assert_eq!(
        els["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["elementId"] == "Pay")
            .count(),
        1
    );
    let (_, i) = call(
        &app,
        "GET",
        &format!("/v2/process-instances/{key}"),
        json!(null),
    )
    .await;
    assert_eq!(i["hasIncident"], true);

    call(
        &app,
        "POST",
        &format!("/v2/process-instances/{key}/cancellation"),
        json!({}),
    )
    .await;
    let gone = search(&app, "incidents", json!({})).await;
    assert_eq!(gone["page"]["totalItems"], 0);
}

#[tokio::test]
async fn definitions_and_xml() {
    let app = router(Arc::new(Review), None);
    let v = search(&app, "process-definitions", json!({})).await;
    assert_eq!(v["page"]["totalItems"], 1);
    let d = &v["items"][0];
    assert_eq!(d["processDefinitionId"], "review");
    assert_eq!(d["name"], "Review process");
    assert_eq!(d["version"], 1);
    assert_eq!(d["resourceName"], "process.bpmn");
    let key = d["processDefinitionKey"].as_str().unwrap();
    let (s, g) = call(
        &app,
        "GET",
        &format!("/v2/process-definitions/{key}"),
        json!(null),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(g["processDefinitionKey"], key);
    let (s, ct, text) = raw_get(&app, &format!("/v2/process-definitions/{key}/xml")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(ct.starts_with("text/xml"));
    assert_eq!(text, XML);
    let (s, _, _) = raw_get(&app, "/v2/process-definitions/12345/xml").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let app = router(Arc::new(Quick), None);
    let v = search(&app, "process-definitions", json!({})).await;
    assert_eq!(v["items"][0]["name"], "quick");
    let key = v["items"][0]["processDefinitionKey"].as_str().unwrap();
    let (s, _, _) = raw_get(&app, &format!("/v2/process-definitions/{key}/xml")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

async fn deploy(app: &axum::Router, body: String) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri("/v2/deployments")
        .header("content-type", "multipart/form-data; boundary=b")
        .body(Body::from(body))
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
async fn deployment_must_carry_the_embedded_document() {
    let app = router(Arc::new(Review), None);
    let part = |xml: &str| {
        format!("--b\r\nContent-Disposition: form-data; name=\"resources\"; filename=\"p.bpmn\"\r\n\r\n{xml}\r\n--b--\r\n")
    };
    let (s, v) = deploy(&app, part(&XML.replace('\n', "\r\n"))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["deployments"][0]["processDefinition"]["processDefinitionId"]
            .as_str()
            .or(v["deployments"][0]["bpmnProcessId"].as_str()),
        Some("review")
    );
    let changed = XML.replace("Please review", "Please check");
    let (s, v) = deploy(&app, part(&changed)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["detail"].as_str().unwrap().contains("differs"));

    // Without an embedded document the process id decides, as before.
    let app = router(Arc::new(Quick), None);
    let (s, _) = deploy(&app, part("<process id=\"quick\"/>")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = deploy(&app, part("<process id=\"other\"/>")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}
