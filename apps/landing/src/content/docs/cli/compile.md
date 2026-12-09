---
title: bpmnkit compile
description: Compile a BPMN process (with its DMN decisions) into a standalone Cargo project that runs the process with no engine and no XML parsing at runtime. What is generated, the flags, exit codes, running the binary and the v1 limits.
sidebar:
  order: 11
---

`bpmnkit compile` turns an executable BPMN process into a complete Rust crate. `cargo run` then
executes the process. The process graph is Rust code: there is no engine, and no BPMN or XML parsing
happens at runtime.

```sh
bpmnkit compile order.bpmn --run -- run --vars '{"amount":10}' --trace
```

One command: it generates `./<process-id>/`, builds it and runs the binary (arguments after `--` go to
the binary). Generating alone takes a few milliseconds; builds share one dependency cache, so only the
first project on a machine pays for compiling dependencies.

## Build and run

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

## What it writes

| File | Owner | Contents |
|------|-------|----------|
| `Cargo.lock` | yours | Written once: pinned dependency versions (cargo rewrites it as needed). |
| `Cargo.toml` | generated | An empty `[workspace]`, so the crate builds on its own. Depends on `bpmnkit-process-rt` (and `bpmnkit-dmn` when a decision is called). |
| `src/main.rs` | generated | Calls `bpmnkit_process_rt::cli::main(Process::new(handlers::App))`. |
| `src/process.rs` | generated | One `Node` enum variant per flow node, the FEEL expressions, the tables, the `Handlers` trait and `impl Process`. |
| `src/handlers.rs` | yours | Written once: a `pub struct App` and an `impl Handlers` with stubs that return `Ok(Vars::new())`, so a fresh crate runs. Edit it freely; `--check` does not overwrite it. |
| `resources/<file>.dmn` | generated | Copies of the decision files, embedded with `include_str!`. |

Files marked generated are rewritten on each compile. Keep your logic in `handlers.rs`.

## Options

| Option | Meaning |
|--------|---------|
| `--out DIR` | Output crate directory. Default `./<process-id>`. |
| `--process ID` | The process to compile. Required when the input has several executable processes; without it the command exits 2 and lists the ids. |
| `--dmn FILE` | A DMN file that business rule tasks call. Repeat the option for several files. |
| `--rt-path DIR` | Use path dependencies on the runtime crates in `DIR` instead of published version dependencies. |
| `--check` | Do not write. Compare the generated files with `DIR` and report drift. |

## Exit codes

| Code | Meaning |
|------|---------|
| `0` | The crate was written (or, with `--check`, matches the generated files). |
| `1` | `--check` found drift: the generated files in `DIR` differ from what the compiler would write. |
| `2` | Diagnostics or a usage error. The compiler prints every diagnostic and writes nothing, so an unsupported model never produces a half-working crate. |

## Running the binary

The generated binary has a `run` command and a `resume` command.

```sh
cargo run -- run [--vars <json>|@file] [--trace] [--state-dir DIR] [--id ID]
cargo run -- resume <id> --state-dir DIR
```

| Flag | Meaning |
|------|---------|
| `--vars` | Initial process variables as a JSON object, or `@file` to read them from a file. |
| `--trace` | Include the sequence of visited nodes in the output. |
| `--state-dir` | Directory where the instance is saved. Needed to `resume` a waiting instance. |
| `--id` | Instance id to use for a new run. |

### Waiting for people and messages

When the process reaches a user task or a message catch, the run stops with status `waiting`. The
pending user tasks are listed on stderr and the binary reads one line from stdin:

```json
{"task": "ReviewOrder", "vars": {"approved": true}}
{"message": "payment-received", "key": "order-42", "vars": {"paid": true}}
```

End of input (EOF) ends the run with status `waiting`. Resume it later with `resume <id>`.

### Output

Each run prints one JSON object to stdout:

```json
{
  "status": "completed",
  "vars": { "amount": 10, "approved": true },
  "trace": ["Start_1", "Gateway_1", "Task_charge", "End_1"]
}
```

| Field | Meaning |
|-------|---------|
| `status` | `completed`, `terminated`, `waiting` or `failed`. |
| `vars` | The process variables at the end of the run. |
| `trace` | Element ids in the order visited. Present only with `--trace`. |
| `error` | Present when `status` is `failed`. |

`run` and `resume` exit `0` for every status except `failed` (exit `1`). A usage error exits `2`.

## Handlers

Each service task, send task, and message throw or end event becomes one `async fn` on the
`Handlers` trait. The name is the job type in `snake_case`. Return the variables to merge into the
process, or a `JobError` to fail the job, which then follows the task's retries (from
`zeebe:taskDefinition retries`, default 3).

```rust
// src/handlers.rs (yours to edit)
impl Handlers for App {
    async fn charge_card(&self, job: Job) -> Result<Vars, JobError> {
        // Call the payment API with the job's inputs, then return the
        // variables to merge into the process.
        Ok(Vars::new())
    }
}
```

A handler can run more than once for the same job, because a failed attempt is retried. Make
handlers idempotent: use the process instance and job as the key for the external side effect.

## Supported elements (v1)

| Element | Support |
|---------|---------|
| None start and end events, terminate end event | Yes |
| Sequence flows with conditions and default flows; loops | Yes |
| Exclusive, parallel and inclusive gateways | Yes |
| Event-based gateway | Yes |
| Service, send and script tasks; message throw and end events | Yes |
| Business rule task (`zeebe:calledDecision`) | Yes, with `--dmn` |
| User and manual tasks | Yes (stdin or HTTP) |
| Receive tasks, message catch events, message start events | Yes |
| Timer catch and start events (duration, date, cycle) | Yes |
| Boundary timer, message and error events (interrupting and non-interrupting) | Yes |
| Embedded sub-processes | Yes |
| Multi-instance tasks (sequential and parallel) | Yes |
| I/O mappings and task headers | Yes |
| Call activities | No (compile error) |
| Cron timers | No (compile error) |
| Compensation, transactions, ad-hoc sub-processes, conditional events, complex gateways, listeners | No (compile error) |

## v1 limits

- **Call activities** are not supported. The runtime cannot call another process.
- **Cron timers** are not supported.
- **Timer and message start events** only start the instance. The trigger itself is not awaited.
- **Handlers run at least once.** See [Handlers](#handlers).
- **One process per crate.** Use `--process` to choose one when the input has several.

Unsupported elements are reported as `Unsupported` diagnostics with the element id and kind.
