# R1: speed and efficiency (2026-12-09)

Scope: core parse and serialize, canvas render, pan and hit-testing, editor edit and undo latency, engine and FEEL
throughput, studio and demo bundle size and startup. All numbers were measured on this container (headless
Chromium without a GPU, Node 22, built `dist/` packages). Nothing here is guessed unless it says "static".

## Method

- Synthetic BPMN generator: a chain of N tasks with DI. Every 10th step adds an XOR gateway with a FEEL condition
  (`=x > 1000 and count(items) > 2`), a default flow and a side task, so there are about 1.2·N flow elements. The
  script and the Playwright harness are not committed (they were kept in the session scratchpad). An esbuild IIFE
  bundle of `@bpmnkit/editor`, `@bpmnkit/canvas` and `@bpmnkit/core` is loaded into a 1600×1000 page.
- Node: `Bpmn.parse`, `Bpmn.export` and `applyAutoLayout` (mean of 5 runs after warmup); `Engine.deploy` and
  `start`.
- Browser:
  - `new BpmnCanvas({xml})` and `editor.load(xml)` up to the next rAF.
  - `updateColor` (one edit), `undo` and `alignSelected` (3 shapes), each up to the next rAF.
  - 60 rAF-paced `setViewport` pans: p50 and p95 frame time.
  - 200× `elementFromPoint`.
- Apps: `pnpm turbo build` for studio and demo, gzip sizes, and a studio cold load over `http.server` with a 40 ms
  RTT and about 5 MB/s.

## 1. Current state (evidence)

### Core (Node)

| N (flow els) | XML KB | parse ms | export ms | autoLayout ms |
|---|---|---|---|---|
| 100 (122) | 45 | 3.2 | 1.4 | – |
| 1000 (1200) | 456 | 11.0 | 11.2 | 122 |
| 2000 (2400) | 923 | 14.2 | 16.2 | 359 |
| 5000 (6000) | 2327 | 29.8 | 48.9 | – |

- Parse and export are linear and fast. The parser is a custom indexOf scanner (`core/src/xml/xml-parser.ts:7-22`).
- `applyAutoLayout` is superlinear: 2× N costs 2.9× the time. The cause is O(E²) crossing counts
  (`core/src/bpmn/auto-layout.ts:1290-1292`, `:1755-1756`) and `pools.find` per edge (`:956`).

### Engine and FEEL (Node)

- `deploy` takes 0.04 ms. Running an instance takes about 13 µs per element: 602 elements in 8.1 ms, including
  60 FEEL gateway conditions.
- **Correctness and perf bug:** a sequential path of ≥ ~700 elements overflows the stack.
  - Seen as `RangeError: Maximum call stack size exceeded` at `engine/dist/instance.js:905`. The instance stays
    `active` forever. In the measured runs, N=500 (602 elements) completes and N=600 (722 elements) hangs.
  - Cause: unbounded async recursion. `enter` (`src/instance.ts:548`) awaits `dispatch` (`:650`), which awaits
    `complete` (`:704` and others), which calls `enter` again (`:677`). An `await` on an already-settled promise
    still nests the stack frames.
- Flow lookup is indexed (`ctx.outgoing`, `instance.ts:111`, `:383-403`). The remaining linear scans (static):
  - link-throw target `[...ctx.elements.values()].find` (`:437`, `:854`)
  - `canStillReach` scans all elements per link-throw (`:1250-1258`)
  - compensation `filter`/`includes` is O(n²) (`:456`, `:1920-1927`)

### Canvas and editor (Chromium)

| N | DOM nodes (editor) | canvas load | editor load | 1 edit | undo | align 3 | pan p50/p95 | hit-test |
|---|---|---|---|---|---|---|---|---|
| 200 | 1 824 | 50 ms | 38 ms | 21 ms | 23 ms | 10 ms | 16.7/18.1 | 0.06 ms |
| 500 | 4 494 | 35 | 40 | 37 | 46 | 15 | 16.6/16.9 | 0.19 |
| 1000 | 8 944 | 60 | 86 | 79 | 78 | 17 | 16.7/16.9 | 0.23 |
| 2000 | 17 844 | 179 | 174 | **180** | **239** | 22 | 21.7/25.4 | 1.03 |

- Pan and zoom are cheap: one `transform` on the viewport `<g>` per rAF (`canvas/src/viewport.ts:104-119`). They
  only drop below 60 fps at 2000 elements, which is DOM or compositing size, not script.
- **Every edit and every undo re-renders the whole diagram.**
  - `_executeOp` (`editor/src/editor.ts:1266-1284`) calls `_renderDefs`. That clears four layers with
    `innerHTML = ""` (`:1198-1213`) and rebuilds every shape and edge, plus a hit polyline per edge
    (`:1230-1239`).
  - It also rebuilds the id maps and the lock, swimlane and resizable sets (`:1217-1227`).
  - Undo and redo take the same path (`_stepTo`, `:972-976`).
  - At 1000+ elements a single colour change costs 80 to 240 ms, which is over the 100 ms
    "instant" budget.
- Undo memory is fine: the stack keeps structurally shared defs, capped at 100, with no clone or serialize
  (`editor/src/command-stack.ts:3-49`).
- Drag preview is incremental (`_previewTranslate`, `editor.ts:1337-1367`) but not rAF-coalesced (`:2636`). The
  space tool is coalesced (`:1502-1513`).
- No viewport culling: every shape and edge is in the DOM (`canvas/src/scene.ts:78-83`), about 9 nodes per element.
- Click hit-testing calls `document.elementFromPoint` (`canvas/src/canvas.ts:243`), which forces a layout. `e.target`
  is already available.

### Apps (production build)

| Chunk | raw | gzip |
|---|---|---|
| studio `index-*.js` (entry) | **4.57 MB** | **961 KB** |
| studio vendor-ui / query / preact | 84 / 28 / 25 KB | 28 / 8 / 10 KB |
| studio `reebe_wasm_bg.wasm` (lazy) | 2.25 MB | – |
| studio CSS | 306 KB | – |
| demo `index-*.js` (single chunk) | **2.02 MB** | **395 KB** |
| editor+canvas+core IIFE (esbuild, unminified) | 1.46 MB | – |

- Studio has 17 pages and none are lazy. The only dynamic import is `@bpmnkit/reebe-wasm`
  (`apps/studio/src/api/wasm-adapter.ts:443`).
- The `vendor-bpmnkit-core` manualChunk rule (`apps/studio/vite.config.ts:18`) produces no chunk. The test is
  `id.includes("/@bpmnkit/core")`, but workspace packages resolve to `packages/core/...`, so the rule never matches.
- Studio cold load at 40 ms RTT and about 5 MB/s: load 1.33 to 1.44 s, LCP 1.28 to 1.39 s (3 runs). Nearly all of it
  is the 961 KB gzip entry chunk.

## 2. Findings (ranked by impact ÷ effort)

**F1: engine stack overflow on long paths.** Impact: correctness (hang) on large models. Effort: S.
- Evidence: §1 Engine, `instance.ts:548/650/677/704`.
- Change: run element activation through a work queue (trampoline). `complete` enqueues the next `enter` instead
  of awaiting it recursively, and a single drain loop awaits each item. Keep event order.
- Regression test: a chain of 5 000 tasks completes.
- Est. 60–120 LOC. Risk: medium, because event order and listener timing must stay identical; the existing engine
  tests guard this.
- Files: `packages/engine/src/instance.ts`, `packages/engine/tests/`.

**F2: studio entry chunk is 961 KB gzip; route-level code splitting.** Impact: high (startup). Effort: S–M.
- Evidence: §1 Apps.
- Change: `lazy()` plus `import()` per page in the router (17 pages). Editor-only plugins load when the editor page
  opens.
- Fix the manualChunk rule (`vite.config.ts:18`) to match `/packages/core/` too, or drop it.
- Add a size budget check in CI with a ceiling on the entry gzip.
- Est. 80–150 LOC. Risk: low, with a Suspense fallback.
- Files: `apps/studio/src/{app,router}*.tsx`, `apps/studio/vite.config.ts`.

**F3: incremental editor re-render (diff by identity).** Impact: high for big diagrams; edit and undo go from
O(N) DOM rebuild to O(changed). Effort: M.
- Evidence: §1 Canvas table, `editor.ts:1198-1239`.
- Change:
  - Keep `Map<id, {shapeRef, el}>`. After an op, walk the new `plane.shapes` and `plane.edges` and compare object
    identity with the previous defs, which are structurally shared, so this costs about 1 ms per 1000 elements.
  - Patch only the changed `<g>`s, reusing the canvas `scene.updateElement` path (`canvas/src/scene.ts:136-172`).
  - Fall back to a full render when the plane identity changes wholesale (load, autoLayout).
- Target: < 16 ms per edit at 2000 elements.
- Est. 200–300 LOC. Risk: medium (stale DOM). Mitigate with a debug assert that compares the full render against
  the incremental one in tests.
- Files: `packages/editor/src/editor.ts`, maybe `packages/canvas/src/scene.ts`.

**F4: derived sets are rebuilt per op.** Impact: medium. Effort: S.
- Evidence: `editor.ts:1217-1227`. The swimlane, lock, unmovable and resizable sets are recomputed every render.
- Change: recompute only when `defs.collaborations` or the lane sets change identity (a memo on the input refs).
- Est. 30 LOC. Risk: low. Comes almost free with F3.

**F5: demo is one 2 MB chunk (395 KB gzip).** Impact: medium (landing → demo first paint). Effort: S.
- Change: split vendor and plugins into chunks; lazy-load the panels the first view doesn't show.
- Est. 30–60 LOC. Risk: low. Files: `apps/demo/vite.config.ts`, `apps/demo/src/main*`.

**F6: viewport culling for large diagrams.** Impact: medium at 2000+ elements (pan p95 25 ms, load 174 ms,
18k nodes). Effort: M.
- Change:
  - Above a threshold (for example 800 elements), toggle `display:none` on `<g>`s outside the viewport plus a
    margin. Recompute on rAF after viewport change from a uniform grid index of the bounds; `scene.ts` already
    has `geomById`.
  - Or add `content-visibility:auto` per lane group as a cheaper first step.
- Est. 120–180 LOC. Risk: medium (overlays, selection, export must see all). Files: `packages/canvas/src/scene.ts`,
  `viewport.ts`.

**F7: rAF-coalesce the drag preview and hover.** Impact: low–medium (smooth drag on 120 Hz pointers). Effort: S.
- Evidence: `editor.ts:2636` runs snap, spacing and guides on every pointermove; `canvas.ts:262-270` handles hover.
- Change: reuse the `_queueSpacePreview` pattern (`editor.ts:1502-1513`). Est. 25 LOC. Risk: low.

**F8: autoLayout is O(E²).** Impact: medium (359 ms at 2000, AI-generated models call it).
Effort: M.
- Evidence: §1 Core; `auto-layout.ts:956`, `:1290-1292`, `:1755-1756`.
- Change: a pool lookup Map; bounding-box and grid-bucket prefilter before `pathCrossings`.
- Est. 60–100 LOC. Risk: low if layout output stays byte-identical; add a golden test.

**F9: small linear scans.** Impact: low. Effort: S.
- Locations:
  - `canvas.ts:243`: use `e.target.closest` before `elementFromPoint`.
  - `canvas.ts:223`: `_shapes.find`.
  - `editor.ts:574/595/615/2193-2226`: `plane.*.find`, use the existing maps.
  - Engine link-throw map (`instance.ts:437/854/1250`).
  - `bpmn-builder.ts:622/667/696/779/945/969/2685/3587…`: per-call `.find`, which makes building large processes
    O(n²); use an id Map.
- Est. 60 LOC total. Risk: low.

**F10: no perf regression guard for TS.** Impact: protects F1–F8. Effort: S.
- Change: add a `bench/` vitest bench for parse, export, layout and engine run at N=1000, and a Playwright smoke
  for edit latency, mirroring `pnpm bench:rs` with the 20 % rule and a JSON baseline. The synthetic generator in §1
  is about 30 LOC.
- Est. 150 LOC. Risk: low (CI change, so it needs a separate PR and owner approval, per `R-ci`).

## 3. Top 5 recommendations

1. **F1**: fix engine recursion. It is a silent hang today on models over ~700 sequential elements. Small and
   high-value.
2. **F2**: lazy-load studio routes and fix the dead manualChunk rule. Target: entry under 350 KB gzip and LCP
   about 0.6 s on the same link.
3. **F3 + F4**: incremental editor render. Edit and undo go from 180–240 ms to under 16 ms at 2000 elements.
4. **F10**: TS benchmarks and an app bundle-size budget in CI, so these wins stay (separate CI PR).
5. **F8 then F6**: autoLayout crossing prefilter, then viewport culling for 2000+ element diagrams.

## 4. Open questions resolved myself

- *Is pan or zoom slow?* Measured: no, 60 fps to 1000 elements. Rejected as a target; culling (F6) is ranked
  below the edit path.
- *Is undo memory a problem (snapshots)?* Static read: no, the snapshots are structurally shared references. The
  cost is re-rendering, so F3 covers it.
- *Is the parser the bottleneck?* Measured: 14 ms for a 923 KB file. No work needed.
- *Does FEEL dominate engine time?* 60 FEEL conditions in a 602-element run take 8 ms total, so it is not hot. The
  recursion depth matters more.
- *Synthetic vs real models:* this was a chain-plus-gateway shape. Real models branch more, which makes F1 less
  likely per path but loops (cycles) can hit it the same way. F3 and F6 scale with total element count whatever
  the shape.
- *Headless numbers without a GPU:* absolute ms will be lower on desktops, but the O(N) slope of edit and undo is
  what matters, and it is linear in DOM size.
- *Skipped:* `apps/reebe-wasm`, `packages/compile-wasm` and `wasm/` (another PR is active there). Desktop, VS Code
  and the Rust benches were not measured (`pnpm bench:rs` already guards Rust).
