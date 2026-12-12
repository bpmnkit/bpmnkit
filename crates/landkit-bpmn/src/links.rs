//! `bpmn links <file.bpmn>` (S6): the tasks of one file with their targets, for editors.

use bpmnkit_bpmn::parse_bpmn;
use landkit_core::model::{Model, Origin};
use serde_json::{json, Value};

use crate::{job_map, link, tasks};

pub(crate) fn origin_str(o: Origin) -> &'static str {
    match o {
        Origin::Land => "land",
        Origin::Job => "job",
        Origin::Bpmn => "bpmn",
    }
}

/// `{ process, tasks: [{ id, name, type, uses, origin }] }`. `process` is the landkit process id
/// bound to `bpmn_path` (workspace-relative), `null` when none is; the BPMN process is then the
/// first in the file. Works on a bound or an unbound model: only `.land`-written steps count as
/// declared. A file that does not parse gives no tasks and an `error` text.
pub fn links(model: &Model, bpmn_path: &str, xml: &str) -> Value {
    let def = match parse_bpmn(xml) {
        Ok(d) => d,
        Err(e) => return json!({ "process": null, "tasks": [], "error": e.to_string() }),
    };
    let bound = model
        .processes
        .iter()
        .find(|(_, p)| p.bpmn.as_ref().is_some_and(|b| b.file == bpmn_path));
    let proc = bound
        .and_then(|(_, p)| {
            let id = &p.bpmn.as_ref()?.process_id;
            def.processes.iter().find(|x| &x.id == id)
        })
        .or_else(|| def.processes.first());
    let Some(proc) = proc else {
        return json!({ "process": null, "tasks": [] });
    };
    let jobs = job_map(model);
    let land = bound.map(|(_, p)| p);
    let out: Vec<Value> = tasks(proc)
        .iter()
        .filter_map(|t| {
            let declared = land.and_then(|p| {
                p.steps
                    .iter()
                    .find(|s| s.origin == Origin::Land && s.element == t.id)
            });
            let l = link(model, &jobs, t, declared);
            (t.activity || l.origin.is_some()).then(|| {
                json!({
                    "id": t.id,
                    "name": t.name,
                    "type": t.ty,
                    "uses": l.uses,
                    "origin": l.origin.map(origin_str),
                })
            })
        })
        .collect();
    json!({ "process": bound.map(|(id, _)| id), "tasks": out })
}
