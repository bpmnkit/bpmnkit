# BPMN → Rust: speed and deployment

Follows `design.md` / `plan.md`. Status on 2026-12-03: phases 1–4 are merged (`bpmnkit compile`, emitter,
`http` feature with a bespoke `/instances` API, `JsonFileStore` resume).

## 1. Measurements

Real generated crates from `bpmn-samples/` (`--rt-path crates`, 117-line `process.rs`). 4 CPUs, rustc 1.97,
GNU ld, crates already downloaded, native release `bpmnkit` binary.

| What | Result |
|---|---|
| `bpmnkit compile` (parse, lower, emit, write), wall | **7 ms** |
| Cold debug build, no `--http` | 16.0 s |
| Cold debug build, `--http` (axum) | 19.8 s |
| Cold release build, `--http`, default profile | 32.8 s |
| Warm no-op build | 0.15 s |
| Incremental after `process.rs` or `handlers.rs` change | 0.6 s |
| **Second crate, shared `CARGO_TARGET_DIR`, cold** | **3.5 s** (was 19.8 s) |
| Binary (`--http`) | debug 66 MB; release 7.8 MB, 6.3 MB stripped |
| `target/` | debug 701 MB, release 252 MB |
| Process start + run one instance to completion (release) | 5 ms |
| `cargo tree` | 130 lines with `--http` (55 without) |

Proxy-crate experiments (hand-written crate, no axum; relative effects only): `lld` 13.1 s vs 13.8 s cold
(no gain); `debug = 0` shrinks the debug binary 4× (46 → 12 MB) and saves ~1.5 s; `opt-level = 1` in dev
is slower (21.6 s). Slowest units: proc-macro2, quote, syn, serde_derive, chrono-tz, regex-automata,
regex-syntax, `bpmnkit-feel`.

<!-- bench-compile:start -->
Measured by `pnpm bench:compile` (4 CPUs, rustc 1.97.0, linux):

| Step | Target | Measured | |
|---|---|---|---|
| `bpmnkit compile` (≤ 100 nodes), wall | < 50 ms | **4 ms** | ok |
| First build on a machine (debug, with C8 server) | < 25.0 s | **17.7 s** | ok |
| New project, shared cache warm | < 3.0 s | **2.8 s** | ok |
| Edit BPMN → running again (`--run`) | < 1.5 s | **601 ms** | ok |
| No-op `--run` | < 200 ms | **119 ms** | ok |
| `--release --target x86_64-unknown-linux-musl`, cache warm | < 45.0 s | **20.1 s** | ok |
| Release binary, stripped | < 10.0 MB | **7.0 MB** | ok |
<!-- bench-compile:end -->

Bottlenecks, ranked:

1. Cold dependency compilation (16–20 s debug, 33 s release): the proc-macro chain and the `bpmnkit-feel`
   stack (chrono-tz, regex unicode tables), plus axum/hyper with `--http`. Identical between generated
   projects, so a shared target dir removes it (19.8 s → 3.5 s).
2. Debug info: most of the remaining 3.5 s is compiling and linking a 66 MB debug binary.
3. No lockfile is emitted: the first build resolves online and two projects can resolve different
   versions, which defeats the shared cache.
4. Two commands and a `--rt-path` today (`compile`, then `cargo run`); no musl target installed, no image.
5. Not bottlenecks: codegen (7 ms), incremental rebuilds (0.6 s), linker choice.

## 2. Speed: decisions and targets

| Decision | Why |
|---|---|
| `bpmnkit compile <bpmn> --run` / `--build` / `--release`: generate, then call cargo with `CARGO_TARGET_DIR=$BPMNKIT_HOME/target` (default `~/.cache/bpmnkit/target`) | One command; every project after the first reuses compiled deps. Set by env, not by an emitted `.cargo/config.toml`, so the project stays a plain portable crate. |
| Emit `Cargo.lock` (template pinned in codegen, checked by a test) and an empty `[workspace]` table | Offline, deterministic first build; identical dep versions across projects so the shared cache always hits. |
| Emit `[profile.dev] debug = "line-tables-only"` and `[profile.release] strip = true, lto = "thin"` | Small binaries, backtraces keep line numbers; avoids fat-LTO time. |
| `--watch`: regenerate + rebuild + restart on BPMN change | Uses the same path as `--run`; no second engine. |
| **Rejected:** prebuilt runtime `.rlib`/dylib | No stable Rust ABI; the shared target dir gives the same effect. |
| **Rejected for now:** interpreted dev mode (`ProcessIr` walked at runtime) | A second dispatch path that can diverge from compiled output; a ~3 s first build per project and 0.6 s rebuilds do not justify it. Revisit only if the phase 7 numbers miss the targets. |
| **Rejected:** slimming `bpmnkit-feel` features (`tz`, `full-regex`) | Changes FEEL semantics; cost disappears with the shared cache. |
| **Rejected:** lld/mold by default | No measured gain. |

Targets (4 cores; enforced by `scripts/bench-compile.mjs` in phase 7, numbers recorded in this file):

| Step | Target |
|---|---|
| `bpmnkit compile` (≤ 100 nodes), wall | < 50 ms (today 7 ms) |
| First build on a machine (debug, with C8 server) | < 25 s (today 19.8 s) |
| New project, shared cache warm | < 3 s (today 3.5 s) |
| Edit BPMN → running again (`--run`/`--watch`) | < 1.5 s (today 7 ms + 0.6 s + start) |
| No-op `--run` | < 0.2 s |
| `--release --target x86_64-unknown-linux-musl`, cache warm | < 45 s |
| Release binary, stripped | < 10 MB |

## 3. Showcase flow

```
(1) bpmnkit bpmn --template … -o order.bpmn        existing TS CLI (or studio / AI)
(2) bpmnkit compile order.bpmn --out order-app      exists; --run/--build in phase 7
(3) bpmnkit compile order.bpmn --release --image    static musl binary → FROM scratch image
(4) bpmnkit process-instance create …               existing C8 clients, unchanged
    worker (packages/worker-client or crates/bpmnkit-worker) polls /v2/jobs/activation
```

### 3.1 Artifact

Static `x86_64-unknown-linux-musl` binary (tokio, axum and serde are pure Rust; no OpenSSL), ~6 MB,
optionally wrapped in a `FROM scratch` OCI image (`Dockerfile` emitted by `compile --image`; build with
docker if present). Config by env: `PORT` (8080), `BPMNKIT_STATE_DIR`, `BPMNKIT_PARTITION_ID` (1).
Wasm rejected: timers, sockets and the HTTP server need a host shim that does not exist.

### 3.2 API: Camunda 8 REST v2 subset

The compiled app serves the C8 API itself. It replaces the bespoke `/instances` API behind the existing
`http` feature and `compile --http` (same `http::router`/`serve` entry points, so the emitter does not
change for it). DTOs from a new light crate `bpmnkit-c8-types` (serde only)
moved out of `apps/reebe/crates/reebe-api/src/dto` (plain serde structs today, but inside a crate that
pulls sqlx and the engine); `reebe-api` re-exports them so there is one definition.

| Endpoint | Behaviour in a compiled app |
|---|---|
| `GET /v2/topology`, `GET /actuator/health` | one broker, one partition (`BPMNKIT_PARTITION_ID`) |
| `POST /v2/deployments` | no-op verify: resource whose process id and content hash match the compiled one → 200 with its key; otherwise 400 `ProblemDetail` ("recompile"). Keeps `bpmnkit deploy` scripts working. |
| `POST /v2/process-instances` | `processDefinitionId` / `bpmnProcessId`, `variables`, `awaitCompletion` |
| `GET /v2/process-instances/{key}`, `POST …/{key}/cancellation` | state from the instance registry |
| `POST /v2/jobs/activation` | long poll (`type`, `maxJobsToActivate`, `timeout`, `requestTimeout`, `worker`) |
| `POST /v2/jobs/{key}/completion` · `failure` · `error` | resumes the waiting token; `failure` uses the runtime's retry/backoff; `error` throws the BPMN error |
| `POST /v2/messages/publication` · `correlation` | name + correlation key; `timeToLive` buffering in memory |
| `POST /v2/user-tasks/search`, `POST /v2/user-tasks/{key}/completion`, `…/assignment` | runtime pending-task list |

Everything else returns 404/501 `ProblemDetail`. No auth and no tenants in the app (`<default>`);
auth belongs to the platform in front of it.

Runtime changes this needs:

- `Engine`: many `Instance`s in one process, registry by key, snapshot per instance, resume all on start.
- Keys: Zeebe layout `partitionId << 51 | counter`, serialised as strings like C8 8.8. Counter is
  persisted. `processDefinitionKey` = partition bits + truncated `bpmnkit.lock` hash; `version` = 1.
- Jobs: generated `Handlers` default bodies park the job in an external queue served by
  `/v2/jobs/activation`; overriding a method in `handlers.rs` runs it in-process instead. So a compiled
  app works with zero Rust written, and C8 workers work unchanged.

### 3.3 Topology and scaling

- **One service per process definition** (a binary contains one root process plus its called processes).
  New process version = new image, rolled by the platform; running instances stay on the old machine
  until it drains (no migration).
- **`bpmnkit-gateway`** (new small axum reverse proxy, static backend list from env/TOML): the single
  C8 endpoint for clients. Routing:
  - by `processDefinitionId` for instance creation and deployments (learned from each backend's
    `GET /v2/process-definitions` equivalent: `GET /_bpmnkit/meta` → process ids, job types, message names, partition id);
  - by partition bits of the key for `/{key}/…` calls;
  - fan-out for `/v2/jobs/activation` (backends advertising the job type, merged up to
    `maxJobsToActivate`), message publication/correlation (backends advertising the name) and searches.
  A single compiled app needs no gateway: clients point at it directly.
- **Horizontal scaling = partitions**, as in Zeebe: N replicas of one service, each with its own
  `BPMNKIT_PARTITION_ID` and state volume; the gateway round-robins instance creation and routes by key.
  An instance lives on one replica (tokens are in memory); a restart resumes from its snapshots.
- **State store**: `JsonFileStore` on a volume in v1. A shared Postgres store (replica failover) is out
  of scope; the `Store` trait is the extension point.

### 3.4 Where it runs

- Local, one script: `tools/compiled-showcase/run.sh` (plain processes: compile → build → start app →
  start worker → create instance → assert completion); `docker-compose.yml` variant with two process
  services plus the gateway.
- Cloud, optional: Fly.io, one Machine per partition with a volume (`fly.toml` in the showcase). Not
  deployed by CI.

Assumptions: Linux x86_64 first; C8 client compatibility means `packages/worker-client`,
`crates/bpmnkit-worker` (REST), `@bpmnkit/api` and the generated CLI commands; gRPC is out of scope.

## 4. Phase 5 decisions and assumptions (2026-12-03)

- **Instance driver**: each instance runs in its own tokio task that owns the `Instance` and selects between
  `run_until_idle` (documented cancel-safe) and a command channel (complete task, correlate, cancel). Reads go
  through a published view (state, variables, waiting tasks), so a step parked on an external job never blocks
  `GET` or other instances.
- **External jobs without touching `sched.rs`/codegen**: the `Engine` wraps the process per instance
  (`Keyed<P>`, delegating `Process`, same definition hash) and runs each `step` inside a tokio task-local that
  carries the engine handle and instance key; `Job::external()` reads it, parks the job in the queue and awaits
  completion/failure/error. Outside an engine it returns `JobError::Fail`.
- **Failure**: `/failure` maps to `JobError::Fail { message, backoff: retryBackOff }`; the retry count is the
  runtime's (from the BPMN `retries`), the client's `retries` field is ignored.
- **Activation timeout**: an activated job not completed within `timeout` ms becomes activatable again with a
  new key. `requestTimeout` default 10 s; `0` returns at once.
- **Keys**: `partition << 51 | counter`, strings in JSON. The counter is reserved in blocks of 1000 in
  `<state-dir>/.keys`, so a restart never reuses a key (it may skip some). User-task and job keys are
  reallocated after a restart (the waiting step is re-entered).
- **Cancellation**: the driver stops, the snapshot is replaced by a terminal one (`TERMINATED`); `sched.rs` has
  no cancel API, so in-flight handler futures are dropped.
- **Deployments verify**: the multipart body is scanned for `<process id="…">` (no multipart dependency). The
  compiled app has no BPMN source hash (codegen exposes none), so a matching process id is accepted; the content
  hash check is phase 8 (emit the hash as a `Process` constant). `processDefinitionKey` = partition bits + the
  low 51 bits of `definition_hash`.
- **Meta job types**: `Process` has no static job-type list (codegen owns that), so `GET /_bpmnkit/meta`
  reports the job types seen so far; message names come from the tables where present. Phase 8 adds static lists.
- **Config**: `serve` keeps `--addr`/`--state-dir`; env `PORT`, `BPMNKIT_STATE_DIR`, `BPMNKIT_PARTITION_ID`
  are the defaults (flags win). Default address `0.0.0.0:$PORT` when `PORT` is set, else `127.0.0.1:8080`.
- **As built**: instance creation returns before the first run (jobs/tasks appear shortly after);
  `awaitCompletion` also returns on an incident and answers 504 on `requestTimeout`; a publish wakes idle
  drivers (watch counter) so a message arriving just before a wait is armed is not lost; cancel rewrites the
  snapshot JSON as terminated (fields of `Snapshot` are private), deleting it if that fails; cancel of an
  unknown or ended instance is 404; `GET /v2/process-instances/{key}` adds `hasIncident`, `errorMessage`,
  `variables`; a restored instance's start date is the restart time.

## 5. Phase 6 gateway: implementation notes (2026-12-03)

`crates/bpmnkit-gateway` (`publish = false`). Env: `BPMNKIT_BACKENDS` (comma list, `http://` only), or `BPMNKIT_GATEWAY_CONFIG` TOML (`backends`, `port`, `refresh_secs`); `PORT` (8080). Assumptions:

- Backend meta is `GET /_bpmnkit/meta` → `{"processIds":[],"jobTypes":[],"messageNames":[],"partitionId":1}` (camelCase; phase 5 must serve exactly this). Refreshed every `refresh_secs` (10) and once on a routing miss; a backend that stops answering drops out of routing.
- Instance creation: `processDefinitionId` or `bpmnProcessId`, round-robin over backends advertising it. Deployments: process ids are byte-scanned from the multipart body (`process … id="x"`), sent to every matching backend, first 2xx wins.
- `/v2/{process-instances,jobs,user-tasks}/{key}/…`: partition = `key >> 51` (own decode in `key.rs`). Non-numeric key → 400, unknown partition → 404.
- Job activation: concurrent to every backend advertising the type, each asked for the full `maxJobsToActivate`; merged and truncated. Surplus jobs are not returned and become activatable again at their job timeout (no per-backend splitting; keeps latency of the slowest long poll only).
- Messages: fan-out to backends advertising the name, first 2xx wins. `POST /v2/user-tasks/search` and `/v2/process-instances/search`: fan-out, `items` concatenated, `totalItems` summed (client paging/sorting is not re-applied across backends).
- `/v2/topology`: brokers concatenated from reachable backends. `/actuator/health`: 200 `UP` if any backend answers meta, else 503. Unknown route/process/partition: 404 `ProblemDetail`; unreachable backend: 503.
- Only `content-type`, `authorization`, `accept` are forwarded; bodies are buffered (32 MB cap). Plain HTTP to backends, no TLS, no auth of its own.

## 6. Phase 7 notes (2026-12-03)

All §2 targets met (table in §1, written by `pnpm bench:compile`); the rejected options stayed rejected.
Decisions taken without asking:

- `Cargo.lock` is a once-only file (cargo rewrites it, so it must not count as `--check` drift). The template is the
  `--http` superset with the crate name as `{{NAME}}`; with version (non-path) runtime deps cargo rewrites the
  `bpmnkit-*` entries. `tests/process_lock.rs` checks every registry package in it exists in the workspace lock.
- `CARGO_TARGET_DIR` is `$CARGO_TARGET_DIR` if set, else `$BPMNKIT_HOME/target`, else `~/.cache/bpmnkit/target`.
- `--run` builds with cargo, then execs the binary itself (no `cargo run`, so `--watch` can kill it cleanly).
  `--watch` polls mtimes of the BPMN and `--dmn` files every 50 ms; no watcher dependency.
- `--build`/`--release`/`--target`/`--run`/`--watch` print or run; `--check` cannot be combined with them.
- Default `--out` is `./<process-id>` (the id when the file has one process or `--process` is given, else `./app`).
- The musl row installs the target with `rustup target add` when missing.

## 7. Phase 8 notes (2026-12-03)

- Generated handler stubs are `job.external().await`; under `bpmnkit run` (no engine) a service task therefore fails
  with "no external job queue", so a process with job tasks needs `serve` or hand-written handlers.
- Static job types: `Process::job_types()` (default empty, emitted when the process has job tasks); `/_bpmnkit/meta`
  reports them merged with any parked at run time. Message names stay derived from the boundary tables.
- **Not done**: the BPMN content hash for `POST /v2/deployments`. `emit` never sees the BPMN bytes and a redeploy
  from another tool changes them, so a matching process id is still accepted (see §4).
- `Dockerfile` is emitted with `--http` only (`FROM scratch`, `COPY app /app`, `ENV PORT=8080`, `EXPOSE 8080`,
  `ENTRYPOINT ["/app","serve"]`). `--image` implies `--http --release --target x86_64-unknown-linux-musl`, copies the
  binary to `<out>/app`, runs `docker build -t <crate-name>:latest <out>`; without docker it prints the command and exits 0
  (`BPMNKIT_DOCKER` overrides the executable).
- Partition decoding of a key path segment lives in `bpmnkit_c8_types::key::partition_of_str`; the gateway uses it.

### Showcase (`tools/compiled-showcase`)

- `run.sh` uses the native CLI for `compile` and the legacy Node CLI (via `BPMNKIT_LEGACY_CLI`) for `build`, `deploy` and
  `process-instance`; it builds `apps/cli` and `packages/worker-client` when `dist` is missing. A temp `XDG_CONFIG_HOME`
  holds a `none`-auth profile (`--base-url <app>/v2`), so the user's profiles are untouched.
- The legacy CLI's `-d` body flag is lost through the native launcher (body `{}`); scripts use `--data`. Not fixed.
- The BPMN comes from `bpmnkit build` text specs (`order.txt`, `payment.txt`); the `.bpmn` files are committed so the Docker build needs no Node.
  `bpmnkit build` also writes `order-review.form` (a user task without a form fails the lint); the compiled app ignores it.
- Compose: order = partition 1, payment = partition 2 (two apps, not two partitions of one service: the gateway routes
  by the key's partition bits, so each replica needs its own id). Images are built by Docker from the repo
  (`rust:1-alpine`, static by default, `FROM scratch`); the `check` service is plain `fetch`. The gateway refreshes meta
  every 10 s, so `check` retries instance creation. The Dockerfile accepts an optional build secret `ca` for TLS-intercepting proxies.
- `fly.toml` is not exercised; `auto_stop_machines = "off"` because instances wait in memory.
- Gap found by compose: message names of catch events (not boundaries) were missing from `/_bpmnkit/meta`, so the gateway
  answered 404 to publications. `Process::message_names()` (default empty) is now emitted for `CatchMessage` nodes and merged into the meta.
