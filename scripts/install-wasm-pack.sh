#!/usr/bin/env bash
# wasm32 target + wasm-pack, the same pin as ci.yml. Shared by bosun's test gate and
# scripts/agent-setup.sh. Idempotent: does nothing when wasm-pack is already on PATH.
set -euo pipefail
WASM_PACK_VERSION=0.15.0
rustup target add wasm32-unknown-unknown >/dev/null
command -v wasm-pack >/dev/null 2>&1 && exit 0
tmp="$(mktemp -d)"
mkdir -p "$HOME/.cargo/bin"
if curl -fsSL --retry 3 --retry-all-errors --retry-delay 5 -o "$tmp/wasm-pack.tgz" \
    "https://github.com/rustwasm/wasm-pack/releases/download/v$WASM_PACK_VERSION/wasm-pack-v$WASM_PACK_VERSION-x86_64-unknown-linux-musl.tar.gz" \
  && tar xzf "$tmp/wasm-pack.tgz" -C "$tmp" --strip-components=1; then
  install -m 755 "$tmp/wasm-pack" "$HOME/.cargo/bin/wasm-pack"
else
  cargo install wasm-pack --version "$WASM_PACK_VERSION" --locked
fi
