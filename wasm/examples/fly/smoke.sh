#!/usr/bin/env bash
# End-to-end check of the appliance: submit the check-stock worker source to the builder, wait for
# the signed build, deploy smoke.bpmn to reebe, start an instance and assert it completes (which
# only happens once the host has hot-loaded the signed worker and served the job).
#
#   export BPMNKIT_BUILDER_TOKEN (the token deploy.sh printed); ./smoke.sh [app-name]
#
# Env: BPMNKIT_BUILDER_URL  default https://<app>.fly.dev (app = fly.toml's `app`)
#      REEBE_URL            default http://127.0.0.1:8080. Reebe has no auth and is not public on
#                           Fly: `fly proxy 8080 -a <app>` in another shell.
#      SMOKE_TIMEOUT        seconds to wait for the instance, default 120
#      SMOKE_WARM_TIMEOUT   seconds to wait for the builder's first warm-up, default 1800
# Needs curl, jq, python3 >= 3.11.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
APP=${1:-$(sed -n 's/^app *= *"\(.*\)"/\1/p' "$HERE/fly.toml")}
BUILDER=${BPMNKIT_BUILDER_URL:-https://$APP.fly.dev}
REEBE=${REEBE_URL:-http://127.0.0.1:8080}
TIMEOUT=${SMOKE_TIMEOUT:-120}
: "${BPMNKIT_BUILDER_TOKEN:?set BPMNKIT_BUILDER_TOKEN to the token deploy.sh printed}"
export BPMNKIT_BUILDER_URL=$BUILDER

for c in curl jq python3; do command -v "$c" >/dev/null || { echo "smoke: $c is needed" >&2; exit 1; }; done
step() { printf '\n== %s\n' "$*"; }
die() { echo "smoke: FAIL: $*" >&2; exit 1; }

step "1/5 builder is up ($BUILDER/healthz)"
# A cold volume answers `warming <version>` while --warm builds the dependency set (minutes).
warm_deadline=$((SECONDS + ${SMOKE_WARM_TIMEOUT:-1800}))
while :; do
  h=$(curl -fsS --retry 5 --retry-all-errors --retry-delay 3 "$BUILDER/healthz") || die "builder /healthz"
  case "$h" in
    ok\ *) echo "$h"; break ;;
    warming\ *) [ "$SECONDS" -lt "$warm_deadline" ] || die "builder still warming"; echo "$h…"; sleep 15 ;;
    *) die "builder /healthz: $h" ;;
  esac
done

step "2/5 reebe is reachable ($REEBE)"
curl -fsS --retry 3 --retry-all-errors --retry-delay 2 -o /dev/null "$REEBE/v2/topology" \
  || die "reebe not reachable at $REEBE (fly proxy 8080 -a $APP)"
echo ok

step "3/5 build and sign the check-stock worker"
# submit.sh posts source + manifest + samples, polls to a final state, and exits 1 on failure.
bash "$HERE/../order-fulfilment/submit.sh" "$HERE/../order-fulfilment/check-stock" "$BUILDER" \
  || die "worker build"

step "4/5 deploy smoke.bpmn"
curl -fsS -X POST "$REEBE/v2/deployments" -F "resources[]=@$HERE/smoke.bpmn" >/dev/null \
  || die "deployment"
echo deployed wasm-smoke

step "5/5 start an instance and wait for it to complete"
key=$(curl -fsS -X POST "$REEBE/v2/process-instances" -H 'content-type: application/json' \
  -d '{"processDefinitionId":"wasm-smoke","variables":{"sku":"widget","quantity":2}}' \
  | jq -er '.processInstanceKey') || die "start instance"
echo "instance $key"
deadline=$((SECONDS + TIMEOUT))
state=""
while [ "$SECONDS" -lt "$deadline" ]; do
  state=$(curl -fsS "$REEBE/v2/process-instances/$key" | jq -r '.state // empty')
  case "$state" in
    COMPLETED) echo "instance $key COMPLETED"; echo; echo "smoke: OK"; exit 0 ;;
    TERMINATED | CANCELED) die "instance $key ended $state" ;;
  esac
  sleep 2
done
die "instance $key still ${state:-unknown} after ${TIMEOUT}s: the host did not serve its job (is the worker loaded? check the machine logs)"
