#!/usr/bin/env bash
# Create (idempotently) the Fly app, volume and secrets, then deploy. Needs flyctl logged in.
# Usage: deploy.sh [app-name]   (default: the app in fly.toml)
# Re-running keeps existing secrets; delete them with `fly secrets unset` to rotate.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
CFG="$HERE/fly.toml"
APP=${1:-$(sed -n 's/^app *= *"\(.*\)"/\1/p' "$CFG")}
REGION=$(sed -n 's/^primary_region *= *"\(.*\)"/\1/p' "$CFG")
VOLUME=$(sed -n 's/^ *source *= *"\(.*\)"/\1/p' "$CFG")

command -v fly >/dev/null || { echo "install flyctl first: https://fly.io/docs/flyctl/install/" >&2; exit 1; }
command -v openssl >/dev/null || { echo "openssl is needed to generate the signing key" >&2; exit 1; }

# Capture first: under pipefail, `fly … | grep -q` can fail with SIGPIPE when grep exits early.
apps=$(fly apps list --json)
grep -q "\"Name\": *\"$APP\"" <<<"$apps" || fly apps create "$APP"

volumes=$(fly volumes list -a "$APP" --json)
grep -q "\"name\": *\"$VOLUME\"" <<<"$volumes" \
  || fly volumes create "$VOLUME" -a "$APP" -r "$REGION" -n 1 --size 10 --yes

secrets=$(fly secrets list -a "$APP" --json)
if ! grep -q BPMNKIT_BUILDER_TOKEN <<<"$secrets"; then
  # ed25519 as the builder expects it: 32-byte seed / public key as hex (last 32 bytes of the DER).
  tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
  openssl genpkey -algorithm ed25519 -outform DER -out "$tmp/k.der"
  openssl pkey -inform DER -in "$tmp/k.der" -pubout -outform DER -out "$tmp/p.der"
  seed=$(tail -c 32 "$tmp/k.der" | od -An -v -tx1 | tr -d ' \n')
  pub=$(tail -c 32 "$tmp/p.der" | od -An -v -tx1 | tr -d ' \n')
  token=$(openssl rand -hex 24)
  fly secrets set -a "$APP" --stage \
    BPMNKIT_BUILDER_TOKEN="$token" BPMNKIT_SIGNING_KEY="$seed" BPMNKIT_TRUSTED_KEY="$pub"
  echo "builder token (save it, it is not shown again): $token"
fi

# Context = repo root: the image builds the shared Rust crates, apps/reebe and wasm/.
cd "$ROOT"
# flyctl reads only <context>/.dockerignore, not Dockerfile.dockerignore: without --ignorefile it
# uploads the whole repository (target/, node_modules/: gigabytes).
fly deploy --remote-only --wait-timeout 10m -a "$APP" --config "$CFG" \
  --dockerfile wasm/examples/fly/Dockerfile --ignorefile wasm/examples/fly/Dockerfile.dockerignore

echo "healthz: curl https://$APP.fly.dev/healthz"
