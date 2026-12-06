//! `/v2/messages`: publication buffers, correlation must match now.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::Json;
use bpmnkit_c8_types::messages::{
    CorrelateMessageRequest, CorrelateMessageResponse, PublishMessageRequest,
    PublishMessageResponse,
};

use super::util::{body, bounded_ms, not_found, vars_of, Res, TENANT};
use crate::api::Process;
use crate::engine::Engine;

pub(super) async fn publish<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<PublishMessageResponse>> {
    let req: PublishMessageRequest = body(&b)?;
    let vars = vars_of(req.variables)?;
    let key = e
        .publish(
            &req.message_name,
            req.correlation_key.as_deref(),
            bounded_ms(req.time_to_live.unwrap_or(0)) as i64,
            vars,
        )
        .await;
    Ok(Json(PublishMessageResponse {
        message_key: key.to_string(),
        tenant_id: TENANT.to_owned(),
    }))
}

pub(super) async fn correlate<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<CorrelateMessageResponse>> {
    let req: CorrelateMessageRequest = body(&b)?;
    let vars = vars_of(req.variables)?;
    let hit = e
        .correlate(&req.message_name, req.correlation_key.as_deref(), vars)
        .await;
    match hit {
        Some((message, instance)) => Ok(Json(CorrelateMessageResponse {
            message_key: message.to_string(),
            process_instance_key: instance.to_string(),
            tenant_id: TENANT.to_owned(),
        })),
        None => Err(not_found(format!(
            "no process instance waits for message {:?}",
            req.message_name
        ))),
    }
}
