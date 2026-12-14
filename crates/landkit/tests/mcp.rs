//! MCP server (S11): JSON-RPC over stdio.
mod common;

use std::path::Path;

use assert_cmd::Command;
use common::detailed;
use landkit::mcp::handle;
use serde_json::{json, Value};

fn rpc(root: &Path, method: &str, params: Value) -> Value {
    let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    handle(root, &msg.to_string()).expect("response")
}

fn call(root: &Path, tool: &str, args: Value) -> (bool, String) {
    let r = rpc(
        root,
        "tools/call",
        json!({ "name": tool, "arguments": args }),
    );
    let res = &r["result"];
    assert!(res.is_object(), "{r}");
    (
        res["isError"].as_bool().unwrap_or(false),
        res["content"][0]["text"].as_str().unwrap().to_string(),
    )
}

#[test]
fn initialize_and_ping() {
    let d = detailed();
    let r = rpc(d.path(), "initialize", json!({}));
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["serverInfo"]["name"], "landkit");
    assert_eq!(rpc(d.path(), "ping", json!({}))["result"], json!({}));
    // Notifications get no answer.
    assert!(handle(
        d.path(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
    )
    .is_none());
}

#[test]
fn ten_tools_with_schemas() {
    let d = detailed();
    let r = rpc(d.path(), "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "land_summary",
            "land_describe",
            "land_find",
            "land_deps",
            "land_impact",
            "land_path",
            "land_process",
            "land_secrets",
            "land_check",
            "land_edit",
            "land_view"
        ]
    );
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(t["description"].as_str().unwrap().len() > 20);
    }
    let edit = tools.iter().find(|t| t["name"] == "land_edit").unwrap();
    assert_eq!(edit["inputSchema"]["required"], json!(["ops"]));
    assert_eq!(edit["annotations"]["readOnlyHint"], false);
}

#[test]
fn every_tool_once() {
    let d = detailed();
    let p = d.path();
    let (e, t) = call(p, "land_summary", json!({}));
    assert!(!e && t.starts_with("# "), "{t}");
    let (e, t) = call(p, "land_describe", json!({ "id": "psp" }));
    assert!(!e && t.contains("psp"), "{t}");
    let (e, t) = call(p, "land_find", json!({ "query": "tech=Kafka" }));
    assert!(!e && t.contains("commerce.shop.events"), "{t}");
    let (e, t) = call(p, "land_deps", json!({ "id": "psp", "direction": "in" }));
    assert!(!e && t.contains("psp"), "{t}");
    let (e, t) = call(p, "land_impact", json!({ "id": "psp" }));
    assert!(!e && t.contains("psp"), "{t}");
    let (e, t) = call(
        p,
        "land_path",
        json!({ "from": "commerce.shop.api", "to": "psp" }),
    );
    assert!(!e, "{t}");
    let (e, t) = call(p, "land_process", json!({ "id": "order-to-cash" }));
    assert!(!e && t.contains("order-to-cash"), "{t}");
    let (e, t) = call(p, "land_check", json!({}));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(!e && v["ok"] == true, "{t}");
    let (e, t) = call(p, "land_view", json!({}));
    assert!(!e && t.contains("view index"), "{t}");
    let (e, t) = call(p, "land_view", json!({ "view": "index" }));
    assert!(!e && t.contains("->"), "{t}");
    let (e, t) = call(p, "land_view", json!({ "view": "index", "format": "svg" }));
    assert!(!e && t.starts_with("<svg"), "{t}");
    let (e, t) = call(
        p,
        "land_edit",
        json!({ "ops": [{ "op": "add", "kind": "system", "id": "x", "props": { "owner": "logistics" } }], "dry_run": true }),
    );
    assert!(!e, "{t}");
}

#[test]
fn budget_cuts_and_cursor_continues() {
    let d = detailed();
    let (_, small) = call(
        d.path(),
        "land_summary",
        json!({ "depth": 3, "max_tokens": 50 }),
    );
    assert!(
        small.contains("; next: land_summary depth=3 after="),
        "{small}"
    );
    let key = small.split("after=").nth(1).unwrap().trim().to_string();
    let (_, rest) = call(
        d.path(),
        "land_summary",
        json!({ "depth": 3, "max_tokens": 5000, "after": key }),
    );
    let (_, all) = call(
        d.path(),
        "land_summary",
        json!({ "depth": 3, "max_tokens": 5000 }),
    );
    let first: Vec<&str> = small.lines().filter(|l| !l.starts_with('#')).collect();
    let tail: Vec<&str> = rest.lines().filter(|l| !l.starts_with('#')).collect();
    let whole: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!([first, tail].concat(), whole);
}

#[test]
fn unknown_id_is_a_json_diagnostic_with_suggestion() {
    let d = detailed();
    let (e, t) = call(d.path(), "land_describe", json!({ "id": "pspp" }));
    assert!(e);
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["error"]["kind"], "unknown");
    assert_eq!(v["error"]["suggest"], "psp");
}

#[test]
fn check_text_reports_diagnostics_as_json() {
    let d = detailed();
    let (e, t) = call(d.path(), "land_check", json!({ "text": "A -> B\nsystem" }));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(!e);
    assert_eq!(v["ok"], false);
    assert!(v["diagnostics"][0]["code"]
        .as_str()
        .unwrap()
        .starts_with('L'));
    assert!(v["diagnostics"][0]["line"].is_u64());
}

#[test]
fn edit_dry_run_then_real_then_idempotent() {
    let d = detailed();
    let p = d.path();
    let ops = json!([
        { "op": "add", "kind": "system", "id": "audit", "title": "Audit log", "props": { "owner": "logistics" } },
        { "op": "connect", "from": "audit", "to": "psp", "label": "reads" }
    ]);
    let (e, t) = call(p, "land_edit", json!({ "ops": ops, "dry_run": true }));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(!e && v["changed"] == true && v["dryRun"] == true, "{t}");
    assert!(!std::fs::read_to_string(p.join("main.land"))
        .unwrap()
        .contains("audit"));

    let (e, t) = call(p, "land_edit", json!({ "ops": ops }));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(!e && v["changed"] == true, "{t}");
    assert!(v["diff"].as_str().unwrap().contains("+"));
    assert!(std::fs::read_to_string(p.join("main.land"))
        .unwrap()
        .contains("audit"));

    let (e, t) = call(p, "land_edit", json!({ "ops": ops }));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(!e && v["changed"] == false, "{t}");
}

#[test]
fn edit_failures_are_tool_errors() {
    let d = detailed();
    let (e, t) = call(
        d.path(),
        "land_edit",
        json!({ "ops": [{ "op": "remove", "id": "psp" }] }),
    );
    let v: Value = serde_json::from_str(&t).unwrap();
    assert!(e);
    assert_eq!(v["error"]["kind"], "referenced");
    let r = rpc(
        d.path(),
        "tools/call",
        json!({ "name": "land_edit", "arguments": { "ops": [{ "op": "nope" }] } }),
    );
    assert_eq!(r["error"]["code"], -32602);
}

#[test]
fn protocol_errors() {
    let d = detailed();
    assert_eq!(
        handle(d.path(), "{not json").unwrap()["error"]["code"],
        -32700
    );
    assert_eq!(rpc(d.path(), "nope", json!({}))["error"]["code"], -32601);
    let r = rpc(d.path(), "tools/call", json!({ "name": "land_nope" }));
    assert_eq!(r["error"]["code"], -32602);
    let r = rpc(
        d.path(),
        "tools/call",
        json!({ "name": "land_describe", "arguments": {} }),
    );
    assert_eq!(r["error"]["code"], -32602);
    assert_eq!(
        handle(d.path(), r#"{"jsonrpc":"2.0","id":3}"#).unwrap()["error"]["code"],
        -32600
    );
}

#[test]
fn resources() {
    let d = detailed();
    let r = rpc(d.path(), "resources/list", json!({}));
    let uris: Vec<&str> = r["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["uri"].as_str().unwrap())
        .collect();
    assert_eq!(uris, ["landkit://guide", "landkit://schema"]);
    let g = rpc(
        d.path(),
        "resources/read",
        json!({ "uri": "landkit://guide" }),
    );
    assert!(g["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("landkit"));
    let s = rpc(
        d.path(),
        "resources/read",
        json!({ "uri": "landkit://schema" }),
    );
    assert!(
        serde_json::from_str::<Value>(s["result"]["contents"][0]["text"].as_str().unwrap()).is_ok()
    );
    assert!(rpc(d.path(), "resources/read", json!({ "uri": "landkit://x" }))["error"].is_object());
}

#[test]
fn stdio_round_trip() {
    let d = detailed();
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n";
    let o = Command::cargo_bin("landkit")
        .unwrap()
        .arg("--root")
        .arg(d.path())
        .arg("mcp")
        .write_stdin(input)
        .output()
        .unwrap();
    assert!(o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert_eq!(serde_json::from_str::<Value>(lines[1]).unwrap()["id"], 2);
}

#[test]
fn edit_file_outside_root_is_a_path_error() {
    let d = detailed();
    let outer = tempfile::TempDir::new().unwrap();
    let abs = outer.path().join("evil.land");
    let ops = json!([{ "op": "add", "kind": "system", "id": "evil", "title": "Evil", "props": { "owner": "logistics" } }]);
    for file in [
        abs.to_str().unwrap(),
        "../evil.land",
        "a/../../evil.land",
        "notes.txt",
    ] {
        let (e, t) = call(d.path(), "land_edit", json!({ "ops": ops, "file": file }));
        let v: Value = serde_json::from_str(&t).unwrap();
        assert!(e, "{file}: {t}");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["kind"], "path", "{file}: {t}");
        assert_eq!(v["error"]["file"], file);
    }
    assert!(!abs.exists());
    // Inside the root a new relative file still works.
    let (e, t) = call(
        d.path(),
        "land_edit",
        json!({ "ops": ops, "file": "sub/new.land" }),
    );
    assert!(!e, "{t}");
    assert!(d.path().join("sub/new.land").exists());
}

#[test]
fn edit_refuses_injecting_prop_keys() {
    let d = detailed();
    let ops = json!([{ "op": "set", "id": "psp", "props": { "a: b": "v" } }]);
    let (e, t) = call(d.path(), "land_edit", json!({ "ops": ops }));
    assert!(e && t.contains("property key"), "{t}");
}

#[test]
fn edit_bootstraps_an_empty_workspace() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let ops = json!([{ "op": "add", "kind": "system", "id": "shop", "title": "Shop" }]);
    let (e, t) = call(p, "land_edit", json!({ "ops": ops }));
    assert!(!e, "{t}");
    assert!(std::fs::read_to_string(p.join("main.land"))
        .unwrap()
        .contains("shop"));
    // A named first file stays confined to the root and to `.land`.
    let d2 = tempfile::tempdir().unwrap();
    let (e, t) = call(
        d2.path(),
        "land_edit",
        json!({ "ops": ops, "file": "../x.land" }),
    );
    assert!(e && t.contains("path"), "{t}");
    let (e, _) = call(
        d2.path(),
        "land_edit",
        json!({ "ops": ops, "file": "sub/a.land" }),
    );
    assert!(!e && d2.path().join("sub/a.land").exists());
}

#[test]
fn land_secrets_lists_the_checklist() {
    let d = detailed();
    let (e, t) = call(d.path(), "land_secrets", json!({}));
    assert!(!e && t.starts_with("# secrets: 2 secrets"), "{t}");
    let (e, t) = call(
        d.path(),
        "land_secrets",
        json!({ "selector": "commerce.shop", "format": "env" }),
    );
    assert!(
        !e && t.contains("DATABASE_URL=") && !t.contains("STRIPE"),
        "{t}"
    );
    let (e, _) = call(d.path(), "land_secrets", json!({ "selector": "nope" }));
    assert!(e);
}
