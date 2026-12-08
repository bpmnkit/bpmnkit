//! The wasm entry points (their native build) produce what the native emitter produces: same files,
//! same bytes, for three phase-2 cases; diagnostics match `lower`'s for the failing ones.

use std::path::Path;

use bpmnkit_codegen::process::{emit, lower, ProcessOptions};
use serde_json::{json, Value};

fn case(name: &str) -> (String, Vec<(String, String)>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../bpmnkit-codegen/tests/process")
        .join(name);
    let bpmn = std::fs::read_to_string(dir.join("input.bpmn")).unwrap();
    let mut dmn = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "dmn") {
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            dmn.push((n, std::fs::read_to_string(&p).unwrap()));
        }
    }
    dmn.sort();
    (bpmn, dmn)
}

fn dmn_json(dmn: &[(String, String)]) -> String {
    Value::Array(
        dmn.iter()
            .map(|(n, c)| json!({"name": n, "content": c}))
            .collect(),
    )
    .to_string()
}

#[test]
fn generate_equals_native_emit() {
    for name in ["script-rule", "and-fork-join", "mi-par"] {
        let (bpmn, dmn) = case(name);
        let defs = vec![bpmnkit_bpmn::parse_bpmn(&bpmn).unwrap()];
        let native = emit(
            &lower(&defs, &dmn).unwrap(),
            &dmn,
            &ProcessOptions {
                bpmn: Some(bpmn.clone()),
                ..ProcessOptions::default()
            },
        )
        .unwrap();
        let out: Value = serde_json::from_str(&bpmnkit_codegen_wasm::generate_json(
            &bpmn,
            &dmn_json(&dmn),
            "",
        ))
        .unwrap();
        assert_eq!(out["ok"], true, "{name}");
        let files = out["files"].as_array().unwrap();
        assert_eq!(files.len(), native.len(), "{name}");
        for (w, n) in files.iter().zip(&native) {
            assert_eq!(w["path"], n.path.as_str(), "{name}");
            assert_eq!(
                w["content"],
                String::from_utf8_lossy(&n.content).as_ref(),
                "{name}/{}",
                n.path
            );
        }
        assert_eq!(
            bpmnkit_codegen_wasm::check_json(&bpmn, &dmn_json(&dmn), ""),
            "[]",
            "{name}"
        );
    }
}

#[test]
fn diagnostics_for_invalid_and_unsupported() {
    for name in ["diag-invalid", "diag-unsupported"] {
        let (bpmn, dmn) = case(name);
        let defs = vec![bpmnkit_bpmn::parse_bpmn(&bpmn).unwrap()];
        let expected = lower(&defs, &dmn).unwrap_err();
        let got: Value = serde_json::from_str(&bpmnkit_codegen_wasm::check_json(
            &bpmn,
            &dmn_json(&dmn),
            "",
        ))
        .unwrap();
        let got = got.as_array().unwrap();
        assert_eq!(got.len(), expected.len(), "{name}");
        assert_eq!(got[0]["elementId"], expected[0].element_id.as_str());
        assert_eq!(got[0]["msg"], expected[0].msg.as_str());
        let g: Value = serde_json::from_str(&bpmnkit_codegen_wasm::generate_json(
            &bpmn,
            &dmn_json(&dmn),
            "",
        ))
        .unwrap();
        assert_eq!(g["ok"], false);
    }
}

#[test]
fn bad_input_is_a_diagnostic() {
    let d: Value =
        serde_json::from_str(&bpmnkit_codegen_wasm::check_json("<nope", "", "")).unwrap();
    assert_eq!(d[0]["kind"], "invalid");
    let d: Value = serde_json::from_str(&bpmnkit_codegen_wasm::check_json("", "{", "")).unwrap();
    assert!(d[0]["msg"].as_str().unwrap().starts_with("dmn:"));
}
