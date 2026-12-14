//! `mcp`: JSON-RPC 2.0 over stdio, one message per line (S11, plan §3).
//!
//! Agent-first: query tools return token-budgeted landkit text with a cursor, `land_check` and
//! `land_edit` return compact JSON diagnostics, and `land_edit` is the only write tool
//! (every op is an "ensure", so repeating a call is safe).

use std::io::{self, BufRead, Read};
use std::path::Path;

use landkit_core::answer::{render, Answer, Line};
use landkit_core::check::report;
use landkit_core::edit::{apply, ApplyOptions, EditError};
use landkit_core::query::{self, Dir, QueryError};
use landkit_core::resolve::analyze;
use landkit_core::secret::Redacted;
use landkit_core::views::view_graph;
use landkit_core::{EditOp, SourceFile, Workspace};
use serde_json::{json, Map, Value};

use crate::load::{analysis, confine, load, LoadError};

const PROTOCOL: &str = "2025-06-18";
const GUIDE: &str = include_str!("../assets/guide.md");
const SCHEMA: &str = include_str!("../../landkit-core/schema/landkit.schema.json");
const DEFAULT_TOKENS: u32 = 2000;
const MAX_DIAGNOSTICS: usize = 50;

/// A JSON-RPC error: code and message.
struct Rpc(i64, String);

fn invalid(m: impl Into<String>) -> Rpc {
    Rpc(-32602, m.into())
}

/// A tool result: text, or the JSON of a failure (`isError`).
struct Out {
    text: String,
    error: bool,
}

fn ok(text: String) -> Result<Out, Rpc> {
    Ok(Out { text, error: false })
}

fn err_json(v: Value) -> Result<Out, Rpc> {
    Ok(Out {
        text: v.to_string(),
        error: true,
    })
}

const MAX_LINE: u64 = 16 << 20;

pub fn run(root: &Path) -> io::Result<()> {
    let mut stdin = io::stdin().lock();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        // Capped so a newline-less stream cannot grow the buffer without bound.
        if (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        if buf.len() as u64 >= MAX_LINE && !buf.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request line too long",
            ));
        }
        // Lossy: one bad byte becomes a JSON parse error for that request, not a dead server.
        let line = String::from_utf8_lossy(&buf);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(r) = handle(root, &line) {
            // `handle` redacted the values; this covers the serialized line as well.
            crate::out::stdout(&Redacted::new(&format!("{r}\n")))?;
        }
    }
    Ok(())
}

fn reply(id: &Value, r: Result<Value, Rpc>) -> Value {
    match r {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(Rpc(code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    }
}

/// One request line to its response line; `None` for notifications.
pub fn handle(root: &Path, line: &str) -> Option<Value> {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return Some(reply(&Value::Null, Err(Rpc(-32700, "parse error".into()))));
    };
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        return Some(reply(
            msg.get("id").unwrap_or(&Value::Null),
            Err(Rpc(-32600, "invalid request: no method".into())),
        ));
    };
    let id = msg.get("id")?; // no id: a notification, never answered
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let r = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL,
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": "landkit", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Describe systems in .land files. Start with land_summary, drill with \
        land_describe/land_deps/land_impact (land_secrets for credentials), change with land_edit (idempotent; use dry_run first), and \
        finish with land_check (ok: true). Read landkit://guide once for the language.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => tools_call(root, &params),
        "resources/list" => Ok(json!({ "resources": [
            { "uri": "landkit://guide", "name": "guide", "mimeType": "text/markdown",
              "description": "The .land language in 3 KB" },
            { "uri": "landkit://schema", "name": "schema", "mimeType": "application/json",
              "description": "JSON Schema of the exported model" },
        ] })),
        "resources/read" => resources_read(&params),
        other => Err(Rpc(-32601, format!("method not found: {other}"))),
    };
    // Every response passes here, so no tool result can echo a credential.
    let mut out = reply(id, r);
    landkit_core::secret::redact_value(&mut out);
    Some(out)
}

fn resources_read(params: &Value) -> Result<Value, Rpc> {
    let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
    let (mime, text) = match uri {
        "landkit://guide" => ("text/markdown", GUIDE),
        "landkit://schema" => ("application/json", SCHEMA),
        _ => return Err(Rpc(-32002, format!("resource not found: {uri}"))),
    };
    Ok(json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] }))
}

fn tool(name: &str, desc: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "description": desc,
        "inputSchema": { "type": "object", "properties": props, "required": required },
        "annotations": { "readOnlyHint": read_only, "idempotentHint": true, "openWorldHint": false },
    })
}

fn tokens() -> Value {
    json!({ "type": "integer", "minimum": 50, "description": "answer budget in tokens (default 2000); a cut ends with a cursor" })
}

fn after() -> Value {
    json!({ "type": "string", "description": "cursor from the previous answer's `next:` trailer" })
}

fn id_prop(what: &str) -> Value {
    json!({ "type": "string", "description": what })
}

fn tools() -> Vec<Value> {
    let id = id_prop("element FQN (e.g. `shop.api`) or `process:<id>`");
    vec![
        tool("land_summary", "Landscape overview: teams, systems, counts, diagnostics. Start here.",
            json!({ "depth": { "type": "integer", "minimum": 1, "description": "levels below the root (default 1)" }, "max_tokens": tokens(), "after": after() }),
            &[], true),
        tool("land_describe", "One element: kind, owner, tech, children, relations, processes touching it.",
            json!({ "id": id, "max_tokens": tokens(), "after": after() }), &["id"], true),
        tool("land_find", "Find elements by text (id, title, tag, tech) or selector (`kind=store`, `owner=payments`, `tech=Rust`, `tag=pci`, `status=live`, `external=true`, `process=<id>`, `a.**`).",
            json!({ "query": { "type": "string" }, "max_tokens": tokens(), "after": after() }), &["query"], true),
        tool("land_deps", "What an element calls (out), is called by (in) or both, up to depth.",
            json!({ "id": id, "direction": { "enum": ["in", "out", "both"], "description": "default both" },
                    "depth": { "type": "integer", "minimum": 1 }, "after": after(), "max_tokens": tokens() }), &["id"], true),
        tool("land_impact", "What breaks if this element fails: hard (sync) and soft (async) dependents, processes, teams.",
            json!({ "id": id, "max_tokens": tokens(), "after": after() }), &["id"], true),
        tool("land_path", "Shortest relation path between two elements.",
            json!({ "from": { "type": "string" }, "to": { "type": "string" }, "max_tokens": tokens(), "after": after() }), &["from", "to"], true),
        tool("land_process", "A business process: steps and the elements each step uses.",
            json!({ "id": id_prop("process id"), "max_tokens": tokens(), "after": after() }), &["id"], true),
        tool("land_secrets", "Secrets checklist grouped by system: env name, store (`in`/`path`), how to create, owner, rotation, users and BPMN connector refs. Values are never stored. `format: env` gives a .env.example.",
            json!({ "selector": { "type": "string", "description": "element, process or selector (`owner=payments`, `shop.**`); default all" },
                    "format": { "enum": ["land", "env"], "description": "default land" }, "max_tokens": tokens(), "after": after() }), &[], true),
        tool("land_check", "Diagnostics as JSON: `{ ok, counts, diagnostics[] }` with code, position, message, hint and fix. Checks the workspace on disk, or `text` (one .land source) when given.",
            json!({ "text": { "type": "string", "description": "check this source instead of the files" }, "strict": { "type": "boolean" } }),
            &[], true),
        tool("land_edit", "The one write tool. Applies ops in order, all or nothing; every op is an ensure, so repeating a call changes nothing. Returns `{ ok, changed, diff, before, after, diagnostics }`. Refused when it would add errors (unless force) or remove something referenced. Try dry_run first.",
            json!({
                "ops": { "type": "array", "minItems": 1, "items": { "type": "object", "required": ["op"],
                    "properties": { "op": { "enum": ["add", "set", "unset", "connect", "disconnect", "link", "unlink", "rename", "move", "remove"] } },
                    "description": "e.g. {\"op\":\"add\",\"kind\":\"system\",\"id\":\"shop\",\"title\":\"Shop\"}, {\"op\":\"connect\",\"from\":\"a\",\"to\":\"b\",\"label\":\"calls\"}; full shapes: schema of EditOp in `landkit guide`" } },
                "dry_run": { "type": "boolean" }, "force": { "type": "boolean" },
                "file": { "type": "string", "description": "file for new statements (created when missing)" },
            }), &["ops"], false),
        tool("land_view", "A view as landkit text (`format: land`, default) or SVG. Without `view`: the list of views.",
            json!({ "view": { "type": "string" }, "format": { "enum": ["land", "svg"] }, "max_tokens": tokens(), "after": after() }), &[], true),
    ]
}

fn tools_call(root: &Path, params: &Value) -> Result<Value, Rpc> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("missing `name`"))?;
    let empty = Value::Object(Map::new());
    let args = params.get("arguments").unwrap_or(&empty);
    if !tools().iter().any(|t| t["name"] == name) {
        return Err(invalid(format!("unknown tool `{name}`")));
    }
    let out = call(root, name, args)?;
    let mut v = json!({ "content": [{ "type": "text", "text": out.text }] });
    if out.error {
        v["isError"] = Value::Bool(true);
    }
    Ok(v)
}

fn s<'a>(args: &'a Value, k: &str) -> Result<&'a str, Rpc> {
    args.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("missing string argument `{k}`")))
}

fn opt_s<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str)
}

/// Unsigned argument, saturated to `u32` (never truncated: 2^32 would wrap to 0).
fn opt_u(args: &Value, k: &str) -> Option<u32> {
    args.get(k)
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

fn no_land(root: &Path, e: LoadError) -> Result<Out, Rpc> {
    let m = match e {
        LoadError::NoLand => format!("no .land file under {}; create one first", root.display()),
        LoadError::Io(m) => m,
    };
    err_json(json!({ "error": { "kind": "no-land-files", "message": m } }))
}

fn query_err(e: QueryError) -> Result<Out, Rpc> {
    let QueryError::Unknown { id, suggest } = &e;
    err_json(
        json!({ "error": { "kind": "unknown", "id": id, "suggest": suggest, "message": e.to_string() } }),
    )
}

/// Budgeted text; the CLI trailer `--after K` becomes the tool argument `after=K`.
fn budgeted(a: &Answer, args: &Value, next: &str) -> Result<Out, Rpc> {
    let max = opt_u(args, "max_tokens").unwrap_or(DEFAULT_TOKENS);
    ok(cursor_args(&render(a, max, opt_s(args, "after"), next)))
}

/// Only the trailer's hint is rewritten; a global replace would also edit element text.
fn cursor_args(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|l| {
            if l.starts_with("# truncated:") {
                l.replace(" --after ", " after=")
            } else {
                l.to_string()
            }
        })
        .collect::<String>()
}

fn call(root: &Path, name: &str, args: &Value) -> Result<Out, Rpc> {
    match name {
        "land_check" => return check(root, args),
        "land_edit" => return edit(root, args),
        _ => {}
    }
    let ws = match load(root) {
        Ok(ws) => ws,
        Err(e) => return no_land(root, e),
    };
    let a = analysis(root, &ws);
    let m = &a.model;
    match name {
        "land_summary" => {
            let depth = opt_u(args, "depth").unwrap_or(1);
            budgeted(
                &query::summary(m, depth),
                args,
                &format!("land_summary depth={depth}"),
            )
        }
        "land_describe" => {
            let id = s(args, "id")?;
            match query::describe(m, id) {
                Ok(r) => budgeted(&r, args, &format!("land_describe id={id}")),
                Err(e) => query_err(e),
            }
        }
        "land_find" => {
            let q = s(args, "query")?;
            budgeted(&query::find(m, q), args, &format!("land_find query={q}"))
        }
        "land_deps" => {
            let id = s(args, "id")?;
            let (dir, d) = match opt_s(args, "direction") {
                Some("in") => (Dir::In, "in"),
                Some("out") => (Dir::Out, "out"),
                Some("both") | None => (Dir::Both, "both"),
                Some(o) => return Err(invalid(format!("bad direction `{o}`: in, out or both"))),
            };
            let depth = opt_u(args, "depth").unwrap_or(1);
            match query::deps(m, id, dir, depth) {
                Ok(r) => budgeted(
                    &r,
                    args,
                    &format!("land_deps id={id} direction={d} depth={depth}"),
                ),
                Err(e) => query_err(e),
            }
        }
        "land_impact" => {
            let id = s(args, "id")?;
            match query::impact(m, id) {
                Ok(r) => budgeted(&r, args, &format!("land_impact id={id}")),
                Err(e) => query_err(e),
            }
        }
        "land_path" => {
            let (f, t) = (s(args, "from")?, s(args, "to")?);
            match query::path(m, f, t) {
                Ok(r) => budgeted(&r, args, &format!("land_path from={f} to={t}")),
                Err(e) => query_err(e),
            }
        }
        "land_process" => {
            let id = s(args, "id")?;
            match query::process(m, id) {
                Ok(r) => budgeted(&r, args, &format!("land_process id={id}")),
                Err(e) => query_err(e),
            }
        }
        "land_secrets" => {
            let sel = opt_s(args, "selector");
            let label = sel.map(|s| format!(" selector={s}")).unwrap_or_default();
            match opt_s(args, "format") {
                Some("env") => match query::secrets_env_page(
                    m,
                    sel,
                    opt_u(args, "max_tokens").unwrap_or(DEFAULT_TOKENS),
                    opt_s(args, "after"),
                    &format!("land_secrets{label} format=env"),
                ) {
                    Ok(t) => ok(cursor_args(&t)),
                    Err(e) => query_err(e),
                },
                Some("land") | None => match query::secrets(m, sel) {
                    Ok(r) => budgeted(&r, args, &format!("land_secrets{label}")),
                    Err(e) => query_err(e),
                },
                Some(o) => Err(invalid(format!("bad format `{o}`: land or env"))),
            }
        }
        "land_view" => view(&a, args),
        _ => Err(invalid(format!("unknown tool `{name}`"))),
    }
}

fn view(a: &landkit_core::resolve::Analysis, args: &Value) -> Result<Out, Rpc> {
    let Some(id) = opt_s(args, "view") else {
        let lines = a
            .model
            .views
            .iter()
            .map(|(id, v)| Line {
                text: format!("view {id}"),
                note: Some(format!("{} elements; {}", v.elements.len(), v.title)),
                key: id.clone(),
            })
            .collect();
        let ans = Answer {
            head: format!("{} views", a.model.views.len()),
            lines,
            json: Value::Null,
        };
        return budgeted(&ans, args, "land_view");
    };
    let Some(g) = view_graph(&a.model, id) else {
        let known: Vec<&str> = a.model.views.keys().map(String::as_str).collect();
        return err_json(json!({ "error": { "kind": "unknown-view", "id": id,
            "message": format!("unknown view `{id}`; views: {}", known.join(", ")) } }));
    };
    match opt_s(args, "format").unwrap_or("land") {
        "svg" => ok(landkit_layout::render_svg(
            &g,
            &landkit_layout::layout(&g),
            &landkit_layout::SvgOptions { standalone: true },
        )),
        "land" => {
            let mut lines: Vec<Line> = g
                .nodes
                .iter()
                .map(|n| Line {
                    text: format!("# {} {} \"{}\"", n.kind.as_str(), n.id, n.title),
                    note: None,
                    key: format!("n:{}", n.id),
                })
                .collect();
            lines.extend(g.edges.iter().map(|e| Line {
                text: match &e.label {
                    Some(l) => format!("{} -> {}: {l}", e.from, e.to),
                    None => format!("{} -> {}", e.from, e.to),
                },
                note: (e.count > 1).then(|| format!("×{}", e.count)),
                key: format!("e:{}", e.id),
            }));
            let ans = Answer {
                head: format!(
                    "view {id}: {} nodes, {} edges",
                    g.nodes.len(),
                    g.edges.len()
                ),
                lines,
                json: Value::Null,
            };
            budgeted(&ans, args, &format!("land_view view={id}"))
        }
        o => Err(invalid(format!("bad format `{o}`: land or svg"))),
    }
}

fn check(root: &Path, args: &Value) -> Result<Out, Rpc> {
    let a = match opt_s(args, "text") {
        Some(t) => analyze(&Workspace::new(vec![SourceFile::new("input.land", t)])),
        None => match load(root) {
            Ok(ws) => analysis(root, &ws),
            Err(e) => return no_land(root, e),
        },
    };
    let strict = args.get("strict").and_then(Value::as_bool).unwrap_or(false);
    let r = report(&a.model, strict || a.model.landscape.strict);
    let total = r.diagnostics.len();
    let mut v = serde_json::to_value(&r).expect("report");
    if total > MAX_DIAGNOSTICS {
        // Errors first (the report is sorted by position, so pick by severity).
        let mut d = r.diagnostics.clone();
        d.sort_by_key(|d| match d.severity {
            landkit_core::Severity::Error => 0,
            landkit_core::Severity::Warning => 1,
            landkit_core::Severity::Info => 2,
        });
        d.truncate(MAX_DIAGNOSTICS);
        v["diagnostics"] = serde_json::to_value(d).expect("diagnostics");
        v["truncated"] = json!(total - MAX_DIAGNOSTICS);
    }
    ok(v.to_string())
}

fn counts(c: &landkit_core::Counts) -> Value {
    json!({ "error": c.error, "warning": c.warning, "info": c.info })
}

fn edit(root: &Path, args: &Value) -> Result<Out, Rpc> {
    let ops: Vec<EditOp> = serde_json::from_value(args.get("ops").cloned().unwrap_or(Value::Null))
        .map_err(|e| invalid(format!("bad `ops`: {e}")))?;
    if ops.is_empty() {
        return Err(invalid("`ops` is empty"));
    }
    let flag = |k| args.get(k).and_then(Value::as_bool).unwrap_or(false);
    let (dry_run, force) = (flag("dry_run"), flag("force"));
    // An empty workspace is the bootstrap case: the first `.land` file is created (confined like
    // every write) so an MCP-only agent can start from nothing.
    let (ws, bootstrap) = match load(root) {
        Ok(ws) => (ws, false),
        Err(LoadError::NoLand) => (Workspace::new(vec![]), true),
        Err(e) => return no_land(root, e),
    };
    let mut file = opt_s(args, "file").map(str::to_string);
    if bootstrap && file.is_none() {
        file = Some("main.land".to_string());
    }
    if let Some(f) = &file {
        if let Err(m) = confine(root, f, true) {
            return err_json(json!({ "ok": false, "error": {
                "kind": "path", "file": f, "message": m } }));
        }
    }
    let opts = ApplyOptions {
        dry_run,
        force,
        file,
    };
    match apply(&ws, &ops, &opts) {
        Ok(r) => {
            if !dry_run {
                let files: Vec<(String, String)> = r
                    .files
                    .iter()
                    .map(|f| (f.path.clone(), f.text.clone()))
                    .collect();
                if let Err((kind, message)) = crate::load::write_all(root, &files) {
                    return err_json(json!({ "ok": false, "error": {
                        "kind": kind, "message": message } }));
                }
            }
            ok(json!({
                "ok": true,
                "changed": r.changed,
                "dryRun": dry_run,
                "files": r.files.iter().map(|f| &f.path).collect::<Vec<_>>(),
                "diff": r.diff,
                "before": counts(&r.before),
                "after": counts(&r.after),
                "diagnostics": r.diagnostics,
            })
            .to_string())
        }
        Err(e) => {
            let mut error = match &e {
                EditError::Unknown { id, suggest } => {
                    json!({ "kind": "unknown", "id": id, "suggest": suggest })
                }
                EditError::Referenced { id, by } => {
                    json!({ "kind": "referenced", "id": id, "by": by })
                }
                EditError::AddsErrors { diagnostics } => {
                    json!({ "kind": "addsErrors", "diagnostics": diagnostics })
                }
                EditError::Invalid { message } => json!({ "kind": "invalid", "message": message }),
                EditError::Credential { file } => json!({ "kind": "credential", "file": file }),
            };
            error["message"] = Value::String(e.to_string());
            err_json(json!({ "ok": false, "error": error }))
        }
    }
}
