# syntax=docker/dockerfile:1
# Build context: the repo root (the apps depend on the in-repo runtime crates).
#   docker build -f tools/compiled-showcase/Dockerfile --target app \
#     --build-arg BPMN=order.bpmn --build-arg PROCESS=order .

# alpine's rustc targets musl with crt-static by default, so release binaries are static
# and can run FROM scratch without a cross target.
FROM rust:1-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
ENV CARGO_TARGET_DIR=/target
# Optional secret `ca`: an extra CA bundle for builds behind a TLS-intercepting proxy.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target \
    --mount=type=secret,id=ca,target=/run/ca.pem,required=false \
    { [ -s /run/ca.pem ] && export CARGO_HTTP_CAINFO=/run/ca.pem; true; } \
 && cargo build --release --locked -p bpmnkit-cli -p bpmnkit-gateway \
 && mkdir /out && cp /target/release/bpmnkit /target/release/bpmnkit-gateway /out/

# One image per process definition: compile the BPMN here, so the image is only a BPMN away.
FROM builder AS app-build
ARG BPMN
ARG PROCESS
COPY tools/compiled-showcase/${BPMN} /build/${BPMN}
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target \
    --mount=type=secret,id=ca,target=/run/ca.pem,required=false \
    { [ -s /run/ca.pem ] && export CARGO_HTTP_CAINFO=/run/ca.pem; true; } \
 && /out/bpmnkit compile /build/${BPMN} --http --release --out /build/app --rt-path /src/crates \
 && cp /target/release/${PROCESS} /out/app

FROM scratch AS app
COPY --from=app-build /out/app /app
ENV PORT=8080 BPMNKIT_STATE_DIR=/state
EXPOSE 8080
ENTRYPOINT ["/app", "serve"]

FROM scratch AS gateway
COPY --from=builder /out/bpmnkit-gateway /gateway
ENV PORT=8080
EXPOSE 8080
ENTRYPOINT ["/gateway"]

# Worker and check: stock C8 REST clients, nothing from this repo but the two scripts.
FROM node:22-alpine AS node
WORKDIR /w
RUN --mount=type=secret,id=ca,target=/run/ca.pem,required=false \
    { [ -s /run/ca.pem ] && export NODE_EXTRA_CA_CERTS=/run/ca.pem; true; } \
 && npm install --no-audit --no-fund @bpmnkit/worker-client
COPY tools/compiled-showcase/worker.mjs tools/compiled-showcase/check.mjs ./
