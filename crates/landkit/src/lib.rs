//! The `landkit` binary as a library, so both bin names (`landkit`, `bpmnkit-land`) share one
//! entry point and integration tests can call commands directly. Commands arrive with S10.

pub mod cli;
pub mod cmd;
pub mod html;
pub mod load;
pub mod mcp;
pub mod serve;

use clap::Parser;

/// Entry point of both binaries; returns the process exit code.
pub fn run() -> i32 {
    // clap exits with 2 on usage errors and 0 on `--help` / `--version` by itself.
    cmd::dispatch(cli::Cli::parse())
}
