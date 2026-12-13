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
        /// Warnings fail too (exit 1).
        #[arg(long)]
        strict: bool,
    },
    /// Format `.land` files in place.
    Fmt {
        /// Only list files that would change (exit 1 when any).
        #[arg(long)]
        check: bool,
        /// Files to format (default: all).
        files: Vec<String>,
    },
    /// Counts and top-level elements; `--depth` levels of children.
    Summary {
        /// Child levels to show.
        #[arg(long, default_value_t = 1)]
        depth: u32,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// One element: title, props, features, edges, children.
    Describe {
        /// Element id (FQN).
        id: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// Selector or free text.
    Find {
        /// Selector (`kind=service tech=Kafka`) or free text.
        query: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// Dependencies of an element (`--in` dependents, `--out` dependencies, `--both`), `--depth` hops.
    Deps {
        /// Element id (FQN).
        id: String,
        /// Dependents only.
        #[arg(long = "in", conflicts_with_all = ["out", "both"])]
        in_: bool,
        /// Dependencies only.
        #[arg(long, conflicts_with = "both")]
        out: bool,
        /// Both directions (default).
        #[arg(long)]
        both: bool,
        /// Hops to follow.
        #[arg(long, default_value_t = 1)]
        depth: u32,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// Transitive dependents: what breaks when this element changes.
    Impact {
        /// Element id (FQN).
        id: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// Shortest dependency path between two elements.
    Path {
        /// Start element.
        a: String,
        /// End element.
        b: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// A process: its steps and the elements each step links to.
    Process {
        /// Element id (FQN).
        id: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// Secrets checklist per system: env, store, create, owner, rotate, users, BPMN refs. Never values.
    Secrets {
        /// Element id, process id or selector (`owner=payments`, `shop.**`); default all.
        selector: Option<String>,
        /// `text` (landkit), `json`, or `env` (a `.env.example` with empty values).
        #[arg(long, value_parser = ["text", "json", "env"], default_value = "text")]
        format: String,
        /// Cursor from a truncated answer.
        #[arg(long)]
        after: Option<String>,
    },
    /// `add <kind> <fqn> ["Title"] [k=v…]`
    Add {
        kind: String,
        id: String,
        /// Optional title, then `k=v` pairs (a first argument shaped `key=value` is a pair, not a title).
        rest: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Set `k=v` props on an element.
    Set {
        /// Element id (FQN).
        id: String,
        /// `k=v` pairs.
        props: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Remove props by key from an element.
    Unset {
        /// Element id (FQN).
        id: String,
        /// Prop keys to remove.
        keys: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Add an edge `from -> to`, optional `--label` and `k=v` props.
    Connect {
        /// Source element.
        from: String,
        /// Target element.
        to: String,
        /// Edge label.
        #[arg(long)]
        label: Option<String>,
        /// `k=v` pairs.
        props: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Remove the edge `from -> to` (`--label` picks one of several).
    Disconnect {
        /// Source element.
        from: String,
        /// Target element.
        to: String,
        /// Pick one edge when several exist.
        #[arg(long)]
        label: Option<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Link a process element (BPMN task id) to landscape targets, `--note` optional.
    Link {
        /// Process id.
        process: String,
        /// BPMN element id inside the process.
        element: String,
        /// Landscape elements the step touches.
        #[arg(required = true)]
        targets: Vec<String>,
        /// Free-text note on the link.
        #[arg(long)]
        note: Option<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Remove links from a process element to targets (all when none given).
    Unlink {
        /// Process id.
        process: String,
        /// BPMN element id inside the process.
        element: String,
        /// Targets to unlink (default: all).
        targets: Vec<String>,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Rename an element id and every reference to it.
    Rename {
        /// Current id.
        id: String,
        /// New id.
        new_id: String,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// New parent, or `-` for the root.
    Move {
        /// Element to move.
        id: String,
        /// New parent id, or `-` for the root.
        parent: String,
        #[command(flatten)]
        w: WriteFlags,
    },
    /// Delete an element; `--cascade` also its children and edges.
    Remove {
        /// Element id (FQN).
        id: String,
        /// Also delete children and their edges.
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
    /// List views (automatic and declared) with their element counts.
    Views,
    /// Print the computed layout of one view.
    Layout {
        /// View id (see `views`).
        view: String,
    },
    /// Export the landscape: json, svg, html or mermaid.
    Export {
        /// Output format.
        #[command(subcommand)]
        what: Export,
    },
    /// BPMN integration: links found in `.bpmn` files.
    Bpmn {
        /// Action.
        #[command(subcommand)]
        what: Bpmn,
    },
    /// Live viewer over HTTP on 127.0.0.1; reloads when files change.
    Serve {
        /// Port to listen on (0 = any free port).
        #[arg(long, default_value_t = 4270)]
        port: u16,
    },
    /// The agent guide (≤ 1200 tokens).
    Guide,
    /// JSON schema of the model.
    Schema,
    /// Create a starter `main.land` when none exists.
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
    /// The full model as JSON.
    Json {
        /// Write here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Pre-rendered SVG per view.
    Svg {
        /// Only this view.
        #[arg(long)]
        view: Option<String>,
        /// Directory (all views) or file (with `--view`).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// One self-contained interactive HTML page.
    Html {
        /// Write here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// A view as a Mermaid flowchart.
    Mermaid {
        #[arg(long, default_value = "index")]
        /// View id.
        view: String,
        /// Write here instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum Bpmn {
    /// `.bpmn` links to landscape elements, and whether they resolve.
    Links {
        /// Path to the `.bpmn` file.
        file: String,
        /// The landkit process, when several share the file.
        #[arg(long)]
        process: Option<String>,
    },
    /// Links of every `.bpmn` under the root.
    Scan,
}
