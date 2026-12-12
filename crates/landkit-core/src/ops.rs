//! Edit operations: one JSON line each for `landkit apply` and the `land_edit` MCP tool.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// Values are a string, bool, number or list of strings; key `meta.k` sets meta key `k`.
pub type Props = IndexMap<String, serde_json::Value>;

/// `id` of `Set`/`Unset`: an element FQN, a team id, `process:<id>` or a relation id.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
// A misspelled field must error: dropped, `target` for `targets` would delete a whole step.
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum EditOp {
    /// `kind`: an element kind, `team` or `process`.
    Add {
        kind: String,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
        props: Props,
    },
    Set {
        id: String,
        props: Props,
    },
    Unset {
        id: String,
        keys: Vec<String>,
    },
    Connect {
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
        props: Props,
    },
    Disconnect {
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Link {
        process: String,
        element: String,
        targets: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// `targets: None` removes the whole step.
    Unlink {
        process: String,
        element: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<Vec<String>>,
    },
    Rename {
        id: String,
        to: String,
    },
    /// `parent: None` moves to the root.
    Move {
        id: String,
        parent: Option<String>,
    },
    Remove {
        id: String,
        #[serde(default)]
        cascade: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: [&str; 10] = [
        r#"{"op":"add","kind":"component","id":"shop.cart","title":"Cart","props":{"tech":"Rust","tags":["pci"],"meta.tier":1}}"#,
        r#"{"op":"set","id":"shop.api->psp#charge-card","props":{"async":true}}"#,
        r#"{"op":"unset","id":"shop","keys":["owner","meta.sunset"]}"#,
        r#"{"op":"connect","from":"shop.api","to":"psp","label":"refund","props":{"tech":"REST"}}"#,
        r#"{"op":"disconnect","from":"shop.web","to":"shop.api"}"#,
        r#"{"op":"link","process":"order-to-cash","element":"Task_Ship","targets":["wms.ship"],"note":"via WMS"}"#,
        r#"{"op":"unlink","process":"order-to-cash","element":"Task_Review","targets":["backoffice"]}"#,
        r#"{"op":"rename","id":"shop.db","to":"shop.orders"}"#,
        r#"{"op":"move","id":"psp","parent":null}"#,
        r#"{"op":"remove","id":"shop.web","cascade":true}"#,
    ];

    #[test]
    fn every_variant_round_trips() {
        for line in LINES {
            let op: EditOp = serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(serde_json::to_string(&op).unwrap(), line);
        }
    }

    #[test]
    fn optional_fields_default() {
        let op: EditOp = serde_json::from_str(r#"{"op":"remove","id":"x"}"#).unwrap();
        assert_eq!(
            op,
            EditOp::Remove {
                id: "x".into(),
                cascade: false
            }
        );
        let op: EditOp = serde_json::from_str(r#"{"op":"add","kind":"team","id":"ops"}"#).unwrap();
        assert!(matches!(op, EditOp::Add { title: None, ref props, .. } if props.is_empty()));
        let op: EditOp = serde_json::from_str(r#"{"op":"move","id":"x"}"#).unwrap();
        assert_eq!(
            op,
            EditOp::Move {
                id: "x".into(),
                parent: None
            }
        );
    }

    #[test]
    fn unknown_fields_are_rejected_for_every_variant() {
        for line in LINES {
            let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
            v["typo"] = true.into();
            assert!(serde_json::from_value::<EditOp>(v).is_err(), "{line}");
        }
        let e = serde_json::from_str::<EditOp>(
            r#"{"op":"unlink","process":"p","element":"e","target":["x"]}"#,
        )
        .unwrap_err();
        assert!(e.to_string().contains("target"), "{e}");
    }

    #[test]
    fn unknown_op_is_rejected() {
        assert!(serde_json::from_str::<EditOp>(r#"{"op":"delete","id":"x"}"#).is_err());
    }
}
