//! `bpmnkit compile` (design `doc/bpmn-to-rust/design.md` §7): a BPMN process to a standalone
//! Rust crate.

use std::path::{Path, PathBuf};

use bpmnkit_codegen::process::{emit, lower, DiagKind, ProcessOptions};
use bpmnkit_codegen::write::{check, write};
use clap::Args;

#[derive(Args)]
pub struct CompileArgs {
    /// The BPMN file
    bpmn: PathBuf,
    /// Output directory of the generated crate
    #[arg(long)]
    out: PathBuf,
    /// The process to compile when the file has several executable ones
    #[arg(long)]
    process: Option<String>,
    /// DMN file for the business rule tasks; repeatable
    #[arg(long)]
    dmn: Vec<PathBuf>,
    /// Directory holding the `bpmnkit-*` crates: path dependencies instead of version ones
    #[arg(long)]
    rt_path: Option<String>,
    /// Also emit `serve [--addr A] [--state-dir D]`: the process behind an HTTP API
    #[arg(long)]
    http: bool,
    /// Exit 1 when generated files differ from what would be written; writes nothing
    #[arg(long)]
    check: bool,
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn absolute(p: &str) -> String {
    std::fs::canonicalize(p)
        .or_else(|_| std::path::absolute(p))
        .map_or_else(|_| p.to_owned(), |x| x.to_string_lossy().into_owned())
}

pub fn run(a: &CompileArgs) -> i32 {
    match compile(a) {
        Ok(code) => code,
        Err(e) => crate::fail(&e),
    }
}

fn compile(a: &CompileArgs) -> Result<i32, String> {
    let xml = read(&a.bpmn)?;
    let defs = bpmnkit_bpmn::parse_bpmn(&xml).map_err(|e| format!("{}: {e}", a.bpmn.display()))?;
    let mut dmn = Vec::new();
    for p in &a.dmn {
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        dmn.push((name, read(p)?));
    }
    let opts = ProcessOptions {
        process: a.process.clone(),
        // Cargo resolves path deps from the generated crate, not the cwd, so a relative path breaks.
        rt_path: a.rt_path.as_deref().map(absolute),
        http: a.http,
    };
    let files = lower(&[defs], &dmn)
        .and_then(|ir| emit(&ir, &dmn, &opts))
        .map_err(|diags| {
            for d in &diags {
                let kind = match d.kind {
                    DiagKind::Unsupported => "unsupported",
                    DiagKind::Invalid => "invalid",
                };
                eprintln!("{}: {kind}: {}", d.element_id, d.msg);
            }
            diags.len()
        });
    let files = match files {
        Ok(f) => f,
        Err(n) => {
            eprintln!("bpmnkit: {n} diagnostic(s); nothing written");
            return Ok(2);
        }
    };
    if a.check {
        let drift = check(&a.out, &files);
        for d in &drift {
            eprintln!("{d}");
        }
        if drift.is_empty() {
            println!("{}: up to date", a.out.display());
            return Ok(0);
        }
        eprintln!(
            "bpmnkit: {} file(s) drifted; run `bpmnkit compile` again",
            drift.len()
        );
        return Ok(1);
    }
    let done = write(&a.out, &files).map_err(|e| format!("{}: {e}", a.out.display()))?;
    println!(
        "{}: {} created, {} updated, {} unchanged, {} kept (yours)",
        a.out.display(),
        done.created.len(),
        done.updated.len(),
        done.unchanged.len(),
        done.kept.len()
    );
    Ok(0)
}
