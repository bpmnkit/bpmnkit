//! Command-line definition (S10).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "landkit",
    version,
    about = "Check, query, edit and export .land system landscapes"
)]
pub struct Cli {
    /// Workspace root; every `*.land` below it is loaded.
    #[arg(long, global = true, default_value = ".")]
    pub root: PathBuf,
    /// One JSON document on stdout instead of landkit text.
    #[arg(long, global = true)]
    pub json: bool,
    /// Token budget (bytes / 4) of read answers.
    #[arg(long, global = true, default_value_t = 2000)]
    pub max_tokens: u32,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Clone, Default)]
pub struct WriteFlags {
    /// Show the diff, write nothing.
    #[arg(long)]
    pub dry_run: bool,
    /// Write even when the edit adds errors.
    #[arg(long)]
    pub force: bool,
    /// File for new statements (created when missing).
    #[arg(long)]
    pub file: Option<String>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Diagnostics of the workspace; exit 0 ok, 1 failing diagnostics, 2 usage or IO.
    Check {
        #[arg(long)]
        strict: bool,
    },
    /// Format `.land` files in place.
    Fmt {
        /// Only list files that would change (exit 1 when any).
        #[arg(long)]
        check: bool,
        files: Vec<String>,
    },
    Summary {
        #[arg(long, default_value_t = 1)]
        depth: u32,
        #[arg(long)]
        after: Option<String>,
    },
    Describe {
        id: String,
        #[arg(long)]
        after: Option<String>,
    },
    /// Selector or free text.
    Find {
        query: String,
        #[arg(long)]
        after: Option<String>,
    },
    Deps {
        id: String,
        #[arg(long = "in", conflicts_with_all = ["out", "both"])]
        in_: bool,
        #[arg(long, conflicts_with = "both")]
        out: bool,
        #[arg(long)]
        both: bool,
        #[arg(long, default_value_t = 1)]
        depth: u32,
        #[arg(long)]
        after: Option<String>,
    },
    Impact {
        id: String,
        #[arg(long)]
        after: Option<String>,
    },
    Path {
        a: String,
        b: String,
        #[arg(long)]
        after: Option<String>,
    },
    Process {
        id: String,
        #[arg(long)]
        after: Option<String>,
    },
    /// `add <kind> <fqn> ["Title"] [k=v…]`
    Add {
        kind: String,
        id: String,
        /// Optional title, then `k=v` pairs.
        rest: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Set {
        id: String,
        props: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Unset {
        id: String,
        keys: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Connect {
        from: String,
        to: String,
        #[arg(long)]
        label: Option<String>,
        props: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Disconnect {
        from: String,
        to: String,
        #[arg(long)]
        label: Option<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Link {
        process: String,
        element: String,
        #[arg(required = true)]
        targets: Vec<String>,
        #[arg(long)]
        note: Option<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Unlink {
        process: String,
        element: String,
        targets: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    Rename {
        id: String,
        new_id: String,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// New parent, or `-` for the root.
    Move {
        id: String,
        parent: String,
        #[command(flatten)]
        w: WriteFlags,
    },
    Remove {
        id: String,
        #[arg(long)]
        cascade: bool,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Edit ops as JSON lines on stdin.
    Apply {
        #[command(flatten)]
        w: WriteFlags,
    },
    Views,
    Layout {
        view: String,
    },
    Export {
        #[command(subcommand)]
        what: Export,
    },
    Bpmn {
        #[command(subcommand)]
        what: Bpmn,
    },
    Serve {
        #[arg(long, default_value_t = 4270)]
        port: u16,
    },
    /// The agent guide (≤ 1200 tokens).
    Guide,
    /// JSON schema of the model.
    Schema,
    Init {
        /// Append a landkit block to AGENTS.md / CLAUDE.md.
        #[arg(long)]
        ai: bool,
    },
    /// MCP server on stdio.
    Mcp,
}

#[derive(Subcommand)]
pub enum Export {
    Json {
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Svg {
        #[arg(long)]
        view: Option<String>,
        /// Directory (all views) or file (with `--view`).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Html {
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Mermaid {
        #[arg(long, default_value = "index")]
        view: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum Bpmn {
    Links { file: String },
    Scan,
}
