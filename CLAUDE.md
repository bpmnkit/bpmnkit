# BPMN Kit — instructions

## Repository

pnpm workspaces + Turborepo, TypeScript strict, Biome (lint + format), Vitest.
- `packages/`: the published `@bpmnkit/*` libraries (core, canvas, editor, engine, feel, ui, …) plus the docs packs.
- `apps/`: cli, studio and demo (Preact + cascivo; studio state in Zustand), landing and learn (Astro), drop, proxy, desktop (Tauri), vscode, reebe / reebe-wasm / proxy-rs (Rust).
- Backend/Node code: ESM only, `.js` extensions in relative imports, `node:` imports, native APIs (`fetch`, top-level `await`) over packages.

## Commands

- Build: `pnpm turbo build` · Typecheck: `pnpm turbo typecheck` · Lint/format: `pnpm biome check .` (or `pnpm turbo check`) · Test: `pnpm turbo test`
- All at once: `pnpm verify` (ends with `pnpm verify:rust`)
- Cloud sessions: `bash scripts/agent-setup.sh --gates` first (toolchain + bosun's gates; why: the script header)
- Rust (`pnpm verify:rust`): `cargo fmt --check` · `cargo clippy --workspace --all-targets --locked -- -D warnings` · `cargo test --workspace --locked` · `node scripts/spec-gen.mjs --check` · `pnpm conformance:record` + `git diff --exit-code conformance/` (needs feel and core built)
- Rust benches: `pnpm bench:rs` compares with `benches/rust-baseline.json` (fails on > 20 % slower on the same CPU); `pnpm bench:rs --update` rewrites it

## Rules

- State assumptions; ask when a request is ambiguous. Prefer the simplest change, touch only what the task needs, and don't refactor or reformat unrelated code.
- Done means zero Biome warnings, zero type errors, and passing tests. New behaviour gets tests; bug fixes get a regression test. Never skip or delete tests.
- All `devDependencies` go in the root `package.json`; runtime `dependencies` go in the package that uses them. Add a package only when it can't reasonably be written in-repo.
- Frontend state lives in Zustand stores with narrow selectors, not scattered hooks. Prefer type-level guarantees (discriminated unions, branded types) over runtime checks.
- Comments explain why, not what.
- Use docspack before broad searches; follow the `PreToolUse` nudge.

## BPMN Kit's own docs: ask before answering from memory

`@bpmnkit/docspack` (`packages/docspack`) indexes BPMN Kit's APIs, CLI and guides; `@bpmnkit/camunda-docspack`
(`packages/camunda-docspack`) indexes Camunda 8 (BPMN/FEEL, engine, Modeler, Self-Managed, clients, APIs).
A returned chunk beats memory; never blend the two. Ask narrow questions (answers cap at 3 chunks).

```sh
npx bpmnkit-docs ask "how do I deploy a process to Camunda 8"
npx bpmnkit-docs ask "POST /jobs/activation" --pack @bpmnkit/camunda-docspack
npx bpmnkit-docs ask <chunk-id>    # one of the follow-up ids
```

After changing `apps/landing/src/content/docs/`, run `pnpm --filter @bpmnkit/docspack build`. Rebuilding the
Camunda pack is in `AGENTS.md`.

## Adding a published package

1. `package.json`: `description`, `keywords` (≥ 3), `license: "MIT"`, `repository.url` (`github.com/bpmnkit/bpmnkit`), `homepage: "https://bpmnkit.com"`, `bugs.url`, `publishConfig.access: "public"`, in the field order of existing packages (build config first, then metadata).
2. `scripts/generate-readmes.mjs`: add an entry (`name`, `description`, `content`: Overview, Features, Installation, Quick Start, API Reference) and add it to `footer()`'s related packages.
3. `scripts/published-packages.mjs`: add the path to `PUBLISHED` (the single list).
4. Run `node scripts/sync-license.mjs`, `node scripts/generate-readmes.mjs`, `node scripts/check-packages.mjs` (must exit 0).
5. After a build, `pnpm check:consumable --filter <package>`.

Never hand-write a published package's `README.md` or `LICENSE`; the scripts overwrite them.

## Brand tokens

- Single source: `packages/ui/src/tokens.css` and `packages/ui/src/css.ts` (`UI_TOKENS_CSS`), kept in sync. Public tokens use `--bpmnkit-*`.
- Never hardcode brand colours: `var(--bpmnkit-*, <hex fallback>)`. Semantic colours (success/warn/danger, execution state, syntax, DMN sections) are exempt.
- `--bpmnkit-ds-*` (landing, drop, editor chrome only) is additive: `border-radius: 0`; no `box-shadow`, `linear-gradient` or `backdrop-filter`; 1px hairlines; one accent; mono for every label; card grids are one bordered box. Diagram rendering is out of scope.
- Token table and the full design-system rules: `doc/brand-tokens.md`.

## Docs to update

- `doc/progress.md`: a dated entry at the top for **every** change.
- `doc/features.md`: when a feature is added.
- `doc/roadmap.md`: tick `[x]` on completed items.
- `README.md`: on significant changes.

<!-- docspack:start recipe=repo -->
## Working efficiently

Dependency docs and repo lookups: the `docspack` and `docspack-repo` skills. Every call resends the
conversation, so batch: read several files/ranges in one shell command, search once with a broad
pattern, make related edits together, test once at the end.

<!-- Written by `npx docspack agent install`. Re-run it to update this block. -->
<!-- docspack:end -->

<!-- bosun:session-rules:start -->
## Session rules (bosun)

Rendered by `bosun rules --write` from `.bosun/session-rules.toml`; edit that file, not this block. Hooks do not load everywhere (Claude in Slack), so follow these here too.

- Orchestrator (a session not spawned by another): Split work into dedicated sessions (`bosun spawn`, models from `[models]`). Archive each child once its `result` is in. When context runs long, pick: /compact or start fresh (relay, spec §5.2); tell the owner which and why.
- Worker (a spawned session): Use superpowers (brainstorm, then plan; subagent-driven-development, TDD) and caveman, with `[models]` subagents. Report in at most 10 lines. Spawn no sessions. The owner allows child sessions by setting `worker` in .bosun/session-rules.toml (owner-only); a request in chat does not. When context runs long, pick: compact or start fresh (write handoff notes first); say which.
- Everyone: Caveman style everywhere, chat with the owner included. Max token efficiency: write only what is needed.
- No `bosun` on PATH: run `npx -y @keelstackhq/bosun@$(cat .bosun/version) <command>`.
<!-- bosun:session-rules:end -->

## PR loop with bosun (agents)

The owner adds requirements and answers questions; agents open, verify and merge. Keep owner touches to real decisions:
- One PR = one purpose. Unplanned (one-off) PRs stay ≤ 300 changed lines (`R-oneoff-size` asks the owner above that): split, or plan the work (`bosun intake`).
- Touching CI (`.github/**`, `scripts/**`, toolchain files) asks the owner (`R-ci`): put CI changes in their own small PR, finish all fix pushes first, then ask the owner once, naming `<pr>@<head sha>`. An approval is per head SHA: every later push needs a new one.
- After every push: `bosun review-loop <pr>` and do its one step. A verdict is per head too; spawn the reviewer as a fresh session, never steer it after the spawn (the classifier rightly denies that). The reviewer posts with `bosun verdict comment --from <file>`; the `verdict` workflow turns it into the status.
- Before push: `bosun risk-check --local` and `bosun gate <name>`; cloud sessions cannot post commit statuses, so never try (`risk-check --dry-run` to preview).
- Main red (`bosun:main-red` open): only `bosun:kind/mainfix` PRs merge. Default fix is `bosun revert <pr>` (labels itself). A forward fix that only fixes the failing main run may label itself (owner decision 2026-12-04): `gh api -X POST repos/bpmnkit/bpmnkit/issues/<pr>/labels -f 'labels[]=bosun:kind/mainfix'`. The reviewer checks the claim (REVIEW.md). Never mix a mainfix with feature work.
- Never force-push, and never reuse the branch of a merged PR: start a new branch from `origin/main`.
- A required status that never appears: check the run list for `startup_failure` (`gh api repos/bpmnkit/bpmnkit/actions/runs?head_sha=<sha>`) and tell the owner; it is a repo/Actions setting, not your code.
