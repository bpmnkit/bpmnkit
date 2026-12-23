# R1 — Modeling productivity & overview (studio / editor / canvas / ui)

Round 1, 2026-12-09. Method: built `apps/studio` (reebe-wasm aliased to a stub, so no
engine), served `vite preview`, drove it with Playwright (Chromium, 1440×900, no cluster,
IndexedDB storage). Code facts from a read-only inventory. Numbers are from one run on the
cloud container; treat timings as order of magnitude.

## 1. Current state (evidence)

| Measure | Value | Source |
|---|---|---|
| First load to network idle | 940 ms | Playwright `goto` |
| First-run welcome modal | auto-opens, 3 choices + skip | `apps/studio/src/components/WelcomeModal.tsx:15-58` |
| "Start from scratch" (welcome) | lands on `/models` list, **not** the editor | Playwright: URL after click = `/models` |
| New model → editor | 3 actions (New Model, type name, Create), 684 ms | `Models.tsx:658`, `:827-865` |
| Name field focused on "New Model" modal | **no** (`activeElement` = BUTTON) | Playwright; typing went nowhere, Create stayed disabled |
| Editor first view | second chooser "How do you want to start?" (scratch / example / AI) | `packages/editor/src/hud.ts:1831-1915` |
| Welcome → first editable canvas | ≥ 5 actions (scratch → New Model → name → Create → scratch again) | above |
| Buttons in DOM on editor page | 79 (incl. hidden modals/drawers) | Playwright |
| Lint on a fresh model (start event only) | ⚠ 3 · ℹ 1 shown immediately | screenshot `6-editor` |
| Properties panel, nothing selected | `FILE —`, `PROCESS —`, "Select an element" | screenshot `6-editor` |
| Studio palette (`Ctrl+K`) | ~11 static cmds: 8 nav, New Model, Ask AI, Improve | `CommandPalette.tsx:690-760` |
| Palette in editor, "add task" | 8 "Add … Task" cmds, 3-step (type → source → label) | `command-palette-editor/index.ts:119-170` |
| Palette search "task" on models page | only "Go to Tasks" + "Ask AI" — no models, no elements | Playwright |
| Find element | `Ctrl+F` bar, name/id, Enter/↑↓ wrap, centres match | `hud.ts:2189-2263` |
| Shortcut help lists `Ctrl+E` "File switcher" | **no handler** anywhere | `hud.ts:182`; grep editor+studio |
| Shortcut help lists `V`/`H` tools | handlers not found (toolbar titles say "Select (V)", "Hand (H)") | `hud.ts:171-185` |
| `Ctrl+K` bound twice | studio `Shell.tsx:61` and plugin `command-palette/index.ts:806` | code |
| Minimap | plugin exists, **not mounted in studio** | `plugins/src/minimap`, no import in `ModelDetail.tsx` |
| Outline / element tree | not found | inventory |
| Context pad "append next" on a selected shape | not found (only palette 3-step) | inventory |
| Problems list (click → element) | none; lint = shape CSS class + count chips + step API | `plugins/src/lint/index.ts:126-168` |
| Open models as tabs / recent files | none in studio (`tabs` plugin exists, unused) | inventory |
| Deploy | dock tab DEPLOY + toolbar Deploy / Deploy & Run when a cluster exists | `ModelDetail.tsx:1455-1490` |
| Undo depth | 100 snapshots | `command-stack.ts:26` |

Local build friction (affects contributor onboarding, measured): `pnpm turbo build`
failed with "Exec format error" after `pnpm install --ignore-scripts`; per-package
`pnpm build` worked. Studio needs `@bpmnkit/reebe-wasm` (Rust → wasm) just to bundle, so a
UI-only contributor cannot build studio without the Rust toolchain.

## 2. Findings (ranked impact ÷ effort)

**F1 — "Start from scratch" does not start.** Welcome button text says "Open the editor";
it routes to the empty models list. User then needs New Model → name → Create → the
editor's own "Start from scratch". Proposed: create `Untitled process` and navigate to
`/models/:id` with the canvas ready (start event selected). Name is editable inline in
the breadcrumb. Saves 4 actions on first run. ~40 LOC. Risk low.
Files: `WelcomeModal.tsx`, `Models.tsx` (reuse create handler), `stores/models.ts`.

**F2 — Double empty-state chooser.** A model created via "New Model" opens on a second
"How do you want to start?" overlay. The user already chose. Proposed: suppress the editor
empty state when the host created the model (option `emptyState: false` or a create
intent), keep it for truly blank opens. ~20 LOC. Risk low.
Files: `packages/editor/src/hud.ts:1831`, `ModelDetail.tsx`.

**F3 — New Model modal: no autofocus, no Enter submit.** Measured: focus on a button,
typing lost. Proposed: autofocus name, prefill `Untitled N`, Enter = Create. 1 action and
1 mouse trip saved on every create. ~5 LOC. Risk none. Files: `Models.tsx:827-865`.

**F4 — Advertised shortcuts that do nothing.** `Ctrl+E` file switcher is in the help
table with no handler; `V`/`H` likewise unverified. Broken promises cost trust. Proposed:
implement `Ctrl+E` as a model quick-open (fuzzy over the models store, Enter opens; same
component as F5), bind V/H/S/C (select/hand/space/connect), and add a test that every row
of `SHORTCUTS` has a handler. ~80 LOC. Risk low. Files: `hud.ts:171-185`, `editor.ts:2719`.

**F5 — Command palette does not search content.** Studio `Ctrl+K` only navigates. Proposed:
one palette, three sources: models (name/folder), elements of the open diagram (name/id/
type → select + centre, reuses `runSearch`), commands (incl. Deploy, Run, Auto-layout,
Export, Toggle minimap) with the shortcut shown. Prefix modes `>` commands, `@` elements,
`#` models. Resolve the double `Ctrl+K` binding (studio owns it, plugin registers commands
into it). ~200 LOC. Risk medium (focus handling across two palettes).
Files: `CommandPalette.tsx`, `plugins/src/command-palette/index.ts:806`.

**F6 — No overview in large diagrams.** Minimap plugin exists but studio does not mount
it; no outline. Proposed: mount minimap (toggle `M`, off by default below N=40 shapes);
add an Outline dock tab: tree of lanes/sub-processes/elements, click = select + centre,
lint badge per row. ~30 LOC (minimap) + ~180 LOC (outline). Risk low.
Files: `ModelDetail.tsx:900-1140`, new `plugins/src/outline`.

**F7 — Validation feedback is a count, not a list.** `⚠ 3 ℹ 1` on a brand-new model,
no list to click through, and the chip is noise before the user has drawn anything.
Proposed: chip opens a Problems popover (rule, element name, message, quick-fix where the
rule has one); click selects + centres; `F8`/`Shift+F8` next/prev (the step API exists,
`lint/index.ts:23`). Hide rules like "process has no end event" until the first edit.
~150 LOC. Risk low. Files: `plugins/src/lint/index.ts`, `ModelDetail.tsx:904`.

**F8 — No context pad "append next".** Building a linear flow = pick tool, place, connect,
per element. The palette path is 3 steps + typing. Proposed: on single selection show a
small pad (task, gateway, end, connect, type-change) and keys: `A` append task right of
selection with auto-connect and inline label edit, `Shift+A` gateway, `E` end event.
Measured baseline to append a task via palette: Ctrl+K, type, Enter, pick source, Enter,
type label, Enter = 7 inputs; target 2 (`A`, type label). ~250 LOC. Risk medium (placement
collisions; reuse `addConnectedElement` + auto-layout spacing).
Files: `packages/editor/src/hud.ts`, `editor.ts`, `modeling.ts`.

**F9 — Empty properties panel when nothing is selected.** Shows `FILE —`, `PROCESS —`.
Proposed: with no selection show the process: id, name, version tag, executable flag,
lint summary, deploy target. ~60 LOC. Risk low. Files: `plugins/src/config-panel-bpmn`.

**F10 — No multi-file working set.** Switching models means back to list → click. No tabs,
no recents. Proposed: recents (last 10) in the palette and sidebar; optional tabs via the
existing `tabs` plugin. ~120 LOC. Risk medium (unsaved state per tab).
Files: `stores/models.ts`, `layout/Sidebar.tsx`, `plugins/src/tabs`.

**F11 — Studio cannot be built without Rust.** `reebe-wasm` is a hard import
(`api/wasm-adapter.ts` dynamic import still resolved at bundle time). Proposed: make it an
optional peer resolved at runtime (or a published prebuilt wasm package) so UI work needs
only Node. Also `turbo` "Exec format error" after `--ignore-scripts` — document
`scripts/agent-setup.sh` as required. ~30 LOC. Risk medium (build config; touches
reebe-wasm wiring, so defer until the active wasm PR lands).

**F12 — UI density.** 79 buttons on the editor route; top toolbar, bottom toolbar, dock
tabs, sidebar, AI drawer all visible at 1440 px, canvas gets ~845×810 px (59 % width).
Proposed: auto-collapse the nav sidebar on the model route (`[` exists), remember per
route. ~15 LOC. Risk low. Files: `layout/Shell.tsx`.

| ID | Impact | Effort (LOC) | Risk |
|---|---|---|---|
| F3 | M | 5 | none |
| F1 | H | 40 | low |
| F2 | M | 20 | low |
| F4 | M | 80 | low |
| F12 | M | 15 | low |
| F6 | H | 210 | low |
| F7 | H | 150 | low |
| F5 | H | 200 | med |
| F8 | H | 250 | med |
| F9 | M | 60 | low |
| F10 | M | 120 | med |
| F11 | M (devs) | 30 | med |

## 3. Top 5 recommendations

1. **One-click start (F1+F2+F3, ~65 LOC):** welcome "scratch" and "New Model" open a ready
   canvas; name autofocus + Enter. Welcome → editable canvas from ≥ 5 actions to 1.
2. **Universal palette (F5+F4, ~280 LOC):** `Ctrl+K` searches models, diagram elements and
   commands; `Ctrl+E` quick-open; every listed shortcut works (test enforces it).
3. **Append-next pad + keys (F8, ~250 LOC):** linear modelling from 7 inputs per element
   to 2.
4. **Overview (F6, ~210 LOC):** mount minimap, add Outline tab with lint badges.
5. **Problems list (F7, ~150 LOC):** click-to-element, F8 navigation, quiet on new models.

Suggested PR split (each ≤ 300 lines, one purpose): R1-a = top 1; R1-b = F4 + test;
R1-c = F5; R1-d = F8; R1-e = F6 minimap; R1-f = outline; R1-g = F7.

Success metrics to record in each PR (Playwright script, keep in `apps/studio/e2e`):
actions welcome → editable canvas; inputs to append 5 tasks in a row; time to find and
select an element by name in a 200-shape diagram (palette vs. pan/zoom).

## 4. Open questions resolved without the owner

- *Studio or demo?* `apps/demo` is a viewer/race-comparison app without an editor, so the
  measurements use studio, which hosts `@bpmnkit/editor` with plugins.
- *Studio would not bundle without reebe-wasm (Rust).* Built studio with a scratch Vite
  config aliasing `@bpmnkit/reebe-wasm` to a stub; no repo change. Engine-dependent flows
  (Play, Run once, Deploy & Run) were not measured; recorded as F11 instead.
- *No cluster.* Deploy click count taken from code (`ModelDetail.tsx:1308-1490`), not run.
- *Ctrl+K owned twice?* Not resolved at runtime; in the run the studio palette opened and
  showed editor "Add …" commands, so the plugin registers into it — still two keydown
  listeners; F5 keeps the studio one.
- *Are V/H broken?* Handlers not found by grep; not pressed in the run. F4's test settles it.
- *Hide lint on new models?* Chosen: hide only until the first edit, never suppress
  errors after that — keeps feedback honest without first-impression noise.
