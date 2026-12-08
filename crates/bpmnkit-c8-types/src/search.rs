//! Generic search request/response of the C8 REST v2 `.../search` endpoints and the result items
//! a compiled app serves (process definitions, instances, element instances, variables,
//! incidents, jobs). Every request field is optional so `{}` and an empty body both work.
//! Absent optional result fields are omitted, so `$exists` filters see them as missing.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    /// Field name to a scalar (equality) or an operator object (`$eq`, `$neq`, `$in`, `$exists`,
    /// `$like`, `$gt`, `$gte`, `$lt`, `$lte`).
    pub filter: Option<Map<String, Value>>,
    pub page: Option<SearchPage>,
    pub sort: Option<Vec<SortRequest>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchPage {
    pub from: Option<i64>,
    pub limit: Option<i64>,
    /// An `endCursor` of an earlier result: continue after it.
    pub after: Option<String>,
    /// A `startCursor`: the page that ends before it.
    pub before: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SortRequest {
    pub field: String,
    /// `ASC` (default) or `DESC`.
    #[serde(default)]
    pub order: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult<T> {
    pub items: Vec<T>,
    pub page: SearchPageResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPageResult {
    /// Matches before paging.
    pub total_items: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDefinitionResult {
    pub process_definition_key: String,
    pub process_definition_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub version: i32,
    pub resource_name: String,
    pub tenant_id: String,
    /// The definition hash of the compiled process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInstanceResult {
    pub process_instance_key: String,
    pub process_definition_key: String,
    pub process_definition_id: String,
    pub process_definition_name: String,
    pub process_definition_version: i32,
    pub state: String,
    pub start_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    pub has_incident: bool,
    pub tenant_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementInstanceResult {
    pub element_instance_key: String,
    pub process_instance_key: String,
    pub process_definition_key: String,
    pub process_definition_id: String,
    pub element_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_name: Option<String>,
    /// C8's field name; `element_type` carries the same value for clients that read that one.
    #[serde(rename = "type")]
    pub type_: String,
    pub element_type: String,
    pub state: String,
    pub start_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    pub has_incident: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incident_key: Option<String>,
    pub tenant_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableResult {
    pub variable_key: String,
    pub name: String,
    /// JSON-encoded, as in C8.
    pub value: String,
    pub process_instance_key: String,
    pub scope_key: String,
    pub tenant_id: String,
    pub is_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncidentResult {
    pub incident_key: String,
    pub process_definition_key: String,
    pub process_definition_id: String,
    pub process_instance_key: String,
    pub element_instance_key: String,
    pub element_id: String,
    pub error_type: String,
    pub error_message: String,
    pub state: String,
    pub creation_time: String,
    pub tenant_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    pub job_key: String,
    #[serde(rename = "type")]
    pub type_: String,
    /// `CREATED` for pending and activated jobs alike: C8 has no activated state.
    pub state: String,
    pub process_instance_key: String,
    pub process_definition_id: String,
    pub process_definition_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_id: Option<String>,
    pub retries: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<String>,
    pub tenant_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_parses() {
        let q: SearchQuery = serde_json::from_str("{}").unwrap();
        assert!(q.filter.is_none() && q.page.is_none() && q.sort.is_none());
    }

    #[test]
    fn query_and_result_wire_format() {
        let q: SearchQuery = serde_json::from_str(
            r#"{"filter":{"state":"ACTIVE"},"page":{"from":2,"limit":5,"after":"7"},"sort":[{"field":"startDate","order":"DESC"}]}"#,
        )
        .unwrap();
        assert_eq!(q.page.unwrap().after.as_deref(), Some("7"));
        let r = SearchResult {
            items: vec![1],
            page: SearchPageResult {
                total_items: 1,
                start_cursor: None,
                end_cursor: Some("1".into()),
            },
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"items":[1],"page":{"totalItems":1,"endCursor":"1"}}"#
        );
    }

    #[test]
    fn element_instance_has_type_and_element_type() {
        let e = ElementInstanceResult {
            element_instance_key: "1".into(),
            process_instance_key: "2".into(),
            process_definition_key: "3".into(),
            process_definition_id: "p".into(),
            element_id: "a".into(),
            element_name: None,
            type_: "USER_TASK".into(),
            element_type: "USER_TASK".into(),
            state: "ACTIVE".into(),
            start_date: "x".into(),
            end_date: None,
            has_incident: false,
            incident_key: None,
            tenant_id: "<default>".into(),
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["type"], v["elementType"]);
        assert!(v.get("endDate").is_none());
    }
}
