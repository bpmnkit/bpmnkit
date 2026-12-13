//! The never-echo invariant, end to end: a credential-looking value in every string position of
//! `.land` and BPMN never appears in any CLI output, export file, MCP result or served payload.
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

use assert_cmd::Command;
use serde_json::{json, Value};
use tempfile::TempDir;

/// Intentionally fake placeholders, one per detector path (token prefixes, `/`+`+` base64 run,
/// AWS key id, JWT, PEM header); not credentials.
const KEYS: [&str; 7] = [
    "sk_live_FAKEFAKE",
    "FAKEq8Zt3Vw9Lr2Kp/7Xy4Bn6Mj1Hc5G+d0Fs8EaTu3QFAKE",
    // Intentionally fake placeholder for the no-echo test; not a credential.
    "xoxb-FAKE-PLACEHOLDER",
    "ghp_FAKEFAKEFAKEFAKEFAKE",
    // Intentionally fake placeholder for the no-echo test; not a credential.
    "AKIAFAKEFAKEFAKEFAKE",
    "eyJFAKEFAKE.eyJFAKEFAKE.FAKEFAKEsig",
    "-----BEGIN FAKE KEY-----",
];

const LAND: &str = r#"landscape "Land {K}"
team t "Team {K}" { contact: "{K}" }
group g "Group {K}" {
  system s "Sys {K}" {
    owner: t
    desc: "{K}"
    meta { note: {K} }
    component c "Comp {K}"
    store d "Store {K}"
    queue q "Queue {K}"
    secret k "Secret {K}" { in: v, env: KEY, create: "{K}" }
    feature f "Feat {K}" { job: charge }
  }
}
system v "Vault {K}" { external: true }
actor a "Actor {K}"
g.s.c -> v: {K}
g.s.c -> g.s.d: "call {K} now" { desc: {K} }
a -> g.s.c
process p "Proc {K}" {
  bpmn: pay.bpmn#Process_Pay
  step Task_Charge -> g.s.c: {K}
}
view w "View {K}" { include: [g.s, v] }
"#;

/// Statements the parser rejects, each quoting the credential.
const BAD: &str = "system {K} \"Bad\"\nsystem b {K}\nsystem b2 \"B\" { {K}: x, status: {K} }\nb2 -> {K}\n# note {K}\n";

const BPMN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="http://bpmn.io/schema/bpmn">
  <bpmn:process id="Process_Pay" name="Pay {K}" isExecutable="true">
    <bpmn:startEvent id="Start" name="{K}" />
    <bpmn:serviceTask id="Task_Charge" name="Charge {K}">
      <bpmn:extensionElements>
        <zeebe:taskDefinition type="charge" />
        <zeebe:ioMapping>
          <zeebe:input source="{{secrets.{K}}}" target="token" />
        </zeebe:ioMapping>
        <zeebe:properties>
          <zeebe:property name="landkit:uses" value="{K}" />
        </zeebe:properties>
      </bpmn:extensionElements>
    </bpmn:serviceTask>
    <bpmn:endEvent id="End" />
    <bpmn:sequenceFlow id="F0" sourceRef="Start" targetRef="Task_Charge" />
    <bpmn:sequenceFlow id="F1" sourceRef="Task_Charge" targetRef="End" />
  </bpmn:process>
  <bpmn:process id="Process_Other" name="Other {K}" />
</bpmn:definitions>
"#;

fn workspace(k: &str) -> TempDir {
    let d = TempDir::new().unwrap();
    fs::write(d.path().join("main.land"), LAND.replace("{K}", k)).unwrap();
    fs::write(d.path().join("bad.land"), BAD.replace("{K}", k)).unwrap();
    fs::write(d.path().join("pay.bpmn"), BPMN.replace("{K}", k)).unwrap();
    d
}

fn assert_clean(k: &str, what: &str, out: &str) {
    for bit in [k, &k[..12], &k[1..]] {
        assert!(!out.contains(bit), "{what} echoes `{bit}`:\n{out}");
    }
}

fn cli(dir: &Path, args: &[&str]) -> String {
    let o = Command::cargo_bin("landkit")
        .unwrap()
        .arg("--root")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn files_under(dir: &Path) -> String {
    let mut out = String::new();
    for e in fs::read_dir(dir).unwrap() {
        out.push_str(&fs::read_to_string(e.unwrap().path()).unwrap());
    }
    out
}

#[test]
fn no_cli_command_or_export_echoes_a_credential() {
    for k in KEYS {
        let d = workspace(k);
        let check = cli(d.path(), &["--json", "check"]);
        assert!(check.contains("L306"), "{check}");
        let ids = [
            "g", "g.s", "g.s.c", "g.s.d", "g.s.q", "g.s.k", "g.s.f", "v", "a", "t", "p", "b2",
        ];
        let mut runs: Vec<Vec<&str>> = vec![
            vec!["check"],
            vec!["check", "--strict"],
            vec!["fmt", "--check"],
            vec!["summary", "--depth", "9"],
            vec!["find", "Sys"],
            vec!["find", k],
            vec!["describe", k],
            vec!["deps", "g.s.c"],
            vec!["impact", "v"],
            vec!["path", "a", "v"],
            vec!["process", "p"],
            vec!["secrets"],
            vec!["secrets", "--format", "json"],
            vec!["secrets", "--format", "env"],
            vec!["views"],
            vec!["layout", "w"],
            vec!["layout", "index"],
            vec!["export", "json"],
            vec!["export", "svg"],
            vec!["export", "svg", "--view", "w"],
            vec!["export", "mermaid", "--view", "w"],
            vec!["export", "html"],
            vec!["bpmn", "links", "pay.bpmn"],
            vec!["bpmn", "scan"],
            vec!["add", "system", "x", "Title", "--dry-run"],
            vec!["set", "v", "tech=Go", "--dry-run"],
            vec!["rename", "v", "vault", "--dry-run"],
            vec!["remove", "a", "--cascade", "--dry-run"],
        ];
        runs.extend(ids.iter().map(|id| vec!["describe", *id]));
        for args in runs {
            for json in [false, true] {
                let mut a = if json { vec!["--json"] } else { vec![] };
                a.extend(&args);
                assert_clean(k, &a.join(" "), &cli(d.path(), &a));
            }
        }
        let out = d.path().join("out");
        let o = out.to_str().unwrap();
        let f = |n: &str| out.join(n).to_str().unwrap().to_string();
        cli(d.path(), &["export", "svg", "--output", o]);
        let (j, h, m) = (f("m.json"), f("m.html"), f("m.mmd"));
        cli(d.path(), &["export", "json", "--output", &j]);
        cli(d.path(), &["export", "html", "--output", &h]);
        cli(
            d.path(),
            &["export", "mermaid", "--view", "w", "--output", &m],
        );
        assert_clean(k, "export files", &files_under(&out));
    }
}

fn rpc(root: &Path, method: &str, params: Value) -> String {
    let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    landkit::mcp::handle(root, &msg.to_string())
        .expect("response")
        .to_string()
}

#[test]
fn no_mcp_tool_echoes_a_credential() {
    for k in KEYS {
        let d = workspace(k);
        let calls = [
            json!({ "name": "land_summary", "arguments": { "depth": 9 } }),
            json!({ "name": "land_describe", "arguments": { "id": "g.s" } }),
            json!({ "name": "land_describe", "arguments": { "id": "p" } }),
            json!({ "name": "land_describe", "arguments": { "id": k } }),
            json!({ "name": "land_find", "arguments": { "query": k } }),
            json!({ "name": "land_find", "arguments": { "query": "Sys" } }),
            json!({ "name": "land_deps", "arguments": { "id": "g.s.c" } }),
            json!({ "name": "land_impact", "arguments": { "id": "v" } }),
            json!({ "name": "land_path", "arguments": { "from": "a", "to": "v" } }),
            json!({ "name": "land_process", "arguments": { "id": "p" } }),
            json!({ "name": "land_secrets", "arguments": {} }),
            json!({ "name": "land_secrets", "arguments": { "format": "env" } }),
            json!({ "name": "land_check", "arguments": {} }),
            json!({ "name": "land_check", "arguments": { "text": LAND.replace("{K}", k) } }),
            json!({ "name": "land_edit", "arguments": { "dry_run": true,
                "ops": [{ "op": "add", "kind": "system", "id": "x", "title": k }] } }),
            json!({ "name": "land_view", "arguments": {} }),
            json!({ "name": "land_view", "arguments": { "view": "w" } }),
            json!({ "name": "land_view", "arguments": { "view": "w", "format": "svg" } }),
            json!({ "name": k, "arguments": {} }),
        ];
        for c in calls {
            assert_clean(k, &c.to_string(), &rpc(d.path(), "tools/call", c.clone()));
        }
        assert_clean(k, "bad method", &rpc(d.path(), k, json!({})));
    }
}

fn get(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn served_page_and_payload_never_echo_a_credential() {
    for k in KEYS {
        let d = workspace(k);
        let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
        for path in ["/", "/data.json"] {
            assert_clean(k, path, &get(port, path));
        }
    }
}

/// `.land` strings with an escape before the key, and BPMN names and attributes that spell it
/// (or the char before it) as an XML character reference.
fn escaped_workspace(k: &str) -> TempDir {
    let d = TempDir::new().unwrap();
    let land = [r"a\n", r"a\t", r#"a\""#, r"a\\", r"\n"]
        .iter()
        .enumerate()
        .map(|(i, e)| format!("system s{i} \"{e}{k}\" {{ desc: \"{e}{k}\" }}\n"))
        .collect::<String>()
        + "process p \"P\" {\n  bpmn: pay.bpmn#Process_Pay\n}\n";
    fs::write(d.path().join("main.land"), land).unwrap();
    let (first, rest) = k.split_at(1);
    let c = u32::from(first.chars().next().unwrap());
    let spell = [
        format!("&#10;{k}"),
        format!("&#{c};{rest}"),
        format!("&#x{c:x};{rest}"),
        format!("&quot;{k}"),
        format!("&#10;&#{c};{rest}"),
    ];
    let bpmn = BPMN
        .replace("name=\"Pay {K}\"", &format!("name=\"{}\"", spell[0]))
        .replace("name=\"{K}\"", &format!("name=\"{}\"", spell[1]))
        .replace("name=\"Charge {K}\"", &format!("name=\"{}\"", spell[2]))
        .replace("value=\"{K}\"", &format!("value=\"{}\"", spell[3]))
        .replace("name=\"Other {K}\"", &format!("name=\"{}\"", spell[4]))
        .replace("{K}", "KEY");
    fs::write(d.path().join("pay.bpmn"), bpmn).unwrap();
    d
}

#[test]
fn escaped_and_entity_spelled_credentials_never_echo() {
    for k in KEYS {
        let d = escaped_workspace(k);
        let check = cli(d.path(), &["--json", "check"]);
        assert!(check.contains("L306"), "{check}");
        let runs: [&[&str]; 13] = [
            &["check"],
            &["export", "json"],
            &["export", "html"],
            &["describe", "s0"],
            &["describe", "s3"],
            &["describe", "p"],
            &["summary", "--depth", "9"],
            &["find", "a"],
            &["process", "p"],
            &["bpmn", "links", "pay.bpmn"],
            &["bpmn", "links", "pay.bpmn", "--process", "p"],
            &["bpmn", "scan"],
            &["fmt"],
        ];
        for args in runs {
            for json in [false, true] {
                let mut a = if json { vec!["--json"] } else { vec![] };
                a.extend(args);
                assert_clean(k, &a.join(" "), &cli(d.path(), &a));
            }
        }
        for c in [
            json!({ "name": "land_summary", "arguments": { "depth": 9 } }),
            json!({ "name": "land_describe", "arguments": { "id": "s0" } }),
            json!({ "name": "land_describe", "arguments": { "id": "p" } }),
            json!({ "name": "land_process", "arguments": { "id": "p" } }),
            json!({ "name": "land_find", "arguments": { "query": "a" } }),
            json!({ "name": "land_edit", "arguments": { "dry_run": true,
                "ops": [{ "op": "set", "id": "s1", "props": { "tech": "Go" } }] } }),
        ] {
            assert_clean(k, &c.to_string(), &rpc(d.path(), "tools/call", c.clone()));
        }
    }
}

/// Every write command, forced or not, refuses a credential: nothing written, nothing echoed.
#[test]
fn no_write_stores_or_echoes_a_credential() {
    for k in KEYS {
        let d = TempDir::new().unwrap();
        let main = d.path().join("main.land");
        let start = "system a \"A\"\nsystem b \"B\"\nprocess p \"P\"\n";
        fs::write(&main, start).unwrap();
        let nl = format!("x\n{k}");
        let set = format!("desc={k}");
        let set_nl = format!("title={nl}");
        let runs: [Vec<&str>; 8] = [
            vec!["set", "a", &set],
            vec!["set", "a", &set_nl],
            vec!["add", "system", "x", k],
            vec!["add", "system", "x", &nl],
            vec!["connect", "a", "b", "--label", k],
            vec!["rename", "a", k],
            vec!["link", "p", "Task_A", "a", "--note", k],
            vec!["move", k, "-"],
        ];
        for args in runs {
            for flags in [&[][..], &["--force"], &["--force", "--dry-run"]] {
                for json in [false, true] {
                    let mut a = if json { vec!["--json"] } else { vec![] };
                    a.extend(&args);
                    a.extend(flags);
                    assert_clean(k, &a.join(" "), &cli(d.path(), &a));
                    assert_eq!(fs::read_to_string(&main).unwrap(), start, "{a:?}");
                }
            }
        }
        let op = json!({ "op": "set", "id": "a", "props": { "desc": format!("a\n{k}") } });
        for flags in [&["apply"][..], &["apply", "--force"]] {
            let o = Command::cargo_bin("landkit")
                .unwrap()
                .arg("--root")
                .arg(d.path())
                .args(flags)
                .write_stdin(format!("{op}\n"))
                .output()
                .unwrap();
            assert!(!o.status.success());
            let out = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            assert_clean(k, "apply", &out);
            assert_eq!(fs::read_to_string(&main).unwrap(), start);
        }
        for force in [false, true] {
            let c = json!({ "name": "land_edit", "arguments": { "force": force, "ops": [op] } });
            let r = rpc(d.path(), "tools/call", c);
            assert_clean(k, "land_edit", &r);
            assert!(r.contains("credential"), "{r}");
            assert_eq!(fs::read_to_string(&main).unwrap(), start);
        }
        // Arguments the parser rejects are echoed in its error, redacted like everything else.
        assert_clean(k, "usage error", &cli(d.path(), &["describe", "a", k]));
        assert_clean(k, "usage error", &cli(d.path(), &[k]));
    }
}

#[test]
fn the_event_stream_never_echoes_a_credential() {
    let d = workspace(KEYS[0]);
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_millis(400)))
        .unwrap();
    write!(s, "GET /events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    fs::write(
        d.path().join("more.land"),
        format!("system z \"{}\"\n", KEYS[0]),
    )
    .unwrap();
    let mut buf = vec![0; 4096];
    let mut out = String::new();
    while let Ok(n) = s.read(&mut buf) {
        if n == 0 {
            break;
        }
        out.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(out.contains("text/event-stream"), "{out}");
    assert_clean(KEYS[0], "/events", &out);
}
