#!/usr/bin/env bash
# Showcase, plain processes: BPMN -> Rust app -> deploy -> C8 clients/workers -> COMPLETED.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
WORK="$(mktemp -d)"
# One target dir for the CLI and the generated app: shared deps compile once.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
# The native CLI delegates bpmn/deploy/process-instance to the Node CLI; point it at the repo build.
export BPMNKIT_LEGACY_CLI="$ROOT/apps/cli/dist/index.js"
export BPMNKIT_NO_UPDATE_CHECK=1
PIDS=()

cleanup() {
  local rc=$?
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  if [ "$rc" -ne 0 ]; then
    echo "--- app log ---"; cat "$WORK/app.log" 2>/dev/null || true
    echo "--- worker log ---"; cat "$WORK/worker.log" 2>/dev/null || true
  fi
  rm -rf "$WORK"
  exit "$rc"
}
trap cleanup EXIT INT TERM

step() { printf '\n== %s\n' "$*"; }
die() { echo "FAIL: $*" >&2; exit 1; }
# GET/POST helper that fails on non-2xx and prints the body.
api() { curl -fsS -H 'content-type: application/json' "$@"; }

step "0. prerequisites"
[ -f "$BPMNKIT_LEGACY_CLI" ] || (cd "$ROOT" && pnpm turbo build --filter=@bpmnkit/cli-legacy --concurrency=1)
[ -f "$ROOT/packages/worker-client/dist/index.js" ] || (cd "$ROOT/packages/worker-client" && pnpm run build)
(cd "$ROOT" && cargo build -q -p bpmnkit-cli)
BK="$CARGO_TARGET_DIR/debug/bpmnkit"

# A free port, picked by the OS; the tiny race before the app binds is acceptable here.
PORT="$(node -e 'const s=require("node:net").createServer().listen(0,()=>{console.log(s.address().port);s.close()})')"
export PORT BPMNKIT_STATE_DIR="$WORK/state" BPMNKIT_PARTITION_ID=1
export ZEEBE_ADDRESS="http://127.0.0.1:$PORT" ZEEBE_REST_ADDRESS="http://127.0.0.1:$PORT" CAMUNDA_REST_ADDRESS="http://127.0.0.1:$PORT"
BASE="http://127.0.0.1:$PORT"

step "1. create the BPMN (bpmnkit build: text spec -> lint -> order.bpmn)"
cp "$HERE/order.txt" "$WORK/"
"$BK" build "$WORK/order.txt" -o "$WORK/order.bpmn"
diff -q "$WORK/order.bpmn" "$HERE/order.bpmn" >/dev/null || echo "note: generated order.bpmn differs from the committed one"

step "2. generate + build the Rust app (bpmnkit compile --http --build)"
"$BK" compile "$WORK/order.bpmn" --http --build --out "$WORK/order-app" --rt-path "$ROOT/crates"
APP="$CARGO_TARGET_DIR/debug/order"
[ -x "$APP" ] || die "expected binary $APP"

step "3. start the app on :$PORT"
"$APP" serve >"$WORK/app.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 100); do curl -fs "$BASE/actuator/health" >/dev/null 2>&1 && break; sleep 0.1; done
curl -fs "$BASE/actuator/health" >/dev/null || die "app did not become healthy"

step "4. deploy (bpmnkit deploy verifies the compiled definition)"
"$BK" deploy deploy "$WORK/order.bpmn" --no-color

# Isolated config dir so the run never touches the user's real profiles.
export XDG_CONFIG_HOME="$WORK/cfg"
"$BK" profile create showcase --base-url "$BASE/v2" --auth-type none >/dev/null 2>&1

step "5. worker (@bpmnkit/worker-client) + create an instance"
WORKER_CLIENT="file://$ROOT/packages/worker-client/dist/index.js" node "$HERE/worker.mjs" >"$WORK/worker.log" 2>&1 &
PIDS+=($!)
CREATED="$("$BK" process-instance create -p showcase --data '{"processDefinitionId":"order","variables":{"orderId":"o-1"}}')"
# The CLI prints a table plus HTTP traces, not bare JSON, so pick the key out by name.
KEY="$(printf '%s' "$CREATED" | grep -E 'processInstanceKey' | grep -oE '[0-9]{6,}' | head -1 || true)"
[ -n "$KEY" ] && [ "$KEY" != undefined ] || die "no processInstanceKey in: $CREATED"
echo "instance $KEY"

step "6. worker completes charge-payment"
for _ in $(seq 100); do grep -q 'charge-payment job' "$WORK/worker.log" && break; sleep 0.2; done
grep -q 'charge-payment job' "$WORK/worker.log" || die "worker never got the job"

step "7. publish the message (REST)"
# The message may beat the catch event's subscription; ttl buffers it.
api -X POST "$BASE/v2/messages/publication" \
  -d '{"name":"payment-confirmed","correlationKey":"o-1","timeToLive":60000}' >/dev/null

step "8. complete the user task (REST)"
TASK=""
for _ in $(seq 100); do
  TASK="$(api -X POST "$BASE/v2/user-tasks/search" -d '{}' | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{const i=JSON.parse(s).items??[];console.log(i[0]?.userTaskKey??"")})')"
  [ -n "$TASK" ] && break; sleep 0.2
done
[ -n "$TASK" ] || die "no user task appeared"
api -X POST "$BASE/v2/user-tasks/$TASK/completion" -d '{"variables":{"approved":true}}' >/dev/null

step "9. assert COMPLETED"
STATE=""
for _ in $(seq 100); do
  STATE="$(api "$BASE/v2/process-instances/$KEY" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).state))')"
  [ "$STATE" = COMPLETED ] && break; sleep 0.2
done
[ "$STATE" = COMPLETED ] || die "instance $KEY is $STATE, expected COMPLETED"
echo "OK: instance $KEY COMPLETED"
