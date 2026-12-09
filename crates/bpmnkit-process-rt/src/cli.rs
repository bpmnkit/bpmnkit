//! The command line of a compiled process: `run`, `resume`. A generated `main.rs` is
//! `cli::main(Process::new(handlers::App)).await`; [`run_with`] is the same with injectable
//! arguments and streams, so the behaviour is testable without a process boundary.
//!
//! Output is one JSON object on stdout, `{"status": "completed|terminated|waiting|failed",
//! "vars": {..}, "trace": [..], "error": ".."}` (`trace` only with `--trace`, `error` only when
//! failed). Pending user tasks are listed on stderr and a line is read from the input:
//! `{"task": 3, "vars": {..}}` or `{"message": "name", "key": "k", "vars": {..}}`. End of input
//! while waiting ends with status `waiting`.

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::api::Process;
use crate::sched::{Instance, Status};
use crate::store::{JsonFileStore, Store};
use crate::vars::Vars;

const USAGE: &str = "usage:
  run [--vars <json>|@file] [--trace] [--state-dir DIR] [--id ID]
  resume <id> --state-dir DIR [--trace]
exit codes: 0 finished or waiting, 1 failed, 2 usage error";

/// Runs the command line of the process on the real process streams.
pub async fn main<P: Process>(p: P) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with(
        p,
        &args,
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout().lock(),
        std::io::stderr().lock(),
    )
    .await
}

enum Cmd {
    Run { vars: Vars, id: Option<String> },
    Resume { id: String },
    Help,
}

struct Opts {
    cmd: Cmd,
    trace: bool,
    state_dir: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut it = args.iter();
    let name = it.next().map(String::as_str);
    let (mut vars, mut id, mut trace, mut state_dir) = (None, None, false, None);
    let mut positional = None;
    let value = |it: &mut std::slice::Iter<'_, String>, flag: &str| {
        it.next()
            .cloned()
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    match name {
        None | Some("-h" | "--help" | "help") => {
            return Ok(Opts {
                cmd: Cmd::Help,
                trace,
                state_dir,
            })
        }
        Some("run" | "resume") => {}
        Some(other) => return Err(format!("unknown command {other:?}")),
    }
    while let Some(a) = it.next() {
        match a.as_str() {
            "--trace" => trace = true,
            "--vars" if name == Some("run") => vars = Some(value(&mut it, "--vars")?),
            "--id" if name == Some("run") => id = Some(value(&mut it, "--id")?),
            "--state-dir" => state_dir = Some(value(&mut it, "--state-dir")?),
            f if f.starts_with("--") => return Err(format!("unknown option {f:?}")),
            _ if name == Some("resume") && positional.is_none() => positional = Some(a.clone()),
            _ => return Err(format!("unexpected argument {a:?}")),
        }
    }
    let cmd = if name == Some("run") {
        Cmd::Run {
            vars: parse_vars(vars.as_deref())?,
            id,
        }
    } else {
        if state_dir.is_none() {
            return Err("resume needs --state-dir".to_owned());
        }
        Cmd::Resume {
            id: positional.ok_or("resume needs an instance id")?,
        }
    };
    Ok(Opts {
        cmd,
        trace,
        state_dir,
    })
}

fn parse_vars(arg: Option<&str>) -> Result<Vars, String> {
    let Some(arg) = arg else {
        return Ok(Vars::new());
    };
    let text = match arg.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("--vars {path}: {e}"))?,
        None => arg.to_owned(),
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("--vars must be a JSON object".to_owned()),
        Err(e) => Err(format!("--vars is not valid JSON: {e}")),
    }
}

/// [`main`] with injectable arguments (without the program name) and streams.
pub async fn run_with<P: Process>(
    p: P,
    args: &[String],
    input: impl BufRead + Send + 'static,
    mut out: impl Write,
    mut err: impl Write,
) -> ExitCode {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(m) => {
            let _ = writeln!(err, "error: {m}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let process = Arc::new(p);
    let store = opts.state_dir.as_deref().map(JsonFileStore::new);
    let (mut inst, id) = match opts.cmd {
        Cmd::Help => {
            let _ = writeln!(out, "{USAGE}");
            return ExitCode::SUCCESS;
        }
        Cmd::Run { vars, id } => {
            let id = id.unwrap_or_else(|| default_id(P::ID));
            (Instance::new(process, vars), id)
        }
        Cmd::Resume { id } => {
            let snap = match store.as_ref().map(|s| s.load(&id)) {
                Some(Ok(Some(s))) => s,
                Some(Ok(None)) => {
                    let _ = writeln!(err, "error: no saved instance {id:?}");
                    return ExitCode::from(2);
                }
                Some(Err(e)) => {
                    let _ = writeln!(err, "error: loading {id:?}: {e}");
                    return ExitCode::from(1);
                }
                None => unreachable!("parse_args requires --state-dir"),
            };
            if let Err(m) = snap.check_definition(&*process) {
                let _ = writeln!(err, "error: {m}");
                return ExitCode::from(2);
            }
            match Instance::restore(process, snap) {
                Ok(i) => (i, id),
                Err(f) => {
                    let _ = writeln!(err, "error: {f}");
                    return ExitCode::from(1);
                }
            }
        }
    };
    if let Some(store) = store {
        let _ = writeln!(err, "instance: {id}");
        inst = inst.with_store(Box::new(store), id);
    }
    let status = drive(&mut inst, input, &mut err).await;
    let (name, error) = match &status {
        Status::Completed => ("completed", None),
        Status::Terminated => ("terminated", None),
        Status::Waiting => ("waiting", None),
        Status::Failed(f) => ("failed", Some(f.to_string())),
    };
    let mut result = Map::new();
    result.insert("status".into(), json!(name));
    result.insert("vars".into(), Value::Object(inst.vars().clone()));
    if opts.trace {
        result.insert("trace".into(), json!(inst.trace()));
    }
    if let Some(e) = error {
        result.insert("error".into(), json!(e));
    }
    let _ = writeln!(out, "{}", Value::Object(result));
    if matches!(status, Status::Failed(_)) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn default_id(process_id: &str) -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("{process_id}-{ms}")
}

/// Runs the instance, feeding it input lines whenever it waits, until it ends or input does.
/// Lines are read on a thread so a pending timer keeps running (and fires) while the CLI waits
/// for input; at end of input the remaining timers are awaited.
async fn drive<P: Process>(
    inst: &mut Instance<P>,
    input: impl BufRead + Send + 'static,
    err: &mut impl Write,
) -> Status {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if !line.trim().is_empty() && tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut listed = Vec::new();
    loop {
        let status = inst.run_until_idle().await;
        if status != Status::Waiting {
            return status;
        }
        let ids: Vec<u64> = inst.tasks().iter().map(|t| t.id).collect();
        if ids != listed {
            for t in inst.tasks() {
                let _ = writeln!(err, "task {} {} {:?}", t.id, t.element_id, t.name);
            }
            let _ = err.flush();
            listed = ids;
        }
        let timer = inst.next_timer();
        let line = tokio::select! {
            l = rx.recv() => match l {
                Some(l) => l,
                // End of input: only timers can still move the instance.
                None => return inst.run().await,
            },
            () = tokio::time::sleep_until(timer.unwrap_or_else(tokio::time::Instant::now)),
                if timer.is_some() => continue,
        };
        if let Err(m) = deliver(inst, line.trim()) {
            let _ = writeln!(err, "error: {m}");
        }
    }
}

fn deliver<P: Process>(inst: &mut Instance<P>, line: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("input is not JSON: {e}"))?;
    let vars = match v.get("vars") {
        None | Some(Value::Null) => Vars::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err("\"vars\" must be an object".to_owned()),
    };
    if let Some(task) = v.get("task") {
        let id = task.as_u64().ok_or("\"task\" must be a task id")?;
        return if inst.complete_task(id, vars) {
            Ok(())
        } else {
            Err(format!("no waiting task {id}"))
        };
    }
    if let Some(name) = v.get("message").and_then(Value::as_str) {
        let key = v.get("key").and_then(Value::as_str);
        return if inst.correlate(name, key, vars) {
            Ok(())
        } else {
            Err(format!("nothing waits for message {name:?}"))
        };
    }
    Err("expected {\"task\": id, \"vars\": {..}} or {\"message\": name, \"key\": k, \"vars\": {..}}"
        .to_owned())
}
