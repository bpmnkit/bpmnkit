#!/usr/bin/env bash
# Phase 16: the whole cloud flow on one machine, nothing remote. Real Worker (wrangler dev --local:
# miniflare D1/R2/DOs), real bpmnkit-build-agent + bpmnkit CLI, real bpmnkit-runner and bpmnkit-gateway;
# only Fly is faked (tools/cloud/fake-fly.mjs). No Cloudflare or Fly API is ever called.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
WORK="$(mktemp -d)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
export npm_config_verify_deps_before_run=false BPMNKIT_NO_UPDATE_CHECK=1
# Loopback must never go through a corporate/agent proxy.
export NO_PROXY="127.0.0.1,localhost${NO_PROXY:+,$NO_PROXY}" no_proxy="127.0.0.1,localhost${no_proxy:+,$no_proxy}"
PIDS=()

# wrangler leaves workerd and esbuild children behind when only its own pid is signalled.
killtree() { local c; for c in $(pgrep -P "$2" 2>/dev/null || true); do killtree "$1" "$c"; done; kill "-$1" "$2" 2>/dev/null || true; }

cleanup() {
  local rc=$?
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && killtree TERM "$p"; done
  sleep 0.5
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && killtree KILL "$p"; done
  if [ "$rc" -ne 0 ]; then
    for f in worker builder fly gateway; do echo "--- $f log (tail) ---"; tail -40 "$WORK/$f.log" 2>/dev/null || true; done
    for f in "$WORK"/fly/*.log; do [ -f "$f" ] && { echo "--- machine $(basename "$f") ---"; tail -20 "$f"; }; done
  fi
  rm -rf "$WORK"
  exit "$rc"
}
trap cleanup EXIT INT TERM

step() { printf '\n== %s\n' "$*"; }
free_port() { node -e 'const s=require("node:net").createServer().listen(0,"127.0.0.1",()=>{console.log(s.address().port);s.close()})'; }
wait_up() { for _ in $(seq 150); do curl -s -o /dev/null "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never answered" >&2; return 1; }
wait_http() { for _ in $(seq 150); do curl -fs -o /dev/null "$1" 2>/dev/null && return 0; sleep 0.2; done; echo "FAIL: $1 never came up" >&2; return 1; }

step "0. prerequisites (cargo build of CLI, build agent, runner, gateway)"
(cd "$ROOT" && cargo build -q --locked -p bpmnkit-cli -p bpmnkit-build-agent -p bpmnkit-runner -p bpmnkit-gateway)
BIN="$CARGO_TARGET_DIR/debug"
WRANGLER="$ROOT/node_modules/.bin/wrangler"
[ -x "$WRANGLER" ] || (cd "$ROOT" && pnpm install --frozen-lockfile)

WP="$(free_port)"; BP="$(free_port)"; FP="$(free_port)"; GP="$(free_port)"
BOOT=boot-$RANDOM$RANDOM; GWTOK=gw-$RANDOM$RANDOM; BUILDTOK=bt-$RANDOM$RANDOM
WORKER="http://127.0.0.1:$WP"; GATEWAY="http://127.0.0.1:$GP"; FLY="http://127.0.0.1:$FP"

step "1. fake Fly on :$FP (Machines REST + GraphQL + Flycast relay; machines are bpmnkit-runner processes)"
mkdir -p "$WORK/fly"
FAKE_FLY_PORT=$FP FAKE_FLY_DIR="$WORK/fly" RUNNER_BIN="$BIN/bpmnkit-runner" node "$HERE/fake-fly.mjs" >"$WORK/fly.log" 2>&1 &
PIDS+=($!)

step "2. Worker (wrangler dev --local) on :$WP, local D1 migrated"
(cd "$ROOT/apps/cloud" && "$WRANGLER" d1 migrations apply bpmnkit-cloud --local --persist-to "$WORK/wr" >"$WORK/migrate.log" 2>&1) || { cat "$WORK/migrate.log"; exit 1; }
(cd "$ROOT/apps/cloud" && exec "$WRANGLER" dev --local --ip 127.0.0.1 --port "$WP" --persist-to "$WORK/wr" \
  --var "PUBLIC_URL:$WORKER" --var "BUILDER_URL:http://127.0.0.1:$BP" --var "BUILDER_TOKEN:$BUILDTOK" \
  --var "BOOTSTRAP_TOKEN:$BOOT" --var "GATEWAY_TOKEN:$GWTOK" \
  --var "FLY_API_TOKEN:fake" --var "FLY_ORG:local" --var "FLY_API_URL:$FLY/v1" --var "FLY_GRAPHQL_URL:$FLY/graphql" \
  --var "FLYCAST_URL_TEMPLATE:$FLY/_flycast/{app}" --var "RUNNER_IMAGE:local/bpmnkit-runner" \
  >"$WORK/worker.log" 2>&1) &
PIDS+=($!)
wait_http "$WORKER/health"

step "3. builder: bpmnkit-build-agent -> bpmnkit compile (profile cloud, host target)"
mkdir -p "$WORK/builder-cwd"
(cd "$WORK/builder-cwd" && PORT=$BP BPMNKIT_BUILD_TOKEN=$BUILDTOK BPMNKIT_BUILDER_CMD="$BIN/bpmnkit" \
  BPMNKIT_BUILD_TARGET=host BPMNKIT_RT_PATH="$ROOT/crates" BPMNKIT_NO_LEGACY=1 BPMNKIT_IDLE_SECS=3600 \
  exec "$BIN/bpmnkit-build-agent" >"$WORK/builder.log" 2>&1) &
PIDS+=($!)
for _ in $(seq 100); do curl -s -o /dev/null "http://127.0.0.1:$BP/build" 2>/dev/null && break; sleep 0.1; done

step "4. gateway on :$GP, pulling backends from the Worker every second"
# The Worker never dials the relay itself: health checks and meta polls go through the gateway's
# /_bpmnkit/backends/<app>/ pass-through, which reaches the fake Flycast relay like it would real Flycast.
PORT=$GP BPMNKIT_BACKENDS_URL="$WORKER/internal/backends" BPMNKIT_BACKENDS_TOKEN=$GWTOK \
  BPMNKIT_FLYCAST_TEMPLATE="$FLY/_flycast/{app}" BPMNKIT_GATEWAY_TOKEN=$GWTOK BPMNKIT_REFRESH_SECS=1 "$BIN/bpmnkit-gateway" >"$WORK/gateway.log" 2>&1 &
PIDS+=($!)
# The gateway answers health 503 until a backend exists, so "listening" is what matters here.
wait_up "$GATEWAY/actuator/health"

# A second definition under the same process id, different structure: a new partition on deploy.
sed 's/\bdone\b/done2/g' "$ROOT/tools/compiled-showcase/order.bpmn" >"$WORK/order-v2.bpmn"

step "5. browser-equivalent flow (tools/cloud/e2e-steps.mjs)"
WORKER="$WORKER" GATEWAY="$GATEWAY" FLY="$FLY" CP_TOKEN="$BOOT" GATEWAY_URL="$GATEWAY" GATEWAY_TOKEN="$GWTOK" \
  BPMN="$ROOT/tools/compiled-showcase/order.bpmn" BPMN_V2="$WORK/order-v2.bpmn" ROOT="$ROOT" \
  node "$HERE/e2e-steps.mjs"
echo "OK: cloud e2e passed"
