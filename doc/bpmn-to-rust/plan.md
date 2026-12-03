# BPMN → standalone Rust app: implementation plan

Design: [design.md](design.md). Four phases, each one implementation session. Phase 1 and 2 are independent
(they meet at the `Process`/`Step` contract below); 3 needs both; 4 needs 3.

Every phase ends with: `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test --workspace --locked`, a `doc/progress.md` entry, and (phase 3+) `doc/features.md`.

## Shared contract (fix first, in phase 1 or 2, whichever starts)

`crates/bpmnkit-process-rt/src/api.rs`:

```rust
pub trait Process: Send + Sync + 'static {
    type Node: Copy + Eq + Hash + Serialize + DeserializeOwned + Send + Sync + 'static;
    const ID: &'static str;
    fn start(&self) -> &'static [Self::Node];
    fn tables(&self) -> &'static Tables<Self::Node>;          // scopes, boundaries, joins
    fn step(&self, node: Self::Node, cx: &mut Cx<'_>) -> impl Future<Output = Result<Step<Self::Node>, Fault>> + Send;
}
pub enum Step<N> { To(N), Fork(&'static [N]), ForkDyn(Vec<N>), Join(JoinId, N), Wait(Wait, N), Race(&'static [(Wait, N)]),
                   Enter(ScopeId, N), Multi(MultiSpec<N>), End, Terminate, Throw(String) }
```

## Phase 1 — runtime crate `bpmnkit-process-rt` (opus)

Concurrency and cancellation semantics; highest risk. Reference: `apps/reebe/crates/reebe-engine/src/processor/{join,multi_instance,catch_event,timer,message,scope}.rs`.

Files (new, `crates/bpmnkit-process-rt/`):
- `Cargo.toml` (workspace metadata as other crates; deps tokio, serde, serde_json, bpmnkit-feel; feature `http` → axum)
- `src/lib.rs`, `src/api.rs` (contract above), `src/vars.rs` (`Vars`, `Cx`: `test`, `eval`, `merge`, `job`)
- `src/sched.rs` (token loop on `JoinSet`, single-writer variable apply, trace sink)
- `src/scope.rs` (scope tree, variable shadowing, cancel), `src/join.rs` (parallel count, inclusive upstream check)
- `src/wait.rs` (timers: duration/date/cycle; message subscriptions name+key; race), `src/multi.rs`
- `src/boundary.rs` (interrupting / non-interrupting, error code match), `src/job.rs` (`Job`, `JobError`, retry)
- `src/store.rs` (`Snapshot`, `Store`, `MemoryStore`, `JsonFileStore`)
- `tests/{sequence,parallel,inclusive,race,boundary,multi,timer,snapshot}.rs` with hand-written `Process` impls
- root `Cargo.toml`: workspace dep entry; `deny.toml` if new licences appear

Tasks: 1 contract + `Vars`/`Cx` · 2 scheduler + exclusive/fork/parallel join · 3 scopes + terminate ·
4 waits (timer, message, race) under `tokio::time::pause` · 5 boundaries + `Throw` propagation ·
6 multi-instance · 7 inclusive join · 8 snapshot/restore round-trip · 9 trace output (`--trace` format: one element id per line).

Test: `cargo test -p bpmnkit-process-rt --locked`.

## Phase 2 — lowering: BPMN → `ProcessIr` (sonnet)

Pure, deterministic, snapshot-tested. No runtime dependency.

Files (`crates/bpmnkit-codegen/`):
- `src/process/mod.rs` (`pub fn lower(defs: &[BpmnDefinitions], dmn: &[(String, String)]) -> Result<Vec<ProcessIr>, Vec<Diag>>`)
- `src/process/ir.rs` (types from design §2), `src/process/diag.rs` (`Diag{element_id, kind: Unsupported|Invalid, msg}`)
- `src/process/lower.rs` (node/flow mapping, mixed-gateway split, scope assignment, boundary attach, MI, ioMapping, FEEL parse-check via `bpmnkit_feel::parse`)
- `src/process/analyze.rs` (join classification, inclusive upstream sets, error-code resolution, called-process resolution)
- `src/lib.rs`: `pub mod process;`
- `tests/process_ir.rs` + `tests/process/<case>/input.bpmn` (≈15 cases: sequence, xor-default, loop, and-fork-join, or-join, timer-catch, message-catch, event-gw, boundary-timer, boundary-error, subprocess, call-activity, mi-seq, mi-par, script+rule) + `tests/snapshots/`
- `tests/process_corpus.rs` (every `conformance/bpmn/*/input.bpmn` and `conformance/builder/*/expected/output.bpmn`: `Ok` or `Diag`, no panic)

Tasks: 1 IR + diag types · 2 lower flat processes · 3 gateways + analysis · 4 events/boundaries · 5 sub-process, call activity, MI · 6 corpus test.

Test: `cargo test -p bpmnkit-codegen --locked process` (accept snapshots with `cargo insta accept` after review).

## Phase 3 — emitter, CLI, end-to-end (opus)

Files:
- `crates/bpmnkit-codegen/src/process/emit.rs` (`ProcessEmitter`: `ProcessIr` → `GenFile`s: `Cargo.toml`, `src/main.rs`, `src/process.rs`, `src/handlers.rs` as `Once`, `resources/*.dmn`; `quote`-free string/`syn` building like `rust.rs`, formatted with prettyplease)
- `crates/bpmnkit-codegen/tests/process_emit.rs` (insta goldens for the phase-2 cases)
- `crates/bpmnkit-codegen/tests/process_e2e.rs` + `tests/process/<case>/{handlers.rs,vars.json,expected.json}` (one temp workspace, path deps, shared `CARGO_TARGET_DIR`, single `cargo build`, then run each binary)
- `crates/bpmnkit-cli/src/compile.rs`, `src/lib.rs` (`Cmd::Compile`, native-command list), `tests/compile.rs` (assert_cmd: writes files, `--check` exits 1 on drift, unsupported element exits 2 with diagnostics)
- `crates/bpmnkit-process-rt/src/cli.rs` (`run`, `resume`, stdin user-task prompt used by generated `main.rs`)
- Docs: `apps/landing/src/content/docs/` page "Compile BPMN to Rust" + `pnpm --filter @bpmnkit/docspack build`; `doc/features.md`; `README.md` one line

Tasks: 1 emit `process.rs` for sequence/xor · 2 forks/joins/tables · 3 waits, boundaries, scopes, MI · 4 handlers trait + `Once` stub · 5 `main.rs` + `Cargo.toml` (`--rt-path` for local path deps) · 6 e2e harness · 7 CLI + tests · 8 docs.

Test: `cargo test -p bpmnkit-codegen --locked` · `cargo test -p bpmnkit-cli --locked compile` · manual: `cargo run -p bpmnkit-cli -- compile bpmn-samples/order-process.bpmn --out /tmp/order && cargo run --manifest-path /tmp/order/Cargo.toml -- run`.

## Phase 4 — HTTP, persistence polish, extended elements (sonnet)

Independent sub-items; cut any that do not fit.

- `crates/bpmnkit-process-rt/src/http.rs` (feature `http`: `POST /instances`, `GET /tasks`, `POST /tasks/{id}/complete`, `POST /messages`); `compile --http` emits `serve`; test with `tower::ServiceExt::oneshot`.
- Resume: `resume <id>` e2e test (kill after a user-task wait, restart from `JsonFileStore`); lock-hash guard.
- Elements: event sub-process, escalation, signal (in-process broadcast), link events — lower + emit + rt + one e2e case each.
- FEEL fast path: `src/process/feel_native.rs` compiles literals and `name <op> literal` from `bpmnkit_feel::ast` to Rust; property test native == linked on `conformance/feel` cases that match the subset.
- `doc/roadmap.md` tick; crate release wiring per `doc/rust-crates-release.md`.

Test: `cargo test -p bpmnkit-process-rt --locked --features http` · `cargo test -p bpmnkit-codegen --locked`.

---

# Speed and deployment phases (see `speed-and-deploy.md`)

Order: **5 ∥ 6 ∥ 7** (separate branches, disjoint files) → **8** (needs all three).
Shared-file rule for the parallel branches: root `Cargo.toml` gets only the phase's own `[workspace.dependencies]`
lines; `Cargo.lock` conflicts are resolved by regenerating, never by hand; `doc/progress.md` entries go at the top
and a merge keeps both.

## Phase 5 — C8 REST v2 server in the runtime (opus)

Owns:
- `crates/bpmnkit-c8-types/**` (new, serde only; published-crate steps from CLAUDE.md): DTOs moved from
  `apps/reebe/crates/reebe-api/src/dto/{jobs,process_instances,messages,user_tasks,deployments,system}.rs`,
  `ProblemDetail`, `PageRequest`, `key.rs` (`encode(partition, counter)`, `partition_of(key)`)
- `crates/bpmnkit-process-rt/src/engine.rs` (new `Engine`: instance registry, persisted key generator, resume-all on
  start, external job queue with long poll + activation timeout, message buffer with TTL, user-task index)
- `crates/bpmnkit-process-rt/src/http.rs` → `src/http/**` (C8 subset of §3.2 + `GET /_bpmnkit/meta`; keeps
  `http::router` / `http::serve` so `compile --http` output is unchanged), `src/job.rs` (external-job hook:
  `Job::external()` parks the job for `/v2/jobs/activation`), `src/lib.rs` mod lines, `Cargo.toml`, `tests/http*.rs`, `tests/c8_*.rs`
- `apps/reebe/crates/reebe-api/src/dto/**` + its `Cargo.toml` (re-export from `bpmnkit-c8-types`; last task, cut if it does not fit)

Does not touch: `bpmnkit-codegen`, `bpmnkit-cli`, `sched.rs` and the other rt modules.

Tasks: 1 types crate + key codec · 2 `Engine` + keys + resume · 3 external job queue (activate/complete/fail/error)
· 4 messages + user tasks · 5 routes + `ProblemDetail`, replace the old API and its tests · 6 deployments verify + meta · 7 reebe re-export.

Test: `cargo test -p bpmnkit-c8-types --locked` · `cargo test -p bpmnkit-process-rt --locked --features http`
(hand-written `Process` impls, `tower::ServiceExt::oneshot`, one test driving `crates/bpmnkit-worker` against a bound port)
· `cargo test --manifest-path apps/reebe/Cargo.toml -p reebe-api` if task 7 is done.

## Phase 6 — gateway (sonnet)

Owns: `crates/bpmnkit-gateway/**` (new bin + lib, axum + a hyper client; own 3-line partition decode, switched to
`bpmnkit-c8-types::key` in phase 8), its `[workspace.dependencies]` lines.

Tasks: 1 config (`BPMNKIT_BACKENDS=http://a:8080,http://b:8080` or TOML) + meta discovery with refresh
· 2 route by process id (create instance, deployments), round-robin across partitions
· 3 route by key partition · 4 fan-out: job activation (long poll, merge, cap), messages, user-task search
· 5 `/v2/topology` aggregate, health, `ProblemDetail` for unknown process / no backend.

Test: `cargo test -p bpmnkit-gateway --locked` (stub axum backends on ephemeral ports).

## Phase 7 — fast path: one command, shared cache (sonnet)

Owns:
- `crates/bpmnkit-codegen/src/process/emit.rs` (only the `Cargo.toml`/`Cargo.lock` emission: lock template
  `src/process/templates/Cargo.lock` + freshness test, `[profile.dev] debug = "line-tables-only"`,
  `[profile.release] strip, lto = "thin"`) and the affected goldens
- `crates/bpmnkit-cli/src/compile.rs`, `tests/compile.rs`: `--run [-- args]`, `--build`, `--release`, `--target`, `--watch`;
  default `--out` (`./<process-id>`); shared `CARGO_TARGET_DIR` under `$BPMNKIT_HOME` (default `~/.cache/bpmnkit/target`)
- `scripts/bench-compile.mjs` + root `package.json` script `bench:compile`: measures every row of the target table,
  fails on a miss; writes the numbers into `speed-and-deploy.md` §1
- `apps/landing/src/content/docs/cli/compile.md` (+ `pnpm --filter @bpmnkit/docspack build`)

Tasks: 1 lock + profiles + freshness test · 2 `--run`/`--build`/`--release`/`--target` with the shared target dir
· 3 `--watch` · 4 bench script, record numbers; if "new project < 3 s" is missed, revisit the rejected options in §2 · 5 docs.

Test: `cargo test -p bpmnkit-codegen --locked` · `cargo test -p bpmnkit-cli --locked compile` · `pnpm bench:compile`.

## Phase 8 — external jobs in generated code, image, showcase (sonnet)

Needs 5, 6, 7 merged. Owns:
- `crates/bpmnkit-codegen/src/process/emit.rs` (handler stubs default to `job.external().await`; `Dockerfile` `FROM scratch`),
  `crates/bpmnkit-cli/src/compile.rs` (`--image`: musl release build + `docker build` when docker exists), goldens, e2e case
- `crates/bpmnkit-gateway/src/key.rs` → `bpmnkit-c8-types::key`
- `tools/compiled-showcase/**`: `order.bpmn`, `payment.bpmn`, `worker.mjs` (`@bpmnkit/worker-client`), `run.sh` (plain processes,
  single app), `docker-compose.yml` (two apps, two partitions of one, gateway, worker, check), `fly.toml`, `README.md`
- `.github/workflows/compiled-showcase.yml`; docs page "Deploy a compiled process" (+ docspack build), `doc/features.md`,
  `doc/roadmap.md`, `README.md` one line

Tasks: 1 external-job stubs + e2e · 2 `--image` · 3 `run.sh`: `bpmnkit bpmn` → `compile --build` → start → `bpmnkit deploy`
(verify) → `bpmnkit process-instance create` → worker completes jobs → publish message → complete user task → assert completed
· 4 compose with gateway · 5 Fly config (documented, not run in CI) · 6 CI workflow + docs.

Test: `cargo test -p bpmnkit-codegen --locked` · `cargo test -p bpmnkit-cli --locked compile` · `tools/compiled-showcase/run.sh` exits 0
· `docker compose -f tools/compiled-showcase/docker-compose.yml up --build --exit-code-from check`.
