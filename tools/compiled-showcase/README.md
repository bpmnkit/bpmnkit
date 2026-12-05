# Compiled showcase

BPMN to a running Camunda 8 compatible service, with unchanged C8 clients and workers:

1. **Create a BPMN** with the TS CLI: `bpmnkit build order.txt -o order.bpmn` (text spec, lint, form).
2. **Generate the Rust project**: `bpmnkit compile order.bpmn --http` (`serve` = the process behind the C8 REST v2 subset).
3. **Bundle and deploy**: `--release --image` (static musl binary, `FROM scratch` image), or the compose file / `fly.toml` here.
4. **Start instances** with `bpmnkit process-instance create`, any C8 REST client and `@bpmnkit/worker-client`.

`order`: start, service task `charge-payment`, message catch `payment-confirmed` (correlation key `orderId`), user task, end.
Prerequisites for `run.sh`: Rust toolchain, Node 22 + `pnpm install`, `wasm-pack` and the `wasm32-unknown-unknown` target (the TS CLI build needs them), `curl`.

`payment`: start, service task `send-receipt`, end. Independent of `order` (it only exists to give the compose setup a second app).

| File | What |
|---|---|
| `order.txt`, `payment.txt` | text specs; `order.bpmn`, `payment.bpmn` (+ `order-review.form`) are their `bpmnkit build` output, committed so the Docker build needs no Node |
| `worker.mjs` | `@bpmnkit/worker-client` worker for `charge-payment` and `send-receipt` |
| `run.sh` | plain processes, one app, asserts the instance is `COMPLETED` |
| `docker-compose.yml`, `Dockerfile` | order + payment (partitions 1 and 2) behind `bpmnkit-gateway`, worker, `check` |
| `check.mjs` | the compose `check` service: plain `fetch` client, exit 0 only on success |
| `fly.toml` | one Machine + volume per app; not deployed by CI |

## Run: plain processes

```sh
tools/compiled-showcase/run.sh
```

Needs cargo, node 22, pnpm. It builds the native CLI, the legacy Node CLI (`apps/cli`, used for
`build`, `deploy` and `process-instance`) and `@bpmnkit/worker-client` when missing, compiles
`order.bpmn` with `--rt-path <repo>/crates`, starts the app on a free port, deploys (a verify: the
process id must match the compiled one), creates an instance, lets the worker complete the job,
publishes the message and completes the user task over REST, and exits 0 only when
`GET /v2/process-instances/{key}` says `COMPLETED`. State and config live in a temp dir.

## Run: compose

```sh
docker compose -f tools/compiled-showcase/docker-compose.yml up --build --exit-code-from check
```

Builds the CLI and gateway from the repo (context = repo root), compiles each BPMN inside Docker and
ships `FROM scratch` images. The first build takes several minutes (cargo cache mounts speed up later
ones). State volumes outlive runs: `down -v` between runs. The gateway is on `localhost:8080` while it runs. Behind a TLS-intercepting proxy, pass its CA
bundle as the optional build secret `ca` (a `secrets:` entry with `file:` in an override file).

## Fly.io

See the comments in `fly.toml`. Not run here.

## Assumptions

- Linux x86_64; Rust 1.94+. The compose images use `rust:1-alpine` (musl with static linking by default).
- `bpmnkit deploy` against a compiled app is a verify, not a deployment: a changed BPMN needs a rebuild.
- The gateway learns its backends every 10 s, so `check` retries creation until both are known.
- `@bpmnkit/worker-client` comes from npm in compose and from the repo build in `run.sh`.
- The legacy CLI's `-d` flag does not reach the request body through the native launcher, so scripts use `--data`.
- No auth, no tenants. Put the platform's auth in front.
