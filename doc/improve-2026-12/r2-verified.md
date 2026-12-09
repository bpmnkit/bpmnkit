# R2: R1 findings checked by running them, blind spots, ranked backlog (2026-12-09)

**Inputs.** `r1-ux.md`, `r1-perf.md` and `r1-dx.md`.

**Method.**
- Setup: `bash scripts/agent-setup.sh` (Node 26, real pnpm, wasm-pack), then `pnpm turbo build` for studio, cli-legacy and demo with all their dependencies. That build took 2 m 24 s cold, 25 tasks, all green.
- Checks run by 4 parallel verification agents:
  - Node scripts against the built `dist/`.
  - Playwright driving the studio `vite preview` (1440×900).
  - A local HTTP server for the API client.
  - `tsc --strict` on README snippets.
- Scratch scripts and screenshots are not committed.
- Verdicts: **C** = confirmed, **R** = refuted, **P** = partial (part holds, or only read from code).

## 1. Verification

### Perf (r1-perf)

| R1 id | Claim | Verdict | Evidence |
|---|---|---|---|
| perf-F1 | Engine stack overflow on long sequential paths | **C** | A chain of N manualTasks (`Bpmn.parse` + `Engine.start`): N = 700 runs fine; N ≥ 702 throws `RangeError: Maximum call stack size exceeded`. The recursion chain is `enter` `instance.ts:548` → `dispatch` → `await complete` `:704` → `activateAll` `:2099` → `activate` `:658` → `await enter` `:677`. In Node it surfaces as an unhandled "Exception in PromiseRejectCallback". The "stuck active" state was not observed. |
| perf-F2 | Studio entry chunk is ~960 KB gzip; no route lazy-loading | **C** | `index-*.js` is 4 570 580 B raw, 957 170 B gzip. `lazy(` and `Suspense` have 0 hits in `apps/studio/src`. The only dynamic imports are `wasm-adapter.ts:443` and `cloud.ts:216`. |
| perf-F2b | Dead manualChunk rule | **C** | `apps/studio/vite.config.ts:18` tests `"/@bpmnkit/core"`, but workspace packages resolve to `packages/core/dist`. `dist/assets` has no core chunk. |
| perf-F3 | Every edit re-renders the whole diagram | **P** (read from code) | `_executeOp` `editor.ts:1266` → `_renderDefs` `:1279` → `innerHTML = ""` on all layers `:1194+`. Undo takes the same path (`:973`). Latency was not re-measured; R1's 180/239 ms at 2000 elements stands. |
| perf-F5 | Demo is one 2 MB chunk | **C** | `index-*.js` is 2 021 720 B raw, 391 687 B gzip. |
| perf-F8 | autoLayout is superlinear | **C (mild)** | N = 500: 44 ms. N = 1000: 82–111 ms. N = 2000: 260 ms. N = 4000: 948 ms. Linear up to about 1000; irrelevant at typical model sizes. |
| perf-F9 | Click uses `elementFromPoint` | **P** | `canvas.ts:243` runs it per click and `:904` per pointer-move. It is a deliberate workaround (comment `:234-242`: SVG hit-testing inside flex/scroll containers), so it is not a plain linear scan. Only check that `:904` is rAF-throttled. Low value. |

### UX (r1-ux)

| R1 id | Claim | Verdict | Evidence |
|---|---|---|---|
| ux-F1 | Welcome "Start from scratch" lands on the models list | **C** | URL after the click is `/models`. Reaching an editable canvas takes 4 actions (R1 said ≥ 5). Also, the welcome modal opens on a `/models` deep link and blocks clicks until Esc. |
| ux-F2 | Editor shows a second "How do you want to start?" chooser | **R** | The node is in the DOM but `isVisible` is false at 0.6 s and 2.6 s; `hud.ts:1954` hides it when the diagram is not empty. **Dropped.** |
| ux-F3 | New Model modal: no autofocus, no Enter submit | **P** | No autofocus is confirmed: `activeElement` is the "Close modal" button and typed text is lost. Enter **does** submit (`Models.tsx:831`). |
| ux-F4 | Ctrl+E, V and H are listed but do nothing | **C** | Pressing them changes nothing. Their help rows are `hud.ts:182,184,185`. The only Ctrl+E handler is in `plugins/src/storage-tabs-bridge/index.ts:569`, which studio does not import. `editor.ts:2747` `case "v"` is Ctrl+V paste. |
| ux-F5 | Palette does not search content | **C** | "Alpha" (a model name) returns only "Ask AI". "Start" returns only Add-commands, not the existing start event. |
| ux-F6 | No minimap or outline | **C** | 0 DOM nodes for either; studio never imports the minimap plugin. |
| ux-F7 | Lint chip is a count, not a list | **C** | A fresh model shows "⚠3 ℹ1". Clicking the chip changes nothing. |
| ux-F8 | No context pad | **R (in part)** | A selected shape shows a floating pad: copy, delete, connect, task, gateway, event. What is missing is keyboard append (`A`/`E`). Keyboard-only append through the palette takes 12 inputs. Tab, arrow keys and Enter on the canvas do nothing: there is no keyboard select or move. |
| ux-F11 | Studio cannot be built without Rust | **C** | Studio needs wasm-pack via `agent-setup.sh`. With it, the build is green. |

### DX (r1-dx)

| R1 id | Claim | Verdict | Evidence |
|---|---|---|---|
| dx-F1 | API README quickstart does not compile | **C** | `tsc --strict` gives TS2339 on all 4 calls (README `:59,64,70,73`). The source is `scripts/generate-readmes.mjs:1331,1342`. |
| dx-F2 | `deploy x.bpmn` fails | **C** | `Unknown command: "deploy x.bpmn"`. `deploy deploy` works. |
| dx-F3 | `old-brand` in the no-profile hint | **C** | Hint text at `profiles/src/client.ts:9,13`. More user-facing strings: `profiles/src/profile.ts:120,125`, worker names `cli-sdk/src/index.ts:369` and `engine/src/cpt/run.ts:46`, `plugins/src/command-palette/index.ts:234-260`, and the `create-casen-plugin` package. |
| dx-F4 | POST is retried on 5xx or timeout | **C** | A local server received 3 POSTs to `/v2/process-instances` for a 500, and 3 for a hang (300 ms timeout); a 400 got 1. `#shouldRetry` has no method check (`http.ts` around `:247`). |
| dx-F5 | Error messages drop status and title | **C** | A 500 ProblemDetail gives `err.message === "boom happened"`. `retryAfter` is read from the body only (`errors.ts` around `:82-88`). |
| dx-F6 | Studio lists are capped at 50 rows | **C** (read from code) | `queries.ts:34,72,126,154,180,206`: `limit: 50`, no paging. |
| dx-F14 | CLI imports every command eagerly | **C** | `commands/index.ts` has about 38 static imports. `--help` median is 413 ms over 5 runs (R1 measured 247 ms on a different Node). |
| dx-F17 | turbo fails with "Exec format error" | **R** (not a repo bug) | The cause is a global pnpm whose version differs from the repo's. `scripts/agent-setup.sh:12-14` documents it and fixes it; after the script, turbo is green. **Dropped.** CLAUDE.md already says to run the script first. |
| dx-D7 (new) | Zero-cluster quickstart | **P / failing** | `bpmnkit reebe start` fails with "reebe-server not found" and suggests `cargo install …`. There is no prebuilt binary. A cold `cargo build --release` took more than 170 s and was aborted. A newcomer's local run path needs a multi-minute Rust build. |

**Not re-run, kept as R1 states them:**
- dx-F7–F13, F15, F16, F18: studio and operate monitoring, API extras. These are code reads; plausible, not re-verified.
- perf-F4, F6, F7, F10.
- ux-F9, F10, F12.

## 2. Blind spots (new, not in R1)

The probe measured studio with 300 seeded models:
- `/models` was ready in 282 ms: 307 cards, 2 826 DOM nodes. That is OK without virtualization.
- 0 unlabeled buttons on `/models` (52) and on the editor (70). a11y labels are fine.

| id | Problem | Evidence | Fix | LOC |
|---|---|---|---|---|
| G1 | **Data loss:** edits made less than 2 s before leaving the page are dropped | Autosave is a 2 s debounce. Unmount only calls `clearTimeout`. There is no `pagehide`, `visibilitychange` or `beforeunload` handler. `ModelDetail.tsx:781-790` (DMN), `:1191-1195,1219` (BPMN). | Keep `doSave` in a ref. Flush it on cleanup, `pagehide` and `visibilitychange` while unsaved. Add a `beforeunload` prompt while a save is pending. | 25 |
| G2 | Import does no validation | Any file is stored as is. An unknown extension silently becomes a "form". The "Imported" toast always shows. Bad XML fails later, in the editor (`Models.tsx:492-520`). | Parse before saving; toast `name: line N: msg` and skip the file; reject unknown extensions. | 30 |
| G7 | Bad XML leaves a blank editor | `editor.load` at `ModelDetail.tsx:1185-1190` is unguarded. `components/ErrorState.tsx` exists but is not wired in. | try/catch, then show ErrorState with the parse message and "Download raw". | 35 |
| G3 | No version history or restore | Each autosave overwrites the model's single content blob. `indexeddb.ts` has 3 stores; `ModelDiff.tsx` only diffs 2 different models. | A v3 `snapshots` store (last 20 per model), written on deploy or AI apply and at most every 5 min, with diff and restore. | 180 |
| G4 | No search inside model contents | Models search is by name only (`Models.tsx:393-397`). | An "in content" search over the already-loaded content, also reachable from Ctrl+K. Folds into ux-F5. | 60 |
| G5 | Models list has no sort | Only folders are sorted (`Models.tsx:560`). `listModels` loads full XML (`indexeddb.ts:52-55`). | A sort dropdown saved as a preference. Later, a metadata-only index. | 40 |
| G6 | Sharing is copy-XML only | `ModelDetail.tsx:688`. No link, no zip export; studio does not link to `apps/drop`. | A share link (`#xml=` deflate for small models) and "Export all .zip". | 90 |
| G8 | Modal Esc and focus handling is inconsistent | Esc is handled only in CommandPalette and 2 drawers. The New Model modal has no focus trap. | A shared `useDialog` hook. | 50 |

## 3. Deduplicated, scored backlog

**Scoring.** Impact 1–5 for productivity, overview or speed.

**Conflict column:**
- **wasm**: touches the active wasm PR area (`apps/reebe-wasm`, `packages/compile-wasm`, `wasm/`).
- **CI**: `scripts/**` or `.github/**`, so a separate CI PR, deferred until the owner approves (`R-ci`).

**Merged duplicates:**
- ux-F11 = dx-D7 = "a newcomer needs Rust". Both depend on the wasm and reebe build.
- ux-F5 + G4: one universal palette.
- dx-F13 + G7: error states.
- ux-F3 + G8: dialog focus.

| # | Item | Imp | LOC | Risk | Conflict | Files |
|---|---|---|---|---|---|---|
| 1 | G1 flush autosave on leave | 5 | 25 | low | – | `studio/src/pages/ModelDetail.tsx` |
| 2 | perf-F1 engine trampoline + 5 000-task regression test | 5 | 100 | med | – | `packages/engine/src/instance.ts`, `packages/engine/tests/` |
| 3 | dx-F4 no retry of POST on 5xx or timeout (only 429/503 before send) + dx-F5 message `"<status> <title>: <detail> (<METHOD> <path>)"`, Retry-After header | 5 | 40 | med | – | `packages/api/src/runtime/{http,errors,retry}.ts`, `packages/api/test/` |
| 4 | ux-F1 + ux-F3: one-click scratch → editor; autofocus name, prefilled `Untitled N` | 4 | 45 | low | – | `studio/src/components/WelcomeModal.tsx`, `studio/src/pages/Models.tsx` |
| 5 | perf-F2: lazy routes + fix or drop the manualChunk rule | 4 | 100 | low | – | `studio/src/app.tsx` (router), `studio/vite.config.ts` |
| 6 | dx-F2 `deploy <file>` default + dx-F3 rewrite the old-brand hint to mention `bpmnkit reebe` (profiles strings only; worker names and the plugin package left as they are) | 4 | 35 | low | – | `apps/cli/src/{args,commands/deploy}.ts`, `packages/profiles/src/{client,profile}.ts` |
| 7 | ux-F4: bind V/H (tool switch) and drop the Ctrl+E row until quick-open exists; test that every SHORTCUTS row has a handler | 3 | 50 | low | – | `packages/editor/src/{hud,editor}.ts`, editor tests |
| 8 | G2 import validation + G7 guarded load with ErrorState | 4 | 65 | low | – | `Models.tsx` (import), `ModelDetail.tsx` (load) |
| 9 | ux-F6a: mount the minimap (toggle `M`) | 3 | 30 | low | – | `ModelDetail.tsx` |
| 10 | dx-F12 polling: pause in the background, stop when the run is terminal + dx-F10 bulk cancel with `allSettled` | 3 | 40 | low | – | `studio/src/api/queries.ts`, `pages/Instances.tsx` |
| 11 | dx-F14 lazy CLI command imports | 3 | 40 | low | – | `apps/cli/src/commands/index.ts` |
| 12 | ux-F7 problems popover + F8 next/previous | 4 | 150 | low | – | `plugins/src/lint`, `ModelDetail.tsx` |
| 13 | perf-F3 + F4 incremental editor render | 4 | 250 | med | – | `editor.ts`, `canvas/src/scene.ts` |
| 14 | ux-F5 + G4 universal palette (models, elements, content) | 4 | 230 | med | – | `CommandPalette.tsx`, `plugins/src/command-palette` |
| 15 | dx-F6 + F7 server-side paging + filters in the URL | 4 | 170 | low | – | `queries.ts`, list pages |
| 16 | ux-F8b keyboard append `A`/`E` + canvas keyboard select | 4 | 250 | med | – | editor |
| 17 | G3 snapshots and restore | 4 | 180 | med | – | `indexeddb.ts`, stores, `ModelDiff.tsx` |
| 18 | dx-F8 `pi inspect`, dx-F11 dashboard, dx-F9 incident bulk retry | 3 | 400 | low | – | cli, studio |
| 19 | G5 sort, G6 share, G8 `useDialog`, ux-F6b outline, ux-F9, F10, F12, perf-F5, F6, F7, F8, dx-F15, F16, F18 | 2–3 | – | – | – | various |
| D1 | dx-F1 README quickstart fix + compile test | 5 | 30 | low | **CI** (`scripts/generate-readmes.mjs`) | separate CI PR, deferred |
| D2 | perf-F10 TS benches + bundle budget | 4 | 150 | low | **CI** | separate CI PR, deferred |
| D3 | ux-F11 / dx-D7: no-Rust studio build, prebuilt reebe-server | 4 | – | med | **wasm** + CI | deferred until the wasm PR lands |

## 4. Cut line: about 60 min, 4 parallel sessions, disjoint files

Rows 1–11 fit above the line, about 570 LOC in total. Each work package is one PR of 300 changed lines or fewer. Every PR also adds a dated entry at the top of `doc/progress.md`, which is the one shared file: each session adds only its own line, and merge conflicts there are trivial. Ticks in `doc/features.md` and `doc/roadmap.md` are made in a final docs pass.

**WP-A "studio: never lose work, start fast"** (rows 1, 4, 8, 9; about 165 LOC)
- Files: `apps/studio/src/pages/ModelDetail.tsx`, `apps/studio/src/pages/Models.tsx`, `apps/studio/src/components/WelcomeModal.tsx`, and studio tests.
- Tests:
  - Autosave flushes on unmount.
  - Import rejects bad XML.
  - Welcome → editor in 1 action (Playwright in `apps/studio/e2e` if it exists, else a unit test of the handler).

**WP-B "engine + editor correctness"** (rows 2, 7; about 150 LOC)
- Files: `packages/engine/src/instance.ts`, `packages/engine/tests/*`, `packages/editor/src/{hud,editor}.ts`, `packages/editor/tests/*`.
- The trampoline must keep event order; the existing engine tests guard that.
- Regression test: a chain of 5 000 tasks completes.

**WP-C "API + CLI first five minutes"** (rows 3, 6, 11; about 115 LOC)
- Files: `packages/api/src/runtime/*`, `packages/api/test/*`, `apps/cli/src/{args.ts,commands/index.ts,commands/deploy.ts}`, `packages/profiles/src/{client,profile}.ts`.
- Tests:
  - A POST hit count of 1 on a 500.
  - The message format.
  - `deploy x.bpmn` routes to the deploy command.
  - `--help` time, before and after.

**WP-D "studio speed"** (rows 5, 10; about 140 LOC)
- Files: `apps/studio/src/app.tsx` (plus `main.tsx` if needed), `apps/studio/vite.config.ts`, `apps/studio/src/api/queries.ts`, `apps/studio/src/pages/Instances.tsx`.
- Target: entry chunk under 350 KB gzip (now 957 KB). Record the before and after in the PR.
- Must not touch `ModelDetail.tsx` or `Models.tsx` (WP-A owns them). Lazy routes import those pages by path only.

**Below the line, next round, in order:** 12 → 13 → 14 → 15 → 16 → 17 → 18. Then D1 and D2 as one small CI PR for owner approval. D3 waits until the wasm PR merges.

## 5. Decisions made without the owner

- **R1's turbo "Exec format error":** not a bug. `agent-setup.sh` already fixes it, so there is no item.
- **ux-F2 dropped:** refuted at runtime.
- **ux-F8 reframed:** the context pad exists; the gap is keyboard append.
- **dx-F1 deferred:** a P1 fix, but `scripts/generate-readmes.mjs` is under `scripts/**`, so it needs a separate CI PR.
- **dx-F3 scope:** only user-facing hint text. Renaming worker names and the `create-casen-plugin` package changes visible identifiers, so it is out of scope.
- **perf-F9 (`elementFromPoint`):** deprioritized. It is a deliberate workaround, and measured clicks are cheap (0.2–1 ms per R1).
