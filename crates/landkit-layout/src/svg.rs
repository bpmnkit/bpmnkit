//! SVG of one view, to the contract of plan §2.7: same input gives the same bytes, integers only.

use std::collections::HashMap;
use std::fmt::Write;

use landkit_core::{VEdge, VNode, ViewGraph};
use serde_json::{json, Value};

use crate::css::VIEW_CSS;
use crate::geometry::{EdgePath, Layout, NodeBox};
use crate::shapes;
use crate::text::{chars_fit, clamp_label, wrap};

#[derive(Clone, Copy, Debug, Default)]
pub struct SvgOptions {
    /// True: `xmlns` and `<style>VIEW_CSS</style>` inside the svg (a file of its own).
    pub standalone: bool,
}

const PAD_X: i32 = 16;
const TITLE_STEP: i32 = 18;
const LINE_STEP: i32 = 16;

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn depth(n: &VNode, by_id: &HashMap<&str, &VNode>) -> usize {
    let (mut d, mut cur) = (0, n);
    while let Some(p) = cur.parent.as_deref().and_then(|p| by_id.get(p)) {
        d += 1;
        cur = p;
    }
    d
}

fn title_lines(n: &VNode, w: i32) -> Vec<String> {
    if n.compound {
        return vec![clamp_to(&n.title, chars_fit(w - 2 * PAD_X, 12))];
    }
    wrap(&n.title, chars_fit(w - 2 * PAD_X, 16), 2)
}

fn clamp_to(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut o: String = s.chars().take(max.saturating_sub(1)).collect();
    o.push('…');
    o
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn foot(n: &VNode) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(o) = &n.owner {
        parts.push(o.clone());
    }
    if n.features > 0 {
        parts.push(plural(n.features, "feature", "features"));
    }
    if n.processes > 0 {
        parts.push(plural(n.processes, "process", "processes"));
    }
    parts.join(" · ")
}

fn tspans(lines: &[String], x: i32, step: i32) -> String {
    let mut s = String::new();
    for (i, l) in lines.iter().enumerate() {
        let dy = if i == 0 { 0 } else { step };
        let _ = write!(s, "<tspan x=\"{x}\" dy=\"{dy}\">{}</tspan>", esc(l));
    }
    s
}

fn node_classes(n: &VNode, compound: bool) -> String {
    let mut c = String::from("lk-node");
    if compound {
        c.push_str(" lk-compound");
    }
    let _ = write!(
        c,
        " lk-kind-{} lk-status-{}",
        n.kind.as_str(),
        status_str(n)
    );
    if n.external {
        c.push_str(" lk-external");
    }
    if n.implicit {
        c.push_str(" lk-implicit");
    }
    c
}

fn status_str(n: &VNode) -> String {
    // Serialises to the lowercase name, the one source of status spellings.
    serde_json::to_value(n.status)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn node_open(n: &VNode, compound: bool) -> String {
    let drill = n
        .drill
        .as_deref()
        .map(|d| format!(" data-drill=\"{}\"", esc(d)))
        .unwrap_or_default();
    format!(
        "<g class=\"{}\" data-id=\"{}\" data-kind=\"{}\" data-owner=\"{}\"{drill} tabindex=\"0\" role=\"button\" aria-label=\"{} {}\">",
        node_classes(n, compound),
        esc(&n.id),
        n.kind.as_str(),
        esc(n.owner.as_deref().unwrap_or("")),
        n.kind.as_str(),
        esc(&n.title),
    )
}

fn compound_svg(n: &VNode, b: &NodeBox) -> String {
    let tx = b.x + PAD_X;
    let mut s = node_open(n, true);
    s.push_str(&shapes::compound(b.x, b.y, b.w, b.h));
    let _ = write!(
        s,
        "<text class=\"lk-eyebrow\" x=\"{tx}\" y=\"{}\">{}</text><text class=\"lk-title\" x=\"{tx}\" y=\"{}\">{}</text></g>",
        b.y + 16,
        n.kind.as_str().to_uppercase(),
        b.y + 32,
        tspans(&title_lines(n, b.w), tx, TITLE_STEP),
    );
    s
}

fn leaf_svg(n: &VNode, b: &NodeBox) -> String {
    let tx = b.x + PAD_X;
    let fit = |px| chars_fit(b.w - 2 * PAD_X, px);
    let title = title_lines(n, b.w);
    let mut y = b.y + 42 + TITLE_STEP * (title.len().max(1) as i32 - 1);
    let title_y = b.y + 42;
    let foot_y = b.y + b.h - 12;

    let (tech_y, tech) = (
        y + LINE_STEP,
        n.tech.as_deref().map(|t| clamp_to(t, fit(11))),
    );
    if tech.is_some() {
        y += LINE_STEP;
    }
    let desc_y = y + LINE_STEP;
    let room = ((foot_y - LINE_STEP - desc_y) / LINE_STEP + 1).clamp(0, 3) as usize;
    let desc = n
        .desc
        .as_deref()
        .map(|d| wrap(d, fit(12), room))
        .unwrap_or_default();

    let mut s = node_open(n, false);
    s.push_str(&shapes::shape(n.kind, b.x, b.y, b.w, b.h));
    let _ = write!(
        s,
        "<text class=\"lk-eyebrow\" x=\"{tx}\" y=\"{}\">{}</text>\
<text class=\"lk-title\" x=\"{tx}\" y=\"{title_y}\">{}</text>\
<text class=\"lk-tech\" x=\"{tx}\" y=\"{tech_y}\">{}</text>\
<text class=\"lk-desc\" x=\"{tx}\" y=\"{desc_y}\">{}</text>\
<text class=\"lk-foot\" x=\"{tx}\" y=\"{foot_y}\">{}</text></g>",
        b.y + 20,
        n.kind.as_str().to_uppercase(),
        tspans(&title, tx, TITLE_STEP),
        esc(tech.as_deref().unwrap_or("")),
        tspans(&desc, tx, LINE_STEP),
        esc(&clamp_to(&foot(n), fit(10))),
    );
    s
}

fn label_text(e: &VEdge, label: &str) -> String {
    let mut t = clamp_label(label);
    if e.count > 1 {
        let _ = write!(t, "{}×{}", if t.is_empty() { "" } else { " " }, e.count);
    }
    t
}

fn edge_svg(e: &VEdge, p: Option<&EdgePath>, marker: &str) -> String {
    let mut c = String::from("lk-edge");
    if e.is_async {
        c.push_str(" lk-async");
    }
    let mut s = format!(
        "<g class=\"{c}\" data-id=\"{}\" data-from=\"{}\" data-to=\"{}\" data-count=\"{}\">",
        esc(&e.id),
        esc(&e.from),
        esc(&e.to),
        e.count
    );
    if let Some(p) = p.filter(|p| p.points.len() >= 2) {
        let d: Vec<String> = p
            .points
            .iter()
            .enumerate()
            .map(|(i, (x, y))| format!("{}{x} {y}", if i == 0 { "M" } else { "L" }))
            .collect();
        let d = d.join(" ");
        let _ = write!(
            s,
            "<path class=\"lk-edge-line\" d=\"{d}\" marker-end=\"url(#{marker})\"/><path class=\"lk-edge-hit\" d=\"{d}\"/>"
        );
        if let (Some(l), Some(label)) = (p.label, edge_label(e)) {
            let _ = write!(
                s,
                "<g class=\"lk-edge-label\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\"/><text x=\"{}\" y=\"{}\">{}</text></g>",
                l.x, l.y, l.w, l.h, l.x + l.w / 2, l.y + 14, esc(&label_text(e, &label))
            );
        }
    }
    s.push_str("</g>");
    s
}

/// Label shown on an edge: its own, or just the merged count.
fn edge_label(e: &VEdge) -> Option<String> {
    match (&e.label, e.count) {
        (Some(l), _) => Some(l.clone()),
        (None, n) if n > 1 => Some(String::new()),
        _ => None,
    }
}

pub fn render_svg(g: &ViewGraph, l: &Layout, opts: &SvgOptions) -> String {
    let boxes: HashMap<&str, &NodeBox> = l.nodes.iter().map(|b| (b.id.as_str(), b)).collect();
    let paths: HashMap<&str, &EdgePath> = l.edges.iter().map(|p| (p.id.as_str(), p)).collect();
    let by_id: HashMap<&str, &VNode> = g.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let marker = format!("lk-arrow-{}", slug(&g.id));

    let mut o = String::new();
    let xmlns = if opts.standalone {
        "xmlns=\"http://www.w3.org/2000/svg\" "
    } else {
        ""
    };
    let _ = writeln!(
        o,
        "<svg {xmlns}class=\"lk-view\" data-view=\"{}\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" role=\"img\" aria-label=\"{}\">",
        esc(&g.id),
        esc(&g.title),
        w = l.width,
        h = l.height
    );
    if opts.standalone {
        let _ = writeln!(o, "<style>{VIEW_CSS}</style>");
    }
    let _ = writeln!(
        o,
        "<defs><marker id=\"{marker}\" viewBox=\"0 0 8 8\" refX=\"8\" refY=\"4\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\"><path d=\"M0 0 L8 4 L0 8 Z\"/></marker></defs>"
    );

    let mut compounds: Vec<(usize, &VNode)> = g
        .nodes
        .iter()
        .filter(|n| n.compound)
        .map(|n| (depth(n, &by_id), n))
        .collect();
    compounds.sort_by_key(|(d, _)| *d); // stable: source order inside a depth
    o.push_str("<g class=\"lk-compounds\">");
    if !compounds.is_empty() {
        o.push('\n');
    }
    for (_, n) in &compounds {
        if let Some(b) = boxes.get(n.id.as_str()) {
            o.push_str(&compound_svg(n, b));
            o.push('\n');
        }
    }
    o.push_str("</g>\n<g class=\"lk-edges\">\n");
    for e in &g.edges {
        o.push_str(&edge_svg(e, paths.get(e.id.as_str()).copied(), &marker));
        o.push('\n');
    }
    o.push_str("</g>\n<g class=\"lk-nodes\">\n");
    for n in g.nodes.iter().filter(|n| !n.compound) {
        if let Some(b) = boxes.get(n.id.as_str()) {
            o.push_str(&leaf_svg(n, b));
            o.push('\n');
        }
    }
    o.push_str("</g>\n</svg>\n");
    o
}

/// Geometry for `landkit layout <view> --json` (design §4): integers only.
pub fn layout_json(g: &ViewGraph, l: &Layout) -> Value {
    let boxes: HashMap<&str, &NodeBox> = l.nodes.iter().map(|b| (b.id.as_str(), b)).collect();
    let paths: HashMap<&str, &EdgePath> = l.edges.iter().map(|p| (p.id.as_str(), p)).collect();
    let nodes: Vec<Value> = g
        .nodes
        .iter()
        .filter_map(|n| {
            let b = boxes.get(n.id.as_str())?;
            Some(json!({ "id": n.id, "x": b.x, "y": b.y, "w": b.w, "h": b.h, "lines": title_lines(n, b.w) }))
        })
        .collect();
    let edges: Vec<Value> = g
        .edges
        .iter()
        .filter_map(|e| {
            let p = paths.get(e.id.as_str())?;
            let label = match (p.label, edge_label(e)) {
                (Some(b), Some(t)) => {
                    json!({ "x": b.x, "y": b.y, "w": b.w, "h": b.h, "text": label_text(e, &t) })
                }
                _ => Value::Null,
            };
            Some(json!({ "id": e.id, "points": p.points, "label": label, "count": e.count }))
        })
        .collect();
    json!({ "view": g.id, "width": l.width, "height": l.height, "nodes": nodes, "edges": edges })
}
