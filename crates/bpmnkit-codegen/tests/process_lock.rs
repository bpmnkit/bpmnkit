//! The pinned `Cargo.lock` template of generated crates stays in step with the workspace lock
//! (which CI resolves against), so a dependency bump cannot leave generated projects stale.

use std::collections::BTreeSet;
use std::path::Path;

use bpmnkit_codegen::process::{emit, lower, ProcessOptions};

/// `name version` of every registry package in a lock file.
fn registry_packages(lock: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for block in lock.split("[[package]]").skip(1) {
        let field = |k: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(" = \"")))
                .map(|r| r.trim_end_matches('"').to_owned())
        };
        if field("source").is_some() {
            out.insert(format!(
                "{} {}",
                field("name").unwrap(),
                field("version").unwrap()
            ));
        }
    }
    out
}

const BPMN: &str = r#"<?xml version="1.0"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" id="D" targetNamespace="x">
  <bpmn:process id="p" isExecutable="true">
    <bpmn:startEvent id="s"/><bpmn:endEvent id="e"/>
    <bpmn:sequenceFlow id="f" sourceRef="s" targetRef="e"/>
  </bpmn:process>
</bpmn:definitions>"#;

#[test]
fn lock_template_matches_workspace_lock() {
    let defs = bpmnkit_bpmn::parse_bpmn(BPMN).unwrap();
    let files = lower(&[defs], &[])
        .and_then(|ir| emit(&ir, &[], &ProcessOptions::default()))
        .unwrap();
    let lock = files.iter().find(|f| f.path == "Cargo.lock").unwrap();
    let content = String::from_utf8(lock.content.clone()).unwrap();
    assert!(content.contains("name = \"p\""), "crate name filled in");
    assert!(!content.contains("{{NAME}}"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let workspace = registry_packages(&std::fs::read_to_string(root).unwrap());
    let stale: Vec<_> = registry_packages(&content)
        .difference(&workspace)
        .cloned()
        .collect();
    assert!(
        stale.is_empty(),
        "stale in src/process/templates/Cargo.lock: {stale:?}; regenerate it from a generated crate with --http"
    );
}
