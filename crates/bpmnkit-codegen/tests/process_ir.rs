//! `ProcessIr` lowering goldens: one BPMN per supported element family under `tests/process/`.
//! The dump is a compact line-per-node rendering so snapshot diffs stay reviewable.

use std::fmt::Write;
use std::path::Path;

use bpmnkit_codegen::process::{lower, ExprKind, ProcessIr};

fn dump(irs: &[ProcessIr]) -> String {
    let mut s = String::new();
    for ir in irs {
        writeln!(
            s,
            "process {} name={:?} messages={:?} decisions={:?}",
            ir.id, ir.name, ir.messages, ir.decisions
        )
        .unwrap();
        for sc in &ir.scopes {
            writeln!(
                s,
                "  scope {} parent={:?} owner={:?} start={:?}",
                sc.id.0,
                sc.parent.map(|p| p.0),
                sc.owner.map(|o| o.0),
                sc.start.iter().map(|n| n.0).collect::<Vec<_>>()
            )
            .unwrap();
        }
        for st in &ir.start {
            writeln!(s, "  start n{} {:?}", st.node.0, st.kind).unwrap();
        }
        for n in &ir.nodes {
            writeln!(
                s,
                "  n{} {} scope={} {:?}",
                n.id.0, n.bpmn_id, n.scope.0, n.kind
            )
            .unwrap();
            for f in &n.out {
                writeln!(
                    s,
                    "    -> n{} cond={:?} default={}",
                    f.target.0,
                    f.cond.map(|c| c.0),
                    f.default
                )
                .unwrap();
            }
            for b in &n.boundaries {
                writeln!(
                    s,
                    "    boundary n{} {:?} interrupting={}",
                    b.node.0, b.kind, b.interrupting
                )
                .unwrap();
            }
            for m in &n.input {
                writeln!(s, "    in e{} -> {}", m.expr.0, m.target).unwrap();
            }
            for m in &n.output {
                writeln!(s, "    out e{} -> {}", m.expr.0, m.target).unwrap();
            }
            if let Some(mi) = &n.mi {
                writeln!(s, "    mi {mi:?}").unwrap();
            }
        }
        for (i, e) in ir.exprs.iter().enumerate() {
            let k = match e.kind {
                ExprKind::Feel => "feel",
                ExprKind::Literal => "lit",
            };
            writeln!(s, "  e{i} {k} {:?}", e.source).unwrap();
        }
    }
    s
}

fn run(case: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/process")
        .join(case);
    let xml = std::fs::read_to_string(dir.join("input.bpmn")).unwrap();
    let defs = vec![bpmnkit_bpmn::parse_bpmn(&xml).unwrap()];
    let mut dmn = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "dmn") {
            dmn.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            ));
        }
    }
    match lower(&defs, &dmn) {
        Ok(irs) => dump(&irs),
        Err(diags) => diags.iter().map(|d| format!("{d}\n")).collect(),
    }
}

macro_rules! cases {
    ($($name:ident => $dir:literal),* $(,)?) => {
        $(#[test]
        fn $name() {
            insta::assert_snapshot!($dir, run($dir));
        })*
    };
}

cases! {
    sequence => "sequence",
    xor_default => "xor-default",
    loop_back_edge => "loop",
    and_fork_join => "and-fork-join",
    or_join => "or-join",
    mixed_gateway => "mixed-gateway",
    timer_catch => "timer-catch",
    message_catch => "message-catch",
    event_gw => "event-gw",
    boundary_timer => "boundary-timer",
    boundary_error => "boundary-error",
    subprocess => "subprocess",
    call_activity => "call-activity",
    usertask_output => "usertask-output",
    message_output => "message-output",
    subprocess_output => "subprocess-output",
    mi_seq => "mi-seq",
    mi_par => "mi-par",
    script_rule => "script-rule",
    diag_unsupported => "diag-unsupported",
    diag_invalid => "diag-invalid",
}

/// Same input, same output: ids and ordering must not depend on map iteration order.
#[test]
fn deterministic() {
    for case in ["or-join", "boundary-error", "mi-par", "diag-invalid"] {
        assert_eq!(run(case), run(case));
    }
}
