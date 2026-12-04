#!/usr/bin/env bash
# Makes a cloud agent session able to run the gates bosun and ci.yml run, then (with --gates)
# runs them. Idempotent; about two minutes on a fresh container.
#
#   bash scripts/agent-setup.sh           # toolchain + pnpm install
#   bash scripts/agent-setup.sh --gates   # ... then fmt, lint, typecheck, test (bosun's TS gates)
#   source ~/.bpmnkit-agent-env           # in later shells
#
# Why each step:
# - Node: CI runs `lts/*`. isolated-vm (apps/proxy) needs Node >= 26 and ships prebuilds for it
#   only, so an older image Node falls back to node-gyp and fails the install.
# - pnpm: a global pnpm whose version differs from `packageManager` self-switches into
#   ~/.local/share/pnpm/.tools, whose `bin/pnpm` is a shebang-less placeholder; turbo execs it
#   directly and every task fails with "Exec format error". A real pnpm of that version avoids it.
# - npm_config_nodedir: better-sqlite3 has no Node 26 prebuild; node-gyp then downloads headers
#   through the proxy and fails ("invalid onError method"). The Node tarball has the headers.
# - wasm32 + wasm-pack: @bpmnkit/reebe-wasm#build:wasm, which engine/studio tests and typecheck need.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ENV_FILE="$HOME/.bpmnkit-agent-env"

lts="$(curl -fsSL https://nodejs.org/dist/index.json |
  node -e 'const a=JSON.parse(require("fs").readFileSync(0));process.stdout.write(a.find(x=>x.lts).version)')"
node_dir="$HOME/.local/node-$lts"
if [ ! -x "$node_dir/bin/node" ]; then
  mkdir -p "$node_dir"
  curl -fsSL "https://nodejs.org/dist/$lts/node-$lts-linux-x64.tar.xz" | tar xJ -C "$node_dir" --strip-components=1
fi
export PATH="$node_dir/bin:$HOME/.cargo/bin:$PATH"

pnpm_version="$(node -p 'require(process.argv[1]).packageManager.split("@")[1]' "$ROOT/package.json")"
[ "$(pnpm -v 2>/dev/null)" = "$pnpm_version" ] && [ "$(command -v pnpm)" = "$node_dir/bin/pnpm" ] ||
  npm install -g --silent "pnpm@$pnpm_version"

bash "$ROOT/scripts/install-wasm-pack.sh"

cat >"$ENV_FILE" <<ENV
export PATH="$node_dir/bin:\$HOME/.cargo/bin:\$PATH"
export npm_config_nodedir="$node_dir"
export TURBO_TELEMETRY_DISABLED=1
ENV
# shellcheck disable=SC1090
source "$ENV_FILE"

cd "$ROOT"
pnpm install --frozen-lockfile
echo "agent-setup: node $(node -v), pnpm $(pnpm -v), $(wasm-pack --version). Run: source $ENV_FILE"

if [ "${1:-}" = "--gates" ]; then
  # .bosun/profiles/ts-pnpm.toml, in its order. Rust gates: `pnpm verify:rust`.
  pnpm run format:check
  pnpm run lint
  pnpm run typecheck
  bash scripts/bosun-test-gate.sh
fi
