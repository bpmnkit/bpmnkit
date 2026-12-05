//! `/v2/user-tasks`: the runtime's pending-task list.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use bpmnkit_c8_types::page::PageResponse;
use bpmnkit_c8_types::user_tasks::{
    AssignUserTaskRequest, CompleteUserTaskRequest, SearchUserTasksRequest, UserTaskDto,
};

use super::util::{
    bad_request, body, iso, not_found, parse_key, problem, vars_of, ApiError, Res, TENANT,
};
use crate::api::Process;
use crate::engine::{Engine, TaskError, TaskInfo};

fn dto<P: Process>(e: &Engine<P>, t: &TaskInfo) -> UserTaskDto {
    UserTaskDto {
        user_task_key: t.key.to_string(),
        process_instance_key: t.instance.to_string(),
        element_instance_key: t.key.to_string(),
        process_definition_key: e.definition_key().to_string(),
        bpmn_process_id: P::ID.to_owned(),
        element_id: t.element_id.to_owned(),
        state: t.state.as_str().to_owned(),
        assignee: t.assignee.clone(),
        form_key: None,
        created_at: iso(t.created_ms),
        completed_at: t.completed_ms.map(iso),
        tenant_id: TENANT.to_owned(),
    }
}

pub(super) async fn search<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<PageResponse<UserTaskDto>>> {
    let req: SearchUserTasksRequest = body(&b)?;
    let filter = req.filter.unwrap_or_default();
    let instance = filter
        .process_instance_key
        .as_deref()
        .map(parse_key)
        .transpose()?;
    let page = req.page.unwrap_or_default();
    let (size, after) = (page.page_size_or_default() as usize, page.after_key());
    let items: Vec<TaskInfo> = e
        .search_tasks()
        .into_iter()
        .filter(|t| {
            filter
                .state
                .as_deref()
                .is_none_or(|s| s == t.state.as_str())
        })
        .filter(|t| {
            filter
                .assignee
                .as_deref()
                .is_none_or(|a| t.assignee.as_deref() == Some(a))
        })
        .filter(|t| instance.is_none_or(|i| i == t.instance))
        .filter(|t| after.is_none_or(|a| t.key > a))
        .take(size)
        .collect();
    let (first, last) = (items.first().map(|t| t.key), items.last().map(|t| t.key));
    let dtos = items.iter().map(|t| dto(&e, t)).collect();
    Ok(Json(PageResponse::new(dtos, first, last)))
}

fn task_error(err: TaskError, key: i64) -> ApiError {
    match err {
        TaskError::NotFound => not_found(format!("user task {key} not found")),
        TaskError::InvalidState => problem(
            StatusCode::CONFLICT,
            "INVALID_STATE",
            format!("user task {key} is not waiting"),
        ),
        TaskError::Assigned => problem(
            StatusCode::CONFLICT,
            "INVALID_STATE",
            format!("user task {key} is assigned; set allowOverride"),
        ),
    }
}

pub(super) async fn complete<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
    b: Bytes,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    let req: CompleteUserTaskRequest = body(&b)?;
    let vars = vars_of(req.variables)?;
    e.complete_task(key, vars)
        .await
        .map(|()| StatusCode::NO_CONTENT)
        .map_err(|err| task_error(err, key))
}

pub(super) async fn assign<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
    b: Bytes,
) -> Res<StatusCode> {
    let key = parse_key(&key)?;
    let req: AssignUserTaskRequest = body(&b)?;
    let assignee = req
        .assignee
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad_request("assignee is required"))?;
    // C8 overrides unless told otherwise.
    e.assign_task(key, assignee, req.allow_override.unwrap_or(true))
        .map(|()| StatusCode::NO_CONTENT)
        .map_err(|err| task_error(err, key))
}
