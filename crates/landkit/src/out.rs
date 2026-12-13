//! Every byte the CLI, the MCP server and the viewer server send out leaves through here, as a
//! [`Redacted`]: the last line of the never-echo invariant. `tests/sinks.rs` fails when any
//! other module writes to stdout, stderr, a socket or an export file.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use landkit_core::secret::Redacted;

pub fn stdout(text: &Redacted) -> io::Result<()> {
    let mut o = io::stdout().lock();
    o.write_all(text.as_str().as_bytes())?;
    o.flush()
}

/// A failing stderr has nowhere left to report to.
pub fn stderr(text: &Redacted) {
    let _ = io::stderr().lock().write_all(text.as_str().as_bytes());
}

pub fn send(w: &mut impl Write, text: &Redacted) -> io::Result<()> {
    w.write_all(text.as_str().as_bytes())?;
    w.flush()
}

pub fn file(path: &Path, text: &Redacted) -> io::Result<()> {
    fs::write(path, text.as_str())
}
