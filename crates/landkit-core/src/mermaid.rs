//! Mermaid flowchart export.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::graph::{VNode, ViewGraph};
use crate::model::{Direction, Kind};

/// Words Mermaid parses as syntax when they stand alone as an id.
const RESERVED: &[&str] = &[
    "end",
    "graph",
    "flowchart",
    "subgraph",
    "class",
    "classDef",
    "click",
    "style",
    "linkStyle",
    "default",
    "direction",
];

/// Mermaid-safe, unique ids: non-alphanumerics become `_`; a clash (with an earlier node or with
/// a node whose own id already looks like the suffixed form) gets a numeric suffix.
fn ids(g: &ViewGraph) -> HashMap<&str, String> {
    let mut used: HashSet<String> = HashSet::new();
    let mut out = HashMap::new();
    for n in &g.nodes {
        let mut base: String =
            n.id.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
        if RESERVED.contains(&base.as_str()) {
            base.push('_');
        }
        let mut id = base.clone();
        let mut k = 1;
        while !used.insert(id.clone()) {
            k += 1;
            id = format!("{base}_{k}");
        }
        out.insert(n.id.as_str(), id);
    }
    out
}

/// Escapes what would end a quoted label or edge text early or read as markup, via Mermaid's
/// `#code;` entities.
fn text(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '#' => o.push_str("#35;"),
            '"' => o.push_str("#quot;"),
            '<' => o.push_str("#lt;"),
            '>' => o.push_str("#gt;"),
            '&' => o.push_str("#amp;"),
            '|' => o.push_str("#124;"),
            '\n' | '\r' => o.push(' '),
            c => o.push(c),
        }
    }
    o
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
        Kind::Secret => format!("{id}{{{{\"{c}\"}}}}"),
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
        // Quoted: unquoted `()[]{}` in edge text is a Mermaid syntax error.
        let label = match (&e.label, e.count) {
            (Some(l), 1) => text(l),
            (Some(l), n) => format!("{} ×{n}", text(l)),
            (None, 1) => String::new(),
            (None, n) => format!("×{n}"),
        };
        let arrow = match (e.is_async, label.is_empty()) {
            (false, true) => "-->".to_string(),
            (false, false) => format!("-->|\"{label}\"|"),
            (true, true) => "-.->".to_string(),
            (true, false) => format!("-.->|\"{label}\"|"),
        };
        // Deserialized graphs may name an endpoint that is not a node; skip the edge, not panic.
        let (Some(from), Some(to)) = (ids.get(e.from.as_str()), ids.get(e.to.as_str())) else {
            continue;
        };
        let _ = writeln!(out, "  {from} {arrow} {to}");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(nodes: &[(&str, &str)], edge_label: &str) -> ViewGraph {
        let n = |(id, title): &(&str, &str)| {
            serde_json::json!({
                "id": id, "kind": "system", "title": title, "status": "live",
                "external": false, "implicit": false, "compound": false,
                "features": 0, "processes": 0
            })
        };
        serde_json::from_value(serde_json::json!({
            "id": "t", "title": "t", "direction": "down",
            "nodes": nodes.iter().map(n).collect::<Vec<_>>(),
            "edges": [{ "id": "e", "from": nodes[0].0, "to": nodes[1].0, "async": false,
                        "count": 1, "label": edge_label, "rels": [] }]
        }))
        .expect("graph json")
    }

    #[test]
    fn labels_are_escaped_and_ids_never_clash() {
        // `a.b` sanitises to `a_b`, which is also a real id; `end` is a Mermaid keyword.
        let g = graph(
            &[
                ("a.b", "A \"x\" <b> #1 | y"),
                ("a_b", "plain"),
                ("a-b", "c"),
                ("end", "e"),
            ],
            "say \"hi\" | now",
        );
        let m = to_mermaid(&g);
        assert!(
            m.contains("a_b[\"A #quot;x#quot; #lt;b#gt; #35;1 #124; y\"]"),
            "{m}"
        );
        assert!(
            m.contains("a_b_2[\"plain\"]") && m.contains("a_b_3[\"c\"]"),
            "{m}"
        );
        assert!(m.contains("end_[\"e\"]"), "{m}");
        assert!(m.contains("-->|\"say #quot;hi#quot; #124; now\"|"), "{m}");
        let m = to_mermaid(&graph(
            &[("a", "A"), ("b", "B")],
            "place order (v2) [x] {y}",
        ));
        assert!(m.contains("-->|\"place order (v2) [x] {y}\"|"), "{m}");
    }
}
