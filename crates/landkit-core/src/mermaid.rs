//! Mermaid flowchart export.

use std::collections::HashMap;
use std::fmt::Write;

use crate::graph::{VNode, ViewGraph};
use crate::model::{Direction, Kind};

/// Mermaid-safe, unique ids: non-alphanumerics become `_`; a clash gets a numeric suffix.
fn ids(g: &ViewGraph) -> HashMap<&str, String> {
    let mut used: HashMap<String, u32> = HashMap::new();
    let mut out = HashMap::new();
    for n in &g.nodes {
        let base: String =
            n.id.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
        let c = used.entry(base.clone()).or_insert(0);
        *c += 1;
        out.insert(
            n.id.as_str(),
            if *c == 1 { base } else { format!("{base}_{c}") },
        );
    }
    out
}

fn text(s: &str) -> String {
    s.replace('"', "#quot;")
}

fn caption(n: &VNode) -> String {
    match &n.tech {
        Some(t) => format!("{}<br/>[{}]", text(&n.title), text(t)),
        None => text(&n.title),
    }
}

fn shape(n: &VNode, id: &str) -> String {
    let c = caption(n);
    match n.kind {
        Kind::Actor => format!("{id}([\"{c}\"])"),
        Kind::Store => format!("{id}[(\"{c}\")]"),
        Kind::Queue => format!("{id}[[\"{c}\"]]"),
        _ => format!("{id}[\"{c}\"]"),
    }
}

fn emit(
    g: &ViewGraph,
    ids: &HashMap<&str, String>,
    at: Option<&str>,
    depth: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(depth);
    for n in g.nodes.iter().filter(|n| n.parent.as_deref() == at) {
        let id = &ids[n.id.as_str()];
        if n.compound {
            let _ = writeln!(out, "{pad}subgraph {id}[\"{}\"]", text(&n.title));
            emit(g, ids, Some(&n.id), depth + 1, out);
            let _ = writeln!(out, "{pad}end");
        } else {
            let _ = writeln!(out, "{pad}{}", shape(n, id));
        }
    }
}

/// A `flowchart` for places that render Mermaid: compound nodes are subgraphs, async edges are
/// dotted, merged edges carry their count.
pub fn to_mermaid(g: &ViewGraph) -> String {
    let dir = match g.direction {
        Direction::Down => "TD",
        Direction::Right => "LR",
    };
    let ids = ids(g);
    let mut out = format!("flowchart {dir}\n");
    emit(g, &ids, None, 1, &mut out);
    for e in &g.edges {
        let label = match (&e.label, e.count) {
            (Some(l), 1) => text(l),
            (Some(l), n) => format!("{} ×{n}", text(l)),
            (None, 1) => String::new(),
            (None, n) => format!("×{n}"),
        };
        let arrow = match (e.is_async, label.is_empty()) {
            (false, true) => "-->".to_string(),
            (false, false) => format!("-->|{label}|"),
            (true, true) => "-.->".to_string(),
            (true, false) => format!("-.->|{label}|"),
        };
        let _ = writeln!(
            out,
            "  {} {arrow} {}",
            ids[e.from.as_str()],
            ids[e.to.as_str()]
        );
    }
    let external: Vec<&str> = g
        .nodes
        .iter()
        .filter(|n| n.external && !n.compound)
        .map(|n| ids[n.id.as_str()].as_str())
        .collect();
    if !external.is_empty() {
        out.push_str("  classDef external stroke-dasharray: 4 3\n");
        let _ = writeln!(out, "  class {} external", external.join(","));
    }
    out
}
