# One-time owner settings for autonomous bosun (bpmnkit/bpmnkit)

Ordered by impact. Agents cannot do any of these (GitHub settings, cloud environments, Routines, or R-gov self-permissions).

## 1. Allow pull_request_target for the two judge workflows (unblocks risk-check and main-open)
Since 2026-12-02 GitHub blocks `pull_request_target` on public repos unless an Actions event policy allows it, so `risk.yml` and `main-open.yml` end in startup_failure.
- UI: github.com/bpmnkit/bpmnkit → **Settings → Actions → Policies → New policy**
  - Name: `bosun judges: allow pull_request_target`
  - Enforcement: **Evaluate** first (check policy insights), then **Active**
  - Target workflows (path include): `.github/workflows/risk.yml`, `.github/workflows/main-open.yml`
  - Rule "Restrict events": allow `pull_request_target`. If the rule is an allowlist, also allow `issue_comment` and `push` (risk.yml uses them).
- REST alternative (owner token; the cloud proxy refuses this path):
  `gh api -X POST repos/bpmnkit/bpmnkit/actions/policies -H 'X-GitHub-Api-Version: 2026-03-10' --input policy.json` with
  `{"name":"bosun judges: allow pull_request_target","enforcement":"active","conditions":{"workflow_path":{"include":[".github/workflows/risk.yml",".github/workflows/main-open.yml"],"exclude":[]}},"rules":[{"type":"restrict_action_events","parameters":{"allowed_events":["pull_request_target","issue_comment","push"]}}]}`. This body was not tested, so check it against the UI.
- Safe because both files run from the base branch, never check out PR code, and are bosun-owned (R-ci and R-gov).
- Verify: push to any open PR. The `risk` and `main-open` runs show `success` or `completed`, not startup_failure, and the `risk-check` and `main-open` statuses appear.

## 2. Cloud environment for bpmnkit with bosun's setup script (unblocks reviewer sessions)
The current "Default" environment has no setup script, so cloud sessions have no `bosun` and no superpowers/caveman plugins (doctor step 13). Installing them mid-session is denied by the auto-mode classifier.
- claude.ai/code → environment menu → new environment `bpmnkit` (keep Default for other repos). Copy the network and secrets you need (Fly, Cloudflare). Setup script: the bootstrap from keelstackhq/bosun README "Cloud sessions: paste once", which runs this repo's pinned `docs/setup-script.sh`. Start bpmnkit sessions (and child sessions) in it.
- Limited network needs `github.com`, `release-assets.githubusercontent.com` and `deb.nodesource.com`, plus package managers.
- Verify: a new session runs `bosun --version` → `bosun 0.25.0`, and `bosun doctor` has no step 13 "missing".

## 3. `.claude/settings.json`: allow-rules for bosun commands, and install bosun when missing (R-gov; the classifier denied the agent making this change)
Commit this yourself, or approve an agent PR that applies exactly this. Merge into `.claude/settings.json`:
```json
"permissions": {
  "allow": [
    "Bash(bosun status:*)", "Bash(bosun doctor:*)", "Bash(bosun mode:*)",
    "Bash(bosun join:*)", "Bash(bosun heartbeat:*)", "Bash(bosun claim:*)", "Bash(bosun release:*)",
    "Bash(bosun resume:*)", "Bash(bosun result:*)", "Bash(bosun handoff:*)", "Bash(bosun handoff-pr:*)",
    "Bash(bosun review-pack:*)", "Bash(bosun review-loop:*)", "Bash(bosun verdict comment:*)",
    "Bash(bosun risk-check --local:*)", "Bash(bosun risk-check --dry-run:*)",
    "Bash(bosun gate:*)", "Bash(bosun test-integrity:*)", "Bash(bosun ci-log:*)", "Bash(bosun pr:*)",
    "Bash(bosun wait:*)", "Bash(bosun msg:*)", "Bash(bosun lesson:*)", "Bash(bosun followups:*)",
    "Bash(bosun ask:*)", "Bash(bosun hold:*)", "Bash(bosun intake:*)", "Bash(bosun main-triage:*)",
    "Bash(bosun revert:*)", "Bash(bosun gate-missed:*)", "Bash(bosun progress:*)", "Bash(bosun metrics:*)"
  ],
  "deny": [ ...keep the existing entries... ]
}
```
None of these sign approvals (`bosun approve`), merge (`bosun merge`) or write statuses. Workflows still judge everything. Optional fallback for item 2: in `hooks.SessionStart`, replace the command `bosun hook session-start` with
`command -v bosun >/dev/null 2>&1 || npm install -g --ignore-scripts "@keelstackhq/bosun@$(tr -d '[:space:]' < "$CLAUDE_PROJECT_DIR/.bosun/version")" >/dev/null 2>&1; bosun hook session-start` (with `"timeout": 120`).

## 4. Answer the 4 policy questions (sent to the orchestrator), then approve one governance PR
Q1 `[mode] name = "booster"` plus pin 0.27.0 · Q2 `[approvals] autonomous_allow` for packages/apps/crates/wasm/… · Q3 the author may apply `bosun:kind/mainfix` to pure forward fixes · Q4 keep reviewer sessions (needs item 2) or `[review] mode = "ci"` (needs an `ANTHROPIC_API_KEY` repo secret).
All of them are R-gov/R-weaken, so the PR needs `/bosun approve <head sha>` once.
Under the autonomous policy, a cloud orchestrator holds no owner key. For keyless approvals, do the CI-signer setup (keelstackhq/bosun docs/migrate-booster.md "Optional: the CI signer"): gate App + `[checks] mode = "checks"`, `[approvals] signer = true`, `bosun keygen --role signer --enroll`, environment `bosun-signer` with secret `BOSUN_SIGNER_KEY`, **Settings → Environments → bosun-signer → Deployment branches → Selected branches: main only**.

## 5. Curator Routine (doctor step 11): closes and triages lesson issues
claude.ai/code → Routines → new, daily, model sonnet, prompt from `bosun doctor --full` → `data.routines[curator]`. Today the lesson and process-fix issues (#351, #352, #362, #363) sit untouched until you close them by hand.

## 6. Merge identity (doctor step 18)
Auto-merge must be done by an identity whose merges start workflows (not `GITHUB_TOKEN`), and that identity must not be a ruleset bypass actor. The Claude GitHub App enabling auto-merge qualifies. After you verify that workflows run on main after an agent-enabled auto-merge, set the repo variable `BOSUN_MERGE_IDENTITY_OK=1`.
