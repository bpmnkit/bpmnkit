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
- claude.ai/code → environment menu → new environment `bpmnkit` (keep Default for other repos), with the network and secrets you need (Fly, Cloudflare). Owner decision Q4: reviewer sessions + this setup script. Start bpmnkit sessions (and child sessions) in it.
- Setup script: exactly the output of `bosun setup-snippet` (0.27.0). It runs the repo's pinned `docs/setup-script.sh`, which installs bosun 0.27.0 and the superpowers/caveman plugins:
```bash
#!/usr/bin/env bash
# bosun bootstrap: paste it once as a Claude Code cloud environment's setup script; it never
# needs a change. It runs as root before each session, in the directory that holds the checkouts.
# Each bosun checkout (or this directory) runs its own committed docs/setup-script.sh, which pins
# the tool versions and checksums and moves them only by reviewed PRs. It never fails the session.
w() { echo "bosun-bootstrap: $*" >&2; }
case "$(uname -m)" in x86_64 | amd64 | aarch64 | arm64) ;; *) w "untested arch $(uname -m); continuing" ;; esac
found=0
for d in . ./*/; do
  d="${d%/}"
  [ -e "$d/.git" ] && [ -f "$d/.bosun/version" ] && [ -f "$d/docs/setup-script.sh" ] || continue
  found=1
  w "running $d/docs/setup-script.sh"
  (cd "$d" && timeout -k 10 1800 bash docs/setup-script.sh </dev/null) ||
    w "$d/docs/setup-script.sh failed (exit $?); continuing"
done
# No repo script and no bosun: the latest bosun, kept only when npm verifies its registry
# signatures and attestations (that needs the host tuf-repo-cdn.sigstore.dev) and each installed
# package has a provenance statement for its digest, signed by a certificate whose identity is
# keelstackhq/keelstack's release workflow on main (keelstackhq/bosun's for npm bosun <= 0.21.0).
prov='const c=require("crypto"),x=require("child_process").execFileSync,d=process.argv[1],l=require(d+"/package-lock.json").packages,
i=r=>"URI:https://github.com/keelstackhq/"+r+"/.github/workflows/release.yml@refs/heads/main",o=s=>{const[a,b,c]=s.split("-")[0].split(".").map(Number);return a*1e12+b*1e6+c<=21e6};let n=0
for(const[k,v]of Object.entries(l)){if(!k.includes("@keelstackhq/")||!require("fs").existsSync(d+"/"+k))continue;n++;const h=Buffer.from(v.integrity.slice(7),"base64").toString("hex")
const a=JSON.parse(x("curl",["-fsS","-m","30","https://registry.npmjs.org/-/npm/v1/attestations/"+encodeURIComponent(k.split("node_modules/").pop())+"@"+v.version])).attestations
if(!a.some(t=>{const m=t.bundle.verificationMaterial,r=(m.certificate||(m.x509CertificateChain||{certificates:[]}).certificates[0]||{}).rawBytes
if(t.predicateType!=="https://slsa.dev/provenance/v1"||!r)return false;const z=new c.X509Certificate(Buffer.from(r,"base64")),e=t.bundle.dsseEnvelope,p=Buffer.from(e.payload,"base64"),y=e.payloadType
return(z.subjectAltName===i("keelstack")||o(v.version)&&z.subjectAltName===i("bosun"))&&c.verify("sha256",Buffer.concat([Buffer.from(`DSSEv1 ${Buffer.byteLength(y)} ${y} ${p.length} `),p]),z.publicKey,Buffer.from(e.signatures[0].sig,"base64"))&&JSON.parse(p).subject.some(u=>u.digest.sha512===h)}))process.exit(1)}process.exit(n?0:1)'
p="${BOSUN_BOOTSTRAP_PREFIX:-/usr/local/lib/bosun-latest}"
if [ "$found" = 0 ] && ! command -v bosun >/dev/null 2>&1; then
  if command -v npm >/dev/null 2>&1 && rm -rf "$p" &&
    npm install --prefix "$p" --ignore-scripts --no-audit --no-fund @keelstackhq/bosun@latest >/dev/null 2>&1 &&
    (cd "$p" && npm audit signatures >/dev/null 2>&1) && node -e "$prov" "$p" >/dev/null 2>&1 &&
    ln -sf "$p/node_modules/.bin/bosun" "${BOSUN_BOOTSTRAP_BIN:-/usr/local/bin}/bosun"; then
    w "no repo setup script; installed the latest bosun (npm signatures and keelstackhq provenance verified)"
  else
    rm -rf "$p"
    w "no repo setup script and no verified bosun (npm, its signature check or the provenance check failed; allow tuf-repo-cdn.sigstore.dev or run npm i -g @keelstackhq/bosun); continuing"
  fi
fi
command -v bosun >/dev/null 2>&1 && { bosun setup-snippet --install-hooks >/dev/null || w "could not install the user-scope hooks (bosun setup-snippet --install-hooks failed); continuing"; }; exit 0
```
- Limited network needs `github.com`, `release-assets.githubusercontent.com` and `deb.nodesource.com`, plus package managers.
- Verify: a new session runs `bosun --version` → `bosun 0.27.0`, and `bosun doctor` has no step 13 "missing".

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
    "Bash(bosun revert:*)", "Bash(bosun gate-missed:*)", "Bash(bosun progress:*)", "Bash(bosun metrics:*)",
    "Bash(gh api -X POST repos/bpmnkit/bpmnkit/issues/*/labels -f 'labels[]=bosun:kind/mainfix')"
  ],
  "deny": [ ...keep the existing entries... ]
}
```
The last rule is Q3 (an author labels a pure forward fix; REVIEW.md makes the reviewer check the claim). None of the bosun rules sign approvals (`bosun approve`), merge (`bosun merge`) or write statuses. Workflows still judge everything. Optional fallback for item 2: in `hooks.SessionStart`, replace the command `bosun hook session-start` with
`command -v bosun >/dev/null 2>&1 || npm install -g --ignore-scripts "@keelstackhq/bosun@$(tr -d '[:space:]' < "$CLAUDE_PROJECT_DIR/.bosun/version")" >/dev/null 2>&1; bosun hook session-start` (with `"timeout": 120`).

## 4. `.bosun/bosun.toml`: booster mode and autonomous allowlist (Q1 and Q2 answered yes; the classifier denied the agent editing approval policy)
The branch already moves the pins to 0.27.0 (`.bosun/version`, `docs/setup-script.sh` from bosun 0.27's own adopt template, `.bosun/adopt.toml`). Commit this exact `.bosun/bosun.toml` on `claude/autonomy-bosun`, or approve an agent commit of it. It is checked with bosun 0.27.0: `bosun mode` gives booster with approvals_batch daily, brake on, budget_feature ask, curator_loosen propose, heal_main revert-pr, heal_pr spawn, push_gates push, spawn_auto on, review_rounds 5.
```toml
# bosun's project config (spec §3). Unknown keys are an error. The bosun channel merges its
# changes to this file key by key; your own values stay.
project = "bpmnkit"

[[stack]]
path = "."
profile = "rust"

[[stack]]
path = "."
profile = "ts-pnpm"

[ci]
# Which CI the repo runs (spec §9): github, circleci or none (bosun then checks locally).
provider = "github"

[review]
# "subagent" (mode a): a fresh subagent reviews each PR (spec §7).
mode = "subagent"

[approvals]
# Who may approve (spec §8); the pinned release must know this value.
policy = "autonomous"

# Owner decision 2026-12-04: this repo's code lives outside bosun's default allowlist (src/, tests/);
# bosun's hard deny set (package.json, *.yaml, Cargo.toml, scripts/, workflows, .bosun/, .claude/, ...) still wins.
autonomous_allow = ["packages/**", "apps/**", "crates/**", "wasm/**", "conformance/**", "fixtures/**", "bpmn-samples/**", "doc/**", "docs/**", "changelog.d/**"]

[mode]
# Owner decision 2026-12-04: booster (push gates, heal_pr spawn, heal_main revert-pr, auto spawn, daily approval batch).
name = "booster"
```
The PR is R-gov plus R-weaken, so it needs `/bosun approve <head sha>` once. After the merge, run `bosun migrate --to booster --finish` (join + plan amend).
Keyless approvals under the autonomous policy: a cloud orchestrator holds no owner key. Set up the CI signer (keelstackhq/bosun docs/migrate-booster.md, "Optional: the CI signer"): gate App + `[checks] mode = "checks"`, `[approvals] signer = true`, `bosun keygen --role signer --enroll`, environment `bosun-signer` with secret `BOSUN_SIGNER_KEY`, then **Settings → Environments → bosun-signer → Deployment branches → Selected branches: main only**. Until then, autonomous approvals need the owner key, and inside the allowlist that is the only owner touch left.

## 5. Curator Routine (doctor step 11): closes and triages lesson issues
claude.ai/code → Routines → new, daily, model sonnet, prompt from `bosun doctor --full` → `data.routines[curator]`. Today the lesson and process-fix issues (#351, #352, #362, #363) sit untouched until you close them by hand.

## 6. Merge identity (doctor step 18)
Auto-merge must be done by an identity whose merges start workflows (not `GITHUB_TOKEN`), and that identity must not be a ruleset bypass actor. The Claude GitHub App enabling auto-merge qualifies. After you verify that workflows run on main after an agent-enabled auto-merge, set the repo variable `BOSUN_MERGE_IDENTITY_OK=1`.
