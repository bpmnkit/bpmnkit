//! `check` and the read commands (S10).

use landkit_core::answer::{json_page, render, Answer};
use landkit_core::check::report;
use landkit_core::query::{self, Dir, QueryError};
use serde_json::json;

use super::{Ctx, Fail, Res};

pub fn human(d: &landkit_core::Diagnostic) -> String {
    let sev = format!("{:?}", d.severity).to_lowercase();
    let mut s = format!(
        "{}:{}:{}: {sev}[{:?} {}]: {}",
        d.file, d.line, d.col, d.code, d.name, d.message
    );
    if let Some(h) = &d.hint {
        s.push_str(&format!("\n  hint: {h}"));
    }
    s
}

pub fn check(ctx: &Ctx, strict: bool) -> Res {
    let (_, a) = ctx.model()?;
    let r = report(&a.model, strict || a.model.landscape.strict);
    let value = serde_json::to_value(&r).expect("report");
    for d in &r.diagnostics {
        super::eput(&human(d));
    }
    let text = format!(
        "# {}: {} errors, {} warnings, {} info\n",
        if r.ok { "ok" } else { "failed" },
        r.counts.error,
        r.counts.warning,
        r.counts.info
    );
    ctx.out(&text, &value);
    Ok(if r.ok { 0 } else { 1 })
}

fn query_fail(e: QueryError) -> Fail {
    let QueryError::Unknown { id, suggest } = &e;
    Fail {
        code: 2,
        json: json!({ "error": { "kind": "unknown", "id": id, "suggest": suggest, "message": e.to_string() } }),
        text: e.to_string(),
    }
}

fn answer(ctx: &Ctx, a: Answer, after: Option<String>, next: &str) -> Res {
    let text = render(&a, ctx.max_tokens, after.as_deref(), next);
    ctx.out(&text, &a.json);
    Ok(0)
}

pub fn summary(ctx: &Ctx, depth: u32, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    answer(
        ctx,
        query::summary(&a.model, depth),
        after,
        &format!("landkit summary --depth {depth}"),
    )
}

pub fn describe(ctx: &Ctx, id: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let r = query::describe(&a.model, id).map_err(query_fail)?;
    answer(ctx, r, after, &format!("landkit describe {id}"))
}

pub fn find(ctx: &Ctx, q: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    answer(
        ctx,
        query::find(&a.model, q),
        after,
        &format!("landkit find '{q}'"),
    )
}

pub fn deps(ctx: &Ctx, id: &str, in_: bool, out: bool, depth: u32, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let (dir, flag) = match (in_, out) {
        (true, _) => (Dir::In, "--in"),
        (_, true) => (Dir::Out, "--out"),
        _ => (Dir::Both, "--both"),
    };
    let r = query::deps(&a.model, id, dir, depth).map_err(query_fail)?;
    answer(
        ctx,
        r,
        after,
        &format!("landkit deps {id} {flag} --depth {depth}"),
    )
}

pub fn impact(ctx: &Ctx, id: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let r = query::impact(&a.model, id).map_err(query_fail)?;
    answer(ctx, r, after, &format!("landkit impact {id}"))
}

pub fn path(ctx: &Ctx, from: &str, to: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let r = query::path(&a.model, from, to).map_err(query_fail)?;
    answer(ctx, r, after, &format!("landkit path {from} {to}"))
}

pub fn process(ctx: &Ctx, id: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let r = query::process(&a.model, id).map_err(query_fail)?;
    answer(ctx, r, after, &format!("landkit process {id}"))
}

pub fn secrets(ctx: &Ctx, selector: Option<&str>, format: &str, after: Option<String>) -> Res {
    let (_, a) = ctx.model()?;
    let next = match selector {
        Some(s) => format!("landkit secrets {s}"),
        None => "landkit secrets".into(),
    };
    if format == "env" {
        let env = query::secrets_env_page(
            &a.model,
            selector,
            ctx.max_tokens,
            after.as_deref(),
            &format!("{next} --format env"),
        )
        .map_err(query_fail)?;
        ctx.out(&env, &json!({ "format": "env", "env": env }));
        return Ok(0);
    }
    let r = query::secrets(&a.model, selector).map_err(query_fail)?;
    if format == "json" {
        let v = json_page(&r, ctx.max_tokens, after.as_deref());
        super::put(&format!(
            "{}\n",
            serde_json::to_string_pretty(&v).expect("json")
        ));
        return Ok(0);
    }
    answer(ctx, r, after, &next)
}
