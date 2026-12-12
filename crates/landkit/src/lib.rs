//! The `landkit` binary as a library, so both bin names (`landkit`, `bpmnkit-land`) share one
//! entry point and integration tests can call commands directly. Commands arrive with S10.

pub mod cli;
pub mod cmd;
pub mod html;
pub mod load;
pub mod mcp;
pub mod serve;

use clap::Parser;

#[derive(Parser)]
#[command(
    name = "landkit",
    version,
    about = "Check, query, edit and export .land system landscapes"
)]
struct Cli {}

/// Entry point of both binaries; returns the process exit code.
pub fn run() -> i32 {
    Cli::parse();
    0
}
