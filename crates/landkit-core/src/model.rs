//! The resolved model: `landkit export json` (design §4), `contract.ts` on the TypeScript side.
//!
//! Output rules: camelCase keys, `None` omitted, lists always written, maps sorted by key so the
//! bytes never depend on source order ([`Model::to_json`]).

use indexmap::IndexMap;
use serde::{Deserialize, Serialize, Serializer};

use crate::diag::Diagnostic;

pub type Meta = IndexMap<String, serde_json::Value>;
/// `(file, line)` of the declaring statement; serialises as `["main.land", 6]`.
pub type Src = (String, u32);

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Group,
    Actor,
    System,
    Component,
    Store,
    Queue,
    Feature,
    /// Describes a credential a system needs; never holds its value.
    Secret,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Group,
        Kind::Actor,
        Kind::System,
        Kind::Component,
        Kind::Store,
        Kind::Queue,
        Kind::Feature,
        Kind::Secret,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Group => "group",
            Kind::Actor => "actor",
            Kind::System => "system",
            Kind::Component => "component",
            Kind::Store => "store",
            Kind::Queue => "queue",
            Kind::Feature => "feature",
            Kind::Secret => "secret",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Planned,
    #[default]
    Live,
    Deprecated,
    Retired,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Land,
    Job,
    Bpmn,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Down,
    Right,
}

fn sorted<S: Serializer, V: Serialize>(map: &IndexMap<String, V>, s: S) -> Result<S::Ok, S::Error> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    s.collect_map(entries)
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub landkit: u32,
    pub landscape: Landscape,
    #[serde(serialize_with = "sorted")]
    pub teams: IndexMap<String, Team>,
    #[serde(serialize_with = "sorted")]
    pub elements: IndexMap<String, Element>,
    pub relations: Vec<Relation>,
    #[serde(serialize_with = "sorted")]
    pub processes: IndexMap<String, Process>,
    #[serde(serialize_with = "sorted")]
    pub views: IndexMap<String, ViewDef>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Landscape {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub strict: bool,
    pub require: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    #[serde(serialize_with = "sorted")]
    pub meta: Meta,
    pub src: Src,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub kind: Kind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub children: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech: Option<String>,
    /// Effective owner: declared, else inherited from the nearest ancestor that declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The ancestor `owner` was inherited from; absent when declared on the element itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_from: Option<String>,
    pub tags: Vec<String>,
    pub status: Status,
    pub external: bool,
    pub implicit: bool,
    pub job: Vec<String>,
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// Secrets only: the element the value is stored in (resolved FQN).
    #[serde(default, rename = "in", skip_serializing_if = "Option::is_none")]
    pub stored_in: Option<String>,
    /// Secrets only: location inside the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Secrets only: environment variable or mount name the system reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// Secrets only: how and where to create the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create: Option<String>,
    /// Secrets only: rotation period such as `90d`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate: Option<String>,
    #[serde(serialize_with = "sorted")]
    pub meta: Meta,
    pub src: Src,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    /// [`relation_id`] of `from`, `to`, `label`.
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(rename = "async")]
    pub is_async: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech: Option<String>,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    /// Process id when the relation was derived from process steps (S6), not written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived: Option<String>,
    pub src: Src,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpmn: Option<BpmnRef>,
    pub steps: Vec<Step>,
    #[serde(serialize_with = "sorted")]
    pub meta: Meta,
    pub src: Src,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BpmnRef {
    /// Relative to the workspace root (the `.land` value is relative to its file).
    pub file: String,
    pub process_id: String,
    /// The file was read and holds the process; `false` until `landkit_bpmn::bind` ran.
    pub found: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// BPMN element id.
    pub element: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Position in BPMN flow order, 1-based; filled by `bind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<u32>,
    pub uses: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub origin: Origin,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ViewDef {
    pub auto: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub depth: u32,
    pub direction: Direction,
    /// Visible FQNs, filled by resolve via `views::visible`.
    pub elements: Vec<String>,
}

impl Model {
    /// Deterministic `export json` bytes: pretty, two-space indent, trailing newline.
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("model serialises");
        s.push('\n');
        s
    }

    /// The box a relation endpoint is drawn on: the nearest non-feature ancestor of a feature;
    /// any other id (structural element, `process:<id>`, unknown) is returned unchanged.
    pub fn structural<'a>(&'a self, fqn: &'a str) -> &'a str {
        let mut id = fqn;
        // A deserialized model may carry a parent cycle; bound the walk by the element count.
        for _ in 0..=self.elements.len() {
            let Some(e) = self.elements.get(id) else {
                break;
            };
            match (&e.kind, &e.parent) {
                (Kind::Feature, Some(p)) => id = p,
                _ => break,
            }
        }
        id
    }
}

/// Lowercase; every run of non-alphanumeric characters becomes one `-`; trimmed of `-`. Unicode
/// letters stay, so labels in other scripts do not all collapse to the same id.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// `"{from}->{to}"`, plus `"#{slug(label)}"` when a label exists (an empty slug adds nothing).
pub fn relation_id(from: &str, to: &str, label: Option<&str>) -> String {
    match label.map(slug).filter(|s| !s.is_empty()) {
        Some(s) => format!("{from}->{to}#{s}"),
        None => format!("{from}->{to}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_cases() {
        assert_eq!(slug("OrderPlaced"), "orderplaced");
        assert_eq!(slug("charge card"), "charge-card");
        assert_eq!(slug("  Place  order! (v2) "), "place-order-v2");
        assert_eq!(slug("Zahlung über PSP"), "zahlung-über-psp");
        assert_ne!(slug("支付"), slug("退款"));
        assert_eq!(slug("--a__b--"), "a-b");
        assert_eq!(slug("!!!"), "");
    }

    #[test]
    fn relation_ids() {
        assert_eq!(relation_id("a", "b", None), "a->b");
        assert_eq!(
            relation_id(
                "commerce.shop.api",
                "commerce.shop.events",
                Some("OrderPlaced")
            ),
            "commerce.shop.api->commerce.shop.events#orderplaced"
        );
        assert_eq!(
            relation_id("process:o2c", "wms.ship", None),
            "process:o2c->wms.ship"
        );
        assert_eq!(relation_id("a", "b", Some("…")), "a->b");
    }

    #[test]
    fn kind_names_round_trip() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
            assert_eq!(serde_json::to_value(k).unwrap(), k.as_str());
        }
        assert_eq!(Kind::parse("team"), None);
    }
}
