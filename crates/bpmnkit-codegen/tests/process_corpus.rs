//! Every BPMN of the shared conformance corpus lowers to `Ok` or a diagnostic list, never a panic.

use std::path::Path;

use bpmnkit_codegen::process::lower;

fn corpus() -> Vec<std::path::PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut files = Vec::new();
    for (dir, rel) in [("bpmn", "input.bpmn"), ("builder", "expected/output.bpmn")] {
        let Ok(rd) = std::fs::read_dir(root.join(dir)) else {
            continue;
        };
        for e in rd.flatten() {
            let f = e.path().join(rel);
            if f.is_file() {
                files.push(f);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn corpus_never_panics() {
    let (mut ok, mut err, mut skipped) = (0, 0, 0);
    for f in corpus() {
        let xml = std::fs::read_to_string(&f).unwrap();
        let Ok(defs) = bpmnkit_bpmn::parse_bpmn(&xml) else {
            skipped += 1;
            continue;
        };
        match lower(&[defs], &[]) {
            Ok(_) => ok += 1,
            Err(d) => {
                assert!(!d.is_empty(), "{}: Err without diagnostics", f.display());
                err += 1;
            }
        }
    }
    assert!(
        ok + err > 50,
        "corpus not found? ok={ok} err={err} skipped={skipped}"
    );
}
