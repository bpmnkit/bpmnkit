#!/usr/bin/env bash
# bosun's TS test gate (.bosun/profiles/ts-pnpm.toml). Like ci.yml it builds the whole workspace
# before testing: several packages' tests import workspace packages they do not declare (e.g.
# @bpmnkit/engine), so a bare `turbo test` can run them before those are built.
# @bpmnkit/reebe-wasm needs wasm-pack plus the wasm32 target, which bosun's own workflow does not
# install (ci.yml does). Same pin as ci.yml.
set -euo pipefail
rustup target add wasm32-unknown-unknown
if ! command -v wasm-pack >/dev/null 2>&1; then
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$HOME/.cargo/bin"
  if curl -fsSL --retry 3 --retry-all-errors --retry-delay 5 -o "$tmp/wasm-pack.tgz" \
      https://github.com/rustwasm/wasm-pack/releases/download/v0.15.0/wasm-pack-v0.15.0-x86_64-unknown-linux-musl.tar.gz \
    && tar xzf "$tmp/wasm-pack.tgz" -C "$tmp" --strip-components=1; then
    install -m 755 "$tmp/wasm-pack" "$HOME/.cargo/bin/wasm-pack"
  else
    cargo install wasm-pack --version 0.15.0 --locked
  fi
  export PATH="$HOME/.cargo/bin:$PATH"
fi
wasm-pack --version
pnpm turbo run build
pnpm turbo run test "$@"
