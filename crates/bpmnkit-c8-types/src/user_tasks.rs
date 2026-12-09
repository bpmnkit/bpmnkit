use crate::page::PageRequest;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchUserTasksRequest {
    pub filter: Option<UserTaskFilter>,
    pub sort: Option<Vec<serde_json::Value>>,
    pub page: Option<PageRequest>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserTaskFilter {
    pub state: Option<String>,
    pub assignee: Option<String>,
    pub process_instance_key: Option<String>,
    pub tenant_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteUserTaskRequest {
    pub variables: Option<serde_json::Value>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignUserTaskRequest {
    pub assignee: Option<String>,
    pub allow_override: Option<bool>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserTaskDto {
    pub user_task_key: String,
    pub process_instance_key: String,
    pub element_instance_key: String,
    pub process_definition_key: String,
    pub bpmn_process_id: String,
    pub element_id: String,
    pub state: String,
    pub assignee: Option<String>,
    pub form_key: Option<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub tenant_id: String,
}
