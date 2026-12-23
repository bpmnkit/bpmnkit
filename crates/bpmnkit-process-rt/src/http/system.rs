//! Topology, health, deployments (verify only), `/_bpmnkit/meta` and the 404 fallback.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use bpmnkit_c8_types::deployments::{DeployedProcess, DeploymentResponse};
use bpmnkit_c8_types::system::{BrokerInfo, PartitionInfo, TopologyResponse};
use serde_json::{json, Value};

use super::util::{not_found, problem, ApiError, Res, TENANT};
use crate::api::Process;
use crate::engine::{Engine, State as InstState};

pub(super) async fn topology<P: Process>(
    State(e): State<Arc<Engine<P>>>,
) -> Json<TopologyResponse> {
    let version = env!("CARGO_PKG_VERSION").to_owned();
    Json(TopologyResponse {
        brokers: vec![BrokerInfo {
            node_id: 0,
            host: "localhost".into(),
            port: 26501,
            partitions: vec![PartitionInfo {
                partition_id: e.partition() as i32,
                role: "LEADER".into(),
                health: "HEALTHY".into(),
            }],
            version: version.clone(),
        }],
        cluster_size: 1,
        partitions_count: 1,
        replication_factor: 1,
        gateway_version: version,
    })
}

pub(super) async fn health() -> Json<Value> {
    Json(json!({ "status": "UP" }))
}

pub(super) async fn status() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Process ids declared in a BPMN document: the `id` of every `<process>` element, whatever its
/// namespace prefix. A scan, not a parse: the multipart body is not worth a dependency.
fn process_ids(text: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(end) = rest.find('>') {
        let before = &rest[..end];
        rest = &rest[end + 1..];
        // XML has no bare `<` inside a tag, so a tag starts at the last one before its `>`; looking
        // for the `>` from every `<` is quadratic.
        let Some((_, tag)) = before.rsplit_once('<') else {
            continue;
        };
        let name = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if name.rsplit(':').next() != Some("process") {
            continue;
        }
        for quote in ['"', '\''] {
            let pat = format!(" id={quote}");
            if let Some(i) = tag.find(&pat) {
                let rest = &tag[i + pat.len()..];
                if let Some(j) = rest.find(quote) {
                    ids.push(&rest[..j]);
                    break;
                }
            }
        }
    }
    ids
}

/// A deployment of the compiled process is a no-op that keeps `bpmnkit deploy` scripts working;
/// anything else needs a rebuild. There is no source hash to compare, so a matching process id
/// is accepted.
pub(super) async fn deployments<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<DeploymentResponse>> {
    let text = String::from_utf8_lossy(&b);
    if let Some(xml) = e.bpmn_xml() {
        // Multipart bodies may carry CRLF where the embedded document has LF.
        let norm = |s: &str| s.replace("\r\n", "\n");
        if !norm(&text).contains(norm(xml).trim()) {
            return Err(problem(
                StatusCode::BAD_REQUEST,
                "INVALID_ARGUMENT",
                format!(
                    "the deployed content differs from the BPMN document this app was compiled from (process {:?}); recompile to deploy another definition",
                    P::ID
                ),
            ));
        }
    } else if !process_ids(&text).contains(&P::ID) {
        return Err(problem(
            StatusCode::BAD_REQUEST,
            "INVALID_ARGUMENT",
            format!(
                "this app is compiled from process {:?}; recompile to deploy another definition",
                P::ID
            ),
        ));
    }
    let resource_name = text
        .split_once("filename=\"")
        .and_then(|(_, r)| r.split_once('"'))
        .map_or("process.bpmn", |(n, _)| n)
        .to_owned();
    Ok(Json(DeploymentResponse {
        deployment_key: e.next_key().to_string(),
        deployments: vec![DeployedProcess {
            process_definition_key: e.definition_key().to_string(),
            bpmn_process_id: P::ID.to_owned(),
            version: 1,
            resource_name,
            tenant_id: TENANT.to_owned(),
        }],
        tenant_id: TENANT.to_owned(),
    }))
}

/// What a gateway needs to route to this app.
pub(super) async fn meta<P: Process>(State(e): State<Arc<Engine<P>>>) -> Json<Value> {
    let live: Vec<_> = e
        .views()
        .into_iter()
        .filter(|(_, v)| v.state == InstState::Active)
        .collect();
    let active = live.len();
    let next_timer = live.iter().filter_map(|(_, v)| v.next_timer_ms).min();
    Json(json!({
        "processIds": [P::ID],
        "jobTypes": e.job_types(),
        "messageNames": e.message_names(),
        "partitionId": e.partition(),
        "activeInstances": active,
        "nextTimerAt": next_timer,
        "definitionHash": e.definition_hash(),
    }))
}

pub(super) async fn not_found_any() -> ApiError {
    not_found("no such endpoint in this app")
}

pub(super) async fn method_not_allowed() -> ApiError {
    problem(
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
        "method not allowed for this endpoint",
    )
}

#[cfg(test)]
mod tests {
    use super::process_ids;

    #[test]
    fn finds_process_ids_with_and_without_prefix() {
        let xml = r#"<?xml version="1.0"?><bpmn:definitions id="d"><bpmn:process id="a" isExecutable="true"><bpmn:startEvent id="s"/></bpmn:process><process id='b'/></bpmn:definitions>"#;
        assert_eq!(process_ids(xml), ["a", "b"]);
    }

    #[test]
    fn scan_is_linear() {
        let t = std::time::Instant::now();
        for s in ["<", "<process ", "<a>"] {
            let body = format!("{}>", s.repeat(2_000_000 / s.len()));
            assert!(process_ids(&body).is_empty());
        }
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
