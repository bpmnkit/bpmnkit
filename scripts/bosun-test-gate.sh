#!/usr/bin/env bash
# bosun's TS test gate (.bosun/profiles/ts-pnpm.toml). turbo builds the workspace deps first, and
# @bpmnkit/reebe-wasm needs wasm-pack plus the wasm32 target, which bosun's own workflow does not
# install (ci.yml does). Same pin as ci.yml.
set -euo pipefail
if ! command -v wasm-pack >/dev/null 2>&1; then
  rustup target add wasm32-unknown-unknown
  tmp="$(mktemp -d)"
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
exec pnpm turbo run test "$@"
