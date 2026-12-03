# syntax=docker/dockerfile:1
# Cloud builder image. Build context: repo root.
#   docker build -f tools/cloud/builder.Dockerfile -t bk-builder .
# `target/` is warm for the generated crate's dependency set: a build whose Cargo.lock hash matches the
# `bpmnkit.lock-hash` label only compiles the generated code. Rebuild when the lock template or
# bpmnkit-process-rt changes.
FROM rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends musl-tools ca-certificates \
 && rm -rf /var/lib/apt/lists/* && rustup target add x86_64-unknown-linux-musl
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo build --release --locked -p bpmnkit-cli -p bpmnkit-build-agent \
 && mkdir /out && cp target/release/bpmnkit target/release/bpmnkit-build-agent /out/

# Warm the dependency cache: compile a sample process once with the `cloud` profile.
COPY tools/compiled-showcase/order.bpmn /sample/order.bpmn
ENV CARGO_TARGET_DIR=/cache/target CARGO_HOME=/cache/cargo
RUN mkdir -p /cache && /out/bpmnkit compile /sample/order.bpmn --out /sample/crate --rt-path /src/crates \
      --build --profile cloud --target x86_64-unknown-linux-musl \
 && sha256sum /sample/crate/Cargo.lock | cut -d' ' -f1 > /cache/lock-hash

FROM rust:1-slim
RUN apt-get update && apt-get install -y --no-install-recommends musl-tools ca-certificates \
 && rm -rf /var/lib/apt/lists/* && rustup target add x86_64-unknown-linux-musl
COPY --from=build /out/bpmnkit /out/bpmnkit-build-agent /usr/local/bin/
COPY --from=build /src/crates /opt/bpmnkit/crates
COPY --from=build /cache /cache
ENV CARGO_TARGET_DIR=/cache/target CARGO_HOME=/cache/cargo PORT=8080 BPMNKIT_IDLE_SECS=120 \
    BPMNKIT_RT_PATH=/opt/bpmnkit/crates
# Label with the lock hash (pass --build-arg LOCK_HASH=$(cat lock-hash) in CI; informational).
ARG LOCK_HASH=unknown
LABEL bpmnkit.lock-hash=$LOCK_HASH
EXPOSE 8080
ENTRYPOINT ["bpmnkit-build-agent"]
