//! Compiles real processes and runs the binaries (design §7): every case under `tests/process/`
//! with an `expected.json` is emitted into one scratch workspace, built with ONE `cargo build`
//! and run with its `vars.json` and optional `stdin.jsonl`; stdout (status, vars, trace) must
//! equal `expected.json`. A case's `handlers.rs` replaces the generated stub (the generated one
//! stays for processes without service tasks).
//!
//! The workspace and target dir live in `target/process-e2e/` and are reused across runs, so
//! only the first run pays for compiling the runtime. Offline: the repo `Cargo.lock` is copied
//! in. `PROCESS_E2E_BLESS=1` rewrites the `expected.json` files from the actual output; review
//! the diff before committing.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bpmnkit_codegen::process::{emit, lower, ProcessOptions};
use serde_json::Value;

/// `(case dir under tests/process, BPMN relative to the repository root, DMN files likewise)`.
type Case = (&'static str, &'static str, &'static [&'static str]);

const P: &str = "crates/bpmnkit-codegen/tests/process";
/// Emitted with `--http` and the generated (external-job) handler stubs; served, not run.
const HTTP_CASE: &str = "external-http";
const CASES: &[Case] = &[
    (
        "external-http",
        "crates/bpmnkit-codegen/tests/process/external-http/input.bpmn",
        &[],
    ),
    (
        "sequence",
        "crates/bpmnkit-codegen/tests/process/sequence/input.bpmn",
        &[],
    ),
    (
        "xor-default",
        "crates/bpmnkit-codegen/tests/process/xor-default/input.bpmn",
        &[],
    ),
    (
        "xor-default-low",
        "crates/bpmnkit-codegen/tests/process/xor-default/input.bpmn",
        &[],
    ),
    (
        "loop",
        "crates/bpmnkit-codegen/tests/process/loop/input.bpmn",
        &[],
    ),
    (
        "and-fork-join",
        "crates/bpmnkit-codegen/tests/process/and-fork-join/input.bpmn",
        &[],
    ),
    (
        "or-join",
        "crates/bpmnkit-codegen/tests/process/or-join/input.bpmn",
        &[],
    ),
    (
        "mixed-gateway",
        "crates/bpmnkit-codegen/tests/process/mixed-gateway/input.bpmn",
        &[],
    ),
    (
        "boundary-error",
        "crates/bpmnkit-codegen/tests/process/boundary-error/input.bpmn",
        &[],
    ),
    (
        "boundary-error-ok",
        "crates/bpmnkit-codegen/tests/process/boundary-error/input.bpmn",
        &[],
    ),
    (
        "boundary-error-other",
        "crates/bpmnkit-codegen/tests/process/boundary-error/input.bpmn",
        &[],
    ),
    (
        "subprocess",
        "crates/bpmnkit-codegen/tests/process/subprocess/input.bpmn",
        &[],
    ),
    (
        "mi-seq",
        "crates/bpmnkit-codegen/tests/process/mi-seq/input.bpmn",
        &[],
    ),
    (
        "mi-par",
        "crates/bpmnkit-codegen/tests/process/mi-par/input.bpmn",
        &[],
    ),
    (
        "message-catch",
        "crates/bpmnkit-codegen/tests/process/message-catch/input.bpmn",
        &[],
    ),
    (
        "boundary-timer",
        "crates/bpmnkit-codegen/tests/process/boundary-timer/input.bpmn",
        &[],
    ),
    (
        "event-gw",
        "crates/bpmnkit-codegen/tests/process/event-gw/input.bpmn",
        &[],
    ),
    (
        "usertask-output",
        "crates/bpmnkit-codegen/tests/process/usertask-output/input.bpmn",
        &[],
    ),
    (
        "message-output",
        "crates/bpmnkit-codegen/tests/process/message-output/input.bpmn",
        &[],
    ),
    (
        "subprocess-output",
        "crates/bpmnkit-codegen/tests/process/subprocess-output/input.bpmn",
        &[],
    ),
    (
        "call-activity",
        "crates/bpmnkit-codegen/tests/process/call-activity/input.bpmn",
        &[],
    ),
    (
        "script-rule-dmn",
        "crates/bpmnkit-codegen/tests/process/script-rule/input.bpmn",
        &["crates/bpmnkit-codegen/tests/process/script-rule-dmn/approve.dmn"],
    ),
    (
        "sample-order-process",
        "bpmn-samples/order-process.bpmn",
        &[],
    ),
    (
        "sample-order-process-reject",
        "bpmn-samples/order-process.bpmn",
        &[],
    ),
    (
        "sample-parallel-approval",
        "bpmn-samples/parallel-approval.bpmn",
        &[],
    ),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Writes only when the content differs, so unchanged files keep their mtime and cargo its cache.
fn put(path: &Path, content: &[u8]) {
    if std::fs::read(path).ok().as_deref() == Some(content) {
        return;
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn emit_case(root: &Path, ws: &Path, (name, bpmn, dmns): &Case) {
    let defs = vec![bpmnkit_bpmn::parse_bpmn(&read(&root.join(bpmn))).unwrap()];
    let dmn: Vec<(String, String)> = dmns
        .iter()
        .map(|d| {
            let p = root.join(d);
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                read(&p),
            )
        })
        .collect();
    let ir = lower(&defs, &dmn).unwrap_or_else(|d| panic!("{name}: {d:?}"));
    let opts = ProcessOptions {
        // The call-activity input holds a caller and its callee.
        process: (*name == "call-activity").then(|| "main".to_owned()),
        rt_path: Some(root.join("crates").to_string_lossy().into_owned()),
        http: *name == HTTP_CASE,
        // Compiling the crate proves the `include_str!` path resolves.
        bpmn: Some(read(&root.join(bpmn))),
    };
    let files = emit(&ir, &dmn, &opts).unwrap_or_else(|d| panic!("{name}: {d:?}"));
    let dir = ws.join(name);
    for f in files {
        let mut content = f.content;
        if f.path == "Cargo.toml" {
            // Package names come from the process ids (`p` in most cases); they must differ. The nested
            // `[workspace]` table would clash with the scratch workspace root.
            let text = String::from_utf8(content).unwrap();
            let head = text.split("[workspace]").next().unwrap();
            let (pre, rest) = head.split_once("name = \"").unwrap();
            let (_, rest) = rest.split_once('"').unwrap();
            content = format!("{pre}name = \"e2e-{name}\"{rest}").into_bytes();
        }
        put(&dir.join(&f.path), &content);
    }
    let case_dir = root.join(P).join(name);
    let handlers = case_dir.join("handlers.rs");
    if handlers.is_file() {
        put(&dir.join("src/handlers.rs"), read(&handlers).as_bytes());
    }
}

fn run_case(root: &Path, target: &Path, name: &str) -> Value {
    let case_dir = root.join(P).join(name);
    let bin = target.join("debug").join(format!("e2e-{name}"));
    let stdin = std::fs::read(case_dir.join("stdin.jsonl")).unwrap_or_default();
    let mut child = Command::new(&bin)
        .args(["run", "--trace", "--vars"])
        .arg(format!("@{}", case_dir.join("vars.json").display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{}: {e}", bin.display()));
    child.stdin.take().unwrap().write_all(&stdin).unwrap();
    // A runtime that blocks (an unanswerable wait) must fail the test, not hang it.
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(child.wait_with_output()).unwrap());
    let Ok(out) = rx.recv_timeout(std::time::Duration::from_secs(60)) else {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
        panic!("{name}: still running after 60s");
    };
    let out = out.unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "{name}: stdout is not JSON ({e}): {stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// Emits and builds the scratch workspace once per test binary; returns its target dir.
fn build() -> &'static Path {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(build_workspace)
}

fn build_workspace() -> PathBuf {
    let root = root();
    let base = root.join("target/process-e2e");
    let (ws, target) = (base.join("ws"), base.join("target"));
    for case in CASES {
        emit_case(&root, &ws, case);
    }
    let members: String = CASES.iter().map(|c| format!("{:?}, ", c.0)).collect();
    put(
        &ws.join("Cargo.toml"),
        format!("[workspace]\nresolver = \"2\"\nmembers = [{members}]\n").as_bytes(),
    );
    put(
        &ws.join("Cargo.lock"),
        &std::fs::read(root.join("Cargo.lock")).unwrap(),
    );
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let build = Command::new(cargo)
        .args(["build", "--offline", "--manifest-path"])
        .arg(ws.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "scratch workspace build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    target
}

#[test]
fn compiled_processes_run_as_expected() {
    let (root, target) = (root(), build().to_owned());
    let bless = std::env::var_os("PROCESS_E2E_BLESS").is_some();
    let mut mismatches = Vec::new();
    for (name, ..) in CASES.iter().filter(|c| c.0 != HTTP_CASE) {
        let actual = run_case(&root, &target, name);
        let expected_path = root.join(P).join(name).join("expected.json");
        if bless {
            let text = serde_json::to_string_pretty(&actual).unwrap() + "\n";
            std::fs::write(&expected_path, text).unwrap();
            continue;
        }
        let expected: Value = serde_json::from_str(&read(&expected_path)).unwrap();
        if actual != expected {
            mismatches.push(format!(
                "{name}:\n  expected {expected}\n  actual   {actual}"
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

/// A run that is killed while its user task waits leaves a snapshot (saved before the prompt);
/// a new process resumes it from stdin and finishes with the full trace.
#[test]
fn killed_instance_resumes_in_a_new_process() {
    use std::io::{BufRead, BufReader};
    let (root, target) = (root(), build().to_owned());
    let case = root.join(P).join("usertask-output");
    let bin = target.join("debug/e2e-usertask-output");
    let dir = target.join(format!("resume-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let mut first = Command::new(&bin)
        .args(["run", "--state-dir"])
        .arg(&dir)
        .args(["--id", "X", "--vars"])
        .arg(format!("@{}", case.join("vars.json").display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(first.stderr.take().unwrap()).lines();
    let prompt = loop {
        let l = lines.next().expect("exited before prompting").unwrap();
        if l.starts_with("task ") {
            break l;
        }
    };
    first.kill().unwrap();
    first.wait().unwrap();
    assert!(prompt.contains("ut"), "{prompt}");
    assert!(dir.join("X.json").is_file());

    let mut second = Command::new(&bin)
        .args(["resume", "X", "--trace", "--state-dir"])
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    second
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"task\": 1, \"vars\": {\"amount\": 21}}\n")
        .unwrap();
    let out = second.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["status"], "completed");
    assert_eq!(v["vars"], serde_json::json!({"doubled": 42}));
    assert_eq!(v["trace"], serde_json::json!(["s", "ut", "e"]));
    let _ = std::fs::remove_dir_all(dir);
}

/// Raw HTTP/1.1 (no client dependency): `(status, JSON body)`.
fn http(port: u16, method: &str, path: &str, body: &str) -> (u16, Value) {
    use std::io::Read;
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(20)))
        .unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let status = raw.split(' ').nth(1).unwrap().parse().unwrap();
    let json = raw
        .split_once("\r\n\r\n")
        .and_then(|(_, b)| b.find('{').map(|i| &b[i..]))
        .and_then(|b| serde_json::from_str(b.trim_end_matches(|c| c != '}')).ok())
        .unwrap_or(Value::Null);
    (status, json)
}

struct Kill(std::process::Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The generated stubs park service tasks as external jobs, so a compiled app needs no Rust:
/// a C8 worker (here: raw REST calls) activates and completes the job.
#[test]
fn generated_stubs_serve_external_jobs_over_http() {
    let target = build().to_owned();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let _app = Kill(
        Command::new(target.join("debug").join(format!("e2e-{HTTP_CASE}")))
            .args(["serve", "--addr", &format!("127.0.0.1:{port}")])
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let up = std::time::Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(up.elapsed().as_secs() < 20, "app did not start");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let (_, meta) = http(port, "GET", "/_bpmnkit/meta", "");
    assert_eq!(meta["jobTypes"], serde_json::json!(["do-work"]));

    let (st, inst) = http(
        port,
        "POST",
        "/v2/process-instances",
        r#"{"processDefinitionId":"ext"}"#,
    );
    assert_eq!(st, 200, "{inst}");
    let key = inst["processInstanceKey"].as_str().unwrap().to_owned();
    let (_, act) = http(
        port,
        "POST",
        "/v2/jobs/activation",
        r#"{"type":"do-work","timeout":30000,"maxJobsToActivate":1,"requestTimeout":10000}"#,
    );
    let job = act["jobs"][0]["jobKey"].as_str().expect("a job").to_owned();
    let (st, _) = http(
        port,
        "POST",
        &format!("/v2/jobs/{job}/completion"),
        r#"{"variables":{"done":true}}"#,
    );
    assert_eq!(st, 204);
    for _ in 0..100 {
        let (_, v) = http(port, "GET", &format!("/v2/process-instances/{key}"), "");
        if v["state"] == "COMPLETED" {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("instance did not complete");
}
