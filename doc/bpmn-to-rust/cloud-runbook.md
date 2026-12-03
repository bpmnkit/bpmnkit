# BPMN → Rust cloud: operator runbook (Cloudflare + Fly)

**Status: NOT yet executed.** Nothing here has been run; nothing was created in Cloudflare or Fly.
Design and decisions: `doc/bpmn-to-rust/cloud.md` (§8). Read §0 first.

Where: `[laptop]` your shell at the repo root unless noted; `[CF dash]` Cloudflare dashboard; `[fly]` flyctl; `[curl]` any shell with tokens exported. Never commit secrets or real IDs.

## 0. Known blockers (resolve before §7)

- **B1 Builder auth mismatch (code).** The Worker (`apps/cloud/src/do/build-session.ts`) sends a per-build single-use
  `bkb_` token as Bearer to `POST /build`; the builder (`crates/bpmnkit-build-agent/src/lib.rs`) accepts only its static
  `BPMNKIT_BUILD_TOKEN`, uploads with that value, ignores `upload_token`, and never checks `BUILDER_TOKEN`. Expect
  `builder returned HTTP 401`. Needs a code fix; not in this runbook.
- **B2 Reachability (open, needs your decision).** Flycast addresses (`<app>.flycast`) are private, so the Worker cannot
  reach runners (deploy health, Waker, `url`). The gateway's backend pull must be `http://` (validated in
  `crates/bpmnkit-gateway/src/config.rs`), but the Worker is HTTPS only.
  - **Option 1 (recommended):** one small public Fly app `bk-relay` with a bearer check. Fly's edge gives TLS.
    `https://bk-relay.fly.dev/r/<app>/…` forwards Worker→runner to `http://<app>.flycast:8080`. Over 6PN,
    `http://bk-relay.internal:8080/internal/backends` forwards the gateway pull to the Worker. Runners and the gateway
    stay private. Cost: one more app. Needs: a proxy written (not in repo) and the `deploy/ops.ts` URL mapping changed.
  - **Option 2:** give `bpmnkit-gateway` a TLS client so it pulls `https://<worker>/internal/backends` directly, and route
    runner calls through the gateway (new admin route). No extra app, but two Rust changes and a new contract.
  - Status: **UNRESOLVED. Needs your choice.** Option 1 is recommended. Until chosen, deploys will fail at health.
- **B3 Gateway image.** `tools/cloud/fly.gateway.toml` names `registry.fly.io/bk-gateway:latest`, but nothing in
  `tools/cloud` builds it. Use the `gateway` target of `tools/compiled-showcase/Dockerfile` (§4.5).
- **B4 Access vs. machine callers.** If Access covers the whole host, builder, runner and gateway callers of
  `/internal/*` and job workers on `/c8/*` are blocked. §3 adds bypass apps for those paths. The Worker still checks tokens.

## 1. Prerequisites

1. `[laptop]` Node 20+, pnpm, Docker with buildx. `cd /home/user/bpmnkit && pnpm install` (wrangler is a root devDependency).
2. `[laptop]` flyctl: `curl -L https://fly.io/install.sh | sh`, then `fly auth login`.
3. `[CF dash]` Workers Paid ($5/month, cloud.md §8.1); enable R2, D1 and Zero Trust (free tier, ≤ 50 users).
4. `[laptop]` Cloudflare auth: `cd apps/cloud && pnpm exec wrangler login`, or `CLOUDFLARE_API_TOKEN` with Workers
   Scripts, D1, R2 and Access Apps and Policies Edit.
5. `[laptop]` Choose the Fly org (cloud.md §8.3): `fly orgs list`. A new org is recommended.
6. `[laptop]` Generate secrets, keep them in a password manager, and never in the repo:
   `export BOOTSTRAP_TOKEN=$(openssl rand -hex 32) GATEWAY_TOKEN=$(openssl rand -hex 32) BUILD_TOKEN=$(openssl rand -hex 32)`

## 2. Cloudflare

Run from `apps/cloud` unless noted.

1. `[laptop]` `pnpm exec wrangler d1 create bpmnkit-cloud`. Paste the printed `database_id` into `wrangler.jsonc`
   (replaces the zero placeholder); keep that edit uncommitted.
2. `[laptop]` `pnpm exec wrangler r2 bucket create bpmnkit-cloud`
3. `[laptop]` `pnpm exec wrangler d1 migrations apply bpmnkit-cloud --remote` (applies `migrations/0001_init.sql`, seeds env `default`).
4. `[laptop]` Worker secrets (`wrangler secret put` prompts; the value is not echoed):
   ```
   pnpm exec wrangler secret put BOOTSTRAP_TOKEN   # $BOOTSTRAP_TOKEN
   pnpm exec wrangler secret put GATEWAY_TOKEN     # $GATEWAY_TOKEN (same value as the gateway, §4.6)
   pnpm exec wrangler secret put FLY_API_TOKEN     # org token from §4.1
   pnpm exec wrangler secret put FLY_ORG           # org slug (env.ts reads it as a secret or var)
   pnpm exec wrangler secret put BUILDER_TOKEN     # optional; inert until B1 is fixed
   ```
5. `[laptop]` Vars, edited in `apps/cloud/wrangler.jsonc` `vars` (wrangler overwrites dashboard values that the config lists):
   - `PUBLIC_URL` = `$WORKER` (the Worker's public origin; upload URLs use it)
   - `CORS_ORIGIN` = studio origin, e.g. `https://studio.example.com` or `http://localhost:5173`
   - `BUILDER_URL` = `https://bk-builder.fly.dev`
   - `TOOLCHAIN` = lock hash from §4.3 (leave `dev` until then)
   - `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD` = leave empty until §3
   - `RUNNER_IMAGE` = `registry.fly.io/bk-runner:v1` (set to the tag you push in §4.4)
6. `[laptop]` `pnpm exec wrangler deploy` (custom domain optional: `[CF dash]` Domains & Routes). `[curl]` `curl -s $WORKER/health` → `{"ok":true}`.

## 3. Access (Cloudflare Zero Trust)

1. `[CF dash]` Zero Trust → Access → Applications → Add → Self-hosted. Name `bpmnkit-cloud`, destination = Worker host.
2. `[CF dash]` Policy "operators": **Allow**, include the emails you choose (cloud.md §8.2 decision).
3. `[CF dash]` Two more self-hosted apps with **Bypass / Everyone** for path prefixes `<host>/internal/*` and
   `<host>/c8/*`. Reason: builder, runner and gateway call `/internal/*` with tokens; job workers call `/c8/*` with `bk_`
   tokens. The Worker enforces auth on those routes (B4).
4. `[CF dash]` Record the **team domain** (Zero Trust → Settings → Custom pages / team domain) and the **AUD tag**
   (main app → Overview → Application Audience (AUD) Tag).
5. `[laptop]` Set `ACCESS_TEAM_DOMAIN` and `ACCESS_AUD` in `wrangler.jsonc`, then `pnpm exec wrangler deploy`.
6. `[curl]` Without a token, `curl -s -o /dev/null -w '%{http_code}\n' $WORKER/whoami` → `401`.

## 4. Fly

Run the `docker` steps from the repo root.

1. `[fly]` Control-plane org token (creates apps, IPs, volumes, machines in the org; expiry 30 days):
   `fly tokens create org $FLY_ORG -x 720h`. Check flags with `fly tokens create org --help`. Store as `FLY_API_TOKEN` (§2.4).
2. `[fly]` Builder app and deploy token:
   ```
   fly apps create bk-builder --org $FLY_ORG
   fly secrets set BPMNKIT_BUILD_TOKEN=$BUILD_TOKEN --app bk-builder
   fly tokens create deploy -a bk-builder -x 720h
   ```
   `BPMNKIT_BUILD_TOKEN` must match what the Worker sends. That is B1, so this value is provisional.
3. `[laptop]` Builder image. The first build creates the lock hash, the second labels it:
   ```
   docker build -f tools/cloud/builder.Dockerfile -t bk-builder:tmp .
   export LOCK_HASH=$(docker run --rm --entrypoint cat bk-builder:tmp /cache/lock-hash)
   docker build -f tools/cloud/builder.Dockerfile --build-arg LOCK_HASH=$LOCK_HASH -t registry.fly.io/bk-builder:$LOCK_HASH .
   ```
   The cold `cargo build` takes a long time. Set `TOOLCHAIN=$LOCK_HASH` in `wrangler.jsonc` (§2.5).
4. `[laptop]` Push and deploy the builder and runner images (runner app first, as a registry namespace):
   ```
   fly auth docker
   docker push registry.fly.io/bk-builder:$LOCK_HASH
   fly deploy --app bk-builder --config tools/cloud/fly.builder.toml --image registry.fly.io/bk-builder:$LOCK_HASH
   fly apps create bk-runner --org $FLY_ORG
   docker build -f tools/cloud/runner.Dockerfile -t registry.fly.io/bk-runner:v1 .
   docker push registry.fly.io/bk-runner:v1
   ```
5. `[laptop]` Gateway for env `default` (B3). Build the image from the showcase Dockerfile's `gateway` target:
   ```
   docker build -f tools/compiled-showcase/Dockerfile --target gateway -t registry.fly.io/bk-gateway:v1 .
   docker push registry.fly.io/bk-gateway:v1
   fly apps create bk-default-gateway --org $FLY_ORG
   ```
   Copy `tools/cloud/fly.gateway.toml` to a scratch dir outside the repo (e.g. `~/bk-cloud/fly.gateway.toml`). Set `app` to
   `bk-default-gateway`, the image to `registry.fly.io/bk-gateway:v1`, add `BPMNKIT_REFRESH_SECS = "2"`, and remove the
   `BPMNKIT_BACKENDS_URL` line (it moves to a secret).
6. `[fly]` Gateway secrets. `GATEWAY_TOKEN` is the value from §1.6:
   ```
   fly secrets set --app bk-default-gateway BPMNKIT_GATEWAY_TOKEN=$GATEWAY_TOKEN BPMNKIT_BACKENDS_TOKEN=$GATEWAY_TOKEN
   fly secrets set --app bk-default-gateway BPMNKIT_BACKENDS_URL='http://bk-relay.internal:8080/internal/backends?env=default'
   ```
   The `BPMNKIT_BACKENDS_URL` value is the Option 1 placeholder from B2. Change it after the decision.
7. `[fly]` `fly deploy --app bk-default-gateway --config ~/bk-cloud/fly.gateway.toml --image registry.fly.io/bk-gateway:v1`
8. `[curl]` `curl -s https://bk-default-gateway.fly.dev/actuator/health` (open route, no token).

## 5. First token bootstrap

`[curl]` Export `WORKER` and `BOOTSTRAP_TOKEN` from §1. Mint tokens; each `secret` is returned once, so store it at once:

```
for spec in 'ops admin' 'laptop-build build' 'laptop-deploy deploy' 'job-worker c8:default'; do
  set -- $spec
  curl -s -X POST $WORKER/tokens -H "authorization: Bearer $BOOTSTRAP_TOKEN" -H 'content-type: application/json' \
    -d "{\"name\":\"$1\",\"scopes\":[\"$2\"]}"
done
```

Store the returned secrets as `BK_ADMIN`, `BK_BUILD`, `BK_DEPLOY`, `BK_C8`. Then `[laptop]` `pnpm exec wrangler secret delete BOOTSTRAP_TOKEN`.

## 6. Environment

`[curl]` Set the gateway for env `default`:

```
curl -s -X PUT $WORKER/envs/default -H "authorization: Bearer $BK_ADMIN" -H 'content-type: application/json' \
  -d '{"region":"fra","vmSize":"shared-cpu-1x","gatewayApp":"bk-default-gateway","gatewayUrl":"https://bk-default-gateway.fly.dev"}'
```

## 7. Smoke test

1. `[curl]` Build the showcase process (expected to fail at the builder until B1 is fixed):
   `curl -s -X POST $WORKER/builds -H "authorization: Bearer $BK_BUILD" -F bpmn=@tools/compiled-showcase/order.bpmn -F profile=cloud`
   Poll `[curl]` `curl -s -H "authorization: Bearer $BK_BUILD" $WORKER/builds/<id>` until `succeeded` or `failed`. Logs:
   `curl -N -H "authorization: Bearer $BK_BUILD" "$WORKER/builds/<id>/logs"`.
2. `[curl]` Deploy (expected to fail at the health check until B2 is fixed):
   `curl -s -X POST $WORKER/deployments -H "authorization: Bearer $BK_DEPLOY" -H 'content-type: application/json' -d '{"buildId":"<id>","env":"default"}'`
   Poll `GET /deployments/<did>` until `active`.
3. `[curl]` Gateway through the Worker: `curl -s -H "authorization: Bearer $BK_C8" -H "x-profile: cloud:default" $WORKER/api/topology`.
4. `[curl]` Start an instance with the `processIds` value from step 1 (`<bpmnProcessId>`):
   `curl -s -X POST $WORKER/api/process-instances -H "authorization: Bearer $BK_C8" -H "x-profile: cloud:default" -H 'content-type: application/json' -d '{"bpmnProcessId":"<bpmnProcessId>","variables":{}}'`
5. Pass: build `succeeded`, deployment `active`, step 3 returns JSON, step 4 returns a key.

## 8. Teardown (reverse order)

1. `[curl]` Delete each deployment: `curl -s -X DELETE "$WORKER/deployments/<id>?force=true" -H "authorization: Bearer $BK_DEPLOY"`.
2. `[fly]` `fly apps list`, then `fly apps destroy bk-default-gateway -y`, and the same for `bk-builder`, `bk-runner` and any left `bk-default-*` apps.
3. `[fly]` Revoke tokens: `fly tokens list`, then `fly tokens revoke <token>`. Also revoke the Worker's `bk_` tokens with `DELETE /tokens/<id>`.
4. `[CF dash]` Delete the Access apps (§3).
5. `[laptop]` Empty the R2 bucket (`wrangler r2 object delete` per key, or dashboard), then `wrangler r2 bucket delete bpmnkit-cloud`.
6. `[laptop]` `pnpm exec wrangler delete`, then `pnpm exec wrangler d1 delete bpmnkit-cloud`.

## 9. Cost notes (estimates from cloud.md §6, not checked against your accounts)

- Cloudflare: Workers Paid about $5/month; Access free up to 50 users. Fly: builder stopped about $0.30/month
  (under $0.01 per build); gateway about $2/month if always on; each process app about $2/month always on
  (or $0.20–0.50 when mostly stopped); relay (B2 Option 1) about $2/month. Set spend alerts on both accounts.

## 10. Decisions needed from you

- B2 relay option (1 or 2). Blocks deploys.
- Domain, Access emails, Fly org and region, spend approval (cloud.md §8.1–8.3). Phase 17 spike: run or drop (§8.6).
- B1 code fix landed before §7.
