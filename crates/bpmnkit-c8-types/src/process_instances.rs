use crate::page::PageRequest;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProcessInstanceRequest {
    /// Camunda 8 v2 calls it `processDefinitionId`; `bpmnProcessId` is the older name.
    #[serde(alias = "processDefinitionId")]
    pub bpmn_process_id: Option<String>,
    pub process_definition_key: Option<String>,
    pub version: Option<i32>,
    pub variables: Option<serde_json::Value>,
    pub tenant_id: Option<String>,
    pub start_instructions: Option<Vec<serde_json::Value>>,
    pub operation_reference: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProcessInstanceResponse {
    pub process_instance_key: String,
    pub process_definition_key: String,
    pub bpmn_process_id: String,
    pub version: i32,
    pub tenant_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProcessInstancesRequest {
    pub filter: Option<ProcessInstanceFilter>,
    pub sort: Option<Vec<serde_json::Value>>,
    pub page: Option<PageRequest>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInstanceFilter {
    pub state: Option<String>,
    #[serde(alias = "processDefinitionId")]
    pub bpmn_process_id: Option<String>,
    pub process_instance_key: Option<String>,
    pub tenant_id: Option<String>,
}

impl ProcessInstanceFilter {
    /// `processInstanceKey`, parsed; the repository search has no key column filter.
    pub fn instance_key(&self) -> Result<Option<i64>, String> {
        self.process_instance_key
            .as_deref()
            .map(|k| {
                k.parse()
                    .map_err(|_| format!("Invalid processInstanceKey: {k}"))
            })
            .transpose()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInstanceDto {
    pub process_instance_key: String,
    pub process_definition_key: String,
    pub process_definition_id: String,
    /// Older name of `processDefinitionId`, kept for existing clients.
    pub bpmn_process_id: String,
    pub version: i32,
    pub state: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub tenant_id: String,
}
