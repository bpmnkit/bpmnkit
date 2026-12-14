//! `bpmn links` and `bpmn scan` (S10).

use std::fs;

use serde_json::json;

use super::{fail, Ctx, Res};
use crate::cli::Bpmn;
use crate::load::find_files;

pub fn run(ctx: &Ctx, what: Bpmn) -> Res {
    let (_, a) = ctx.model()?;
    match what {
        Bpmn::Links { file, process } => {
            let rel = file
                .strip_prefix(&format!("{}/", ctx.root.display()))
                .unwrap_or(&file)
                .trim_start_matches("./")
                .to_string();
            let path =
                crate::load::confine(&ctx.root, &rel, false).map_err(|m| fail(2, "path", m))?;
            let xml =
                fs::read_to_string(path).map_err(|e| fail(2, "io", format!("{file}: {e}")))?;
            let v = landkit_bpmn::links::links_for(&a.model, &rel, &xml, process.as_deref());
            super::put(&format!(
                "{}\n",
                serde_json::to_string_pretty(&v).expect("json")
            ));
        }
        Bpmn::Scan => {
            let paths = find_files(&ctx.root, ".bpmn").map_err(|e| fail(2, "io", e.to_string()))?;
            let files: Vec<(String, String)> = paths
                .into_iter()
                .filter_map(|p| {
                    crate::load::confine(&ctx.root, &p, false)
                        .ok()
                        .and_then(|f| fs::read_to_string(f).ok())
                        .map(|t| (p, t))
                })
                .collect();
            let text = landkit_bpmn::scan::scan(&a.model, &files);
            ctx.out(&text, &json!({ "text": text }));
        }
    }
    Ok(0)
}
