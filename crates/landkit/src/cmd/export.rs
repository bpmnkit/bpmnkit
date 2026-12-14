//! `views`, `layout`, `export` (S10).

use std::fs;
use std::path::Path;

use landkit_core::views::view_graph;
use landkit_layout::{layout as run_layout, layout_json, render_svg, SvgOptions};
use serde_json::json;

use super::{fail, Ctx, Fail, Res};
use crate::cli::Export;

fn graph(a: &landkit_core::resolve::Analysis, id: &str) -> Result<landkit_core::ViewGraph, Fail> {
    view_graph(&a.model, id).ok_or_else(|| {
        let known: Vec<&str> = a.model.views.keys().map(String::as_str).collect();
        fail(
            2,
            "unknown-view",
            format!("unknown view `{id}`; views: {}", known.join(", ")),
        )
    })
}

fn write(path: &Path, text: &str) -> Result<(), Fail> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| fail(2, "io", format!("{}: {e}", dir.display())))?;
    }
    // Exports leave the workspace like stdout does, so they are redacted the same way.
    let text = landkit_core::secret::Redacted::new(text);
    crate::out::file(path, &text).map_err(|e| fail(2, "io", format!("{}: {e}", path.display())))
}

pub fn views(ctx: &Ctx) -> Res {
    let (_, a) = ctx.model()?;
    let list: Vec<_> = a
        .model
        .views
        .iter()
        .map(|(id, v)| json!({ "id": id, "title": v.title, "auto": v.auto, "elements": v.elements.len() }))
        .collect();
    let text: String = a
        .model
        .views
        .iter()
        .map(|(id, v)| {
            let kind = if v.auto { "auto" } else { "view" };
            format!("{id}\t{kind}\t{} elements\t{}\n", v.elements.len(), v.title)
        })
        .collect();
    ctx.out(&text, &json!(list));
    Ok(0)
}

/// Integer geometry; always JSON (`--json` is accepted for symmetry).
pub fn layout(ctx: &Ctx, view: &str) -> Res {
    let (_, a) = ctx.model()?;
    let g = graph(&a, view)?;
    let value = layout_json(&g, &run_layout(&g));
    super::put(&format!(
        "{}\n",
        serde_json::to_string_pretty(&value).expect("json")
    ));
    Ok(0)
}

fn file_name(view: &str, ext: &str) -> String {
    let s: String = view
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{s}.{ext}")
}

/// One file name per view id, never repeating (case-insensitively, for case-folding file
/// systems): sanitizing is lossy, so a later clash gets a `-2`, `-3`… suffix instead of
/// silently overwriting the earlier view's file.
fn unique_names<'a>(ids: impl IntoIterator<Item = &'a str>, ext: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    ids.into_iter()
        .map(|id| {
            let base = file_name(id, ext);
            let mut name = base.clone();
            let mut n = 2;
            while !seen.insert(name.to_lowercase()) {
                name = file_name(&format!("{id}-{n}"), ext);
                n += 1;
            }
            name
        })
        .collect()
}

pub fn export(ctx: &Ctx, what: Export) -> Res {
    let (_, a) = ctx.model()?;
    match what {
        Export::Json { output } => {
            let text = a.model.to_json();
            match output {
                Some(p) => write(&p, &text)?,
                None => super::put(&text),
            }
        }
        Export::Svg { view, output } => {
            let svg = |id: &str| -> Result<String, Fail> {
                let g = graph(&a, id)?;
                Ok(render_svg(
                    &g,
                    &run_layout(&g),
                    &SvgOptions { standalone: true },
                ))
            };
            match (view, output) {
                (Some(v), Some(p)) => write(&p, &svg(&v)?)?,
                (Some(v), None) => super::put(&svg(&v)?),
                (None, Some(dir)) => {
                    let ids = a.model.views.keys();
                    let names = unique_names(ids.clone().map(String::as_str), "svg");
                    for (id, name) in ids.zip(names) {
                        write(&dir.join(name), &svg(id)?)?;
                    }
                }
                (None, None) => super::put(&svg("index")?),
            }
        }
        Export::Mermaid { view, output } => {
            let text = landkit_core::mermaid::to_mermaid(&graph(&a, &view)?);
            match output {
                Some(p) => write(&p, &text)?,
                None => super::put(&text),
            }
        }
        Export::Html { output } => {
            let page = crate::html::page(&crate::html::payload(&a, false));
            match output {
                Some(p) => write(&p, &page)?,
                None => super::put(&page),
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colliding_view_ids_get_distinct_file_names() {
        let names = unique_names(["a/b", "a-b", "Shop", "shop", "plain"], "svg");
        assert_eq!(
            names,
            [
                "a-b.svg",
                "a-b-2.svg",
                "Shop.svg",
                "shop-2.svg",
                "plain.svg"
            ]
        );
    }
}
