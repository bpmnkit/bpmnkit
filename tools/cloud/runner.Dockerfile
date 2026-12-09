# syntax=docker/dockerfile:1
# Generic launcher image for process machines: fetches ARTIFACT_SHA from ARTIFACT_URL and execs it.
#   docker build -f tools/cloud/runner.Dockerfile -t bk-runner .
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo build --release --locked -p bpmnkit-runner

# alpine rather than scratch: the launcher needs CA roots for HTTPS and the artifact may be a script in tests.
FROM alpine:3
RUN apk add --no-cache ca-certificates
COPY --from=build /src/target/release/bpmnkit-runner /usr/local/bin/bpmnkit-runner
ENV PORT=8080 BPMNKIT_STATE_DIR=/state
EXPOSE 8080
ENTRYPOINT ["bpmnkit-runner"]
