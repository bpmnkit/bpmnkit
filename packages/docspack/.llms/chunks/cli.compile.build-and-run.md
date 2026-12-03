# bpmnkit compile — Build and run

| Option | Meaning |
|--------|---------|
| `--build` | Generate, then `cargo build` (debug). Prints the binary path. |
| `--release` | Release profile (stripped, thin LTO). Implies `--build`. |
| `--target TRIPLE` | Cross target, e.g. `x86_64-unknown-linux-musl` for a static binary. Implies `--build`. |
| `--run [-- ARGS]` | Build, then run the binary with `ARGS`. Exits with its exit code. |
| `--watch` | Regenerate, rebuild and restart whenever the BPMN or a `--dmn` file changes. Implies `--run`; with `--build` it only rebuilds. |

Builds use one target directory, `$BPMNKIT_HOME/target` (default `~/.cache/bpmnkit/target`; an existing
`CARGO_TARGET_DIR` wins). It is set through the environment, so the generated crate stays a plain
portable crate. The crate also gets a pinned `Cargo.lock` (written once; cargo keeps it up to date), so
every project resolves the same dependency versions and reuses the compiled ones, and `[profile.dev]
debug = "line-tables-only"` keeps debug binaries small. Measured numbers: `doc/bpmn-to-rust/speed-and-deploy.md`.

---
Source: https://bpmnkit.com/docs/cli/compile
