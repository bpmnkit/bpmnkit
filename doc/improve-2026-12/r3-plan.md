# R3 — Implementation plan (final round)

Source: `r2-verified.md` §3–4 (rows 1–11 above the cut line). Each WP = one session, own branch, disjoint files, TDD.
All merge into `claude/affectionate-wright-dms4wm` → one PR. Merge order: B, C, D, A (A last: largest studio diff).

| WP | Branch suffix | Model | Rows | Scope |
|---|---|---|---|---|
| A | `-wpa` | sonnet | 1, 4, 8, 9 | studio: flush autosave on leave (G1); one-click scratch → editor + New Model autofocus/`Untitled N`; import validation + guarded load with ErrorState; minimap toggle `M` |
| B | `-wpb` | opus | 2, 7 | engine: iterative (trampoline) token run, 5 000-task chain test, event order kept; editor: bind V/H, drop dead Ctrl+E row, test every SHORTCUTS row has a handler |
| C | `-wpc` | sonnet | 3, 6, 11 | api: no retry of non-idempotent POST after send (5xx/timeout), error message `"<status> <title>: <detail> (<METHOD> <path>)"`, Retry-After header; cli: `deploy <file>` default, lazy command imports; profiles: hint names `bpmnkit reebe` not old-brand |
| D | `-wpd` | sonnet | 5, 10 | studio speed: lazy routes, fix manualChunk, entry < 350 KB gzip; polling pauses when hidden / stops on terminal state; bulk cancel via `allSettled` |

Rules for every WP: ≤ 300 changed lines; no `scripts/**`, `.github/**`, wasm dirs; `doc/progress.md` one dated line at top;
gates: `pnpm biome check .`, typecheck + tests of touched packages. Record before/after numbers in the commit body.

Deferred (next round): rows 12–18 (problems popover, incremental render, universal palette, server paging, keyboard append,
snapshots, ops overview); CI PR for README quickstart (dx-F1) and bench/bundle budgets (perf-F10); prebuilt reebe binary (after wasm PR).
