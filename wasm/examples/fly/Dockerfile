# One image, three processes (see start.sh). Build context is the REPO ROOT:
#   fly deploy --config wasm/examples/fly/fly.toml --dockerfile wasm/examples/fly/Dockerfile --remote-only
# BuildKit reads Dockerfile.dockerignore next to this file; without it the context is the whole
# repo (GBs of node_modules and target dirs).
ARG RUST_VERSION=1.97

FROM rust:${RUST_VERSION}-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /src
# crates/* inherit edition, version and dependencies from the root workspace manifest.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps/reebe ./apps/reebe
COPY wasm ./wasm
# reebe-server with the built-in SQLite store (no external database on the volume).
RUN cd apps/reebe && cargo build --release --locked --no-default-features --features embedded -p reebe-server
RUN cd wasm && cargo build --release --locked -p bpmnkit-wasm-builder -p bpmnkit-wasm-host

FROM rust:${RUST_VERSION}-slim-bookworm
# The runtime keeps the full toolchain: the builder runs cargo for wasm32-wasip2 per request.
RUN rustup target add wasm32-wasip2 \
 && apt-get update \
 && apt-get install -y --no-install-recommends bubblewrap ca-certificates util-linux procps \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/apps/reebe/target/release/reebe-server /usr/local/bin/reebe-server
COPY --from=build /src/wasm/target/release/bpmnkit-wasm-builder /usr/local/bin/bpmnkit-wasm-builder
COPY --from=build /src/wasm/target/release/bpmnkit-wasm-host /usr/local/bin/bpmnkit-wasm-host
# Worker builds depend on the SDK crate as sources.
COPY wasm/Cargo.toml /opt/bpmnkit/wasm/
COPY wasm/crates/sdk /opt/bpmnkit/wasm/crates/sdk
COPY wasm/examples/fly/start.sh /usr/local/bin/start.sh
RUN chmod +x /usr/local/bin/start.sh
ENV BPMNKIT_WASM_SDK=/opt/bpmnkit/wasm/crates/sdk
EXPOSE 8787 8080
CMD ["/usr/local/bin/start.sh"]
