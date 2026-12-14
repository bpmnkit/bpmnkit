//! `export html` page and the viewer payload (S11, plan §2.7).

use landkit_core::resolve::Analysis;
use landkit_core::views::view_graph;
use landkit_layout::{layout, render_svg, SvgOptions, VIEW_CSS};
use serde_json::{json, Map, Value};

const VIEWER_JS: &str = include_str!("../assets/viewer.js");
const VIEWER_CSS: &str = include_str!("../assets/viewer.css");

/// The `Payload` of the viewer: model plus every view as pre-rendered SVG, redacted, so the
/// viewer only ever renders masked credentials.
pub fn payload(a: &Analysis, live: bool) -> Value {
    let mut views = Map::new();
    for id in a.model.views.keys() {
        let Some(g) = view_graph(&a.model, id) else {
            continue;
        };
        let svg = render_svg(&g, &layout(&g), &SvgOptions { standalone: false });
        views.insert(
            id.clone(),
            json!({
                "title": g.title,
                "svg": svg,
                "nodes": g.nodes.iter().map(|n| &n.id).collect::<Vec<_>>(),
                "edges": g.edges.iter()
                    .map(|e| json!({ "id": e.id, "from": e.from, "to": e.to, "rels": e.rels }))
                    .collect::<Vec<_>>(),
            }),
        );
    }
    let mut p = json!({
        "landkit": 1,
        "live": live,
        "model": serde_json::to_value(&a.model).expect("model"),
        "views": views,
    });
    landkit_core::secret::redact_value(&mut p);
    p
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Payload JSON safe inside `<script>`: `<` becomes `<` (valid only inside strings, and
/// JSON has no `<` outside them), so no title can write `</script>`.
pub fn payload_json(p: &Value) -> String {
    serde_json::to_string(p)
        .expect("json")
        .replace('<', "\\u003c")
}

/// One self-contained page; byte-stable for the same payload.
pub fn page(p: &Value) -> String {
    let title = p["model"]["landscape"]["title"]
        .as_str()
        .filter(|t| !t.is_empty())
        .unwrap_or("landkit");
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n\
<style>\n{VIEWER_CSS}\n</style>\n<style>\n{VIEW_CSS}\n</style>\n</head>\n<body>\n\
<div id=\"lk-app\"></div>\n\
<script type=\"application/json\" id=\"lk-data\">{}</script>\n\
<script>\n{VIEWER_JS}\n</script>\n</body>\n</html>\n",
        esc(title),
        payload_json(p)
    )
}

#[cfg(test)]
mod tests {
    /// stdout and HTTP bodies are redacted whole, page included: the bundle must hold nothing
    /// the detector would mask, or the page would break.
    #[test]
    fn viewer_bundle_survives_redaction() {
        for asset in [super::VIEWER_JS, super::VIEWER_CSS] {
            assert_eq!(landkit_core::secret::credential_ranges(asset), []);
        }
    }
}
