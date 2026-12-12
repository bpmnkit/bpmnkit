//! View graph: the visible nodes and (lifted, merged) edges of one view; input to layout and SVG.

use serde::{Deserialize, Serialize};

use crate::model::{Direction, Kind, Status};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ViewGraph {
    pub id: String,
    pub title: String,
    pub direction: Direction,
    /// Parents before children, then source order.
    pub nodes: Vec<VNode>,
    pub edges: Vec<VEdge>,
}

/// Features are never nodes; they count into `features` of their parent. Process views draw no
/// process node.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VNode {
    pub id: String,
    /// Visible parent, when it is a node of this view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub kind: Kind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub status: Status,
    pub external: bool,
    pub implicit: bool,
    /// Drawn expanded, with its visible children inside.
    pub compound: bool,
    /// View opened by double-click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<String>,
    pub features: u32,
    pub processes: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VEdge {
    /// The relation id, or `"{from}=>{to}"` when lifted or merged.
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// True only when every merged relation is async.
    #[serde(rename = "async")]
    pub is_async: bool,
    pub count: u32,
    /// Ids of the model relations drawn by this edge.
    pub rels: Vec<String>,
}

/// Id of a lifted or merged edge.
pub fn lifted_edge_id(from: &str, to: &str) -> String {
    format!("{from}=>{to}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_json_uses_async_key() {
        let e = VEdge {
            id: lifted_edge_id("shop", "psp"),
            from: "shop".into(),
            to: "psp".into(),
            label: None,
            is_async: false,
            count: 2,
            rels: vec!["shop.api->psp".into(), "shop.web->psp".into()],
        };
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(
            json,
            r#"{"id":"shop=>psp","from":"shop","to":"psp","async":false,"count":2,"rels":["shop.api->psp","shop.web->psp"]}"#
        );
        assert_eq!(serde_json::from_str::<VEdge>(&json).unwrap(), e);
    }
}
