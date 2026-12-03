use bpmnkit_c8_types::jobs::{ActivateJobsRequest, ActivatedJob};
use bpmnkit_c8_types::problem::ProblemDetail;
use bpmnkit_c8_types::process_instances::CreateProcessInstanceRequest;
use serde_json::json;

#[test]
fn activate_jobs_request_parses() {
    let r: ActivateJobsRequest = serde_json::from_value(json!({
        "type": "payment", "timeout": 30000, "maxJobsToActivate": 5,
        "worker": "w1", "requestTimeout": 1000, "fetchVariable": ["amount"],
        "tenantIds": ["<default>"]
    }))
    .unwrap();
    assert_eq!(r.job_type, "payment");
    assert_eq!(r.max_jobs_to_activate, 5);
    assert_eq!(
        r.fetch_variable.as_deref(),
        Some(&["amount".to_string()][..])
    );
}

#[test]
fn create_instance_request_parses() {
    let r: CreateProcessInstanceRequest = serde_json::from_value(json!({
        "processDefinitionId": "order", "variables": {"a": 1}, "tenantId": "<default>"
    }))
    .unwrap();
    assert_eq!(r.bpmn_process_id.as_deref(), Some("order"));
    assert_eq!(r.variables.unwrap()["a"], 1);
}

#[test]
fn activated_job_roundtrips_with_camel_case_keys() {
    let job = ActivatedJob {
        job_key: "2251799813685249".into(),
        job_type: "payment".into(),
        process_instance_key: "1".into(),
        element_instance_key: "2".into(),
        process_definition_key: "3".into(),
        process_definition_id: "order".into(),
        process_definition_version: 1,
        element_id: "Task_1".into(),
        retries: 3,
        deadline: 99,
        worker: "w1".into(),
        custom_headers: json!({}),
        variables: json!({"x": 1}),
        tenant_id: "<default>".into(),
        kind: "BPMN_ELEMENT".into(),
        listener_event_type: None,
        root_process_instance_key: None,
    };
    let v = serde_json::to_value(&job).unwrap();
    for k in [
        "jobKey",
        "type",
        "processInstanceKey",
        "customHeaders",
        "tenantId",
        "processDefinitionVersion",
    ] {
        assert!(v.get(k).is_some(), "{k}");
    }
    let back: ActivatedJob = serde_json::from_value(v).unwrap();
    assert_eq!(back.job_key, job.job_key);
}

#[test]
fn problem_detail_serializes_rfc7807() {
    let v = serde_json::to_value(ProblemDetail::new(404, "NOT_FOUND", "no job")).unwrap();
    assert_eq!(v["type"], "about:blank");
    assert_eq!(v["status"], 404);
    assert_eq!(v["title"], "NOT_FOUND");
    assert_eq!(v["detail"], "no job");
    let p: ProblemDetail =
        serde_json::from_value(json!({"title":"t","status":400,"detail":"d"})).unwrap();
    assert_eq!(p.problem_type, "about:blank");
}
