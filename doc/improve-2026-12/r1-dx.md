# R1 — Developer/ops productivity & overview (outside the editor)

Round 1, 2026-12-09. Scope: CLI (`apps/cli`, `packages/cli*`), operate/monitoring (`packages/operate`,
`packages/user-tasks`, studio runtime pages), error messages, docs findability, `packages/api` +
`packages/core` builder ergonomics. Journey measured: **model → deploy → run → inspect incident**.
No code changed. `reebe-wasm`, `compile-wasm` and `wasm/` were not touched (another PR is active there).

## 1. Current state (evidence)

### Measurements (cloud container, Node 22, cold)

| Step | Result |
|---|---|
| `pnpm install --frozen-lockfile --ignore-scripts` | 8.1 s |
| `pnpm turbo build --filter=@bpmnkit/cli...` | **failed**: `Exec format error (os error 8)` spawning every task. The cause is the environment or turbo binary, not repo code (turbo with `--ignore-scripts`) |
| Manual per-package `pnpm run build` for the CLI's dependencies | core 9.3 s, api 2.6 s, connector-gen 3.4 s, others 1–2.5 s; CLI `tsc` 4.0 s; about 35 s sequential |
| `packages/engine` build | **fails** without `@bpmnkit/reebe-wasm` (`src/wasm-init.ts:10`, `src/cpt/run.ts:361`): the local "run" path needs a Rust→wasm build first |
| First CLI run after building only its declared deps | **crash** `ERR_MODULE_NOT_FOUND worker-client` from `packages/flow/dist/worker.js`, even for `--help`. Every command module is imported eagerly |
| `bpmnkit-legacy --help` / `--version` / `deploy --help` | 247 / 247 / 255 ms (Node startup plus importing all commands) |
| `bpmnkit-legacy incident list` with no profile | 327 ms, then the error `<old-brand> profile create …` (old brand name, `packages/profiles/src/client.ts:13`) |
| `npx bpmnkit-docs ask "how do I find incidents for a process instance"` | 4.3 s, top chunk correct (`packages.api.incident-resolution`) |

### CLI surface
- `--help` prints 92 lines and about 70 resources in one flat list. About 25 are hand-written workflows (build, check,
  deploy, dev, test, worker…). About 45 are generated raw REST resources (`clock`, `cluster-variable`,
  `mapping-rule`, `members`…). Nothing groups or ranks them, so the 5 commands a newcomer needs sit among admin endpoints.
- `deploy --help` lists one sub-command, also named `deploy` (`apps/cli/src/commands/deploy.ts:106,150`), so the
  actual call is `bpmnkit deploy deploy <file>`. `bpmnkit deploy x.bpmn` answers
  `Unknown command: "deploy x.bpmn"`. That is the obvious first try, and it fails.
- Incidents: `incident list|get|resolve` plus two statistics commands exist, but there is no
  `pi inspect <key>` (state, active element, incidents and variables in one view), no `incident retry`
  (job retries plus resolve), and no `--watch`.
- No-profile error: the text suggests a bearer-token profile. It does not mention local Reebe (`bpmnkit reebe`),
  the zero-config path that `deploy` itself advertises.

### Monitoring views (studio `apps/studio/src/pages`, `packages/operate`)
- Studio Instances and Incidents lists are hard-capped at `page {from:0, limit:50}` with no pagination and no "more exist" hint
  (`apps/studio/src/api/queries.ts:34,72,126,154,180,206`). Search is client-side over those 50 rows only
  (`Instances.tsx:81-85`, `Incidents.tsx:20-26`).
- Filters live only in `useState` (`Instances.tsx:62-63`, `Incidents.tsx:11`), so they are lost on reload and cannot be shared.
  operate uses hash routes with no query params (`packages/operate/src/router.ts:55`).
- Incidents list: no state filter, no bulk retry, no per-row retry. The Age column shows the date only (`Incidents.tsx:84`).
- Bulk cancel (`Instances.tsx:87-97`) sends one request per key in sequence and always toasts "Cancelled N", even after failures.
- The dashboard has 5 stat cards (`Dashboard.tsx:679-817`): RUNNING instances only, CREATED jobs only. It has no per-state breakdown,
  no incidents-per-process and no throughput. Studio has no Jobs list page (`useJobs` feeds only a widget).
- Incident detail is good: one click shows error, diagram marker, variables and retry (`IncidentDetail.tsx:236-240,356-378`).
  Two gaps: the toast says "Incident resolved" for a retry (`:247`), and variables are not scoped to the failing element.
- Polling: 15 s `refetchInterval` on dashboard (5 search calls) and lists, with no background pause
  (`queries.ts:77,131,253`). Run history polls at 5 s and 3 s with `staleTime:0` even after the run has finished (`queries.ts:397-409`).
  operate incident-detail fetches the parent chain one hop at a time (`views/incident-detail.ts:338-360`).
- Error UX: one generic "Unable to reach the Camunda API" message for 401, 5xx and network failures, and
  `isError` replaces the page, which drops rows already loaded (`Incidents.tsx:33`, `Instances.tsx:99`).

### API / builder ergonomics (`packages/api`, `packages/core`)
- Shortest model→deploy→start→incidents is about 10 lines with 2 imports. Friction points:
  - deploy needs a hand-built `FormData`+`Blob` (`api/src/generated/resources.ts:614`)
  - auto-layout is opt-in (`withAutoLayout()`, `core/src/bpmn/bpmn-builder.ts:3673`)
  - there is no bridge from `Bpmn` to the client
- **The `packages/api/README.md` quickstart does not compile.** It calls `client.deployment.create` (:59),
  `processInstance.create` (:64), `userTask.search` (:70) and `userTask.complete` (:73), and none of them exist. The real names are
  `resource.createDeployment(FormData)`, `processInstance.createProcessInstance`, `userTask.searchUserTasks`
  and `userTask.completeUserTask`.
- `extractMessage` (`api/src/runtime/errors.ts:112-120`) returns `message`, else `detail`, else `title`, else `HTTP <status>`.
  For a ProblemDetail it keeps only `detail`, so status, title, method and path never appear in `.message`.
- Retry ignores the HTTP method (`api/src/runtime/http.ts:69-80, 243-257`). Timeouts, network errors and 5xx are
  retried for POST as well, so `createProcessInstance` can start an instance twice after a timeout.
- There is no pagination iterator, no `waitForCompletion`, no `deploy(xml)` and no instance-incident shortcut (grep of `api/src` found none).
- JSDoc coverage of the generated client is effectively complete (about 213 doc blocks for 179 methods), but there are no `@example` tags.

## 2. Findings (ranked by impact ÷ effort)

| id | Problem | Evidence | Proposed change | LOC | Risk | Files |
|---|---|---|---|---|---|---|
| F1 | API README quickstart uses 4 methods that don't exist, so the first copy-paste fails | `packages/api/README.md:59,64,70,73` | Fix the entry in `scripts/generate-readmes.mjs` (READMEs are generated) and add a compile test of the snippet | 30 | low | `scripts/generate-readmes.mjs`, `packages/api/test/readme.test.ts` |
| F2 | `bpmnkit deploy <file>` fails; users must type `deploy deploy` | `apps/cli/src/commands/deploy.ts:106,150`; measured error | Make the single-command group default to its only command when the first arg is a path; apply the same rule generically in the arg router | 25 | low | `apps/cli/src/args.ts`, `commands/deploy.ts` |
| F3 | No-profile error names the dead `old-brand` brand and hides the local path | `packages/profiles/src/client.ts:13` | Rewrite: "No active profile. Local: `bpmnkit reebe` then `bpmnkit deploy <file>`; Cloud: `bpmnkit profile create …`". Grep for other user-facing `old-brand` strings | 10 | low | `packages/profiles/src/client.ts` |
| F4 | POST retried on timeout, network error or 5xx, which can double-start instances or double-publish messages | `packages/api/src/runtime/http.ts:69-80,243-257` | Retry non-idempotent methods only on 429/503 before the body is sent; opt-in `retry.unsafe` | 15 | med (behaviour change; needs a test) | `api/src/runtime/http.ts`, `retry.ts` |
| F5 | API error messages drop status and title, and `Retry-After` is read from the body | `api/src/runtime/errors.ts:112-120`, `~58` | `.message = "<status> <title>: <detail> (<METHOD> <path>)"`; read the `Retry-After` header | 20 | low | `api/src/runtime/errors.ts`, `http.ts` |
| F6 | Studio lists silently capped at 50 rows; search covers only those rows | `studio/src/api/queries.ts:34-206`, `Instances.tsx:81` | Server-side filter (state, processDefinitionId, date range, text→key), `page.from`, Prev/Next with `totalItems`, "showing 50 of N" | 130 | low | `queries.ts`, `Instances.tsx`, `Incidents.tsx`, shared table |
| F7 | Filters not in the URL, so views can't be shared or bookmarked | `Instances.tsx:62-63`, `Incidents.tsx:11` | `useQueryParam` over wouter `useSearch`; reuse it in every list page | 40 | low | `studio/src/hooks/useQueryParam.ts`, list pages |
| F8 | No single "what's wrong with instance X" view in the CLI | `incident --help` output | `bpmnkit pi inspect <key>`: state, ASCII diagram with the active/failed element (via `@bpmnkit/ascii`), incidents, top-level variables; `--watch` | 150 | low | `apps/cli/src/commands/inspect.ts` (port to native later) |
| F9 | Incidents list: no state filter, no bulk or per-row retry; detail toast says "resolved" for a retry | `Incidents.tsx`, `IncidentDetail.tsx:247` | ACTIVE/RESOLVED tabs, checkbox column (pattern from `Instances.tsx:66`), `Promise.allSettled` retry with an "N ok / M failed" toast | 90 | low | `Incidents.tsx`, `IncidentDetail.tsx`, `queries.ts` |
| F10 | Bulk cancel is sequential and reports false success | `Instances.tsx:87-97` | Concurrency 5, `allSettled`, partial-failure toast, one invalidate | 25 | low | `Instances.tsx` |
| F11 | Dashboard lacks an overview: no per-state counts, incidents by process, throughput or jobs page | `Dashboard.tsx:679-817`, `queries.ts:225-250` | Use the existing `incident get-process-instance-statistics-by-definition` / `-by-error` endpoints for a "top incidents by process/error" card; add state counts and a `/jobs` page reusing `useJobs` | 160 | low | `Dashboard.tsx`, `queries.ts`, `pages/Jobs.tsx` |
| F12 | Polling waste: hidden tabs poll every 15 s; finished runs keep polling at 3–5 s | `queries.ts:77,131,253,397-409` | `refetchIntervalInBackground:false`; stop polling when the run is terminal; share the dashboard count query with the lists | 15 | low | `queries.ts` |
| F13 | Error state wipes loaded rows; 401, 5xx and offline all show the same message | `Incidents.tsx:33`, `Instances.tsx:99` | Banner over stale data; message chosen by `CamundaHttpError` subclass (401 → "check profile token", 5xx → "engine error", network → "start proxy") | 50 | low | `studio/src/components/ErrorState.tsx`, list pages |
| F14 | CLI imports every command at startup: about 250 ms for `--help`, and one missing build output breaks every command | measured; `ERR_MODULE_NOT_FOUND` via `flow/dist/worker.js` | Lazy `import()` per command in `commands/index.ts`; measure `--help` against a < 80 ms target | 40 | low | `apps/cli/src/commands/index.ts` |
| F15 | `--help` is a flat list of about 70 resources | `bpmnkit --help` (92 lines) | Two sections: "Workflow" (build/check/deploy/test/dev/worker/inspect) and "API resources"; `--help --all` shows the generated admin resources | 40 | low | `apps/cli/src/help.ts` |
| F16 | Deploy needs FormData; no deploy→run convenience | `api/src/generated/resources.ts:614` | Hand-written `client.deploy(xml \| {name,content}[])`, `client.paginate(fn,q)` async iterator, `processInstance.waitFor(key,{timeout})` returning on terminal state or first incident | 100 | low | `api/src/extras.ts`, `index.ts` |
| F17 | `turbo build` from a fresh `--ignore-scripts` install fails with an Exec format error | measured | Document `pnpm install` without `--ignore-scripts` in `scripts/agent-setup.sh` / CONTRIBUTING, or add a turbo binary check (needs an `R-ci` owner ask) | 5 | low | `scripts/agent-setup.sh` |
| F18 | operate incident-detail walks the parent chain one fetch per hop | `operate/src/views/incident-detail.ts:338-360` | Cache by key, or a single `rootProcessInstanceKey` search | 30 | low | `operate/src/views/*.ts` |

## 3. Top 5 recommendations

1. **F1 + F3 + F2: fix the first-five-minutes failures** (about 65 LOC, a single PR). The README quickstart, the
   `old-brand` hint and `deploy deploy` are what a newcomer hits first. Cheapest fix with the largest effect on time-to-first-success.
2. **F4 + F5: API safety and error clarity** (about 35 LOC). Stops POSTs from executing twice and puts status, title and path
   into every error. That improves both the CLI and studio messages, because both wrap `@bpmnkit/api`.
3. **F8: `bpmnkit pi inspect <key> [--watch]`** (about 150 LOC). Gives a terminal overview of one instance and closes the
   "inspect incident" step without a browser. Reuses `@bpmnkit/ascii`.
4. **F6 + F7 + F12: studio lists that scale** (about 185 LOC). Server-side filters and pagination, state in the URL,
   no hidden-tab polling. Without them, every view is wrong once there are more than 50 instances.
5. **F9 + F11: an incident-first overview** (about 250 LOC). Bulk/row retry and a "top incidents by process/error" card
   built on the statistics endpoints the API already has, plus a Jobs page.

Follow-ups for round 2: F14/F15 (CLI speed and help grouping), F16 (API conveniences), F13, F10.

## 4. Open questions resolved without asking

- **Which CLI is measured?** `packages/cli` is a launcher for a native Rust binary (`binaryVersion 0.7.1`) with
  `@bpmnkit/cli-legacy` (`apps/cli`) as fallback. Building the native binary did not fit the 20-min timebox, so I measured the legacy CLI.
  The UX findings (F2, F3, F8, F15) apply to both, because the native binary falls back to the legacy one for these commands.
- **The local run leg (Reebe / engine) was not executed.** The engine needs `@bpmnkit/reebe-wasm`, which is off-limits
  this round. I measured run→inspect statically from code and against a CLI with no profile.
- **Agent findings checked before inclusion:** README method names (`grep`), retry not gated on method
  (`http.ts:69-80`), `extractMessage` order (`errors.ts:112-120`), the 50-row cap (`queries.ts`), and the `old-brand` hint
  (`profiles/src/client.ts:13`) were all confirmed directly. The jobs page and dashboard counts come from a subagent read and were not re-verified.
- **Duplicates with the roadmap/progress:** checked `doc/roadmap.md` open items (`[ ]`). None covers pagination,
  `pi inspect`, the retry safety fix or README accuracy. "Trace capture → regression scenarios" (roadmap:242) is adjacent to F8 but separate.
- **turbo Exec format error:** recorded as an environment finding (F17) and not debugged further, which would be CI/scripts territory (`R-ci`).
