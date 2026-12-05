# BPMN → Rust in the cloud: model, build, deploy and operate from the browser

Follows `speed-and-deploy.md` (phases 5–8: C8 REST v2 server, `bpmnkit-gateway`, `compile --image`, showcase).
Goal: studio in the browser → Rust project → build → deploy → start instances over the C8 API → watch them.
No local toolchain. The user runs Cloudflare and Fly.io.

Status 2026-12-03: design only. Nothing was created in either account. Live account inventory was not done
(the calls need interactive approval), so product availability is an open decision (§8). Prices and platform
limits below are from memory of public pricing, not from the account: treat them as ±50 % and confirm in phase 16.

## 1. Decision

| Question | Decision | Optional / later |
|---|---|---|
| Codegen | Builder runs `bpmnkit compile` from the BPMN (7 ms). Browser runs the same crate as wasm for diagnostics and a Rust preview only. | — |
| Build | **Fly Machine builder**: one app, prebuilt image with the dependency `target/` baked in, started by Fly proxy autostart, stopped when idle. | GitHub Actions for self-hosters without Fly. |
| Runtime | **Native musl binary, one Fly app per process version**, volume for snapshots, scale to zero with proxy autostart + a wake alarm for timers. | wasm32 on Workers + Durable Objects: timeboxed spike (phase 17). |
| Control plane | **Cloudflare Worker** (`apps/cloud`): auth, D1 registry, R2 artifacts, Durable Objects for build logs and timer wake. It is the only public origin. | — |
| C8 routing | Existing **`bpmnkit-gateway` on Fly** (private, token-checked) behind the Worker. Routing and fan-out logic stay in Rust, written once. | — |
| Browser auth | Cloudflare Access in front of studio and the API for people; hashed API tokens (`bk_…`) for job workers and scripts. | — |

Scope assumption: **single tenant** (the user's own accounts and team). The builder compiles only code that
`bpmnkit compile` generated from BPMN/DMN; hand-written `handlers.rs` is not accepted in v1, so no untrusted Rust,
`build.rs` or proc macro runs on the builder. Service tasks are completed by C8 job workers (phase 8 stubs).

## 2. Trade-offs

### 2.1 Where the build runs

| Option | For | Against | Verdict |
|---|---|---|---|
| Fly Machine builder | 4 dedicated vCPUs on demand, per-second billing, stopped = storage cost only; full control of the image, so the warm `target/` is a layer; same vendor as the runtime | ~2–5 s machine start; 1.5–2 GB image to maintain per runtime release | **Primary** |
| Fly volume or sccache-in-R2 as cache | Survives runtime bumps without an image rebuild | A volume pins builds to one machine (no concurrency); sccache cannot cache proc-macro/link steps and adds R2 round trips. The dependency set is fixed by the pinned `Cargo.lock`, so a baked layer already hits 100 % | Rejected |
| Cloudflare Containers | One vendor fewer for the build; Worker binding instead of HTTP | Ephemeral disk only, smaller instance types, slower cold start for a multi-GB image, beta-grade limits; no gain over Fly, which the user already runs | Rejected (revisit if Fly is dropped) |
| GitHub Actions | No infrastructure | 20–60 s queue + cache restore before cargo starts, poor log streaming, needs a repo and a GitHub token per user | Optional fallback only |
| Build in the browser | No builder at all | rustc does not run usefully in wasm | Rejected |

Cache rule: the builder image is rebuilt by CI whenever the codegen `Cargo.lock` template or `bpmnkit-process-rt`
changes, tagged with the lock hash. A build whose lock hash differs from the image's is still correct, only cold (33–60 s).

Cloud builds use a `cloud` cargo profile (release, `lto = "off"`, `codegen-units = 16`, `strip`): link time matters
more than the last 10 % of speed for a 7 MB binary. `--release` with thin LTO stays available as `profile: "release"`.

### 2.2 Runtime target

| | (a) Fly Machine, native | (b) Workers + Durable Objects, wasm32 |
|---|---|---|
| Runtime changes | Small: two meta fields, operate read API (§5), cloud profile | Large: `sched.rs` off `tokio::task::JoinSet` and `tokio::time` (no timer driver on wasm32-unknown-unknown); timers as DO alarms that re-enter `run_until_idle`; `Store` made async on DO storage; `Engine` (driver task per instance, in-memory job queue, long poll) redesigned as one DO per instance plus an index DO per process for jobs/messages/search; axum served through `workers-rs` without the `tokio` feature |
| Scale to zero | Fly proxy autostart; cold start ~0.5–1.5 s; needs the wake alarm for timers | Native; ms cold start; timers are durable by construction |
| State | JSON snapshots on a 1 GB volume per machine (single host) | DO storage, replicated |
| Limits | None relevant | 128 MB, CPU time per event, script size (FEEL pulls chrono-tz and regex tables), one script upload per version |
| Risk | Low: it is the showcase topology | A second engine backend, roughly phases 1 and 5 again |

**Primary (a).** (b) is the better end state for cost and durability but is a rewrite of the engine's concurrency
core; it gets a timeboxed spike after the flow works (phase 17), with a go/no-go on measured wasm size and a
passing subset of `tests/c8_*.rs`.

Consequences of (a) that the design handles:

- **One Fly app per process version** (`bk-<env>-<process>-<n>`), private (Flycast address, no public IP).
  Fly's proxy load-balances across all machines of an app, so different processes cannot share one; apps are free.
- **Scale to zero.** `auto_stop_machines = "stop"`. Two things would otherwise keep a machine up or asleep forever:
  job-worker long polls (the gateway answers `/v2/jobs/activation` with an empty list for a backend whose cached meta
  says `activeInstances: 0`, without contacting it) and timers (the app reports `nextTimerAt`; a Durable Object alarm
  pings its health endpoint at that time, which autostarts it and resumes snapshots). A machine with parked external
  jobs and polling workers stays up; that is correct.
- **Versions do not migrate.** A new build with a different definition hash is a new app with a new partition id.
  The old one is marked `draining`: the gateway sends it no new instances but still routes by key; the control plane
  destroys it when `activeInstances` reaches 0 (or on request). Same model (source minus XML comments) = in-place binary swap; any other BPMN/DMN change is a new partition.
- **Artifact delivery without a registry.** One generic image `bpmnkit-runner` (static launcher, a few MB): on boot
  it loads `/state/.bin/<sha256>` or fetches it from the control plane (`ARTIFACT_URL`, deploy token), verifies the
  hash and `exec`s it. Deploy = Machines API create/update with env; no per-process image build or pull.
  Rejected: pushing a `FROM scratch` image per build to `registry.fly.io` (registry credentials on the builder,
  slower deploy) and Machines `files` injection (not meant for multi-MB binaries).

### 2.3 Control plane and gateway

A Worker is the right place for the control plane: it is idle almost always, needs a database, object storage,
SSE fan-out and alarms, and sits next to Access. The C8 data path is different: `bpmnkit-gateway` already has
routing by process id and key partition, job-activation fan-out and search merging, and it must reach private
Fly apps. Reimplementing it in TypeScript would create two routers to keep in step. So the Worker authenticates
and forwards `/api/*` to the gateway's Fly address with a service token; the gateway stays the router.
Cost: one extra hop (~10–30 ms) and one always-on shared-cpu-1x machine per environment (it can also autostop).

Rejected: gateway only on Fly as the public endpoint (auth, CORS and token storage would move into Rust and
the browser would need two origins); routing table in KV (D1 is the source, the gateway pulls it; KV adds
staleness for no gain).

## 3. Architecture

```
browser: studio (Access JWT) ──┐                         job workers / CLI (Bearer bk_…)
                               ▼                                   │
        Cloudflare Worker  apps/cloud  ◄───────────────────────────┘
        ├ D1: environments, builds, deployments, tokens
        ├ R2: sources/<buildId>.tar, artifacts/<sha256>, logs/<buildId>.ndjson
        ├ DO BuildSession (one per build): calls the builder, stores and streams log lines (SSE)
        ├ DO Waker (one per deployment): alarm at nextTimerAt → GET health
        └ Fly Machines API client (create app/volume/machine, update, destroy)
              │ POST /build (build token)                 │ /v2/* (service token)
              ▼                                           ▼
   Fly app bk-builder (performance-4x, autostop)   Fly app bk-<env>-gateway (bpmnkit-gateway)
   image: rust + musl + bpmnkit CLI + warm target        │ pulls backends from the Worker
   compile → cargo build → PUT artifact to Worker        ▼  <app>.flycast:8080
                                                   Fly apps bk-<env>-<process>-<n>
                                                   image bpmnkit-runner → exec artifact, volume /state
```

Build: studio `POST /builds` (BPMN + DMN) → row in D1, source in R2 → `BuildSession` DO `fetch`es the builder
(Fly proxy starts it) → builder runs `bpmnkit compile --build --profile cloud --target x86_64-unknown-linux-musl`,
streams NDJSON log lines in the response body, `PUT`s the binary to `/internal/artifacts/<sha256>` → DO marks the
build `succeeded` with `artifact`, `definitionHash`, `processIds`, `jobTypes`.

Deploy: `POST /deployments {buildId, env}` → same definition hash as the active deployment: update its machine's
`ARTIFACT_SHA` (restart, snapshots resume) → otherwise allocate the next partition id, create app + Flycast IP +
volume + machine, wait for health, mark the previous deployment `draining`, bump the backend list version.
The gateway polls `GET /internal/backends` (ETag) and applies it within its refresh interval (set to 2 s here).

Rollback: `POST /deployments/:id/rollback` re-activates the previous deployment if it still exists (flip
`active`/`draining`), else redeploys its artifact as a new partition. Instances already started stay where they are.

Operate: studio already has Definitions, Instances, Incidents and Tasks pages that call `${proxyUrl}/api/<c8 path>`
with an `x-profile` header. The Worker serves that surface: `x-profile: cloud:<env>` → gateway `/v2/<path>`.
The compiled app today lacks the read API those pages need (§5).

Auth: the Worker accepts a valid `Cf-Access-Jwt-Assertion` (team domain and AUD from config, keys cached) or
`Authorization: Bearer bk_…` (SHA-256 in D1, scopes `build`, `deploy`, `c8:<env>`). Internal routes take
per-build tokens (single use, 10 min), the gateway service token and per-deployment artifact tokens. Fly API
token and service tokens are Worker secrets. CORS: studio origin only.

## 4. Control plane API (`apps/cloud`)

JSON; errors are `ProblemDetail`. IDs are ULIDs. `env` defaults to `default`.

| Method, path | Purpose |
|---|---|
| `GET /health`, `GET /whoami` | liveness; identity and scopes |
| `POST /builds` | multipart: `bpmn` (1), `dmn` (0..n), `profile` (`cloud`\|`release`) → `201 {id, status:"queued"}`. Same source hash + toolchain as a succeeded build → `200` with that build (no rebuild) |
| `GET /builds`, `GET /builds/:id` | `{id, status: queued\|running\|succeeded\|failed, sourceHash, artifact?, definitionHash?, processIds, jobTypes, diagnostics[], startedAt, durationMs}` |
| `GET /builds/:id/logs` | `text/event-stream`: `event: log` (`{t, stream, line}`), `event: status`; replays from `Last-Event-ID`; closes after the final status. `?format=text` returns the stored log |
| `GET /builds/:id/source` | the generated crate as tar (preview/download) |
| `POST /deployments` | `{buildId, env?, region?, vm?}` → `202 {id, status:"creating"}` |
| `GET /deployments?env=`, `GET /deployments/:id` | `{id, env, processId, version, partitionId, buildId, status: creating\|active\|draining\|stopped\|failed\|destroyed, machineState, activeInstances, nextTimerAt, url}` |
| `GET /deployments/:id/events` | SSE of status changes (creating → active) |
| `POST /deployments/:id/rollback` · `/stop` · `/start` | see §3; stop/start the machine |
| `DELETE /deployments/:id?force=` | destroy app and volume; refuses while `activeInstances > 0` unless `force` |
| `GET /envs`, `PUT /envs/:env` | environment (gateway app, region, default VM size) |
| `POST /tokens`, `GET /tokens`, `DELETE /tokens/:id` | API tokens; the secret is returned once |
| `ANY /api/*` (`x-profile: cloud:<env>`) and `ANY /c8/:env/v2/*` | C8 REST v2 through the gateway; the second form is the base URL for job workers and `bpmnkit` profiles |
| `POST /internal/builds/:id/artifact/:sha256`, `GET /internal/artifacts/:sha256`, `GET /internal/backends?env=` | builder upload; runner download; gateway backend list `{version, backends:[{url, partitionId, draining}]}` |

D1 tables: `envs`, `builds`, `deployments` (unique `(env, partition_id)`), `tokens`, `partition_seq`.

## 5. Changes to existing code

- **Runtime (`bpmnkit-process-rt`, `http` feature):** `/_bpmnkit/meta` adds `activeInstances`, `nextTimerAt`,
  `definitionHash`; operate read API from the instance registry and trace: `process-definitions/search`, `/{key}`,
  `/{key}/xml`, `process-instances/search`, `element-instances/search`, `variables/search`, `incidents/search`,
  `jobs/search` (filters studio uses; in-memory paging). Completed instances are kept as terminal snapshots with
  a retention count.
- **Codegen/CLI:** emit `resources/process.bpmn` and embed it (`include_str!`) for `/xml`; this also provides the
  content hash that `POST /v2/deployments` could not check (speed-and-deploy §7). `compile --profile cloud`.
- **Gateway:** `BPMNKIT_GATEWAY_TOKEN` bearer check; `BPMNKIT_BACKENDS_URL` pull with ETag; `draining` backends
  (no new instances); idle short-circuit of job activation; fan-out for the new search routes.
- **New:** `crates/bpmnkit-builder` (HTTP agent), `crates/bpmnkit-runner` (launcher), `crates/bpmnkit-codegen-wasm`
  + `packages/compile-wasm` (browser diagnostics/preview), `apps/cloud` (Worker), studio cloud store/UI.

Studio UI (minimal): Settings → "Cloud" (control plane URL, token or Access); ModelDetail → "Deploy to cloud"
button with live diagnostics from wasm codegen (unsupported elements block the button), a build drawer (SSE log,
status), deployment row (status, version, rollback, stop), "Start instance" (variables JSON) → existing
InstanceDetail under profile `cloud:<env>`. A "mock worker" toggle completes jobs from the browser with
`@bpmnkit/worker-client` so a process with service tasks can be demonstrated without any local process.

## 6. Cost and latency (estimates; confirm in phase 16)

| Step | Estimate | Basis |
|---|---|---|
| Codegen diagnostics in the browser | < 50 ms | 4–7 ms native |
| Build, builder stopped (usual case) | 15–25 s | 2–5 s start + upload + ~10–15 s `cloud` profile on 4 vCPU (13–20 s measured for thin-LTO musl release, cache warm) + artifact upload |
| Build, builder still running | 8–15 s | same without the start |
| Build, lock hash ≠ image (after a runtime release, before the image rebuild) | 40–70 s | 33 s measured cold release + start |
| Repeat build of unchanged source | < 1 s | dedupe on source hash |
| First deploy of a process version | 8–15 s | app + IP + volume + machine create, runner fetch (7 MB), health |
| In-place redeploy (same model, e.g. a toolchain rebuild) | 3–6 s | machine update + restart |
| Cold start from scale-to-zero | 0.5–1.5 s | Fly autostart + exec (5 ms) + snapshot resume |
| C8 call, machine running | 30–80 ms | Worker → gateway → app |
| Edit in studio → new version running | ~25–40 s | sum of the above |

| Cost | Estimate |
|---|---|
| One build (performance-4x, ~30 s incl. idle tail) | < $0.01; 100 builds/month ≈ $0.50 |
| Builder stopped (≈2 GB rootfs) | ≈ $0.30/month |
| Process app, shared-cpu-1x 256 MB + 1 GB volume | ≈ $2/month always on; ≈ $0.20–0.50/month mostly stopped |
| Gateway per environment, shared-cpu-1x 256 MB | ≈ $2/month always on (less with autostop) |
| Cloudflare | Workers Paid $5/month recommended (Durable Objects, higher D1/R2 limits); Access free ≤ 50 users; R2/D1 usage inside included tiers at this scale |
| Typical demo (3 processes, 1 env, 100 builds) | **≈ $8–12/month**, of which $5 is the Workers plan |

## 7. Risks

- Fly autostop with long-lived connections and the idle short-circuit must be proven on real machines (phase 16);
  the fallback is `min_machines_running = 1` per deployment (cost ×5–10 for idle processes, still small).
- `JsonFileStore` on a single-host volume: a host failure loses in-flight instances of that partition. Accepted for
  v1; the `Store` trait is the extension point (Postgres/Tigris), and (b) removes it.
- The operate read API is new surface in the runtime and the largest piece of real engineering here (phase 9).
- Builder trust rests on "BPMN in, generated code only". Accepting user Rust later needs per-build isolated machines.
- Partition ids are 13 bits in the key layout; one per process version per environment. Destroyed partitions are
  never reused; enough for ~8000 versions per environment.

## 8. Open decisions for the user

1. **Spend and plans:** confirm Workers Paid ($5/month) and Fly usage of roughly $5–10/month, and that R2, D1 and
   Durable Objects are enabled on the Cloudflare account (not checked live).
2. **Domain and Access:** which zone/hostname for studio and the API (e.g. `cloud.bpmnkit.com`), and whether
   Cloudflare Access (which identity provider, which emails) is acceptable; otherwise v1 ships with API tokens only.
3. **Fly org and region:** new org or the existing personal org (it already holds unrelated apps; many `bk-*` apps
   will appear); default region (assumed `fra`).
4. **Secrets:** a Fly deploy token scoped to that org as a Worker secret (created by the user, never in the repo).
5. **Tenancy:** single tenant is assumed. A public multi-user service changes the builder isolation and auth design.
6. **Phase 17 spike** (Workers + Durable Objects runtime): run it or drop it.

## 9. Phase 9 — runtime operate API: decisions and assumptions

- `Process::bpmn_xml()` (default `None`) was added to `api.rs`, outside the phase's file list: the plan names the
  method and the trait lives there. Generated code returns `include_str!("../resources/process.bpmn")`.
- `ProcessOptions` gained `bpmn: Option<String>` (contract for phase 14's wasm codegen: pass the BPMN text, or `None`
  for unchanged output). The CLI always passes it. Cargo is now always called with `--profile <name>`.
- Meta: `nextTimerAt` is epoch **milliseconds** (number) or `null`, ready for a Durable Object `setAlarm`; rounded, a
  few ms off. `activeInstances` counts ACTIVE instances, incidents included. `definitionHash` is the structural
  `definition_hash` (same value snapshots check), not a hash of the XML bytes.
- `POST /v2/deployments` accepts a body only if it contains the embedded document (CRLF→LF, trimmed); otherwise
  400 `INVALID_ARGUMENT` (recompile). No SHA dependency added.
- Retention: `BPMNKIT_RETAIN_TERMINAL` (default 1000); eviction drops the oldest terminal instances by end time from
  memory and deletes `<state>/<key>.json`.
- Element instances: one `PROCESS` record per instance (key = instance key) plus one per trace entry; element type
  from a scan of the embedded XML (`UNSPECIFIED` without it). After a restart history is rebuilt from the snapshot
  trace with new keys and start = restart time.
- Jobs search lists live jobs only; pending and activated both report `CREATED` (activated adds `worker`,
  `deadline`). Incidents: `JOB_NO_RETRIES`, `UNHANDLED_ERROR_EVENT` or `UNKNOWN`; removed from search on cancel.
  Variable keys are synthetic (`encode(partition, fnv1a(instance, name))`). `versionTag` carries the definition hash.
- Search bodies: `{filter, page: {from, limit, after, before}, sort: [{field, order}]}`; cursors are base-10 offsets;
  `limit` default 100, max 10000. Results: `{items, page: {totalItems, startCursor, endCursor}}`
  (`bpmnkit_c8_types::search`), for the gateway's fan-out (phase 10).
## Phase 10 notes (gateway)

- The gateway HTTP client has no TLS. `BPMNKIT_BACKENDS_URL` must be `http://` (validated). The Worker is `https://`
  public, so phase 13 must expose `/internal/backends` over plain http on a private path (Flycast/6PN) or a TLS client
  must be added to the gateway later. Contract change for phase 13/16. Now https via rustls (phase 16 follow-up).
- `BPMNKIT_BACKENDS_TOKEN`: bearer sent when pulling the list (not in the plan; the Worker needs auth on internal routes).
  `BPMNKIT_REFRESH_SECS` sets the poll/refresh interval (cloud uses 2).
- A pulled backend that disappears from the list is disabled, not removed (indices stay valid); `partitionId` in the
  list is informational, routing uses each backend's `/_bpmnkit/meta`.
- Idle short-circuit: all candidate backends idle → `200 {"jobs":[]}` without contacting any.
- Search routes merge `items` and sum `page.totalItems`; no sorting/paging across backends.
## Phase 11 notes (builder agent, runner, images)

- **Crate name:** `crates/bpmnkit-builder` is already the published fluent BPMN/DMN builder library, so the agent is
  `crates/bpmnkit-build-agent` (`publish = false`, binary `bpmnkit-build-agent`). `bpmnkit-runner` is as planned.
  No `[workspace.dependencies]` lines added (nothing depends on them).
- **Compile contract (phase 10 must meet it):** the agent runs
  `$BPMNKIT_BUILDER_CMD compile <bpmn> [<dmn>…] --out <tmp>/crate --build --profile <cloud|release> --target x86_64-unknown-linux-musl`
  with env `BPMNKIT_BUILD_DIR=<tmp>`, and expects `<tmp>/artifact.json` =
  `{binary (absolute path), definitionHash, processIds, jobTypes, diagnostics}` on exit 0. The CLI does not write it yet.
- **Builder:** `POST /build` needs `Authorization: Bearer $BPMNKIT_BUILD_TOKEN`; the same token authenticates the
  artifact `PUT` to `upload_url`. Multipart fields: `bpmn`, `dmn`*, `profile`, `upload_url`; response is
  `application/x-ndjson` (`{t,stream,line}` lines, then `{status, artifact (sha256), definitionHash, processIds,
  jobTypes, diagnostics, durationMs}`). Failures end with `{status:"failed", diagnostics:[…]}`. Errors before the
  stream are `application/problem+json` (400/401/429). Process exits after `BPMNKIT_IDLE_SECS` (default 120) idle;
  never during a build. Multipart parsing is a small in-crate reader (buffered body, 64 MB cap).
- **Runner:** env `ARTIFACT_SHA` (64 hex), `ARTIFACT_URL`, `ARTIFACT_TOKEN` (Bearer), `BPMNKIT_STATE_DIR` (default
  `/state`). Cache `.bin/<sha>`; a cached file is re-hashed on every start. `.bin/current` and `.bin/previous` are
  kept, everything else pruned, so rollback to the previous sha needs no download. Execs `<bin> serve [args]`.
- **Images/Fly:** `tools/cloud/*` are templates, not applied. The builder image warms `target/` from
  `tools/compiled-showcase/order.bpmn` using `--profile cloud` (phase 10) and records the lock hash in a
  `LOCK_HASH` build-arg label. The `docker build` was not run: the CLI lacks `--profile` until phase 10 merges.
  Gateway config assumes `BPMNKIT_BACKENDS_URL` / `BPMNKIT_GATEWAY_TOKEN` from phase 9/10.
## Phase 12 — control plane I (implementation notes)

`apps/cloud` (`@bpmnkit/cloud`, private). Decisions taken without asking, per the plan's instruction:

- **Tests run in plain Node, as `apps/drop`** (not `@cloudflare/vitest-pool-workers`, which would be a new
  devDependency): D1 is `node:sqlite` running `migrations/*.sql`, R2 and Durable Object state are in-memory fakes
  (`tests/helpers`), the Worker is driven through `createApp(deps).fetch(req, env)`, the builder is a stub
  `Fetcher` on `env.BUILDER`. `wrangler dev --local` is the workerd smoke.
- **Router** (`src/router.ts`): a flat `Route[]` (`method`, `path` with `:param` and trailing `*`, `access`,
  `handler`). `access` is `public` | `internal` (handler checks its own token) | `authenticated` |
  `{scope}` where `scope` may be a function of the request (for `c8:<env>`). Phase 13 spreads its modules into
  `routes`. Phase 13 also needs one line each in `wrangler.jsonc` (Waker binding + migration tag `v2`) and
  `src/worker.ts` (`export { Waker }`): a Durable Object class must be exported from the entry module and bound.
  `src/env.ts` already declares `WAKER?`, `FLY_API_TOKEN?`, `FLY_ORG?`, `GATEWAY_TOKEN?`.
- **Auth.** `Authorization: Bearer` wins over the Access header. `BOOTSTRAP_TOKEN` (secret) is an admin bearer
  for minting the first `bk_` token when Access is not set up (§8.2). Access users and bootstrap hold every
  scope; tokens hold `admin` | `build` | `deploy` | `c8:<env>`; `admin` implies all. Token and env management
  need `admin`; a token cannot mint scopes it does not hold.
- **Builder protocol** (matches phase 11): the DO `POST`s multipart `bpmn`, `dmn`, `profile`, `upload_url`
  (`${PUBLIC_URL}/internal/builds/<id>/artifact`) and `upload_token` to `/build`, with the per-build token also as
  `Authorization: Bearer` and `BUILDER_TOKEN` (required shared secret; the builder authenticates only this) as `x-bpmnkit-builder-token`. The upload
  route takes `PUT` or `POST`, with or without a trailing `/<sha256>` (verified when present). Upload tokens are
  `bkb_…`, single use, 10 min; runner tokens are `bkd_…` on `deployments.artifact_token_hash` (minted by phase 13).
- **Dedupe:** a `queued`/`running` build with the same source hash and toolchain is returned as well (200), not
  only a `succeeded` one, so a double click does not start two builds.
- **`GET /builds/:id/source`** serves the uploaded BPMN/DMN as a tar (`bpmn/…`, `dmn/…`); the generated crate
  exists only on the builder in v1.
- Migration `0001_init.sql` holds every §4 table, including `deployments` (with Fly ids, `artifact_token_hash`,
  `previous_id`) and `partition_seq`, so phase 13 adds no migration for the base flow. The `default` env row is seeded.
## Phase 14 notes: codegen in the browser

Assumptions and decisions (no questions asked, per the phase rules):

- **Contract.** `loadCompiler(source?)` → `{check(bpmn, dmn?, opts?) → Diag[]`, `generate(bpmn, dmn?, opts?) → {ok:true, files:{path,content}[]} | {ok:false, diagnostics}}`.
  `Diag = {elementId, kind: "unsupported"|"invalid", msg}`; `dmn = [{name, content}]`; `opts = {process?, http?}`
  (`rt_path` is not exposed: no paths in a browser). Unparseable BPMN/JSON becomes an `invalid` diagnostic with an empty `elementId`, never a throw.
  `check` also runs the emitter, so it reports what `generate` would reject.
- **Crossing the boundary with JSON strings** (not serde-wasm-bindgen): no extra dependency; the wrapper parses. Cost is negligible next to codegen.
- **Build** without wasm-pack: `cargo build --target wasm32-unknown-unknown --release` then `wasm-bindgen --target web` into
  `packages/compile-wasm/src/generated/` (git-ignored; biome already ignores `src/generated`). Needs the wasm32 target and
  `wasm-bindgen-cli` at the `Cargo.lock` version (0.2.130). Rebuilt only when a Rust source is newer than the output.
  CI images that run `pnpm turbo build` need both installed (the studio's existing wasm job already installs the target).
- **Size:** 2.0 MB raw, 459 KB gzip with the workspace release profile (fat LTO); no extra size flags needed.
- **`pnpm turbo` here** failed in this container for every package (`Exec format error`, as in the compiled showcase's `run.sh`
  note), so the package tests were run with `pnpm --filter @bpmnkit/compile-wasm build|test|typecheck`.
- Phase 15 imports it dynamically: `import("@bpmnkit/compile-wasm")` then `loadCompiler()`; in Vite the `.wasm` resolves through
  `import.meta.url` next to the glue. Not wired into studio by this phase.
## Phase 15 notes (studio)

- SSE uses `fetch` streaming, not `EventSource` (which cannot send the bearer header); resumes with `Last-Event-ID`.
- Mock worker calls `/c8/:env/v2/jobs/activation` + `/jobs/:key/completion` directly: `@bpmnkit/worker-client` reads
  `process.env` (Node only). Job types come from the last build's `jobTypes`.
- `@bpmnkit/compile-wasm` is imported dynamically by computed specifier; expected export `diagnostics(xml) -> {severity, message, elementId?}[]`.
- Start instance posts `/api/process-instances {bpmnProcessId, variables}` under `x-profile: cloud:<env>`.
- Environment had unbuilt workspace packages, so full `turbo typecheck` could not run; new files typecheck clean, `tests/cloud.test.ts` passes.
## Phase 13 notes (control plane II)

Decisions taken without asking, per the phase rules:

- **Fly client** (`src/fly/`): `FlyApi` over Machines REST v1 via an injected `fetch`; the Flycast IP uses GraphQL
  `allocateIpAddress(private_v6)` (no REST endpoint). 429/5xx retried twice. `createApp` treats 409/422 "already" as
  success; `deleteApp`/cleanup treat 404 as gone. `vmGuest` sizes: shared-1x 256 MB, shared-2x 512 MB, performance
  1x/2x/4x 2/4/8 GB. `FakeFly` (in `src`, usable for local dev) backs every test. `Deps.fly` overrides the client;
  without it and without `FLY_API_TOKEN` deploy routes answer 503; `FLY_ORG` defaults to `personal`.
- **Reachability (resolved in phase 16):** the gateway is the only public Fly app per env (Fly TLS, bearer
  `GATEWAY_TOKEN` except `/actuator/health`); process apps stay on Flycast. The Worker never contacts Flycast:
  deploy health and Waker `/_bpmnkit/meta` go through the gateway pass-through
  `ANY <gateway_url>/_bpmnkit/backends/<app>/<path>` (forwarded to `BPMNKIT_FLYCAST_TEMPLATE`). `BACKENDS` binding removed.
  The gateway pulls `/internal/backends` over https. No relay app.
- **C8 proxy:** `/api/<rest>` (`x-profile: cloud:<env>`, `[a-z0-9-]{1,32}`) and `/c8/:env/v2/<rest>` → `<gateway_url>/v2/<rest>`;
  scope `c8:<env>`; incoming auth/cookies/Access headers dropped, `GATEWAY_TOKEN` sent as bearer; bodies streamed both
  ways, no redirects followed; upstream CORS headers dropped. Unknown env 404, no gateway 503, fetch failure 502.
  Preflight allows `PATCH`. Each proxied request pokes the env's active/draining Wakers (2 s throttle).
- **`/internal/backends`:** bearer = `GATEWAY_TOKEN` (same value as the gateway's `BPMNKIT_BACKENDS_TOKEN`); ETag
  `"<env>-<version>"`; `backends_version` bumps whenever a row's `{url, draining}` entry changes.
- **Deploy:** one deployment per (env, first `processId` of the build). The route stores the job in the deployment's
  Waker DO, which runs it from an alarm (not request-bound). Health = `GET <url>/actuator/health` (the runtime has
  no `/health`), 30 tries 2 s apart; the Fly check uses `/_bpmnkit/meta`. Machine env: `ARTIFACT_SHA/URL/TOKEN`
  (`bkd_…`, hash in `artifact_token_hash`), `BPMNKIT_STATE_DIR=/state`, `BPMNKIT_PARTITION_ID`, `PORT=8080`; 1 GB volume
  `state`; autostop/autostart, `min_machines_running: 0`. App `bk-<env>-<process>-<partition>`. A second deploy while
  one is `creating` → 409; same artifact as active → 200 no-op. Same model and definition hash → in-place swap (same row,
  machine, partition and token; `ARTIFACT_SHA` updated, version+1, `202 {inPlace:true}`; failure restores the old
  config); swaps set no `previous_id`. New partition: new row active first, then previous → `draining` with
  `previous_id`. Failure → `failed` + `error`, created Fly resources destroyed, partition burned, previous untouched.
- **Rollback/stop/start/delete:** rollback re-activates the previous deployment if its machine exists (synchronous,
  200), else redeploys its build (202). Stop → `stopped` (out of the backend list); start → `draining` if another is
  active, else `active`. Delete: 409 while `activeInstances > 0` (unless `force=true`) or `creating`; 502 if Fly
  cleanup fails (row kept).
- **Waker:** alarm fetches `/_bpmnkit/meta`; next alarm at `nextTimerAt` (≥ now+1 s), else +60 s while instances are
  active, else none; meta failures back off 5 s → 300 s. Draining with 0 instances for 30 s → machine stopped (kept
  for rollback), row `stopped`. `/events` SSE polls D1 every 1 s (max 900) and emits on change.
## Phase 16 notes (local end-to-end, runbook)

Decisions taken without asking:

- **Emulation boundary:** only Fly is faked (`tools/cloud/fake-fly.mjs`: Machines REST v1 + GraphQL `allocateIpAddress`; machine create/start spawns the real `bpmnkit-runner` with the machine's env; `/_flycast/<app>/*` is a reverse proxy that autostarts a stopped machine). Worker (`wrangler dev --local`), build agent, native CLI, runner and gateway are real. The build uses the host target, not musl (`BPMNKIT_BUILD_TARGET=host`).
- **New env knobs (defaults unchanged):** `FLY_API_URL`, `FLY_GRAPHQL_URL`, `FLYCAST_URL_TEMPLATE` (Worker; now only shapes the stored deployment `url` that the gateway dials); `BPMNKIT_FLYCAST_TEMPLATE` (gateway pass-through target, default `http://{app}.flycast:8080`); `BPMNKIT_BUILD_TARGET` (agent); `BPMNKIT_RT_PATH` (CLI).
- **Run:** `tools/cloud/e2e.sh` (steps in `e2e-steps.mjs`). Cold runs also compile the generated crate's deps. CI: `cloud-e2e.yml`.
- **Integration bugs** found and fixed with regression tests: `phase16-bugs.md`.
- **Reachability (resolved):** the gateway `bk-<env>-gateway` is the one public Fly app per env (Fly TLS, bearer token, health exempt). Process apps are private (Flycast). The Worker reaches runners only through the gateway pass-through `/_bpmnkit/backends/<app>/…` and the gateway pulls `/internal/backends` over https (rustls). No relay app; `BACKENDS` binding removed. Deploys need the env's `gatewayUrl` set first (runbook §6).
- **Not verifiable locally, left open:** Fly autostop timing; musl; Access JWTs; the real limits/costs of §6 (confirm in the real account). Gateway may route a new instance to a draining backend for up to one refresh interval.
- **Runbook:** `cloud-runbook.md` lists the commands the user runs (Fly org/apps, images, `wrangler deploy`, secrets, Access). Nothing was applied.
