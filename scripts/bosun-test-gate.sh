#!/usr/bin/env bash
# bosun's TS test gate (.bosun/profiles/ts-pnpm.toml). turbo builds the workspace deps first, and
# @bpmnkit/reebe-wasm needs wasm-pack plus the wasm32 target, which bosun's own workflow does not
# install (ci.yml does).
set -euo pipefail
bash "$(dirname "$0")/install-wasm-pack.sh"
export PATH="$HOME/.cargo/bin:$PATH"
# Each wasm-pack build runs `rustup target add` when it finds no wasm32 std for its toolchain.
# Run in parallel, two of them install the same component at once and one fails ("detected
# conflict"). Building them one at a time first lets the second find the first's install; the
# test run below then hits turbo's cache for these tasks.
pnpm turbo run build:wasm --concurrency=1
# Three packages at once, as in `pnpm test`: each starts several Vitest workers, and timing tests fail
# when they starve.
exec pnpm turbo run test --concurrency=3 "$@"
