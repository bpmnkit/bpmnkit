//! The `landkit` binary as a library, so both bin names (`landkit`, `bpmnkit-land`) share one
//! entry point and integration tests can call commands directly. Commands arrive with S10.

pub mod cli;
pub mod cmd;
pub mod html;
pub mod load;
pub mod mcp;
pub mod out;
pub mod serve;

use clap::Parser;

/// Entry point of both binaries; returns the process exit code.
pub fn run() -> i32 {
    // Usage errors quote the rejected argument, so they leave through `out` like all output.
    match cli::Cli::try_parse() {
        Ok(c) => cmd::dispatch(c),
        Err(e) => {
            let text = e.render().to_string();
            let text = landkit_core::secret::Redacted::new(&text);
            if e.use_stderr() {
                out::stderr(&text);
            } else if let Err(err) = out::stdout(&text) {
                cmd::eput(&format!("error: stdout: {err}"));
            }
            e.exit_code()
        }
    }
}
