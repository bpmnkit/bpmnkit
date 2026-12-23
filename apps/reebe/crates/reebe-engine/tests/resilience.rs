//! One command must never stop the partition: whatever a document, an expression or a
//! variable holds, the engine answers that command and processes the next one.

mod common;

use base64::Engine as _;
use reebe_db::records::DbRecord;
use reebe_db::{InMemoryBackend, StateBackend};
use reebe_engine::{Engine, EngineHandle, RealClock};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

fn start() -> (Arc<InMemoryBackend>, EngineHandle) {
    let backend = Arc::new(InMemoryBackend::new());
    let (engine, handle) = Engine::new(
        backend.clone() as Arc<dyn StateBackend>,
        1,
        Arc::new(RealClock),
    );
    tokio::spawn(Arc::new(engine).run());
    (backend, handle)
}

/// The engine's answer to a command; panics when it gives none.
async fn send(
    handle: &EngineHandle,
    value_type: &str,
    intent: &str,
    payload: Value,
) -> Result<Value, String> {
    let sent = handle.send_command(
        value_type.to_string(),
        intent.to_string(),
        payload,
        "<default>".to_string(),
    );
    tokio::time::timeout(Duration::from_secs(20), sent)
        .await
        .unwrap_or_else(|_| panic!("{value_type} {intent} was never answered"))
        .map_err(|e| e.to_string())
}

fn document(process_id: &str, body: &str) -> String {
    format!(
        r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
             xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="d" targetNamespace="t">
  <bpmn:message id="m" name="stop"/>
  <bpmn:process id="{process_id}" isExecutable="true">{body}</bpmn:process>
</bpmn:definitions>"#
    )
}

async fn deploy(handle: &EngineHandle, xml: &str) -> Result<Value, String> {
    let content = base64::engine::general_purpose::STANDARD.encode(xml);
    let resources = json!({ "resources": [{ "name": "p.bpmn", "content": content }] });
    send(handle, "DEPLOYMENT", "CREATE", resources).await
}

async fn create(handle: &EngineHandle, process_id: &str, variables: Value) {
    let payload = json!({ "bpmnProcessId": process_id, "version": -1, "variables": variables });
    send(handle, "PROCESS_INSTANCE_CREATION", "CREATE", payload)
        .await
        .expect("instance creation");
}

async fn publish(handle: &EngineHandle, time_to_live: i64) -> Result<Value, String> {
    let payload =
        json!({ "messageName": "stop", "correlationKey": "", "timeToLive": time_to_live });
    send(handle, "MESSAGE", "PUBLISH", payload).await
}

/// Poll until `found` yields a value.
async fn eventually<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    for _ in 0..1000 {
        if let Some(value) = found() {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never saw {what}");
}

/// The rest of the `stop` message in [`document`], correlated by the variable `n`.
const SUBSCRIPTION: &str = r#"name="stop"><bpmn:extensionElements><zeebe:subscription correlationKey="=string(n)"/></bpmn:extensionElements></bpmn:message>"#;

const TASK: &str = r#"<bpmn:startEvent id="s"/>
<bpmn:serviceTask id="t"><bpmn:extensionElements><zeebe:taskDefinition type="work"/></bpmn:extensionElements>LOOP</bpmn:serviceTask>
<bpmn:endEvent id="e"/>
<bpmn:sequenceFlow id="f1" sourceRef="s" targetRef="t"/>
<bpmn:sequenceFlow id="f2" sourceRef="t" targetRef="e"/>"#;

async fn next_job(backend: &InMemoryBackend) -> String {
    eventually("a job", || {
        let jobs = backend.list_jobs();
        let job = jobs.iter().find(|j| j.state == "ACTIVATABLE")?;
        Some(job.key.to_string())
    })
    .await
}

#[tokio::test]
async fn a_message_can_live_for_any_time() {
    let (_, handle) = start();
    for time_to_live in [i64::MAX, i64::MIN, 0] {
        publish(&handle, time_to_live).await.expect("published");
    }
}

#[tokio::test]
async fn a_job_takes_any_timeout_and_back_off() {
    let (backend, handle) = start();
    deploy(&handle, &document("p", &TASK.replace("LOOP", "")))
        .await
        .expect("deployed");
    create(&handle, "p", json!({})).await;
    let key = next_job(&backend).await;
    for ms in [i64::MAX, i64::MIN] {
        send(
            &handle,
            "JOB",
            "UPDATE_TIMEOUT",
            json!({ "jobKey": key, "timeout": ms }),
        )
        .await
        .expect("timeout updated");
        send(
            &handle,
            "JOB",
            "FAIL",
            json!({ "jobKey": key, "retries": 1, "retryBackOff": ms }),
        )
        .await
        .expect("job failed");
    }
    publish(&handle, 0).await.expect("the engine goes on");
}

#[tokio::test]
async fn timers_of_any_length_are_scheduled() {
    let (backend, handle) = start();
    for (kind, text) in [
        ("timeDuration", "P2000000000D"),
        ("timeDuration", "-P2000000000D"),
        ("timeDuration", "P106751991167D"),
        ("timeCycle", "R/P2000000000D"),
        ("timeCycle", "R/-P2000000000D"),
        ("timeCycle", "R3/2026-01-01T00:00:00Z/P2000000000D"),
    ] {
        let body = format!(
            r#"<bpmn:startEvent id="s"/><bpmn:receiveTask id="w" messageRef="m"/>
<bpmn:boundaryEvent id="b" attachedToRef="w" cancelActivity="false"><bpmn:timerEventDefinition id="td"><bpmn:{kind}>=text</bpmn:{kind}></bpmn:timerEventDefinition></bpmn:boundaryEvent>
<bpmn:endEvent id="e"/><bpmn:sequenceFlow id="f1" sourceRef="s" targetRef="w"/>
<bpmn:sequenceFlow id="f2" sourceRef="w" targetRef="e"/><bpmn:sequenceFlow id="f3" sourceRef="b" targetRef="e"/>"#
        );
        let xml = document("p", &body).replace(r#"name="stop"/>"#, SUBSCRIPTION);
        deploy(&handle, &xml).await.expect("deployed");
        create(&handle, "p", json!({ "n": 1, "text": text })).await;
        let timer = eventually("the timer", || {
            backend
                .list_timers()
                .into_iter()
                .find(|t| t.state == "ACTIVE")
        })
        .await;
        // Firing it schedules the next one of a cycle.
        let trigger = json!({ "timerKey": timer.key.to_string() });
        send(&handle, "TIMER", "TRIGGER", trigger)
            .await
            .expect("triggered");
        for timer in backend.list_timers() {
            let _ = backend.update_timer_state(timer.key, "CANCELED").await;
        }
    }
}

#[tokio::test]
async fn a_loop_counter_set_by_a_job_stays_within_the_collection() {
    let (backend, handle) = start();
    let looped = r#"<bpmn:multiInstanceLoopCharacteristics><bpmn:extensionElements><zeebe:loopCharacteristics inputCollection="=[1,2]" inputElement="i" outputCollection="out" outputElement="=i"/></bpmn:extensionElements></bpmn:multiInstanceLoopCharacteristics>"#;
    deploy(&handle, &document("p", &TASK.replace("LOOP", looped)))
        .await
        .expect("deployed");
    for counter in [0, -5, i64::MAX, 1 << 40] {
        create(&handle, "p", json!({})).await;
        let key = next_job(&backend).await;
        let payload = json!({ "jobKey": key, "variables": { "loopCounter": counter } });
        send(&handle, "JOB", "COMPLETE", payload)
            .await
            .expect("completed");
        publish(&handle, 0).await.expect("the engine goes on");
    }
}

#[tokio::test]
async fn an_unclosed_declaration_is_a_rejected_deployment() {
    let (_, handle) = start();
    for xml in [" <?", "<a><!", "\u{e9}<!--"] {
        deploy(&handle, xml).await.expect_err("rejected");
    }
    publish(&handle, 0).await.expect("the engine goes on");
}

#[tokio::test]
async fn terminating_a_long_call_chain_works() {
    let (backend, handle) = start();
    let call = |id: &str, boundary: &str| {
        document(
            id,
            &format!(
                r#"<bpmn:startEvent id="s"/><bpmn:endEvent id="e"/>
<bpmn:exclusiveGateway id="g" default="stop"/>
<bpmn:callActivity id="c"><bpmn:extensionElements><zeebe:calledElement processId="child"/><zeebe:ioMapping><zeebe:input source="=n - 1" target="n"/></zeebe:ioMapping></bpmn:extensionElements></bpmn:callActivity>{boundary}
<bpmn:receiveTask id="w" messageRef="m"/>
<bpmn:sequenceFlow id="f1" sourceRef="s" targetRef="g"/>
<bpmn:sequenceFlow id="more" sourceRef="g" targetRef="c"><bpmn:conditionExpression>=n &gt; 0</bpmn:conditionExpression></bpmn:sequenceFlow>
<bpmn:sequenceFlow id="stop" sourceRef="g" targetRef="w"/>
<bpmn:sequenceFlow id="f3" sourceRef="c" targetRef="e"/><bpmn:sequenceFlow id="f4" sourceRef="w" targetRef="e"/>"#
            ),
        )
        .replace(r#"name="stop"/>"#, SUBSCRIPTION)
    };
    deploy(&handle, &call("child", "")).await.expect("child");
    let boundary = r#"<bpmn:boundaryEvent id="b" attachedToRef="c"><bpmn:messageEventDefinition messageRef="m"/></bpmn:boundaryEvent><bpmn:endEvent id="be"/><bpmn:sequenceFlow id="bf" sourceRef="b" targetRef="be"/>"#;
    deploy(&handle, &call("root", boundary))
        .await
        .expect("root");
    let depth = 800;
    create(&handle, "root", json!({ "n": depth })).await;
    eventually("the last instance", || {
        backend
            .list_element_instances()
            .iter()
            .find(|e| e.element_id == "w" && e.state == "ACTIVATED")
            .map(|_| ())
    })
    .await;
    let payload = json!({ "messageName": "stop", "correlationKey": (depth - 1).to_string(), "timeToLive": 0 });
    send(&handle, "MESSAGE", "PUBLISH", payload)
        .await
        .expect("published");
    eventually("every instance to end", || {
        backend
            .list_process_instances()
            .iter()
            .all(|p| p.state != "ACTIVE")
            .then_some(())
    })
    .await;
}

/// Cancels `process_instance_key` as the API does.
async fn cancel(handle: &EngineHandle, process_instance_key: i64) {
    let payload = json!({ "processInstanceKey": process_instance_key.to_string() });
    send(handle, "PROCESS_INSTANCE", "CANCEL", payload)
        .await
        .expect("cancelled");
}

#[tokio::test]
async fn cancelling_an_instance_ends_the_instances_it_called() {
    let (backend, handle) = start();
    let call = |id: &str, called: &str| {
        document(
            id,
            &format!(
                r#"<bpmn:startEvent id="s"/><bpmn:callActivity id="c"><bpmn:extensionElements><zeebe:calledElement processId="{called}"/></bpmn:extensionElements></bpmn:callActivity>
<bpmn:sequenceFlow id="f" sourceRef="s" targetRef="c"/>"#
            ),
        )
    };
    for xml in [
        document("leaf", &TASK.replace("LOOP", "")),
        call("middle", "leaf"),
        call("root", "middle"),
    ] {
        deploy(&handle, &xml).await.expect("deployed");
    }
    create(&handle, "root", json!({})).await;
    create(&handle, "root", json!({})).await;
    eventually("both jobs", || {
        (backend.list_jobs().len() == 2).then_some(())
    })
    .await;

    let instances = backend.list_process_instances();
    let root = instances
        .iter()
        .find(|p| p.bpmn_process_id == "root")
        .unwrap();
    cancel(&handle, root.key).await;

    // The other root instance and what it called are not affected.
    let mut active: Vec<String> = backend
        .list_process_instances()
        .into_iter()
        .filter(|p| p.state == "ACTIVE")
        .map(|p| p.bpmn_process_id)
        .collect();
    active.sort();
    assert_eq!(active, ["leaf", "middle", "root"]);
    let jobs = backend.list_jobs();
    let open = jobs.iter().filter(|j| j.state == "ACTIVATABLE").count();
    assert_eq!(open, 1, "{jobs:?}");
}

/// A process that calls itself keeps running if one call escapes the cancellation, so it
/// is cancelled here after a call activity asked for an instance and before it exists.
#[tokio::test]
async fn cancelling_ends_a_call_whose_instance_does_not_exist_yet() {
    let backend = Arc::new(InMemoryBackend::new());
    let (engine, _handle) = Engine::new(
        backend.clone() as Arc<dyn StateBackend>,
        1,
        Arc::new(RealClock),
    );
    let append = |value_type: &str, intent: &str, payload: Value| {
        let record = DbRecord {
            partition_id: 1,
            position: 0,
            record_type: "COMMAND".to_string(),
            value_type: value_type.to_string(),
            intent: intent.to_string(),
            record_key: 0,
            timestamp_ms: 0,
            payload,
            source_position: None,
            tenant_id: "<default>".to_string(),
        };
        backend.append_command(record, Box::new(|_| ()))
    };
    let xml = document(
        "p",
        r#"<bpmn:startEvent id="s"/><bpmn:callActivity id="c"><bpmn:extensionElements><zeebe:calledElement processId="p"/></bpmn:extensionElements></bpmn:callActivity>
<bpmn:sequenceFlow id="f" sourceRef="s" targetRef="c"/>"#,
    );
    let content = base64::engine::general_purpose::STANDARD.encode(xml);
    let resources = json!({ "resources": [{ "name": "p.bpmn", "content": content }] });
    append("DEPLOYMENT", "CREATE", resources).await.unwrap();
    let payload = json!({ "bpmnProcessId": "p", "version": -1 });
    append("PROCESS_INSTANCE_CREATION", "CREATE", payload)
        .await
        .unwrap();

    let mut position = 0;
    let mut cancelled = false;
    for _ in 0..100 {
        let commands = backend
            .fetch_commands_from(1, position + 1, 1)
            .await
            .unwrap();
        let Some(command) = commands.first() else {
            assert!(cancelled);
            let instances = backend.list_process_instances();
            assert!(instances.iter().all(|p| p.state != "ACTIVE"));
            return;
        };
        if !cancelled && command.payload["parentElementInstanceKey"].is_string() {
            let root = &command.payload["parentProcessInstanceKey"];
            let payload = json!({ "processInstanceKey": root });
            let cancel = DbRecord {
                value_type: "PROCESS_INSTANCE".to_string(),
                intent: "CANCEL".to_string(),
                payload,
                ..command.clone()
            };
            assert!(engine.process_one(&cancel).await);
            cancelled = true;
        }
        assert!(engine.process_one(command).await);
        position = command.position;
    }
    panic!("the process still runs");
}

#[tokio::test]
async fn a_deeply_nested_document_does_not_stop_a_database_backed_engine() {
    let Some(pool) = common::setup_db(5).await else {
        eprintln!("REEBE_DATABASE__URL not set — skipping");
        return;
    };
    let engine = common::start_engine_with_clock(pool, Arc::new(RealClock));
    let nested = |levels| (0..levels).fold(json!(1), |inner, _| json!([inner]));
    let message =
        |x: Value| json!({ "messageName": "deep", "timeToLive": 0, "variables": { "x": x } });
    // The record's own object and `variables` are two of the 127 levels.
    send(&engine.handle, "MESSAGE", "PUBLISH", message(nested(125)))
        .await
        .expect("published");
    let error = send(&engine.handle, "MESSAGE", "PUBLISH", message(nested(126)))
        .await
        .unwrap_err();
    assert!(error.contains("at most 127 levels"), "{error}");
    publish(&engine.handle, 0)
        .await
        .expect("the engine goes on");

    // A follow-up command that nests a stored value deeper is not written either.
    let call = r#"<bpmn:startEvent id="s"/><bpmn:callActivity id="c"><bpmn:extensionElements><zeebe:calledElement processId="q"/><zeebe:ioMapping><zeebe:input source="=[[[x]]]" target="x"/></zeebe:ioMapping></bpmn:extensionElements></bpmn:callActivity>
<bpmn:sequenceFlow id="f" sourceRef="s" targetRef="c"/>"#;
    let called = document("q", r#"<bpmn:startEvent id="s"/>"#);
    deploy(&engine.handle, &called).await.expect("deployed");
    deploy(&engine.handle, &document("p", call))
        .await
        .expect("deployed");
    create(&engine.handle, "p", json!({ "x": nested(124) })).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    publish(&engine.handle, 0)
        .await
        .expect("the engine goes on");
    engine.stop();
}

#[tokio::test]
async fn a_long_collection_starts_every_instance() {
    let Some(pool) = common::setup_db(5).await else {
        eprintln!("REEBE_DATABASE__URL not set — skipping");
        return;
    };
    let engine = common::start_engine_with_clock(pool.clone(), Arc::new(RealClock));
    let looped = r#"<bpmn:multiInstanceLoopCharacteristics><bpmn:extensionElements><zeebe:loopCharacteristics inputCollection="=for i in 1..7000 return i"/></bpmn:extensionElements></bpmn:multiInstanceLoopCharacteristics>"#;
    deploy(
        &engine.handle,
        &document("p", &TASK.replace("LOOP", looped)),
    )
    .await
    .expect("deployed");
    create(&engine.handle, "p", json!({})).await;
    let mut started = 0;
    for _ in 0..500 {
        started = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM partition_records
             WHERE intent = 'ACTIVATE_ELEMENT' AND payload ? 'loopCounter'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if started > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(started, 7000);
    engine.stop();
}
