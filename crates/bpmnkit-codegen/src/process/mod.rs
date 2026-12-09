//! BPMN to `ProcessIr` lowering (design `doc/bpmn-to-rust/design.md` §2). Pure and WASM-safe.

mod analyze;
mod diag;
mod emit;
mod inline;
mod ir;
mod lower;

use std::collections::BTreeSet;

use bpmnkit_bpmn::BpmnDefinitions;

pub use diag::{Diag, DiagKind};
pub use emit::{emit, ProcessOptions};
pub use ir::*;

/// Lowers every executable process of `defs`. `dmn` is `(file name, contents)` of the
/// available decision tables. Returns all diagnostics when any element is unsupported or
/// invalid: unsupported input never yields a half-working IR.
pub fn lower(
    defs: &[BpmnDefinitions],
    dmn: &[(String, String)],
) -> Result<Vec<ProcessIr>, Vec<Diag>> {
    let executable = |p: &bpmnkit_bpmn::BpmnProcess| p.is_executable != Some(false);
    let known: BTreeSet<String> = defs
        .iter()
        .flat_map(|d| d.processes.iter())
        .filter(|p| executable(p))
        .map(|p| p.id.clone())
        .collect();
    let mut out = Vec::new();
    let mut diags = Vec::new();
    for d in defs {
        for p in d.processes.iter().filter(|p| executable(p)) {
            let (ir, ds) = lower::process(d, p, dmn, &known);
            out.push(ir);
            diags.extend(ds);
        }
    }
    if diags.is_empty() {
        Ok(out)
    } else {
        Err(diags)
    }
}
