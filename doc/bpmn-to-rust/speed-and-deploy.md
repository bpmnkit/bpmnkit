# BPMN → Rust: speed and deployment

Follows `design.md` / `plan.md`. Status on 2026-12-03: phases 1 (runtime) and 2 (lowering) are merged;
the emitter and `bpmnkit compile` (phase 3) do not exist yet. Build numbers below therefore come from a
**proxy crate** shaped like the designed output (path deps on `bpmnkit-process-rt` + `bpmnkit-feel`,
tokio `rt,macros,time`, serde, a 2-node `Process`); they must be re-measured on real output in phase 7.

## 1. Measurements

4 CPUs, rustc 1.97, GNU ld, crates already downloaded. 53 compiled units, 43 unique deps.

| What | Result |
|---|---|
| Parse + `lower` of a sample BPMN (release) | 0.3–0.4 ms |
| Cold debug build | ~14 s (21.8 s with cold file cache) |
| Cold release build (no LTO) | 22 s wall, 76 s CPU |
| Warm no-op build | 0.03–0.08 s |
| Incremental after editing `main.rs` | 0.4–0.5 s |
| **Second crate, shared `CARGO_TARGET_DIR`, cold** | **1.5 s** |
| Cold debug, `lld` | 13.1 s (no gain) |
| Cold debug, `debug = 0` | 12.2 s; binary 12 MB instead of 46 MB |
| `debug = 0` + `opt-level = 1` | 21.6 s (worse) |
| Binary | debug 46 MB; release 6.1 MB, 5.1 MB stripped |
| `target/` | debug 500 MB, release 194 MB |

Bottlenecks, ranked:

1. Cold dependency compilation: the proc-macro chain (proc-macro2, quote, syn, serde_derive, tokio-macros)
   and the `bpmnkit-feel` stack (chrono-tz, regex with unicode tables). All of it is identical between
   generated projects, so a shared target dir removes it (14 s → 1.5 s).
2. Debug info: 4× binary and disk size for ~1.5 s of build time.
3. Release profile: 22 s without LTO; the repo's `lto = "fat"` profile took 37 s on a smaller binary.
4. Not bottlenecks: codegen (sub-millisecond lowering), linking (0.45 s relink; lld changes nothing).

Not measurable yet: `bpmnkit compile` wall time, incremental build after regenerating a large
`process.rs`, cost of adding axum. Also found: `bpmn-samples/order-process.bpmn` and
`parallel-approval.bpmn` do not lower (missing `zeebe:taskDefinition`, unconditioned gateway flows), so
the phase 3 manual test line must use a `tests/process/<case>/input.bpmn` fixture or the samples get fixed.

## 2. Speed: decisions and targets

| Decision | Why |
|---|---|
| `bpmnkit compile <bpmn> --run` / `--build` / `--release`: generate, then call cargo with `CARGO_TARGET_DIR=$BPMNKIT_HOME/target` (default `~/.cache/bpmnkit/target`) | One command; every project after the first reuses compiled deps. Set by env, not by an emitted `.cargo/config.toml`, so the project stays a plain portable crate. |
| Emit `Cargo.lock` (template pinned in codegen, checked by a test) and an empty `[workspace]` table | Offline, deterministic first build; identical dep versions across projects so the shared cache always hits. |
| Emit `[profile.dev] debug = "line-tables-only"` and `[profile.release] strip = true, lto = "thin"` | Small binaries, backtraces keep line numbers; avoids fat-LTO time. |
| Native Rust CLI only (`crates/bpmnkit-cli`) for `compile` | No node startup. |
| `--watch`: regenerate + rebuild + restart on BPMN change | Uses the same path as `--run`; no second engine. |
| **Rejected:** prebuilt runtime `.rlib`/dylib | No stable Rust ABI; the shared target dir gives the same effect. |
| **Rejected for now:** interpreted dev mode (`ProcessIr` walked at runtime) | A second dispatch path that can diverge from compiled output; a 1.5 s warm build does not justify it. Revisit only if the phase 7 numbers miss the targets. |
| **Rejected:** slimming `bpmnkit-feel` features (`tz`, `full-regex`) | Changes FEEL semantics; cost disappears with the shared cache. |
| **Rejected:** lld/mold by default | No measured gain. |

Targets (4 cores; enforced by `scripts/bench-compile.mjs` in phase 7, numbers recorded in this file):

| Step | Target |
|---|---|
| `bpmnkit compile` (≤ 100 nodes), wall | < 100 ms (codegen itself < 20 ms) |
| First build on a machine (debug, with C8 server) | < 30 s |
| New project, shared cache warm | < 3 s |
| Edit BPMN → running again (`--run`/`--watch`) | < 2 s |
| No-op `--run` | < 0.2 s |
| `--release --target x86_64-unknown-linux-musl`, cache warm | < 45 s |
| Release binary, stripped | < 10 MB |

## 3. Showcase flow

```
(1) bpmnkit bpmn --template … -o order.bpmn        existing TS CLI (or studio / AI)
(2) bpmnkit compile order.bpmn --out order-app      phase 3 + 7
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

The compiled app serves the C8 API itself; the bespoke `/instances` API from plan phase 4 is dropped.
Feature `c8` in `bpmnkit-process-rt` (axum), DTOs from a new light crate `bpmnkit-c8-types` (serde only)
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
