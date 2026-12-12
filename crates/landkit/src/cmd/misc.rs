//! `guide`, `schema`, `init`, `serve` and `mcp` (S10, S11).

use std::fs;

use serde_json::json;

use super::{fail, Ctx, Res};

const GUIDE: &str = include_str!("../../assets/guide.md");
const SCHEMA: &str = include_str!("../../../landkit-core/schema/landkit.schema.json");

const MAIN: &str = r#"# landkit: describe your systems; `landkit guide` explains the language.
#
# team payments "Payments team"
#
# actor customer "Customer"
# system shop "Web shop" {
#   owner: payments
#   component web "Storefront" { tech: Next.js }
#   component api "Shop API" { tech: Rust }
#   store db "Orders DB" { tech: Postgres }
#   web -> api: place order
#   api -> db
# }
# system psp "Payment provider" { external: true }
#
# customer -> shop.web: browses
# shop.api -> psp: charge card { tech: REST }

actor user "User"
system example "Example system"
user -> example: uses
"#;

const AI_MARK: &str = "## landkit";
const AI_BLOCK: &str = "## landkit

This repo describes its systems in `.land` files. Run `landkit guide` before editing.
Query with `landkit summary|describe|impact <id>`; change with `landkit add|connect|set`.
`landkit check --json` must report `ok: true` before you finish.
";

pub fn guide(_: &Ctx) -> Res {
    super::put(GUIDE);
    Ok(0)
}

pub fn schema(_: &Ctx) -> Res {
    super::put(SCHEMA);
    Ok(0)
}

pub fn init(ctx: &Ctx, ai: bool) -> Res {
    let io =
        |p: &std::path::Path, e: std::io::Error| fail(2, "io", format!("{}: {e}", p.display()));
    fs::create_dir_all(&ctx.root).map_err(|e| io(&ctx.root, e))?;
    let mut done: Vec<String> = vec![];
    let has_land = crate::load::find_files(&ctx.root, ".land").map_err(|e| io(&ctx.root, e))?;
    if has_land.is_empty() {
        let p = ctx.root.join("main.land");
        fs::write(&p, MAIN).map_err(|e| io(&p, e))?;
        done.push("main.land".into());
    }
    if ai {
        let name = ["AGENTS.md", "CLAUDE.md"]
            .into_iter()
            .find(|n| ctx.root.join(n).exists())
            .unwrap_or("AGENTS.md");
        let p = ctx.root.join(name);
        // Only a missing file starts empty; an unreadable one must not be overwritten.
        let old = match fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(io(&p, e)),
        };
        if !old.contains(AI_MARK) {
            let sep = if old.is_empty() || old.ends_with("\n\n") {
                ""
            } else if old.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            fs::write(&p, format!("{old}{sep}{AI_BLOCK}")).map_err(|e| io(&p, e))?;
            done.push(name.into());
        }
    }
    let text: String = done.iter().map(|d| format!("wrote {d}\n")).collect();
    ctx.out(
        if text.is_empty() {
            "# nothing to do\n"
        } else {
            &text
        },
        &json!({ "written": done }),
    );
    Ok(0)
}

pub fn serve(ctx: &Ctx, port: u16) -> Res {
    // Fail early with the usual hint when there is nothing to show.
    ctx.workspace()?;
    crate::serve::serve(ctx.root.clone(), port)
        .map_err(|e| fail(2, "io", format!("serve: {e}")))?;
    Ok(0)
}

pub fn mcp(ctx: &Ctx) -> Res {
    crate::mcp::run(&ctx.root).map_err(|e| fail(2, "io", format!("mcp: {e}")))?;
    Ok(0)
}
