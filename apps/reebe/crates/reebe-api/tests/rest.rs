//! REST endpoints against a running engine on PostgreSQL: process instance
//! modification, and decision evaluation by id and by key.
//!
//! These tests need PostgreSQL, like the engine's `integration` and `compatibility`
//! suites: they skip themselves unless `REEBE_DATABASE__URL` is set (see
//! `reebe-engine/tests/common/mod.rs`).

// The engine suites' Postgres setup; this suite does not stop or restart engines.
#[path = "../../reebe-engine/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use reebe_api::auth::AuthConfig;
use reebe_db::{SqlxBackend, StateBackend};
use serde_json::{json, Value};

/// start → a → sp[ sp-start → b ] → after → end.
const PROCESS: &str = r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" targetNamespace="t">
  <bpmn:process id="proc" isExecutable="true">
    <bpmn:startEvent id="start"><bpmn:outgoing>f1</bpmn:outgoing></bpmn:startEvent>
    <bpmn:serviceTask id="a"><bpmn:extensionElements><zeebe:taskDefinition type="a"/></bpmn:extensionElements>
      <bpmn:incoming>f1</bpmn:incoming><bpmn:outgoing>f2</bpmn:outgoing></bpmn:serviceTask>
    <bpmn:subProcess id="sp"><bpmn:incoming>f2</bpmn:incoming><bpmn:outgoing>f3</bpmn:outgoing>
      <bpmn:startEvent id="sp-start"><bpmn:outgoing>s1</bpmn:outgoing></bpmn:startEvent>
      <bpmn:serviceTask id="b"><bpmn:extensionElements><zeebe:taskDefinition type="b"/></bpmn:extensionElements>
        <bpmn:incoming>s1</bpmn:incoming></bpmn:serviceTask>
      <bpmn:sequenceFlow id="s1" sourceRef="sp-start" targetRef="b"/>
    </bpmn:subProcess>
    <bpmn:serviceTask id="after"><bpmn:extensionElements><zeebe:taskDefinition type="after"/></bpmn:extensionElements>
      <bpmn:incoming>f3</bpmn:incoming><bpmn:outgoing>f4</bpmn:outgoing></bpmn:serviceTask>
    <bpmn:endEvent id="end"><bpmn:incoming>f4</bpmn:incoming></bpmn:endEvent>
    <bpmn:sequenceFlow id="f1" sourceRef="start" targetRef="a"/>
    <bpmn:sequenceFlow id="f2" sourceRef="a" targetRef="sp"/>
    <bpmn:sequenceFlow id="f3" sourceRef="sp" targetRef="after"/>
    <bpmn:sequenceFlow id="f4" sourceRef="after" targetRef="end"/>
  </bpmn:process>
</bpmn:definitions>"#;

struct Setup {
    base: String,
    client: reqwest::Client,
    backend: SqlxBackend,
    engine: Arc<reebe_engine::EngineHandle>,
    pool: reebe_db::DbPool,
}

async fn setup() -> Option<Setup> {
    setup_with(AuthConfig::default()).await
}

async fn setup_with(auth: AuthConfig) -> Option<Setup> {
    let pool = common::setup_db(5).await?;
    let engine = Arc::new(common::start_engine(pool.clone()));
    let app = reebe_api::create_app(
        engine.clone(),
        vec![engine.clone()],
        1,
        pool.clone(),
        None,
        auth,
        reebe_api::AccessPolicy::new("127.0.0.1", &[], &[]),
    )
    .await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Some(Setup {
        base,
        client: reqwest::Client::new(),
        backend: SqlxBackend::new(pool.clone()),
        engine,
        pool,
    })
}

impl Setup {
    async fn deploy(&self, name: &str, xml: &str) -> Value {
        self.engine
            .send_command(
                "DEPLOYMENT".to_string(),
                "CREATE".to_string(),
                json!({ "resources": [{ "name": name, "content": base64::engine::general_purpose::STANDARD.encode(xml) }] }),
                "<default>".to_string(),
            )
            .await
            .expect("deployment")
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let response = self
            .client
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn start(&self) -> i64 {
        let (status, body) = self
            .post("/v2/process-instances", json!({ "bpmnProcessId": "proc" }))
            .await;
        assert!(status < 300, "{status} {body}");
        body["processInstanceKey"]
            .as_str()
            .and_then(|k| k.parse().ok())
            .or_else(|| body["processInstanceKey"].as_i64())
            .unwrap()
    }

    /// Wait for `count` jobs and return the first one's key: an element shows as activated
    /// before its job is stored.
    async fn jobs(&self, count: usize) -> String {
        for _ in 0..100 {
            let (_, body) = self.post("/v2/jobs/search", json!({})).await;
            let items = body["items"].as_array().filter(|i| i.len() >= count);
            if let Some(key) = items.and_then(|i| i[0]["jobKey"].as_str()) {
                return key.to_string();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{count} jobs were never created");
    }

    /// Wait until the element instance of `element_id` is in `state`.
    async fn element(
        &self,
        pi: i64,
        element_id: &str,
        state: &str,
    ) -> reebe_db::state::element_instances::ElementInstance {
        for _ in 0..100 {
            let found = self
                .backend
                .get_element_instances_by_process_instance(pi)
                .await
                .unwrap_or_default()
                .into_iter()
                .find(|e| e.element_id == element_id && e.state == state);
            if let Some(found) = found {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{element_id} never reached {state}");
    }
}

#[tokio::test]
async fn modification_activates_and_terminates_over_rest() {
    let Some(s) = setup().await else { return };
    s.deploy("proc.bpmn", PROCESS).await;
    let pi = s.start().await;
    let a = s.element(pi, "a", "ACTIVATED").await;

    let (status, body) = s.post(&format!("/v2/process-instances/{pi}/modification"), json!({
        "activateInstructions": [{
            "elementId": "b",
            "variableInstructions": [{ "scopeId": "sp", "variables": { "inSp": 1 } }, { "variables": { "global": 2 } }],
        }],
        "terminateInstructions": [{ "elementInstanceKey": a.key.to_string() }],
    })).await;
    assert_eq!(status, 204, "{body}");
    s.element(pi, "a", "TERMINATED").await;
    let sp = s.element(pi, "sp", "ACTIVATED").await;
    s.element(pi, "b", "ACTIVATED").await;
    let in_sp = s.backend.get_variables_by_scope(sp.key).await.unwrap();
    assert!(
        in_sp
            .iter()
            .any(|v| v.name == "inSp" && v.value == json!(1)),
        "{in_sp:?}"
    );
    let global = s.backend.get_variables_by_scope(pi).await.unwrap();
    assert!(
        global
            .iter()
            .any(|v| v.name == "global" && v.value == json!(2)),
        "{global:?}"
    );

    // The 8.9 move instruction: b moves out of the sub-process, which is left with
    // nothing to do and terminated.
    let (status, body) = s
        .post(
            &format!("/v2/process-instances/{pi}/modification"),
            json!({
                "moveInstructions": [{
                    "sourceElementInstruction": { "sourceType": "byId", "sourceElementId": "b" },
                    "targetElementId": "after",
                    "ancestorScopeInstruction": { "ancestorScopeType": "inferred" },
                }],
            }),
        )
        .await;
    assert_eq!(status, 204, "{body}");
    s.element(pi, "b", "TERMINATED").await;
    s.element(pi, "sp", "TERMINATED").await;
    s.element(pi, "after", "ACTIVATED").await;
}

#[tokio::test]
async fn modification_rejections_over_rest() {
    let Some(s) = setup().await else { return };
    s.deploy("proc.bpmn", PROCESS).await;
    let pi = s.start().await;
    s.element(pi, "a", "ACTIVATED").await;

    let (status, body) = s
        .post(
            "/v2/process-instances/12345/modification",
            json!({ "activateInstructions": [{ "elementId": "b" }] }),
        )
        .await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(
        body["detail"],
        "Expected to modify process instance but no process instance found with key '12345'"
    );

    let (status, body) = s
        .post(
            &format!("/v2/process-instances/{pi}/modification"),
            json!({ "activateInstructions": [{ "elementId": "ghost" }] }),
        )
        .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body["detail"],
        "Expected to modify instance of process 'proc' but it contains one or more activate instructions with an element that could not be found: 'ghost'",
    );

    // The gateway's own checks, as Zeebe's ProcessInstanceRequestValidator makes them (it
    // joins them with ". " and adds a "." when the last does not end with one).
    let (status, body) = s
        .post(
            &format!("/v2/process-instances/{pi}/modification"),
            json!({
                "activateInstructions": [{ "variableInstructions": [{ "variables": {} }] }],
                "terminateInstructions": [{ "elementInstanceKey": "not-a-key" }],
            }),
        )
        .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body["detail"],
        "No elementId provided. No variables provided. The provided elementInstanceKey 'not-a-key' is not a valid key. \
         Expected a numeric value. Did you pass an entity id instead of an entity key?.",
    );
    s.element(pi, "a", "ACTIVATED").await;
}

/// A DRG `greetings` with the literal decision `greet`, which says `{greeting} {name}`.
fn greeting_dmn(greeting: &str) -> String {
    format!(
        r#"<definitions xmlns="https://www.omg.org/spec/DMN/20191111/MODEL/" id="greetings" name="Greetings" namespace="t">
  <decision id="greet" name="Greet">
    <literalExpression><text>"{greeting} " + name</text></literalExpression>
  </decision>
</definitions>"#
    )
}

#[tokio::test]
async fn decision_evaluation_by_id_and_key_over_rest() {
    let Some(s) = setup().await else { return };
    let v1 = s.deploy("greet.dmn", &greeting_dmn("Hello")).await;
    let duplicate = s.deploy("greet.dmn", &greeting_dmn("Hello")).await;
    let v2 = s.deploy("greet.dmn", &greeting_dmn("Hi")).await;
    let v1_key = v1["decisions"][0]["decisionKey"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        duplicate["decisions"][0]["decisionKey"], v1["decisions"][0]["decisionKey"],
        "a duplicate keeps version 1"
    );
    assert_eq!(v2["decisions"][0]["version"], 2);

    // By id: the latest version.
    let (status, body) = s
        .post(
            "/v2/decision-definitions/evaluation",
            json!({
                "decisionDefinitionId": "greet", "variables": { "name": "Ada" },
            }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["output"], r#""Hi Ada""#);
    assert_eq!(body["decisionDefinitionVersion"], 2);
    assert_eq!(
        body["decisionDefinitionKey"],
        v2["decisions"][0]["decisionKey"]
    );
    assert_eq!(body["decisionDefinitionName"], "Greet");
    assert_eq!(body["decisionRequirementsId"], "greetings");
    assert_eq!(body["failureMessage"], Value::Null);

    // By key: that version.
    let (status, body) = s
        .post(
            "/v2/decision-definitions/evaluation",
            json!({
                "decisionDefinitionKey": v1_key, "variables": { "name": "Ada" },
            }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["output"], r#""Hello Ada""#);
    assert_eq!(body["decisionDefinitionVersion"], 1);

    let (status, body) = s
        .post(
            "/v2/decision-definitions/evaluation",
            json!({ "decisionDefinitionKey": "424242" }),
        )
        .await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(
        body["detail"],
        "Expected to evaluate decision '424242', but no decision found for key '424242'"
    );
    let (status, body) = s
        .post(
            "/v2/decision-definitions/evaluation",
            json!({ "variables": {} }),
        )
        .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body["detail"],
        "At least one of [decisionDefinitionId, decisionDefinitionKey] is required."
    );
}

#[tokio::test]
async fn far_away_durations_are_accepted_and_the_engine_goes_on() {
    let Some(s) = setup().await else { return };
    s.deploy("proc.bpmn", PROCESS).await;
    let pi = s.start().await;
    s.element(pi, "a", "ACTIVATED").await;

    let job = s.jobs(1).await;
    let path = format!("/v2/jobs/{job}/failure");
    let failure = s.post(&path, json!({ "retries": 1, "retryBackOff": i64::MAX }));
    let (status, body) = tokio::time::timeout(Duration::from_secs(10), failure)
        .await
        .expect("the engine answers");
    assert_eq!(status, 204, "{body}");

    // The engine still processes commands, and the stored dates can still be read.
    let pi = s.start().await;
    s.element(pi, "a", "ACTIVATED").await;
    s.jobs(2).await;
    let (status, body) = s
        .post(
            "/v2/jobs/activation",
            json!({ "type": "a", "timeout": i64::MAX, "maxJobsToActivate": 10 }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["jobs"].as_array().unwrap().len(), 1, "{body}");
    let (status, body) = s.post("/v2/jobs/search", json!({})).await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn limits_out_of_range_are_bounded_or_rejected() {
    let Some(s) = setup().await else { return };
    for limit in [-1, 0, i64::MAX] {
        let (status, body) = s
            .post(
                "/v2/batch-operations/search",
                json!({ "page": { "limit": limit } }),
            )
            .await;
        assert_eq!(status, 200, "limit {limit}: {body}");
    }
    let (status, body) = s
        .post(
            "/v2/jobs/activation",
            json!({ "type": "a", "timeout": 1000, "maxJobsToActivate": -1 }),
        )
        .await;
    assert_eq!(status, 400, "{body}");

    let variable = s
        .client
        .get(format!("{}/v2/variables/{}", s.base, i64::MIN))
        .send()
        .await
        .unwrap();
    assert_eq!(variable.status().as_u16(), 404);
}

#[tokio::test]
async fn one_activation_returns_a_bounded_number_of_jobs() {
    let Some(s) = setup().await else { return };
    let max = reebe_db::state::jobs::MAX_JOBS_PER_ACTIVATION;
    sqlx::query(
        "INSERT INTO jobs (key, partition_id, job_type, state, process_instance_key,
             element_instance_key, process_definition_key, bpmn_process_id, element_id, retries,
             custom_headers, variables, created_at, tenant_id)
         SELECT n, 1, 'bulk', 'ACTIVATABLE', 1, 1, 1, 'p', 'e', 3, '{}', '{}', NOW(), '<default>'
         FROM generate_series(1, $1) n",
    )
    .bind(max + 10)
    .execute(&s.pool)
    .await
    .unwrap();
    for expected in [max, 10] {
        let (status, body) = s
            .post(
                "/v2/jobs/activation",
                json!({ "type": "bulk", "timeout": 60000, "maxJobsToActivate": i32::MAX }),
            )
            .await;
        assert_eq!(status, 200);
        assert_eq!(body["jobs"].as_array().unwrap().len() as i64, expected);
    }
}

#[tokio::test]
async fn basic_auth_refuses_disabled_users_and_names_no_reason() {
    let auth = AuthConfig {
        enabled: true,
        method: reebe_api::auth::AuthMethod::Basic,
        ..Default::default()
    };
    let Some(s) = setup_with(auth).await else {
        return;
    };
    let users = reebe_db::state::identity::UserRepository::new(&s.pool);
    for (name, enabled) in [("ann", true), ("bob", false)] {
        users
            .insert(&reebe_db::state::identity::User {
                username: name.into(),
                name: None,
                email: None,
                password_hash: Some(reebe_api::auth::basic::hash_password("right").unwrap()),
                enabled,
                created_at: chrono::Utc::now(),
            })
            .await
            .unwrap();
    }
    let topology = |user: &'static str, password: &'static str| {
        s.client
            .get(format!("{}/v2/topology", s.base))
            .basic_auth(user, Some(password))
            .send()
    };
    assert_eq!(topology("ann", "right").await.unwrap().status(), 200);
    let mut details = Vec::new();
    for (user, password) in [("ann", "wrong"), ("bob", "right"), ("nobody", "right")] {
        let response = topology(user, password).await.unwrap();
        assert_eq!(response.status(), 401, "{user}");
        details.push(response.text().await.unwrap());
    }
    assert!(details.iter().all(|d| d == &details[0]), "{details:?}");
}

#[tokio::test]
async fn browsers_are_served_for_known_origins_only() {
    let Some(s) = setup().await else { return };
    let url = format!("{}/v2/topology", s.base);
    let preflight = |origin: &'static str| {
        s.client
            .request(reqwest::Method::OPTIONS, &url)
            .header("origin", origin)
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "authorization")
            .send()
    };
    let local = preflight("http://localhost:5173").await.unwrap();
    assert!(local.status().is_success());
    let headers = local.headers();
    assert_eq!(
        headers["access-control-allow-origin"],
        "http://localhost:5173"
    );
    assert_eq!(headers["access-control-allow-headers"], "authorization");

    let other = preflight("https://other.example").await.unwrap();
    assert_eq!(other.status(), 403);
    assert!(!other.headers().contains_key("access-control-allow-origin"));

    let get =
        |name: &'static str, value: &'static str| s.client.get(&url).header(name, value).send();
    assert_eq!(
        get("origin", "https://other.example")
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(get("host", "other.example").await.unwrap().status(), 403);
    assert_eq!(get("accept", "*/*").await.unwrap().status(), 200);
}

#[tokio::test]
async fn a_deployed_document_cannot_run_scripts_in_a_browser() {
    let Some(s) = setup().await else { return };
    let part = reqwest::multipart::Part::bytes(PROCESS.as_bytes()).file_name("p.bpmn");
    let form = reqwest::multipart::Form::new().part("resources", part);
    let deployment: Value = s
        .client
        .post(format!("{}/v2/deployments", s.base))
        .multipart(form)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let key = &deployment["deployments"][0]["processDefinition"]["processDefinitionKey"];
    let url = format!(
        "{}/v2/process-definitions/{}/xml",
        s.base,
        key.as_str().unwrap()
    );
    let response = s.client.get(url).send().await.unwrap();
    let policy = response.headers()["content-security-policy"].to_str();
    assert_eq!(policy.unwrap(), "default-src 'none'; sandbox");
    assert_eq!(response.text().await.unwrap(), PROCESS);
}
