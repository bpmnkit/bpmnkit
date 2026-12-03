//! `bpmnkit-codegen` for the browser (phase 14 of `doc/bpmn-to-rust`): diagnostics and the generated
//! crate's files, the same code `bpmnkit compile` runs. The wasm exports take and return JSON
//! strings, so the JS side needs no glue types; the typed wrapper is `@bpmnkit/compile-wasm`.
//!
//! Wire format (camelCase):
//! - `dmn`: `[{"name": "a.dmn", "content": "<xml>"}]`
//! - `opts`: `{"process"?: string, "http"?: bool}` (`rt_path` is not offered: a browser has no paths)
//! - diagnostics: `[{"elementId", "kind": "unsupported" | "invalid", "msg"}]`
//! - files: `[{"path", "content"}]`

use bpmnkit_codegen::process::{emit, lower, Diag, DiagKind, ProcessIr, ProcessOptions};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

fn diag_json(d: &Diag) -> Value {
    json!({
        "elementId": d.element_id,
        "kind": match d.kind { DiagKind::Unsupported => "unsupported", DiagKind::Invalid => "invalid" },
        "msg": d.msg,
    })
}

fn diags_json(ds: &[Diag]) -> Value {
    Value::Array(ds.iter().map(diag_json).collect())
}

/// Input problems (bad XML, bad JSON) are diagnostics too, so callers handle one shape.
fn input_error(msg: String) -> Vec<Diag> {
    vec![Diag::invalid("", msg)]
}

fn parse_dmn(dmn_json: &str) -> Result<Vec<(String, String)>, Vec<Diag>> {
    let v: Value = if dmn_json.trim().is_empty() {
        json!([])
    } else {
        serde_json::from_str(dmn_json).map_err(|e| input_error(format!("dmn: {e}")))?
    };
    let arr = v
        .as_array()
        .ok_or_else(|| input_error("dmn: expected an array".into()))?;
    arr.iter()
        .map(|e| {
            let field = |k: &str| e.get(k).and_then(Value::as_str).map(str::to_owned);
            field("name")
                .zip(field("content"))
                .ok_or_else(|| input_error("dmn: each entry needs name and content".into()))
        })
        .collect()
}

fn parse_opts(opts_json: &str, bpmn: &str) -> Result<ProcessOptions, Vec<Diag>> {
    // Embedded like the CLI does, so the browser preview matches what the builder compiles.
    let bpmn = Some(bpmn.to_owned());
    if opts_json.trim().is_empty() {
        return Ok(ProcessOptions {
            bpmn,
            ..ProcessOptions::default()
        });
    }
    let v: Value =
        serde_json::from_str(opts_json).map_err(|e| input_error(format!("opts: {e}")))?;
    Ok(ProcessOptions {
        process: v.get("process").and_then(Value::as_str).map(str::to_owned),
        rt_path: None,
        http: v.get("http").and_then(Value::as_bool).unwrap_or(false),
        bpmn,
    })
}

type Lowered = (Vec<ProcessIr>, Vec<(String, String)>);

fn lowered(bpmn: &str, dmn_json: &str) -> Result<Lowered, Vec<Diag>> {
    let dmn = parse_dmn(dmn_json)?;
    let defs = bpmnkit_bpmn::parse_bpmn(bpmn).map_err(|e| input_error(format!("bpmn: {e}")))?;
    let irs = lower(&[defs], &dmn)?;
    Ok((irs, dmn))
}

/// Diagnostics for the model; `[]` when it compiles (emitter-level problems included).
pub fn check_json(bpmn: &str, dmn_json: &str, opts_json: &str) -> String {
    let result = lowered(bpmn, dmn_json).and_then(|(irs, dmn)| {
        let opts = parse_opts(opts_json, bpmn)?;
        emit(&irs, &dmn, &opts).map(|_| ())
    });
    diags_json(&result.err().unwrap_or_default()).to_string()
}

/// `{"ok": true, "files": [...]}` or `{"ok": false, "diagnostics": [...]}`.
pub fn generate_json(bpmn: &str, dmn_json: &str, opts_json: &str) -> String {
    let result = lowered(bpmn, dmn_json).and_then(|(irs, dmn)| {
        let opts = parse_opts(opts_json, bpmn)?;
        emit(&irs, &dmn, &opts)
    });
    match result {
        Ok(files) => json!({
            "ok": true,
            "files": files.iter().map(|f| json!({
                "path": f.path,
                "content": String::from_utf8_lossy(&f.content),
            })).collect::<Vec<_>>(),
        }),
        Err(ds) => json!({ "ok": false, "diagnostics": diags_json(&ds) }),
    }
    .to_string()
}

#[wasm_bindgen]
pub fn check(bpmn: &str, dmn_json: &str, opts_json: &str) -> String {
    check_json(bpmn, dmn_json, opts_json)
}

#[wasm_bindgen]
pub fn generate(bpmn: &str, dmn_json: &str, opts_json: &str) -> String {
    generate_json(bpmn, dmn_json, opts_json)
}
