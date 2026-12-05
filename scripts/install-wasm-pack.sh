#!/usr/bin/env bash
# wasm32 target + wasm-pack, the same pin as ci.yml. Shared by bosun's test gate and
# scripts/agent-setup.sh. Idempotent: does nothing when wasm-pack is already on PATH.
# The prebuilt tarball is sha256-pinned per arch; an unknown arch or a mismatch (tampered or
# truncated download) falls back to building from source.
set -euo pipefail
WASM_PACK_VERSION=0.15.0
rustup target add wasm32-unknown-unknown >/dev/null
command -v wasm-pack >/dev/null 2>&1 && exit 0
tmp="$(mktemp -d)"
mkdir -p "$HOME/.cargo/bin"
arch="$(uname -m)"
case "$arch" in
  x86_64)  sha=c09f971ecaed9a2efc80fdcea7a00ef6b53c7fadc8c57d1f61b53a6aa66b668a ;;
  aarch64 | arm64) arch=aarch64
           sha=e17ef0806381c3a0acb9c9ddad643a49facaa5a2ecf657a421d4d8f3357a24b7 ;;
  *)       sha="" ;;
esac
if [ -n "$sha" ] \
  && curl -fsSL --retry 3 --retry-all-errors --retry-delay 5 -o "$tmp/wasm-pack.tgz" \
    "https://github.com/rustwasm/wasm-pack/releases/download/v$WASM_PACK_VERSION/wasm-pack-v$WASM_PACK_VERSION-$arch-unknown-linux-musl.tar.gz" \
  && echo "$sha  $tmp/wasm-pack.tgz" | sha256sum -c --quiet - \
  && tar xzf "$tmp/wasm-pack.tgz" -C "$tmp" --strip-components=1; then
  install -m 755 "$tmp/wasm-pack" "$HOME/.cargo/bin/wasm-pack"
else
  cargo install wasm-pack --version "$WASM_PACK_VERSION" --locked
fi
