//! `/v2/process-instances`.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bpmnkit_c8_types::process_instances::{
    CreateProcessInstanceRequest, CreateProcessInstanceResponse, ProcessInstanceDto,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::util::{body, bounded_ms, iso, not_found, parse_key, problem, vars_of, Res, TENANT};
use crate::api::Process;
use crate::engine::{CancelError, Engine, State as InstState, View};

/// Request fields the shared DTO does not carry.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Extra {
    await_completion: bool,
    request_timeout: Option<i64>,
}

pub(super) async fn create<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<Value>> {
    let req: CreateProcessInstanceRequest = body(&b)?;
    let extra: Extra = body(&b)?;
    let by_id = req.bpmn_process_id.as_deref().map(|i| i == P::ID);
    let by_key = req
        .process_definition_key
        .as_deref()
        .map(|k| k == e.definition_key().to_string());
    match (by_id, by_key) {
        (None, None) => {
            return Err(super::util::bad_request(
                "processDefinitionId or processDefinitionKey is required",
            ))
        }
        (Some(false), _) | (_, Some(false)) => {
            return Err(not_found(format!(
                "this app serves process {:?} only",
                P::ID
            )))
        }
        _ => {}
    }
    let key = e.create(vars_of(req.variables)?);
    let resp = CreateProcessInstanceResponse {
        process_instance_key: key.to_string(),
        process_definition_key: e.definition_key().to_string(),
        bpmn_process_id: P::ID.to_owned(),
        version: 1,
        tenant_id: TENANT.to_owned(),
    };
    let mut out = serde_json::to_value(resp).unwrap_or(Value::Null);
    if extra.await_completion {
        let wait = Duration::from_millis(
            extra
                .request_timeout
                .filter(|t| *t > 0)
                .map_or(10_000, bounded_ms),
        );
        let Some(mut rx) = e.watch(key) else {
            return Err(not_found("instance vanished"));
        };
        // An incident ends the wait too: a failed instance never completes by itself.
        let done = tokio::time::timeout(
            wait,
            rx.wait_for(|v| v.state != InstState::Active || v.incident.is_some()),
        )
        .await;
        match done {
            Ok(Ok(v)) => out["variables"] = Value::Object(v.vars.clone()),
            _ => {
                return Err(problem(
                    StatusCode::GATEWAY_TIMEOUT,
                    "DEADLINE_EXCEEDED",
                    "the instance did not complete within requestTimeout",
                ))
            }
        }
    }
    Ok(Json(out))
}

/// The C8 DTO plus three extensions: `hasIncident`, `errorMessage` (the incident) and the
/// root `variables`.
fn dto<P: Process>(e: &Engine<P>, key: i64, v: &View) -> Value {
    let dto = ProcessInstanceDto {
        process_instance_key: key.to_string(),
        process_definition_key: e.definition_key().to_string(),
        process_definition_id: P::ID.to_owned(),
        bpmn_process_id: P::ID.to_owned(),
        version: 1,
        state: v.state.as_str().to_owned(),
        start_date: iso(v.start_ms),
        end_date: v.end_ms.map(iso),
        tenant_id: TENANT.to_owned(),
    };
    let mut out = serde_json::to_value(dto).unwrap_or(Value::Null);
    out["hasIncident"] = json!(v.incident.is_some());
    if let Some(m) = &v.incident {
        out["errorMessage"] = json!(m);
    }
    out["variables"] = Value::Object(v.vars.clone());
    out
}

pub(super) async fn get<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
) -> Res<Json<Value>> {
    let key = parse_key(&key)?;
    let v = e
        .view(key)
        .ok_or_else(|| not_found(format!("process instance {key} not found")))?;
    Ok(Json(dto(&e, key, &v)))
}

pub(super) async fn cancel<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    match e.cancel(key).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(CancelError::NotFound) => Err(not_found(format!("process instance {key} not found"))),
        Err(CancelError::Ended) => Err(not_found(format!("process instance {key} is not active"))),
    }
}
