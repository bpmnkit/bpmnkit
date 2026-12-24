#!/usr/bin/env bash
# Entry point: reebe-server, bpmnkit-wasm-builder and bpmnkit-wasm-host in one container.
# Exits (so Fly restarts the machine) as soon as any of the three dies.
# Secrets (fly secrets set): BPMNKIT_BUILDER_TOKEN, BPMNKIT_SIGNING_KEY (ed25519 seed, hex),
# BPMNKIT_TRUSTED_KEY (matching public key, hex).
set -euo pipefail

: "${BPMNKIT_BUILDER_TOKEN:?set the BPMNKIT_BUILDER_TOKEN secret (>= 16 chars)}"
: "${BPMNKIT_SIGNING_KEY:?set the BPMNKIT_SIGNING_KEY secret (64 hex chars)}"
: "${BPMNKIT_TRUSTED_KEY:?set the BPMNKIT_TRUSTED_KEY secret (64 hex chars)}"

DATA=${DATA_DIR:-/data}
mkdir -p "$DATA/registry" "$DATA/target" "$DATA/work"

# Key files live on tmpfs-ish /run so the secrets never touch the volume.
KEYS=$(mktemp -d /run/keys.XXXXXX)
umask 077
printf '%s\n' "$BPMNKIT_SIGNING_KEY" >"$KEYS/signing.hex"
printf '%s\n' "$BPMNKIT_TRUSTED_KEY" >"$KEYS/trusted.hex"
unset BPMNKIT_SIGNING_KEY BPMNKIT_TRUSTED_KEY

# reebe: REST on 8080, gRPC on 26500; embedded SQLite under $XDG_DATA_HOME/reebe.
export XDG_DATA_HOME="$DATA/reebe-data"
mkdir -p "$XDG_DATA_HOME"
# Open to the private network for `fly proxy`; fly.toml publishes only the builder.
REEBE_HOST=0.0.0.0 REEBE_PORT=8080 REEBE_GRPC_PORT=26500 reebe-server &
pids=($!)

# builder: bearer-token API on 8787; --warm pre-builds dependencies into the shared target dir.
bpmnkit-wasm-builder serve \
  --listen 0.0.0.0:8787 \
  --registry "$DATA/registry" \
  --signing-key "$KEYS/signing.hex" \
  --target-dir "$DATA/target" \
  --work-dir "$DATA/work" \
  --sdk "$BPMNKIT_WASM_SDK" \
  --warm &
pids+=($!)

# host: hot-loads signed workers from the registry; talks to the local reebe over REST.
# The host serves the workers present at start and exits when there are none, so a supervisor
# starts it once the first build lands and restarts it when a new worker name appears (a new
# version of a known worker is hot-swapped by the host itself).
export CAMUNDA_REST_ADDRESS=http://127.0.0.1:8080
export CAMUNDA_AUTH_STRATEGY=NONE
workers() { ls "$DATA"/registry/*/CURRENT 2>/dev/null | sort || true; }
host_supervisor() {
  local hp="" have="" now
  trap '[ -n "$hp" ] && kill "$hp" 2>/dev/null; exit 0' TERM INT
  while :; do
    now=$(workers)
    if [ -n "$now" ] && { [ -z "$hp" ] || ! kill -0 "$hp" 2>/dev/null || [ "$now" != "$have" ]; }; then
      [ -n "$hp" ] && { kill "$hp" 2>/dev/null || true; wait "$hp" 2>/dev/null || true; }
      bpmnkit-wasm-host run --registry "$DATA/registry" --trusted-key "$KEYS/trusted.hex" \
        --poll-ms 2000 &
      hp=$!
      have=$now
    fi
    sleep 2
  done
}
host_supervisor &
pids+=($!)

trap 'kill "${pids[@]}" 2>/dev/null || true' TERM INT
# wait -n returns when the first child exits; take the rest down with it.
wait -n || true
echo "start.sh: a process exited; shutting down" >&2
kill "${pids[@]}" 2>/dev/null || true
wait || true
exit 1
