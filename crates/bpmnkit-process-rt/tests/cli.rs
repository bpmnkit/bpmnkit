#[macro_use]
mod common;

use std::io::Cursor;
use std::sync::Arc;

use bpmnkit_process_rt::cli::run_with;
use bpmnkit_process_rt::*;
use serde_json::{json, Value};

nodes!(Node {
    Start,
    Add,
    Ask,
    Wait,
    Boom,
    End
});

static ADD: Expr = feel!("x + 1");
static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

/// `Start -> Add -> Ask (user task) -> End`; with `x < 0`, `Add` fails instead.
struct P;

impl Process for P {
    type Node = Node;
    const ID: &'static str = "cli";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Add),
            Node::Add => {
                if cx.eval(&feel!("x < 0")) == json!(true) {
                    return Err(Fault::Incident("negative".into()));
                }
                let v = cx.eval(&ADD);
                cx.set("y", v);
                Step::To(Node::Ask)
            }
            Node::Ask => Step::Wait(Wait::UserTask { name: "approve" }, Node::End),
            Node::Wait | Node::Boom | Node::End => Step::End,
        })
    }
}

/// `P` with another definition (an extra node id), same process id.
struct Q;

impl Process for Q {
    type Node = Node;
    const ID: &'static str = "cli";
    fn start(&self) -> &'static [Node] {
        P.start()
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    fn node_ids(&self) -> &'static [&'static str] {
        &["Extra"]
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        P.step(node, cx).await
    }
}

/// `Start -> race(timer | user task) -> End`.
struct R(&'static str);

static RACE: [(Wait, Node); 2] = [
    (Wait::Timer(Timer::Duration(Arg::Lit("PT1H"))), Node::Boom),
    (Wait::UserTask { name: "answer" }, Node::End),
];
static RACE_SHORT: [(Wait, Node); 2] = [
    (Wait::Timer(Timer::Duration(Arg::Lit("PT1S"))), Node::Boom),
    (Wait::UserTask { name: "answer" }, Node::End),
];

impl Process for R {
    type Node = Node;
    const ID: &'static str = "race";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, _cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start if self.0 == "long" => Step::Race(&RACE),
            Node::Start => Step::Race(&RACE_SHORT),
            _ => Step::End,
        })
    }
}

fn exit_code(code: std::process::ExitCode) -> u8 {
    if code == std::process::ExitCode::SUCCESS {
        0
    } else if code == std::process::ExitCode::from(1) {
        1
    } else {
        2
    }
}

fn run_p<Pr: Process>(p: Pr, args: &[&str], stdin: &str) -> (u8, Value, String) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = rt.block_on(run_with(
        p,
        &args,
        Cursor::new(stdin.to_owned()),
        &mut out,
        &mut err,
    ));
    let json = serde_json::from_str(String::from_utf8(out).unwrap().trim()).unwrap_or(Value::Null);
    (exit_code(code), json, String::from_utf8(err).unwrap())
}

fn cli(args: &[&str], stdin: &str) -> (u8, Value, String) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = rt.block_on(run_with(
        P,
        &args,
        Cursor::new(stdin.to_owned()),
        &mut out,
        &mut err,
    ));
    let out = String::from_utf8(out).unwrap();
    let json = serde_json::from_str(out.trim()).unwrap_or(Value::Null);
    let code = if code == std::process::ExitCode::SUCCESS {
        0
    } else if code == std::process::ExitCode::from(1) {
        1
    } else {
        2
    };
    (code, json, String::from_utf8(err).unwrap())
}

#[test]
fn user_task_answered_on_stdin_completes_with_trace() {
    let (code, out, err) = cli(
        &["run", "--vars", r#"{"x": 1}"#, "--trace"],
        "{\"task\": 1, \"vars\": {\"ok\": true}}\n",
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out["status"], "completed");
    assert_eq!(out["vars"], json!({"x": 1, "y": 2, "ok": true}));
    assert_eq!(out["trace"], json!(["Start", "Add", "Ask", "End"]));
    assert!(err.contains("task 1 Ask \"approve\""), "{err}");
}

#[test]
fn eof_while_waiting_ends_waiting() {
    let (code, out, _) = cli(&["run", "--vars", r#"{"x": 1}"#], "");
    assert_eq!(code, 0);
    assert_eq!(out["status"], "waiting");
    assert_eq!(out.get("trace"), None);
}

#[test]
fn bad_input_lines_are_reported_and_skipped() {
    let (code, out, err) = cli(
        &["run", "--vars", r#"{"x": 1}"#],
        "nonsense\n{\"task\": 9}\n\n{\"task\": 1}\n",
    );
    assert_eq!(code, 0);
    assert_eq!(out["status"], "completed");
    assert!(
        err.contains("not JSON") && err.contains("no waiting task 9"),
        "{err}"
    );
}

#[test]
fn failure_exits_one() {
    let (code, out, _) = cli(&["run", "--vars", r#"{"x": -1}"#], "");
    assert_eq!(code, 1);
    assert_eq!(out["status"], "failed");
    assert_eq!(out["error"], "incident: negative");
}

#[test]
fn usage_errors_exit_two() {
    for args in [
        &["bogus"][..],
        &["run", "--vars", "[1]"],
        &["run", "--vars"],
        &["run", "--nope"],
        &["resume", "x"],
        &["resume"],
    ] {
        let (code, _, err) = cli(args, "");
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.contains("usage:"), "{err}");
    }
    assert_eq!(cli(&["--help"], "").0, 0);
}

#[test]
fn state_dir_resumes_a_waiting_instance() {
    let dir = std::env::temp_dir().join(format!("rt-cli-{}", std::process::id()));
    let d = dir.to_str().unwrap();
    let (code, out, err) = cli(
        &[
            "run",
            "--vars",
            r#"{"x": 1}"#,
            "--state-dir",
            d,
            "--id",
            "i1",
        ],
        "",
    );
    assert_eq!(
        (code, out["status"].as_str()),
        (0, Some("waiting")),
        "{err}"
    );
    let (code, out, err) = cli(
        &["resume", "i1", "--state-dir", d, "--trace"],
        "{\"task\": 1}\n",
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(out["status"], "completed");
    assert_eq!(out["vars"]["y"], json!(2));
    assert_eq!(out["trace"], json!(["Start", "Add", "Ask", "End"]));
    let (code, _, err) = cli(&["resume", "nope", "--state-dir", d], "");
    assert_eq!(code, 2, "{err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn vars_from_file() {
    let path = std::env::temp_dir().join(format!("rt-vars-{}.json", std::process::id()));
    std::fs::write(&path, r#"{"x": 5}"#).unwrap();
    let arg = format!("@{}", path.display());
    let (_, out, _) = cli(&["run", "--vars", &arg], "");
    assert_eq!(out["vars"]["y"], json!(6));
    let _ = std::fs::remove_file(path);
}

#[test]
fn resume_refuses_a_snapshot_of_another_definition() {
    let dir = std::env::temp_dir().join(format!("rt-cli-def-{}", std::process::id()));
    let d = dir.to_str().unwrap();
    let run = [
        "run",
        "--vars",
        r#"{"x": 1}"#,
        "--state-dir",
        d,
        "--id",
        "i",
    ];
    assert_eq!(cli(&run, "").1["status"], "waiting");
    // Same definition: fine. Another one: exit 2 and a clear message, nothing resumed.
    let (code, _, err) = run_p(Q, &["resume", "i", "--state-dir", d], "{\"task\": 1}\n");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("different definition"), "{err}");
    let snap = JsonFileStore::new(&dir).load("i").unwrap().unwrap();
    assert!(Instance::restore(Arc::new(Q), snap.clone()).is_err());
    assert!(Instance::restore(Arc::new(P), snap).is_ok());
    let (code, out, err) = cli(&["resume", "i", "--state-dir", d], "{\"task\": 1}\n");
    assert_eq!(
        (code, out["status"].as_str()),
        (0, Some("completed")),
        "{err}"
    );

    // A snapshot without the field (written before it existed) is accepted by any build.
    let path = dir.join("i.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(v.as_object_mut().unwrap().remove("definition").is_some());
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(
        run_p(Q, &["resume", "i", "--state-dir", d], "").0,
        0,
        "legacy snapshots resume"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn input_is_read_while_a_timer_is_pending() {
    // The user task wins against a one-hour timer without waiting for it.
    let (code, out, err) = run_p(R("long"), &["run", "--trace"], "{\"task\": 1}\n");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out["status"], "completed");
    assert_eq!(out["trace"], json!(["Start", "End"]));
}

#[test]
fn timer_fires_when_input_ends() {
    let (code, out, err) = run_p(R("short"), &["run", "--trace"], "");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out["trace"], json!(["Start", "Boom"]));
}
