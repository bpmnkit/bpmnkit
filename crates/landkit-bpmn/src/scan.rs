//! `bpmn scan`: suggested `process` blocks (S6).

use bpmnkit_bpmn::parse_bpmn;
use landkit_core::edit::place;
use landkit_core::model::{slug, Model};

use crate::{job_map, link, tasks};

/// `.land` text with one `process` block per BPMN process the model does not declare yet. Each
/// block lists the tasks as comments, with the targets job types and `landkit:uses` already
/// give; files that do not parse are skipped. Paths are relative to the workspace root, where the
/// text is meant to go.
pub fn scan(model: &Model, files: &[(String, String)]) -> String {
    let jobs = job_map(model);
    let mut used: Vec<String> = model.processes.keys().cloned().collect();
    let mut out = String::new();
    for (path, xml) in files {
        let Ok(def) = parse_bpmn(xml) else { continue };
        for p in &def.processes {
            let declared = model.processes.values().any(|d| {
                d.bpmn
                    .as_ref()
                    .is_some_and(|b| &b.file == path && b.process_id == p.id)
            });
            if declared {
                continue;
            }
            let title = p.name.clone().unwrap_or_else(|| p.id.clone());
            let base = [slug(&title), slug(&p.id)]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_else(|| "process".into());
            let mut id = base.clone();
            let mut n = 2;
            while used.contains(&id) {
                id = format!("{base}-{n}");
                n += 1;
            }
            used.push(id.clone());
            if !out.is_empty() {
                out.push('\n');
            }
            out += &format!(
                "process {id} {} {{\n  bpmn: {}\n",
                place::quote(&title),
                place::scalar_text(&format!("{path}#{}", p.id)),
            );
            for t in tasks(p).iter().filter(|t| t.activity) {
                let l = link(model, &jobs, t, None);
                let name = t.name.as_deref().unwrap_or("").replace(['\n', '\r'], " ");
                let targets = if l.uses.is_empty() {
                    "<target>".to_string()
                } else {
                    l.uses.join(", ")
                };
                out += &format!("  # step {} -> {targets}  ({}: {name})\n", t.id, t.ty);
            }
            out += "}\n";
        }
    }
    out
}
