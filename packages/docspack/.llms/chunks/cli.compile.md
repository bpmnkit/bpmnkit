# bpmnkit compile

`bpmnkit compile` turns an executable BPMN process into a complete Rust crate. `cargo run` then
executes the process. The process graph is Rust code: there is no engine, and no BPMN or XML parsing
happens at runtime.

```sh
bpmnkit compile order.bpmn --out order-app/
cd order-app
cargo run -- run --vars '{"amount":10}' --trace
```


## What it writes

| File | Owner | Contents |
|------|-------|----------|
| `Cargo.toml` | generated | An empty `[workspace]`, so the crate builds on its own. Depends on `bpmnkit-process-rt` (and `bpmnkit-dmn` when a decision is called). |
| `src/main.rs` | generated | Calls `bpmnkit_process_rt::cli::main(Process::new(handlers::App))`. |
| `src/process.rs` | generated | One `Node` enum variant per flow node, the FEEL expressions, the tables, the `Handlers` trait and `impl Process`. |
| `src/handlers.rs` | yours | Written once: a `pub struct App` and an `impl Handlers` with stubs that return `Ok(Vars::new())`, so a fresh crate runs. Edit it freely; `--check` does not overwrite it. |
| `resources/<file>.dmn` | generated | Copies of the decision files, embedded with `include_str!`. |

Files marked generated are rewritten on each compile. Keep your logic in `handlers.rs`.

---
Source: https://bpmnkit.com/docs/cli/compile
