//! `/v2/jobs`: the external job queue for C8 workers.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bpmnkit_c8_types::jobs::{
    ActivateJobsRequest, ActivateJobsResponse, ActivatedJob, CompleteJobRequest, FailJobRequest,
    ThrowErrorRequest,
};
use serde_json::{Map, Value};

use super::util::{bad_request, body, bounded_ms, not_found, parse_key, vars_of, Res, TENANT};
use crate::api::Process;
use crate::engine::{Activation, Engine};

const DEFAULT_REQUEST_TIMEOUT_MS: u64 = 10_000;

fn activated<P: Process>(e: &Engine<P>, a: Activation, fetch: Option<&[String]>) -> ActivatedJob {
    let mut vars = a.job.vars;
    if let Some(names) = fetch.filter(|n| !n.is_empty()) {
        vars.retain(|k, _| names.contains(k));
    }
    let headers: Map<String, Value> = a
        .job
        .headers
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::String((*v).to_owned())))
        .collect();
    ActivatedJob {
        job_key: a.key.to_string(),
        job_type: a.job.job_type.to_owned(),
        process_instance_key: a.instance.to_string(),
        element_instance_key: a.key.to_string(),
        process_definition_key: e.definition_key().to_string(),
        process_definition_id: P::ID.to_owned(),
        process_definition_version: 1,
        element_id: a.job.element_id.to_owned(),
        // Remaining attempts including this one, as Zeebe counts them.
        retries: a
            .job
            .retries
            .saturating_sub(a.job.attempt.saturating_sub(1))
            .max(1) as i32,
        deadline: a.deadline_ms,
        worker: a.worker,
        custom_headers: Value::Object(headers),
        variables: Value::Object(vars),
        tenant_id: TENANT.to_owned(),
        kind: "BPMN_ELEMENT".to_owned(),
        listener_event_type: None,
        root_process_instance_key: Some(a.instance.to_string()),
    }
}

pub(super) async fn activate<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<ActivateJobsResponse>> {
    let req: ActivateJobsRequest = body(&b)?;
    if req.max_jobs_to_activate < 1 {
        return Err(bad_request("maxJobsToActivate must be at least 1"));
    }
    if req.timeout < 1 {
        return Err(bad_request("timeout must be at least 1"));
    }
    let wait = Duration::from_millis(
        req.request_timeout
            .map_or(DEFAULT_REQUEST_TIMEOUT_MS, bounded_ms),
    );
    let jobs = e
        .activate(
            &req.job_type,
            req.max_jobs_to_activate as usize,
            Duration::from_millis(bounded_ms(req.timeout)),
            req.worker.as_deref().unwrap_or_default(),
            wait,
        )
        .await;
    let fetch = req.fetch_variable;
    Ok(Json(ActivateJobsResponse {
        jobs: jobs
            .into_iter()
            .map(|a| activated(&e, a, fetch.as_deref()))
            .collect(),
    }))
}

fn done(found: bool, key: i64) -> Res<StatusCode> {
    if found {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found(format!("job {key} not found or not activated")))
    }
}

pub(super) async fn complete<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
    b: Bytes,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    let req: CompleteJobRequest = body(&b)?;
    done(e.complete_job(key, vars_of(req.variables)?), key)
}

/// The retry count is the runtime's (the BPMN `retries`); the request's `retries` is ignored.
pub(super) async fn fail<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
    b: Bytes,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    let req: FailJobRequest = body(&b)?;
    let backoff = req
        .retry_back_off
        .filter(|ms| *ms >= 0)
        .map(|ms| Duration::from_millis(bounded_ms(ms)));
    let message = req.error_message.unwrap_or_else(|| "job failed".to_owned());
    done(e.fail_job(key, message, backoff), key)
}

pub(super) async fn error<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
    b: Bytes,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    let req: ThrowErrorRequest = body(&b)?;
    let message = req.error_message.unwrap_or_default();
    done(e.throw_job(key, req.error_code, message), key)
}
