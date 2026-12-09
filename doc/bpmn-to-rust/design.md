# BPMN → standalone Rust app: design

Status: proposal (2026-12-02). Plan: [plan.md](plan.md).

Goal: `bpmnkit compile order.bpmn --out order-app/` writes a complete cargo project. `cargo run` executes
the process. No engine, no BPMN/XML parsing at runtime: the process graph is Rust code.

## 1. Feasibility

Feasible. Everything needed exists: `bpmnkit-bpmn` (model + Zeebe extensions), `bpmnkit-feel` (public AST,
parse-once `Expression`), `bpmnkit-dmn` (`evaluate_decision_graph`), and `bpmnkit-codegen` (the `Emitter` →
`GenFile{Generated|Once}` pipeline, `write --check`, lockfile, prettyplease, insta goldens) which today emits
job-worker crates. `apps/reebe/crates/reebe-engine/src/processor/` is the semantic reference
(`bpmn_element.rs`, `join.rs`, `multi_instance.rs`, `catch_event.rs`, `timer.rs`, `message.rs`).

BPMN is an arbitrary graph (loops, unstructured joins), so translating to structured `async` blocks does not
work in general. The generated code is a **token state machine**: one enum variant per flow node, one `match`
arm per node with its successors hard-coded. A small runtime library drives tokens.

### Scope

| Element | v1 | How |
|---|---|---|
| None start / end, terminate end | yes | pure generated |
| Sequence flow, conditions, default flow | yes | generated `if` chain over FEEL |
| Loops (back edges) | yes | free: graph is a state machine |
| Exclusive gateway | yes | pure generated |
| Parallel gateway fork/join | yes | generated; rt counts arrived tokens per join |
| Inclusive gateway | yes | fork generated; join uses a compile-time upstream node set, rt checks no live token in it |
| Service / send task, message throw/end | yes | `Handlers` trait method per job type |
| Script task (FEEL `zeebe:script`) | yes | generated FEEL eval |
| Business rule task (`zeebe:calledDecision`) | yes | DMN embedded with `include_str!`, `bpmnkit-dmn` linked; job-type variant → handler |
| User task, manual task | yes | rt `UserTasks` hook: stdin prompt or HTTP (feature `http`) |
| Receive task, message catch, message start | yes | rt message correlation (name + FEEL key) |
| Timer catch / start (duration, date, cycle) | yes | rt timer wheel on tokio |
| Event-based gateway | yes | rt race, first event wins, others cancelled |
| Boundary timer / message / error (interrupting + non-interrupting) | yes | rt scope cancel; error codes matched in generated code |
| Embedded sub-process | yes | nested scope, nodes inlined in the same enum |
| Call activity | yes if the called process is in the input files | compiled as a second graph in the same crate |
| Multi-instance (sequential, parallel), `inputCollection`/`outputCollection`/completion condition | yes | rt scope per item |
| `zeebe:ioMapping`, task headers | yes | generated FEEL eval into scope variables |
| Event sub-process, escalation, signal, link events | phase 4 | |
| Compensation, transaction, ad-hoc sub-process, conditional events, complex gateway, cron timers, listeners | no | compile error `Unsupported{element_id, kind}` |

Unsupported input never produces a half-working crate: the compiler returns all diagnostics and writes nothing.

## 2. Architecture

```
*.bpmn (+ *.dmn) ──parse──► bpmnkit-bpmn model ──lower──► ProcessIr ──emit──► Vec<GenFile> ──write──► crate
                                    (bpmnkit-codegen::process)        (existing Emitter / write.rs)
```

### Where code lives

- `crates/bpmnkit-codegen/src/process/` (new module, feature-free): `ir.rs`, `lower.rs`, `emit.rs`, `diag.rs`.
  Reuses `GenFile`, `write.rs`, `names.rs`, `lock.rs`. No new generator crate.
- `crates/bpmnkit-process-rt/` (new published crate, the "tiny runtime"): scheduler, scopes, joins, timers,
  messages, persistence trait, optional HTTP. Deps: `tokio`, `serde`, `serde_json`, `bpmnkit-feel`; `axum`
  behind `http`. Not an engine: it has no BPMN model and cannot run a process it was not compiled with.
- `crates/bpmnkit-cli`: `Cmd::Compile` (`bpmnkit compile <files…> --out <dir> [--name] [--check] [--http]`),
  added to the native-command list; mirrors `worker gen`.

### ProcessIr

```rust
struct ProcessIr { id, name, nodes: Vec<Node>, scopes: Vec<Scope>, start: Vec<NodeId>, messages, decisions }
struct Node { id: NodeId, bpmn_id, scope: ScopeId, kind: NodeKind, out: Vec<Flow>, boundaries: Vec<Boundary> }
enum NodeKind { Pass, Job{ty, retries, headers}, Script{expr, result}, Decision{id, result}, UserTask{..},
                Xor, AndFork, AndJoin{arity}, OrFork, OrJoin{upstream: Vec<NodeId>}, EventGw,
                CatchTimer(Timer), CatchMessage{name, key}, Throw{ty}, SubProcess{scope}, Call{process},
                End, Terminate, ErrorEnd{code} }
struct Flow { target: NodeId, cond: Option<ExprId>, default: bool }
```

Lowering validates everything statically: FEEL parses, flow targets exist, joins are classified
(fork/join/mixed gateways are split into join+fork), inclusive-join upstream sets are computed, error codes
resolve to a boundary. The IR is the golden-test surface and the contract between phases.

### Generated crate

```
order-app/
  Cargo.toml            Generated   deps: bpmnkit-process-rt, bpmnkit-feel, tokio, serde_json (+ bpmnkit-dmn if used)
  bpmnkit.lock          Generated   existing lockfile mechanism; source hashes
  src/main.rs           Generated   CLI: run [--vars json] | serve (http) | resume <id>
  src/process.rs        Generated   enum Node, step(), EXPRS, Handlers trait
  src/handlers.rs       Once        user code: impl Handlers, todo!() stubs — never overwritten
  resources/*.dmn       Generated   embedded with include_str!
```

`process.rs` sketch:

```rust
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Node { Start, ChargeCard, GwApproved, Ship, Reject, End }

pub trait Handlers: Send + Sync + 'static {
    async fn charge_card(&self, job: Job) -> Result<Vars, JobError>;   // one per distinct job type
}

impl<H: Handlers> Process for Order<H> {
    type Node = Node;
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Step<Node> {
        match node {
            Node::Start => Step::to(Node::ChargeCard),
            Node::ChargeCard => { let out = self.h.charge_card(cx.job("charge-card")).await?; cx.merge(out); Step::to(Node::GwApproved) }
            Node::GwApproved => if cx.test(&E0) { Step::to(Node::Ship) } else { Step::to(Node::Reject) },
            Node::Ship => Step::fork([Node::A, Node::B]),
            Node::End => Step::End,
        }
    }
}
```

`Step` variants: `to`, `fork`, `join(JoinId)`, `wait(Wait::Timer|Message|UserTask|Race)`, `enter(scope)`,
`multi(…)`, `End`, `Terminate`, `Throw(code)`. Boundary events and scope structure are emitted as `const`
tables (`fn boundaries(node) -> &'static [Boundary]`), not parsed from XML.

### Tokens and parallelism

A token is `(Node, ScopeId)`. The rt loop pops runnable tokens and runs each `step` as a task on a tokio
`JoinSet`, so parallel branches and multi-instance bodies run concurrently. Variable writes go through
`Cx` and are applied by the single scheduler task, so there are no locks in generated code. Joins, races,
scope cancellation (interrupting boundary, terminate) are rt bookkeeping keyed by generated ids.

### Persistence (optional)

Instance state = `{tokens, scope tree + variables, join counters, pending timers/messages/user tasks}`; all
`Serialize` because `Node` is. `trait Store { save(&Snapshot), load(id) }`; rt snapshots after each scheduler
turn. v1 ships `MemoryStore` (default) and `JsonFileStore` (`--state-dir`). Handlers are at-least-once after a
crash; documented. A `bpmnkit.lock` hash in the snapshot refuses resume across an incompatible regenerate.

### FEEL

Link `bpmnkit-feel`, do not transpile (v1). Each expression is parsed at **compile time** for validation and
emitted as `static E0: LazyLock<Expression>`; runtime cost is one parse per expression per process lifetime.
Reason: FEEL semantics (decimal, null propagation, temporal, ranges) are large and already conformance-tested;
a second implementation would drift. Phase 4 adds a fast path through the public `ast`: literals and
`name <op> literal` comparisons compile to native Rust, the rest stays linked. Variables are
`bpmnkit_feel::Context`; `Vars` converts from/to `serde_json::Value`.

### Service tasks and user tasks

- One `Handlers` trait method per distinct `zeebe:taskDefinition type` (names via `names.rs`). `Job` carries
  variables (after input mapping), headers, element id, attempt. `JobError::Fail` → retry up to `retries`
  with backoff, then the instance stops with an incident-style error; `JobError::Bpmn{code}` → error boundary.
- `handlers.rs` is `GenFile::Once`; adding a task to the BPMN makes the crate fail to compile until the user
  implements the new method. That is the intended feedback loop.
- User tasks: rt keeps a pending list. Default `main.rs` prompts on stdin (`run`). With `--http`, `serve`
  exposes `POST /instances`, `GET /tasks`, `POST /tasks/{id}/complete`, `POST /messages`. A user can replace
  the hook via `trait UserTasks`.

## 3. Testing

1. **IR goldens** (insta): `tests/process/<case>/input.bpmn` → `ProcessIr` debug snapshot.
2. **Emit goldens** (insta): generated `process.rs`, `Cargo.toml`, `main.rs` per case; all output is parsed
   with `syn` (already the case via prettyplease).
3. **Runtime unit tests** in `bpmnkit-process-rt` with hand-written `Process` impls (joins, races, cancel,
   multi-instance, snapshot round-trip); `tokio::time::pause` for timers.
4. **Compile-and-run** (`tests/process_e2e.rs`): generates every case into one temp cargo workspace with path
   deps on this repo and a shared target dir, drops in a test `handlers.rs`, runs
   `cargo run -- run --vars … --trace`, and compares the element-id trace and final variables with
   `expected.json`. One cargo build for all cases. Runs in `cargo test --workspace` (so in `verify:rust`).
5. **Conformance reuse**: `conformance/` holds no execution traces (it is parse/layout/lint/FEEL), so it is
   used as a corpus: every `conformance/bpmn/*/input.bpmn` and `conformance/builder/*/expected/output.bpmn`
   must either lower to IR or return a typed `Unsupported`; never panic. FEEL correctness is inherited from
   `conformance/feel`. Assumption: differential traces against `reebe` are a later addition, not v1.

## 4. Assumptions and decisions

- Target dialect is Camunda 8 / Zeebe extensions, same as reebe. One instance model per binary run (`run`) or
  many (`serve`).
- Generated crates target tokio and rust-version 1.94; native `async fn` in traits, no `async-trait`.
- A runtime crate is acceptable under "no engine": it holds scheduling primitives only, no process model.
- New crate `bpmnkit-process-rt` follows `doc/rust-crates-release.md`; `tokio`/`axum` are the only new deps.
- Multi-process files: every executable process is compiled; `--process <id>` picks the entry point.

## 5. Phase 1 runtime: decisions (2026-12-02)

Contract: `crates/bpmnkit-process-rt/src/api.rs`. Changes against plan.md's sketch (phase 2 does not
depend on them; phase 3 emits against `api.rs`):

- `Tables<N>` = `{ element_id: fn(N) -> &str, scopes: &[ScopeDef{start}], boundaries: &[Boundary], joins: &[JoinDef] }`.
- `Wait` is const-constructible so `Race(&'static [(Wait, N)])` stays static: timer values, message names
  and correlation keys are `Arg::Lit(&str) | Arg::Expr(&'static Expr)`, evaluated by the rt in the
  token's scope when the wait starts. `Expr = LazyLock<bpmnkit_feel::Expression>`.
- `Enter(scope, next)`/`Multi{body, next, ..}`: `next` is the continuation in the parent scope after the
  child scope instance(s) complete. A multi-instance *task* is lowered to a body scope whose node returns
  `End` (the rt has one MI mechanism, over scopes).
- `Fault = Job(JobError) | Incident(String)`; `JobError = Fail{message, backoff} | Bpmn{code, message}`.
  `Fail` re-runs the step (writes discarded) until `attempt == retries` (given by `cx.job(ty, retries)`),
  default backoff 1 s doubling, capped 60 s. `Bpmn` behaves as `Step::Throw` from the node.
- `Vars = serde_json::Map<String, Value>` (serialisable); FEEL contexts are built per evaluation.
- Variable writes: `cx.set`/`cx.merge` propagate like Zeebe (nearest scope instance that defines the name,
  else the root); `cx.set_local` writes the token's scope instance. Applied after the step returns.
- Instance API (`sched.rs`): `Instance::new(Arc<P>, Vars)`, `run().await -> Status` runs until nothing is
  runnable and no timer is pending (timers are awaited on tokio time, so `time::pause` tests are instant);
  `Status = Completed | Terminated | Waiting | Failed(Fault)`. External input between runs:
  `correlate(name, key, vars) -> bool` (no buffering: an unmatched message is dropped and returns false),
  `complete_task(id, vars)`, `tasks()`. `snapshot()`/`Instance::restore(Arc<P>, Snapshot)`; timer deadlines
  are stored as wall-clock millis derived from a (tokio `Instant`, `SystemTime`) base pair.
- Trace: element id recorded when a token enters a node (`trace()`; `--trace` prints one per line).
- Parallel join counts arrivals per (scope instance, join), not per incoming flow; two tokens on one flow in
  a loop could fire a join early (same simplification as many engines; noted, not handled).
- Interrupting boundaries abort the running step task (handler future dropped); the handler may have had
  side effects (at-least-once, as documented for crashes).
- Feature `http` (axum) is added in phase 4 with `http.rs`; phase 1 ships no feature flags.
- Implemented deltas: `Arg`/`Timer`/`Wait`/`MultiSpec` compare FEEL expressions by pointer (needed for
  `Step: PartialEq`). An `Enter`/`Multi` token stays alive as owner of its child scope instance(s).
  `Snapshot` is non-generic (nodes as JSON); a multi-instance activity in flight restarts from its node on
  restore. Retry re-runs appear again in the trace. Output collections hold `null` for cancelled
  instances. Known gap: a scope with partial parallel-join arrivals and no live tokens completes instead
  of being reported stuck.
## 6. Phase 2 lowering decisions (as built)

- IR: `Start{node, kind: None|Timer|Message}`; boundary events get their own `Pass` node that `Boundary.node` points to; `Throw{ty,retries,headers}` covers send tasks and message throw/end events; `Timer` values live in the shared expression table; `Call` carries propagate flags. IR derives `Debug, Clone, PartialEq` only (no `Serialize`).
- Exclusive gateway with several incoming flows is one `Xor` (implicit merge). Parallel/inclusive mixed gateways split into a join and a `<id>#fork` node. A single-flow gateway is `Pass`.
- Conditions only on flows leaving exclusive/inclusive gateways, FEEL only (`=` prefix); a gateway with >1 outgoing needs a condition or the default flow. Other expressions (ioMapping sources, timers, correlation keys) may be literals; script/MI/condition must be FEEL.
- `OrJoin.upstream` = nodes backward-reachable from the join's incoming flows within the scope; a boundary node counts its host as predecessor.
- Timer cycle literal must start with `R`, else Unsupported (cron). Dynamic (`=expr`) message names and job types: Unsupported. Message catch/receive/boundary need a correlation key.
- Error codes are recorded, not resolved against boundaries (runtime fault if unhandled); error boundary without code is catch-all.
- Business rule: `calledDecision` → `Decision` (checked by `id="…"` substring when DMN given), else `taskDefinition` → `Job`. Script task needs `zeebe:script` (or `taskDefinition` → `Job`).
- Unsupported: compensation, transaction, ad-hoc/event sub-process, complex gateway, conditional/signal/escalation/link events, multiple event definitions, listeners. Flows touching unsupported elements are dropped so one problem is one diagnostic.
- Multi-instance needs `zeebe:loopCharacteristics inputCollection`; `loopCardinality` and non-MI loops are ignored/unsupported.

## 7. Phase 3 emitter, CLI: decisions (2026-12-03)

Generated crate (`bpmnkit compile x.bpmn --out dir`): `Cargo.toml` (Generated; empty `[workspace]` so it
builds standalone; deps `bpmnkit-process-rt` (+ `bpmnkit-dmn` when decisions are called) as version deps,
or path deps under `--rt-path <dir with the crates>`; `tokio` with `rt-multi-thread, macros`),
`src/main.rs` (Generated: `bpmnkit_process_rt::cli::main(Process::new(handlers::App))`), `src/process.rs`
(Generated: `Node` enum, FEEL statics, tables, `Handlers` trait, `impl Process`), `src/handlers.rs` (Once:
`pub struct App` + `impl Handlers` stubs returning `job.external().await` since phase 8, so a compiled app serves its jobs to C8 workers), and
`resources/<file>.dmn` (Generated copies, `include_str!`'d).

- One process per crate. Several executable processes need `--process <id>`; else exit 2 listing ids.
- `Process::start`: the none start events; if there are none, every start event (timer/message start
  events then just start the instance, the trigger is not awaited).
- Node naming: `pascal(bpmn_id)`, deduplicated with a numeric suffix. Extra synthesized variants:
  `<X>Body` (multi-instance task body, ends with `End`) and `<X>Next` (routing continuation of a wait,
  join, sub-process, race arm or multi-instance node whose outgoing flows are not exactly one unconditional
  flow; its element id is the BPMN element's, so it shows twice in a trace).
- Routing after a node: 0 flows → `End`, 1 → `To`, several (non-gateway) → `Fork`. Exclusive: first true
  condition in document order, else default, else `Fault::Incident`. Inclusive fork: `ForkDyn` of the true
  conditions, else default, else incident. Joins: `Join(id, continuation)`.
- Event-based gateway arms continue at the catch event's `<X>Next`, so the catch event appears in the trace
  when it fires.
- Handlers: one `async fn` per distinct job type (service/send task, message throw/end), named
  `snake(type)`: `fn x(&self, job: Job) -> impl Future<Output = Result<Vars, JobError>> + Send`. Retries:
  `zeebe:taskDefinition retries` when a number literal, else 3.
- I/O mappings (rt `io.rs`): inputs are evaluated into the job's variables / the script's and decision's
  context; with no output mappings the result merges (`cx.merge`), else outputs are evaluated against
  visible vars + result and `cx.set`. Inputs on other elements are `set_local` in the current scope
  (approximation: Zeebe makes them locals of the element's own scope). User-task and catch-event output
  mappings are ignored in v1; completion/message variables merge as the rt does.
- Decisions: `bpmnkit_dmn::evaluate_decision_graph` over the parsed `resources/*.dmn` (lazy statics);
  `--dmn <file>` (repeatable) on the CLI.
- Call activities: unsupported in v1, built in phase 4 (§8).
- rt `cli.rs`: `run [--vars <json>|@file] [--trace] [--state-dir DIR] [--id ID]`, `resume <id> --state-dir DIR`.
  Prints one JSON object to stdout: `{"status": "completed|terminated|waiting|failed", "vars": {..},
  "trace": [..] (with --trace), "error": ".." (failed)}`. When waiting, pending user tasks are listed on
  stderr and one stdin line is read: `{"task": id, "vars": {..}}` or `{"message": name, "key": k, "vars":
  {..}}`; EOF ends with `waiting`. Exit code 0 except `failed` (1) and usage errors (2).
- CLI `bpmnkit compile <bpmn> --out DIR [--process ID] [--dmn F]... [--rt-path P] [--check]`: diagnostics
  → exit 2; `--check` drift → exit 1 (shared `write::check`).
- Built (emit/cli): the rt re-exports `serde`/`serde_json`, so generated crates depend only on the rt, tokio (+ dmn); the node enum uses `#[serde(crate = "bpmnkit_process_rt::serde")]`. `emit` returns `Err(Vec<Diag>)` for every failure (several processes without `--process`, unknown process, decision without a `--dmn` file, call activity, generator bugs).
- Built: a multi-instance task that waits (user task, catch) also gets a `<X>Done` variant (body continuation, returns `End`). Event-gateway arms are `static RACE_<n>` tables (a `Wait` holding `&Expr` cannot be promoted in a `step` body). Handler stubs are `async fn`; the trait uses `-> impl Future + Send`. Generated `process.rs` has `#![allow(dead_code, unused_variables, unused_mut)]`; `handlers.rs` is parsed and pretty-printed too (so its comments are `///` docs).
- Known gap (fixed in §8): `Instance::run` awaits pending timers, so the CLI could not read stdin while a timer was pending.
- Known gap: catch-event input and output mappings on event-gateway arms are ignored (user-task, catch-event and sub-process output mappings: §8).
- Built (cli/e2e): `compile` prints diagnostics itself as `element_id: kind: msg` (the `Diag` Display is `kind: id: msg`) and writes nothing on diagnostics. `tests/process_e2e.rs` replaces the package name (`p` in most cases) with `e2e-<case>`, strips the nested `[workspace]`, and keeps the workspace in `target/process-e2e/` (files rewritten only on change, so the build is cached). The `boundary-timer`, `timer-catch` and `event-gw` cases are not run: the first two need a clock, the third and the user-task-plus-timer combination hit the known gap above (verified: a user task with a boundary timer never reads stdin). The shipped `script-rule` DMN is a stub, so the e2e case `script-rule-dmn` uses `tests/process/script-rule-dmn/approve.dmn`. `mi-par` collects `[null, null, null]` because `=r` names no variable in the scope (kept as a regression of the current behaviour).

## 8. Phase 4 decisions

- Output mappings of nodes the rt completes itself: `Process::output_map(node) -> Option<Mapping>` (default `None`). On a wait completion (user task, message/timer catch, receive task) the completion variables are evaluated through the mapping (`io::mapped`, against visible vars plus completion vars) and only the mapped targets are written; on completion of a sub-process scope the mapping is evaluated against the finished instance's variables and written into the parent. The IR already carried `output` for every node. Not applied: multi-instance sub-processes (the MI output collection is the mechanism there) and event-gateway arms.
- Call activities are inlined by the emitter (`inline.rs`, IR unchanged): the callee's nodes, scopes and expressions are appended to the caller with shifted ids and the `Call` node is emitted as a sub-process entering the callee's root scope. Recursive calls are `Unsupported`. Chosen over a recursive `Instance` run because it needs no new rt call mechanism and keeps one trace, snapshot and set of boundaries.
- Call input mappings run in a synthesized `<call>#in` node inside the callee scope (locals of the callee); output mappings use the sub-process mechanism above. `propagateAllChildVariables=false` is `Process::isolated(node)`: variables first written inside the call stay in its scope (`Scopes::set_isolated`), only mapped outputs return. Not implemented: `propagateAllParentVariables=false` (the callee always sees the caller's variables), the callee's start event kind (timer/message start events just start it), a separate process-instance id/state for the callee.
- Resume: the CLI saves the snapshot at the top of each scheduler turn, so it exists before the stderr task prompt; e2e `killed_instance_resumes_in_a_new_process` kills the first run at the prompt and resumes in a new process.
- Definition hash: `Snapshot.definition` = FNV-1a 64 (hand-written, stable) over process id, sorted node element ids (`Process::node_ids`, emitted; default empty) and the tables (scope starts, boundaries, joins), 16 hex digits. `Snapshot::check_definition` runs in `Instance::restore` (incident) and in `resume` (exit 2). Snapshots without the field (`serde(default)`) are accepted. It catches added/removed/renamed elements, not rewired flows between unchanged elements.
- Timer gap: `Instance::run_until_idle` returns `Waiting` when only not-yet-due timers are pending; `next_timer()` gives the deadline. The CLI reads stdin on a thread (`run_with` input is now `BufRead + Send + 'static`) and selects between a line and the next timer; at EOF it falls back to `run()` (awaits the remaining timers). e2e `boundary-timer` and `event-gw` now run; `timer-catch` stays out (needs a clock).
- HTTP (rt feature `http`, `src/http.rs`; axum with `default-features = false` plus `http1,json,tokio`, so a build without the feature pulls no axum): `router(Arc<P>, Option<PathBuf>)` / `serve` / `main(p, args)`. Instances sit in one tokio `Mutex<BTreeMap>`; each external input runs `run_until_idle` under the lock and, if a timer is pending, spawns a pump task that sleeps until `next_timer()` and re-runs (extra pumps are harmless: `run_until_idle` is idempotent). With a state dir each instance gets a `JsonFileStore`.
- Endpoints: `POST /instances` (409 on a duplicate id, ids default to `<process>-<n>`), `GET /instances/{id}`, `GET /tasks`, `POST /tasks/{id}/complete` (`{instance, vars}`; task ids are per instance, so the instance is part of the body; 404 for an unknown instance or task), `POST /messages` (`{matched}` = instances that took the message; each takes it at most once). Added `Instance::status()`.
- `compile --http` (`ProcessOptions::http`): the manifest depends on the rt with `features = ["http"]` and `main.rs` dispatches `serve` to `http::main`, else `cli::main`. Without the flag the output is byte-identical. Cut: restoring saved instances at `serve` start-up (use `resume`), auth/TLS, graceful shutdown, a generated-crate e2e test of `serve`.


**Generated `main` runs a current-thread tokio runtime.** Token steps complete in poll order, so traces of
parallel branches are reproducible (the e2e expected traces depend on it). Handlers stay async; CPU-heavy
work belongs in `tokio::task::spawn_blocking`.
