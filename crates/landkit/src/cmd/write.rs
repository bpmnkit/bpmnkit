//! `fmt` and the write commands (S10).

use std::io::Read;

use landkit_core::edit::{apply, ApplyOptions, EditError};
use landkit_core::{EditOp, Props};
use serde_json::{json, Value};

use super::{fail, Ctx, Fail, Res};
use crate::cli::WriteFlags;

pub fn fmt(ctx: &Ctx, check: bool, only: &[String]) -> Res {
    let ws = ctx.workspace()?;
    // A typo'd path must not look like "nothing to format" (`fmt --check typo.land` exiting 0).
    for o in only {
        let o = o.trim_start_matches("./");
        if !ws.files.iter().any(|f| f.path == o) {
            return Err(fail(
                2,
                "unknown-file",
                format!("no .land file `{o}` in the workspace"),
            ));
        }
    }
    let mut changed = vec![];
    let mut staged: Vec<(String, String)> = vec![];
    for f in &ws.files {
        if !only.is_empty() && !only.iter().any(|o| o.trim_start_matches("./") == f.path) {
            continue;
        }
        let new = landkit_core::fmt::format(&f.text);
        if new != f.text {
            staged.push((f.path.clone(), new));
            changed.push(f.path.clone());
        }
    }
    // Same confinement as the edit commands: a `.land` symlink must not lead out of the root.
    if !check {
        crate::load::write_all(&ctx.root, &staged).map_err(|(k, m)| fail(2, k, m))?;
    }
    let text: String = changed.iter().map(|p| format!("{p}\n")).collect();
    ctx.out(&text, &json!({ "check": check, "changed": changed }));
    Ok(i32::from(check && !changed.is_empty()))
}

/// `[a,b]` is a list, `true`/`false` booleans, everything else a string.
fn value(v: &str) -> Value {
    match v {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ if v.starts_with('[') && v.ends_with(']') => Value::Array(
            v[1..v.len() - 1]
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.trim_matches('"').to_string()))
                .collect(),
        ),
        _ => Value::String(v.to_string()),
    }
}

fn props(items: &[String]) -> Result<Props, Fail> {
    let mut p = Props::default();
    for it in items {
        let (k, v) = it
            .split_once('=')
            .ok_or_else(|| fail(2, "usage", format!("expected k=v, got `{it}`")))?;
        p.insert(k.to_string(), value(v));
    }
    Ok(p)
}

fn counts(c: &landkit_core::Counts) -> Value {
    json!({ "error": c.error, "warning": c.warning, "info": c.info })
}

fn run(ctx: &Ctx, ops: Vec<EditOp>, w: &WriteFlags) -> Res {
    if let Some(f) = &w.file {
        crate::load::confine(&ctx.root, f, true).map_err(|m| fail(2, "path", m))?;
    }
    let ws = ctx.workspace()?;
    let opts = ApplyOptions {
        dry_run: w.dry_run,
        force: w.force,
        file: w.file.clone(),
    };
    match apply(&ws, &ops, &opts) {
        Ok(r) => {
            if !w.dry_run {
                let files: Vec<(String, String)> = r
                    .files
                    .iter()
                    .map(|f| (f.path.clone(), f.text.clone()))
                    .collect();
                crate::load::write_all(&ctx.root, &files).map_err(|(k, m)| fail(2, k, m))?;
            }
            for d in &r.diagnostics {
                super::eput(&super::read::human(d));
            }
            let value = json!({
                "ok": true,
                "changed": r.changed,
                "dryRun": w.dry_run,
                "files": r.files.iter().map(|f| &f.path).collect::<Vec<_>>(),
                "diff": r.diff,
                "before": counts(&r.before),
                "after": counts(&r.after),
                "diagnostics": r.diagnostics,
            });
            let text = if r.changed {
                r.diff.clone()
            } else {
                "# unchanged\n".to_string()
            };
            ctx.out(&text, &value);
            Ok(0)
        }
        Err(e) => Err(edit_fail(e)),
    }
}

fn edit_fail(e: EditError) -> Fail {
    let (code, error) = match &e {
        EditError::Unknown { id, suggest } => (
            2,
            json!({ "kind": "unknown", "id": id, "suggest": suggest }),
        ),
        EditError::Referenced { id, by } => {
            (1, json!({ "kind": "referenced", "id": id, "by": by }))
        }
        EditError::AddsErrors { diagnostics } => {
            for d in diagnostics {
                super::eput(&super::read::human(d));
            }
            (
                1,
                json!({ "kind": "addsErrors", "diagnostics": diagnostics }),
            )
        }
        EditError::Invalid { message } => (2, json!({ "kind": "invalid", "message": message })),
        EditError::Credential { file } => (1, json!({ "kind": "credential", "file": file })),
    };
    let mut error = error;
    error["message"] = Value::String(e.to_string());
    Fail {
        code,
        json: json!({ "ok": false, "error": error }),
        text: e.to_string(),
    }
}

/// `key=value` with a key shaped like a property key. A title such as `Rate = high` merely
/// contains `=`, so it stays a title.
fn looks_like_prop(s: &str) -> bool {
    s.split_once('=').is_some_and(|(k, _)| {
        !k.is_empty()
            && k.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    })
}

pub fn add(ctx: &Ctx, kind: String, id: String, rest: Vec<String>, w: &WriteFlags) -> Res {
    let (title, pairs) = match rest.split_first() {
        Some((t, tail)) if !looks_like_prop(t) => (Some(t.clone()), tail.to_vec()),
        _ => (None, rest),
    };
    run(
        ctx,
        vec![EditOp::Add {
            kind,
            id,
            title,
            props: props(&pairs)?,
        }],
        w,
    )
}

pub fn set(ctx: &Ctx, id: String, p: Vec<String>, w: &WriteFlags) -> Res {
    run(
        ctx,
        vec![EditOp::Set {
            id,
            props: props(&p)?,
        }],
        w,
    )
}

pub fn unset(ctx: &Ctx, id: String, keys: Vec<String>, w: &WriteFlags) -> Res {
    run(ctx, vec![EditOp::Unset { id, keys }], w)
}

pub fn connect(
    ctx: &Ctx,
    from: String,
    to: String,
    label: Option<String>,
    p: Vec<String>,
    w: &WriteFlags,
) -> Res {
    run(
        ctx,
        vec![EditOp::Connect {
            from,
            to,
            label,
            props: props(&p)?,
        }],
        w,
    )
}

pub fn disconnect(
    ctx: &Ctx,
    from: String,
    to: String,
    label: Option<String>,
    w: &WriteFlags,
) -> Res {
    run(ctx, vec![EditOp::Disconnect { from, to, label }], w)
}

pub fn link(
    ctx: &Ctx,
    process: String,
    element: String,
    targets: Vec<String>,
    note: Option<String>,
    w: &WriteFlags,
) -> Res {
    run(
        ctx,
        vec![EditOp::Link {
            process,
            element,
            targets,
            note,
        }],
        w,
    )
}

pub fn unlink(
    ctx: &Ctx,
    process: String,
    element: String,
    targets: Vec<String>,
    w: &WriteFlags,
) -> Res {
    let targets = (!targets.is_empty()).then_some(targets);
    run(
        ctx,
        vec![EditOp::Unlink {
            process,
            element,
            targets,
        }],
        w,
    )
}

pub fn rename(ctx: &Ctx, id: String, to: String, w: &WriteFlags) -> Res {
    run(ctx, vec![EditOp::Rename { id, to }], w)
}

pub fn mv(ctx: &Ctx, id: String, parent: &str, w: &WriteFlags) -> Res {
    let parent = (parent != "-").then(|| parent.to_string());
    run(ctx, vec![EditOp::Move { id, parent }], w)
}

pub fn remove(ctx: &Ctx, id: String, cascade: bool, w: &WriteFlags) -> Res {
    run(ctx, vec![EditOp::Remove { id, cascade }], w)
}

pub fn apply_stdin(ctx: &Ctx, w: &WriteFlags) -> Res {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| fail(2, "io", format!("stdin: {e}")))?;
    let mut ops = vec![];
    for (i, line) in input
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let op: EditOp = serde_json::from_str(line)
            .map_err(|e| fail(2, "usage", format!("stdin line {}: {e}", i + 1)))?;
        ops.push(op);
    }
    run(ctx, ops, w)
}
