#!/usr/bin/env bash
# bosun's TS test gate (.bosun/profiles/ts-pnpm.toml). turbo builds the workspace deps first, and
# @bpmnkit/reebe-wasm needs wasm-pack plus the wasm32 target, which bosun's own workflow does not
# install (ci.yml does).
set -euo pipefail
bash "$(dirname "$0")/install-wasm-pack.sh"
export PATH="$HOME/.cargo/bin:$PATH"
exec pnpm turbo run test "$@"
