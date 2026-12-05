pub use bpmnkit_c8_types::process_instances::*;

/// Reebe-side filter check, kept out of the shared wire-type crate.
pub trait ProcessInstanceFilterExt {
    fn matches(&self, pi: &reebe_db::state::process_instances::ProcessInstance) -> bool;
}

impl ProcessInstanceFilterExt for ProcessInstanceFilter {
    /// The non-key filters, for an instance fetched by key.
    fn matches(&self, pi: &reebe_db::state::process_instances::ProcessInstance) -> bool {
        let eq = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w == have);
        eq(&self.state, &pi.state)
            && eq(&self.bpmn_process_id, &pi.bpmn_process_id)
            && eq(&self.tenant_id, &pi.tenant_id)
    }
}

pub fn process_instance_dto_from(
    pi: reebe_db::state::process_instances::ProcessInstance,
) -> ProcessInstanceDto {
    {
        ProcessInstanceDto {
            process_instance_key: pi.key.to_string(),
            process_definition_key: pi.process_definition_key.to_string(),
            process_definition_id: pi.bpmn_process_id.clone(),
            bpmn_process_id: pi.bpmn_process_id,
            version: pi.version,
            state: pi.state,
            start_date: pi.start_date.to_rfc3339(),
            end_date: pi.end_date.map(|d| d.to_rfc3339()),
            tenant_id: pi.tenant_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_accepts_the_camunda_8_v2_process_definition_id() {
        for field in ["processDefinitionId", "bpmnProcessId"] {
            let req: CreateProcessInstanceRequest =
                serde_json::from_value(serde_json::json!({ field: "order" })).unwrap();
            assert_eq!(req.bpmn_process_id.as_deref(), Some("order"), "{field}");
        }
    }

    fn instance(key: i64, state: &str) -> reebe_db::state::process_instances::ProcessInstance {
        reebe_db::state::process_instances::ProcessInstance {
            key,
            partition_id: 1,
            process_definition_key: 7,
            bpmn_process_id: "order".into(),
            version: 1,
            state: state.into(),
            start_date: chrono::Utc::now(),
            end_date: None,
            parent_process_instance_key: None,
            parent_element_instance_key: None,
            root_process_instance_key: key,
            tenant_id: "<default>".into(),
        }
    }

    #[test]
    fn search_filter_accepts_the_camunda_8_v2_names() {
        let f: ProcessInstanceFilter = serde_json::from_value(serde_json::json!({
            "processDefinitionId": "order", "processInstanceKey": "42"
        }))
        .unwrap();
        assert_eq!(f.bpmn_process_id.as_deref(), Some("order"));
        assert_eq!(f.instance_key(), Ok(Some(42)));
    }

    #[test]
    fn search_filter_matches_other_fields_of_a_keyed_instance() {
        let f = ProcessInstanceFilter {
            state: Some("ACTIVE".into()),
            ..Default::default()
        };
        assert!(f.matches(&instance(1, "ACTIVE")));
        assert!(!f.matches(&instance(1, "COMPLETED")));
        let f = ProcessInstanceFilter {
            bpmn_process_id: Some("other".into()),
            ..Default::default()
        };
        assert!(!f.matches(&instance(1, "ACTIVE")));
    }

    #[test]
    fn dto_carries_the_camunda_8_v2_process_definition_id() {
        let v = serde_json::to_value(process_instance_dto_from(instance(1, "ACTIVE"))).unwrap();
        assert_eq!(v["processDefinitionId"], "order");
        assert_eq!(v["bpmnProcessId"], "order");
    }
}
