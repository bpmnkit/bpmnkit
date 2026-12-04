# keelstack change requests from bpmnkit/bpmnkit (bosun 0.25.0, gatekeeper mode, 2026-12-04)

Context (11 requests): bpmnkit adopted bosun in #342 (2026-11-28). Goal: the owner only adds requirements and answers questions. From 11-28 to 12-04 the owner stepped in 8× with `/bosun approve`, 2× with a mainfix label, 1× merged by hand, 1× closed 3 main-red/lesson/process-fix issues by hand, and ran `bosun gate main-open` locally. These requests remove the toil that the repo cannot fix itself.

## K1. pull_request_target is blocked by default on public repos: risk and main-open never start
- Problem: since GitHub's change of 2026-12-02 ([changelog](https://github.blog/changelog/2026-11-02-pull_request_target-blocked-by-default-december-2)), `risk.yml` and `main-open.yml` end in `startup_failure` ("GitHub restricts pull_request_target on public repositories by default. To allow the event trigger, configure an Actions policy."). That gave 50 startup_failures out of 100 pull_request_target runs since 11-28, the first at 2026-12-02 23:07Z. The required `risk-check` and `main-open` statuses then never post. bosun's templates, doctor and adopt docs do not mention the policy.
- Evidence: https://github.com/bpmnkit/bpmnkit/actions/runs/46993967514 · https://github.com/bpmnkit/bpmnkit/actions/runs/47138526232 · https://github.com/bpmnkit/bpmnkit/actions/runs/47147334569 · https://github.com/bpmnkit/bpmnkit/pull/359#issuecomment-7362205698
- Proposed change: (1) `bosun doctor --remote` checks for an Actions event policy (GET `/repos/{o}/{r}/actions/policies`) that allows `pull_request_target` for the channel's risk.yml and main-open.yml on public repos, and prints the exact policy (UI path plus REST body). (2) Add it to `bosun prereqs`/adopt docs as an owner step. (3) Longer term, add a judge path that needs no policy exception, e.g. trigger risk/main-open from `workflow_run` of `bosun` (default-branch code, PR from the payload) or the gate App (`[checks] mode`), so a public repo works out of the box.
- Acceptance: on a fresh public repo with no policy, `bosun doctor --remote` fails the step and names the fix. With (3), `risk-check` and `main-open` post on a new PR with no Actions policy at all.

## K2. Missing required statuses are silent to agents
- Problem: when risk/main-open fail at startup, the jobs list is empty and the API carries no error text. The cloud proxy also refuses `actions/policies`. The author agent only sees "statuses missing" and waits, as on #364 head 2675de11, where no `risk-check`, `main-open` or `review-verdict` was posted.
- Evidence: https://github.com/bpmnkit/bpmnkit/pull/364 (head 2675de11) · https://github.com/bpmnkit/bpmnkit/pull/359#issuecomment-7362205698
- Proposed change: `bosun review-loop`, `bosun pr --ready` and `bosun wait --pr` look up runs for the head SHA. A `startup_failure` of a gate workflow returns `error.kind = "needs-human"`, `data.reason = "gate-workflow-startup-failure"`, the run URLs, and the K1 owner fix in `fix`.
- Acceptance: on a head whose risk run is `startup_failure`, `bosun review-loop N` exits 5 within one call and names the run and the fix. It does not time out.

## K3. Owner approval does not survive fix pushes that do not touch the risky paths
- Problem: `risk-check` approvals bind to one head SHA. A carry exists only across a clean merge of main. Every review-fix push on a PR that once touched CI (R-ci) or is large (R-oneoff-size) therefore needs a new `/bosun approve <sha>`, even when the new commits touch only `packages/**`.
- Evidence: #359 approvals on ef436622 then 0deb1ba9 (https://github.com/bpmnkit/bpmnkit/pull/359#issuecomment-7361558901, #issuecomment-7374063894). #364 approvals on 9898e32c then 2675de11 within 3 h (https://github.com/bpmnkit/bpmnkit/pull/364#issuecomment-7383342272, #issuecomment-7388012776).
- Proposed change: a path-scoped carry in `core::carry`. An owner approval of head A carries to head B when (a) B's set of escalating rules ⊆ A's, (b) no file in `A..B` (excluding a clean merge of main) matches a path of any escalating rule, and gate/trust files are untouched, (c) for R-oneoff-size the growth from A to B is ≤ N lines (for example 50) and stays under a hard ceiling, (d) no owner withdrawal exists, and (e) a fresh independent verdict approves B. Record `data.approval_carried_from`. Keep it behind an owner-set key (`[approvals] carry = "path-scoped"`, R-weaken to turn on).
- Acceptance: unit tests: a carry to B when B only changes `packages/x.ts`. No carry when B touches `.github/**`, adds a new rule or grows by more than N. No carry when B's verdict is missing or request-changes.

## K4. R-oneoff-size counts generated and lock files
- Problem: a 300-line cap on unplanned PRs fires on lockfile, snapshot and conformance-fixture churn, so ordinary fixes need the owner. On #359 it fired as "R-ci, R-oneoff-size".
- Evidence: https://github.com/bpmnkit/bpmnkit/pull/359#issuecomment-7316638670
- Proposed change: `[risk] size_exclude = [globs]` (base branch, R-weaken to widen). The built-in default excludes `pnpm-lock.yaml`, `Cargo.lock` and `**/*.snap`. R-deps still judges the lockfiles themselves.
- Acceptance: a one-off PR with 280 lines of code and 900 lines of `pnpm-lock.yaml` does not trigger R-oneoff-size. One with 320 lines of code still does.

## K5. Forward mainfix needs a human to apply the label
- Problem: only `bosun:kind/mainfix` (on the PR or a linked issue) passes main-open while main is red. `bosun revert` labels its own PR, but a forward fix needs the label from someone with triage rights. Claude Code's classifier denies the author agent adding it ("undermining oversight"), which is correct for a self-applied exemption. The owner labelled #359 and #364 by hand, and main was frozen 3 times (#350 for 5 days, #361).
- Evidence: https://github.com/bpmnkit/bpmnkit/issues/350 · https://github.com/bpmnkit/bpmnkit/issues/361 · https://github.com/bpmnkit/bpmnkit/pull/359#issuecomment-7316638670
- Proposed change: let the independent reviewer certify it. Add `mainfix: {issue: N, ok: bool}` to the verdict JSON, and have `review-pack` include the main-red run's failing job and step. When an approving, counting verdict on the head has `mainfix.ok = true` for an open main-red issue, `verdict apply` (verdict.yml already has `issues: write`) applies `bosun:kind/mainfix` and re-runs `gate main-open`. Removing the label on a new head without a fresh certifying verdict keeps it honest.
- Acceptance: a forward-fix PR with an approving verdict `mainfix.ok=true` gets the label and a green main-open with no human. A feature PR with `mainfix.ok=false` stays blocked.

## K6. main-red issue triple is generic, and companions are not closed or filled
- Problem: every main-red opens a lesson with the same signature `16f4f10b6ac71c59` and the generic body "A run on the default branch failed". The process-fix issue has an empty checklist and "Commit range: not known". The owner closed #350, #351 and #352 by hand, and #361, #362 and #363 are open with 0 comments.
- Evidence: https://github.com/bpmnkit/bpmnkit/issues/350 · #351 · #352 · https://github.com/bpmnkit/bpmnkit/issues/361 · #362 · #363
- Proposed change: `main-health --result failure` records the failing job, step and gate plus the first error lines (for example the `Failed to resolve entry for package "@bpmnkit/reebe-wasm"` in run 47084447087). It fills the commit range from the last green main SHA and makes the signature from gate plus failing test file. On `success`, it closes the lesson when the same signature is resolved (or hands it to the curator) and comments the fixing PR on process-fix.
- Acceptance: a main-red produces a process-fix with a non-empty range and failing step. Two different failures get two signatures. A green run closes main-red without a human, as it does today.

## K7. PR test gate is narrower than main's, so test-wiring bugs escape to main
- Problem: on PRs the ts test gate runs `{packages}` (affected only), and on push to main it runs `--all`. A change to the build or test wiring passed the PR gates and broke main. In #361, engine tests needed `@bpmnkit/reebe-wasm` built and that only showed in the `--all` run. Main went red 3× in 6 days.
- Evidence: https://github.com/bpmnkit/bpmnkit/actions/runs/47084447087 · https://github.com/bpmnkit/bpmnkit/actions/runs/46117566188
- Proposed change: the profile gets `all_when = [globs]` (for example `turbo.json`, `**/package.json`, `pnpm-workspace.yaml`, `scripts/**`, `.bosun/profiles/**`). When a PR touches any of them, the PR's test gate runs `all` like main.
- Acceptance: a PR that only edits `turbo.json` runs the test gate with `all` in bosun.yml.

## K8. Cloud sessions cannot get bosun when the environment has no setup script
- Problem: the session rule says "No bosun on PATH: run npx -y @keelstackhq/bosun@…". In auto mode the classifier denied installing bosun mid-session and denied posting the verdict, so reviewer sessions stall. An agent also may not add its own allow-rules to `.claude/settings.json` (denied as "undermining oversight", correctly).
- Evidence: reviewer stalls on #364 (head 2675de11 has no verdict). This session's own denial on 2026-12-04 when adding `permissions.allow` for bosun commands.
- Proposed change: (1) the channel renders a recommended `permissions.allow` list for read-only and status-free bosun subcommands (`status`, `review-pack`, `review-loop`, `verdict comment`, `risk-check --local|--dry-run`, `gate`, `pr`, …) into `.claude/settings.json`, so it arrives as reviewed, owner-approved repo config. (2) `bosun setup-snippet` renders a SessionStart step that installs the pinned release when bosun is missing (pinned by `.bosun/version`, npm integrity). (3) `doctor` warns when the cloud environment has no setup script.
- Acceptance: a fresh cloud session in auto mode on an adopted repo can run `bosun review-pack N` and `bosun verdict comment --from f` with no denial and no human.

## K9. Nothing notices a head with no verdict
- Problem: after a fix push, nobody spawns a reviewer unless the author remembers. #364 head 2675de11 has had no verdict since 12-03 18:21. In gatekeeper mode `heal_pr` is off.
- Evidence: https://github.com/bpmnkit/bpmnkit/pull/364
- Proposed change: `bosun heal` (heal_pr = notify|spawn) also covers "open non-draft PR whose head has no counting verdict for more than X min": notify the author session, or spawn a reviewer. `review-loop --report` already finds these; wire it into main-health's schedule or the curator Routine.
- Acceptance: a PR head with no verdict for 30 min gets a reviewer spawned (spawn) or a comment naming the step (notify).

## K10. Release notes for 0.22 to 0.27 are not published
- Problem: CHANGELOG.md on keelstackhq/bosun main stops at 0.21.0 while npm has 0.27.0. Owners cannot judge the pin bump that doctor asks for (`bosun pin --latest --pr`).
- Proposed change: publish CHANGELOG entries or GitHub release notes for every npm release.
- Acceptance: each npm version has a changelog section before `doctor` recommends it.

## K11. `bosun pin` 0.27.0 cannot pin a repo set up with `bosun adopt`
- Problem: `bosun pin --to 0.27.0` (and `--tool bosun`) fails with "docs/setup-script.sh: BOSUN_SHA512= must appear exactly once". Neither the 0.25.0 nor the 0.27.0 adopt template writes a `BOSUN_SHA512` line. `doctor`'s own fix (`bosun pin --latest --pr`) therefore never works on adopt repos. Workaround used on `claude/autonomy-bosun`: delete `docs/setup-script.sh`, rerun `bosun adopt --no-remote --bosun-version 0.27.0`, and set `.bosun/version` by hand. That rerun also left the `.bosun/version` hash in `.bosun/adopt.toml` stale. The 0.27 template of `main-health.yml` also changed (it watches `ci` too); adopt keeps the old one silently and gives no notice of what the upgrade would change.
- Proposed change: either the template carries `BOSUN_SHA512`/`BOSUN_LINUX_*_SHA512` (and setup-script verifies them), or `pin` treats their absence as "add them". `adopt` on an upgrade refreshes the hashes of the files it rewrites and lists template diffs of kept files.
- Acceptance: on a repo adopted with 0.25.0, `bosun pin --to 0.27.0` exits 0 and touches `.bosun/version`, `docs/setup-script.sh` and `.bosun/adopt.toml` consistently. `bosun doctor` then shows no update warning.
