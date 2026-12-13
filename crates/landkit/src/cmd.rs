//! CLI commands (S10).

pub mod bpmn;
pub mod export;
pub mod misc;
pub mod read;
pub mod write;

use std::path::PathBuf;

use landkit_core::resolve::Analysis;
use landkit_core::Workspace;
use serde_json::{json, Value};

use crate::cli::{Cli, Command};
use crate::load::{analysis, load, LoadError};

/// A failed command: exit code, JSON for `--json`, text for stderr.
pub struct Fail {
    pub code: i32,
    pub json: Value,
    pub text: String,
}

pub type Res = Result<i32, Fail>;

pub fn fail(code: i32, kind: &str, message: impl Into<String>) -> Fail {
    let message = message.into();
    Fail {
        code,
        json: json!({ "error": { "kind": kind, "message": message } }),
        text: message,
    }
}

/// Writes to stdout; a closed pipe (`landkit … | head`) is the reader's choice, not a panic.
/// Every stdout byte passes here, redacted: the last line of the never-echo invariant.
pub fn put(text: &str) {
    use std::io::Write;
    let text = landkit_core::secret::redact(text);
    if let Err(e) = std::io::stdout().lock().write_all(text.as_bytes()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("error: stdout: {e}");
        }
    }
}

/// stderr line, redacted like [`put`].
pub fn eput(line: &str) {
    eprintln!("{}", landkit_core::secret::redact(line));
}

pub struct Ctx {
    pub root: PathBuf,
    pub json: bool,
    pub max_tokens: u32,
}

impl Ctx {
    /// stdout: the JSON document with `--json`, else the text.
    pub fn out(&self, text: &str, value: &Value) {
        if self.json {
            put(&format!(
                "{}\n",
                serde_json::to_string_pretty(value).expect("json")
            ));
        } else {
            put(text);
            if !text.ends_with('\n') {
                put("\n");
            }
        }
    }

    pub fn workspace(&self) -> Result<Workspace, Fail> {
        load(&self.root).map_err(|e| match e {
            LoadError::NoLand => fail(
                2,
                "no-land-files",
                format!(
                    "no .land file under {}; run `landkit init` to create one",
                    self.root.display()
                ),
            ),
            LoadError::Io(m) => fail(2, "io", m),
        })
    }

    /// Workspace and its bound model.
    pub fn model(&self) -> Result<(Workspace, Analysis), Fail> {
        let ws = self.workspace()?;
        let a = analysis(&self.root, &ws);
        Ok((ws, a))
    }
}

pub fn dispatch(cli: Cli) -> i32 {
    let ctx = Ctx {
        root: cli.root,
        json: cli.json,
        max_tokens: cli.max_tokens,
    };
    let r = match cli.command {
        Command::Check { strict } => read::check(&ctx, strict),
        Command::Fmt { check, files } => write::fmt(&ctx, check, &files),
        Command::Summary { depth, after } => read::summary(&ctx, depth, after),
        Command::Describe { id, after } => read::describe(&ctx, &id, after),
        Command::Find { query, after } => read::find(&ctx, &query, after),
        Command::Deps {
            id,
            in_,
            out,
            both: _,
            depth,
            after,
        } => read::deps(&ctx, &id, in_, out, depth, after),
        Command::Impact { id, after } => read::impact(&ctx, &id, after),
        Command::Path { a, b, after } => read::path(&ctx, &a, &b, after),
        Command::Process { id, after } => read::process(&ctx, &id, after),
        Command::Secrets {
            selector,
            format,
            after,
        } => read::secrets(&ctx, selector.as_deref(), &format, after),
        Command::Add { kind, id, rest, w } => write::add(&ctx, kind, id, rest, &w),
        Command::Set { id, props, w } => write::set(&ctx, id, props, &w),
        Command::Unset { id, keys, w } => write::unset(&ctx, id, keys, &w),
        Command::Connect {
            from,
            to,
            label,
            props,
            w,
        } => write::connect(&ctx, from, to, label, props, &w),
        Command::Disconnect { from, to, label, w } => write::disconnect(&ctx, from, to, label, &w),
        Command::Link {
            process,
            element,
            targets,
            note,
            w,
        } => write::link(&ctx, process, element, targets, note, &w),
        Command::Unlink {
            process,
            element,
            targets,
            w,
        } => write::unlink(&ctx, process, element, targets, &w),
        Command::Rename { id, new_id, w } => write::rename(&ctx, id, new_id, &w),
        Command::Move { id, parent, w } => write::mv(&ctx, id, &parent, &w),
        Command::Remove { id, cascade, w } => write::remove(&ctx, id, cascade, &w),
        Command::Apply { w } => write::apply_stdin(&ctx, &w),
        Command::Views => export::views(&ctx),
        Command::Layout { view } => export::layout(&ctx, &view),
        Command::Export { what } => export::export(&ctx, what),
        Command::Bpmn { what } => bpmn::run(&ctx, what),
        Command::Serve { port } => misc::serve(&ctx, port),
        Command::Guide => misc::guide(&ctx),
        Command::Schema => misc::schema(&ctx),
        Command::Init { ai } => misc::init(&ctx, ai),
        Command::Mcp => misc::mcp(&ctx),
    };
    match r {
        Ok(code) => code,
        Err(f) => {
            if ctx.json {
                put(&format!(
                    "{}\n",
                    serde_json::to_string_pretty(&f.json).expect("json")
                ));
            }
            eput(&format!("error: {}", f.text));
            f.code
        }
    }
}
