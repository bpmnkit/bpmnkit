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

## Phases 9–17 — cloud flow (browser → build → deploy → operate)

Design and API contract: [cloud.md](cloud.md). Contracts are fixed there (meta fields §5, control-plane API §4,
`/internal/*` §4), so phases code against the document, not against each other.

Waves: **A** = 9, 10, 11, 12, 14, 15 in parallel (disjoint files) · **B** = 13 (needs 12) · **C** = 16 (needs all)
· 17 optional, any time after 9. No phase creates, deploys or deletes real cloud resources; tests use `wrangler dev
--local` / miniflare, a fake Fly API and stub HTTP servers on ephemeral ports. Each phase ends with the checks of
its language (Rust: fmt, clippy `-D warnings`, tests; TS: `pnpm biome check .`, `pnpm turbo typecheck test --filter <pkg>`)
and a `doc/progress.md` entry. New devDependencies go in the root `package.json`.

### Phase 9 — runtime: operate read API, meta, embedded BPMN (opus)

Owns: `crates/bpmnkit-process-rt/src/{engine.rs,http/**}`, `tests/c8_*.rs`; `crates/bpmnkit-c8-types/**` (search DTOs);
`crates/bpmnkit-codegen/src/process/emit.rs` + goldens (emit `resources/process.bpmn`, `Process::bpmn_xml()`,
`[profile.cloud]`); `crates/bpmnkit-cli/src/compile.rs`, `tests/compile.rs` (pass BPMN bytes, `--profile cloud`).
Does not touch: `sched.rs`, `bpmnkit-gateway`.

Tasks: 1 meta: `activeInstances`, `nextTimerAt`, `definitionHash` · 2 terminal-instance retention + element-instance
history from the trace sink · 3 search routes: process-definitions (`search`, `/{key}`, `/{key}/xml`),
process-instances, element-instances, variables, incidents, jobs (the filters `apps/studio/src/api/queries.ts` sends)
· 4 embedded BPMN + content-hash check in `POST /v2/deployments` · 5 `cloud` profile.

Test: `cargo test -p bpmnkit-process-rt --locked --features http` · `cargo test -p bpmnkit-codegen --locked` ·
`cargo test -p bpmnkit-cli --locked compile`.

### Phase 10 — gateway: token, pulled backends, draining, idle short-circuit (sonnet)

Owns: `crates/bpmnkit-gateway/**`.

Tasks: 1 `BPMNKIT_GATEWAY_TOKEN` bearer check (health exempt) · 2 `BPMNKIT_BACKENDS_URL` poll with ETag, shape
`{version, backends:[{url, partitionId, draining}]}`; env list still works · 3 `draining`: excluded from instance
creation and deployments, kept for key routes and fan-out · 4 job activation skips backends whose meta has
`activeInstances: 0` (absent field = poll, so old apps still work) · 5 fan-out + merge for the phase 9 search routes
(stub backends serve canned JSON; no dependency on phase 9 code).

Test: `cargo test -p bpmnkit-gateway --locked`.

### Phase 11 — builder agent, runner, images (sonnet)

Owns: `crates/bpmnkit-builder/**`, `crates/bpmnkit-runner/**` (both `publish = false`), their workspace lines,
`tools/cloud/{builder.Dockerfile,runner.Dockerfile,fly.builder.toml,fly.process.toml,fly.gateway.toml}`.

Tasks: 1 builder `POST /build` (build token; multipart `bpmn`, `dmn`, `profile`, `upload_url`): temp dir, run
`bpmnkit compile … --build` (executable overridable by `BPMNKIT_BUILDER_CMD`), stream NDJSON `{t,stream,line}` then
`{status, artifact, definitionHash, processIds, jobTypes, diagnostics}`, `PUT` the binary; one build at a time
(429 otherwise); exit after `BPMNKIT_IDLE_SECS` so the machine stops · 2 runner: `ARTIFACT_SHA`, `ARTIFACT_URL`,
`ARTIFACT_TOKEN`; cache in `$BPMNKIT_STATE_DIR/.bin`, sha256 verify, `exec … serve`; keeps the previous binary for
rollback · 3 builder image: rust + musl target + release `bpmnkit` + a generated sample crate built once with the
`cloud` profile so `target/` is warm; label with the lock hash · 4 Fly config templates (not applied).

Test: `cargo test -p bpmnkit-builder -p bpmnkit-runner --locked` (stub control plane on an ephemeral port; fake
compile command; one `#[ignore]` test with the real toolchain) · `docker build -f tools/cloud/builder.Dockerfile .` when docker exists.

### Phase 12 — control plane I: Worker skeleton, auth, builds (opus)

Owns: `apps/cloud/**` except the files phase 13 lists (`src/worker.ts`, `src/router.ts`, `src/auth/**`, `src/db/**`,
`migrations/0001_init.sql` with all §4 tables, `src/routes/{builds,tokens,envs,internal-artifacts}.ts`,
`src/do/build-session.ts`, `wrangler.jsonc`, `package.json`, `vitest.config.ts`, `tests/{auth,builds,tokens}.test.ts`).
Follow `apps/drop` for layout and test setup.

Tasks: 1 scaffold, D1/R2/DO bindings, `ProblemDetail` helper, CORS · 2 auth: Access JWT verifier (JWKS behind an
interface, faked in tests) + `bk_` tokens with scopes · 3 `POST/GET /builds`, source-hash dedupe · 4 `BuildSession`
DO: call the builder (`BUILDER_URL`), persist lines, SSE with `Last-Event-ID` replay, final log to R2 ·
5 artifact upload/download routes with per-build / per-deployment tokens · 6 tokens and envs routes.

Test: `pnpm --filter @bpmnkit/cloud test` (workers pool or miniflare; the builder is a stub `fetch` handler
injected through a service binding) · `pnpm --filter @bpmnkit/cloud exec wrangler dev --local` smoke.

### Phase 13 — control plane II: deployments, Fly client, C8 proxy, waker (opus)

Needs 12. Owns: `apps/cloud/src/{fly/**,routes/deployments.ts,routes/c8.ts,routes/internal-backends.ts,do/waker.ts}`,
`apps/cloud/tests/{deployments,c8,waker,fly}.test.ts`; adds its routes to `src/router.ts` (only shared file).

Tasks: 1 `FlyApi` interface (apps, Flycast IP, volumes, machines create/update/start/stop/destroy/wait) with a
`fetch` implementation and an in-memory fake · 2 deploy state machine (new partition vs in-place swap, health wait,
previous → `draining`, failure cleanup), `/events` SSE · 3 rollback, stop/start, delete with the
`activeInstances` guard · 4 `/internal/backends` with version/ETag · 5 `/api/*` (`x-profile: cloud:<env>`) and
`/c8/:env/v2/*` streaming proxy to the gateway with the service token (long polls must not be buffered) ·
6 `Waker` DO: poll meta after activity, alarm at `nextTimerAt`, reap drained deployments.

Test: `pnpm --filter @bpmnkit/cloud test` (fake `FlyApi`; gateway and apps as stub handlers; DO alarms driven by the
test runtime). No request leaves the test process.

### Phase 14 — codegen in the browser (sonnet)

Owns: `crates/bpmnkit-codegen-wasm/**` (wasm-bindgen, as `apps/reebe/crates/reebe-wasm`), `packages/compile-wasm/**`
(`private: true`; build script, typed wrapper, tests), workspace lines.

Tasks: 1 `check(bpmn, dmn[]) → Diag[]` and `generate(bpmn, dmn[], opts) → {path, content}[]` over
`bpmnkit_codegen::process` · 2 wasm-pack build wired into turbo, size budget in a test (< 1.5 MB gzip) ·
3 golden: wasm output equals the native emitter for three phase-2 cases.

Test: `cargo test -p bpmnkit-codegen-wasm --locked` · `pnpm turbo build test --filter @bpmnkit/compile-wasm`.

### Phase 15 — studio: deploy to cloud, operate (sonnet)

Owns: `apps/studio/src/{stores/cloud.ts,api/cloud.ts,components/cloud/**}`; edits `pages/{ModelDetail,Settings}.tsx`,
`stores/cluster.ts` and `api/client.ts` (profile `cloud:<env>`: base URL = control plane, auth header) only where
those hooks attach. Codes against cloud.md §4 with a `fetch` stub; uses `@bpmnkit/compile-wasm` behind a dynamic
import with a typed fallback (diagnostics unavailable) so it does not wait for phase 14.

Tasks: 1 `cloud` Zustand store (endpoint, token, builds, deployments; narrow selectors) + API client with SSE ·
2 Settings section · 3 ModelDetail: diagnostics, "Deploy to cloud", build drawer (log, status), deployment row
(rollback, stop) · 4 "Start instance" → InstanceDetail under the cloud profile · 5 mock worker toggle
(`@bpmnkit/worker-client`) · brand tokens per CLAUDE.md.

Test: `pnpm turbo typecheck test --filter @bpmnkit/studio` (store and client tests with stubbed `fetch`/`EventSource`).

### Phase 16 — local end-to-end emulation, runbook, docs (sonnet)

Needs 9–15. Owns: `tools/cloud/{e2e.sh,fake-fly.mjs,README.md}`, `.github/workflows/cloud-e2e.yml`,
`apps/landing/src/content/docs/` page "Build and deploy from the browser" (+ docspack build), `doc/features.md`,
`doc/roadmap.md`, `README.md` line, cloud.md §6 with measured local numbers.

Tasks: 1 `fake-fly.mjs`: Machines API subset that runs "machines" as local processes (runner + artifact) ·
2 `e2e.sh`: `wrangler dev --local`, builder agent, gateway, fake Fly → `POST /builds` → SSE until succeeded →
`POST /deployments` → create instance via `/c8/default/v2` → worker completes → assert `COMPLETED` → second version →
old one drains → rollback · 3 CI job · 4 runbook for the real setup (commands for the user to run: Fly org/apps,
builder image, `wrangler deploy`, secrets, Access); nothing is applied by the phase · 5 docs.

Test: `tools/cloud/e2e.sh` exits 0 with no outbound requests beyond crates/npm.

### Phase 17 (optional) — spike: wasm32 runtime on Workers + Durable Objects (opus, timeboxed)

Owns: `crates/bpmnkit-process-rt-do/**` (new, `publish = false`), `doc/bpmn-to-rust/workers-spike.md`.
Tasks: one generated sequence + timer + external-job process running in a DO under miniflare (`workers-rs`, timers
as alarms, DO storage as store); measure wasm size and list every `sched.rs`/`engine.rs` change a real port needs.
Deliverable: go/no-go with numbers. Test: `pnpm --filter … exec wrangler dev --local` script in the spike doc.
