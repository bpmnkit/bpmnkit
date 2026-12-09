# Wasm workers on Fly.io

One Fly app runs the whole appliance: `reebe-server`, `bpmnkit-wasm-builder serve` and
`bpmnkit-wasm-host run`, under `start.sh`, on one machine with one volume (`/data`: signed registry,
warm cargo target, reebe data). If one process dies the machine restarts. Only the builder API is
public (bearer token, TLS); reebe has no auth, so you reach it with `fly proxy`.

| File | What it does |
|---|---|
| `Dockerfile`, `start.sh` | multi-stage image (reebe, builder, host; runtime keeps rustup + `wasm32-wasip2` and `bwrap` for builds) and its entry script. The host exits on an empty registry and only serves the worker names present at start, so `start.sh` supervises it: it starts after the first build and restarts when a new worker name appears |
| `fly.toml` | one machine (4 GB), volume `/data`, builder service, `/healthz` check |
| `deploy.sh` | app, volume, secrets, `fly deploy --remote-only` |
| `smoke.sh`, `smoke.bpmn` | end-to-end scenario against a running appliance |

## 1. Deploy

Needs `flyctl` (logged in) and `openssl`.

```sh
wasm/examples/fly/deploy.sh [app-name]
```

On the first run it creates the app, a 10 GB volume and three secrets: `BPMNKIT_BUILDER_TOKEN`,
`BPMNKIT_SIGNING_KEY` (ed25519 seed, hex) and `BPMNKIT_TRUSTED_KEY` (its public key, hex). **The
builder token is printed once**, save it. Later runs keep the secrets. The first boot warms the
dependency set (`--warm`, several minutes); meanwhile `/healthz` answers `warming <version>`
and build requests get 503. `smoke.sh` waits for `ok <version>`.

```sh
curl https://bpmnkit-wasm.fly.dev/healthz       # ok <version>
```

## 2. Smoke test

`smoke.sh` runs the appliance's whole path through its public API:

1. `GET /healthz` on the builder, `GET /v2/topology` on reebe.
2. Submit the `check-stock` worker (source, manifest, samples) to `POST /builds`
   (via `../order-fulfilment/submit.sh`) and wait for the signed registry entry.
3. `POST /v2/deployments` with `smoke.bpmn` (start, `check-stock` service task, end).
4. `POST /v2/process-instances` for `wasm-smoke` with `sku=widget`, `quantity=2`.
5. Poll the instance until it is `COMPLETED`. That only happens once the host has verified and
   hot-loaded the signed worker and served the job. It fails on `TERMINATED`, or after
   `SMOKE_TIMEOUT` seconds (default 120).

```sh
curl https://bpmnkit-wasm.fly.dev/healthz        # wakes the machine (auto-stop)
fly proxy 8080 -a bpmnkit-wasm &                 # reebe, on 127.0.0.1:8080
export BPMNKIT_BUILDER_TOKEN                  # the value deploy.sh printed
wasm/examples/fly/smoke.sh [app-name]
```

`fly proxy` resolves `<app>.internal`, which lists only started machines: `host was not found in
DNS` means the machine is stopped (auto-stop, or a failed boot: `fly logs -a bpmnkit-wasm`).

Variables: `BPMNKIT_BUILDER_URL` (default `https://<app>.fly.dev`), `REEBE_URL` (default
`http://127.0.0.1:8080`), `SMOKE_TIMEOUT`. Needs `curl`, `jq` and `python3` >= 3.11. The same script
runs against a local stack: run `start.sh` with the three binaries on `PATH`, `DATA_DIR`,
`BPMNKIT_WASM_SDK` and the three secrets as environment variables, then
`BPMNKIT_BUILDER_URL=http://127.0.0.1:8787 smoke.sh`.

### Output of a live run

> **Placeholder: not yet run on Fly.** `deploy.sh` and `smoke.sh` need the owner's Fly account, so
> the run below was not captured. Replace this block with the real output of `deploy.sh` then
> `smoke.sh` against the deployed app.

```text
(live run output goes here)
```

Local-stack output of `smoke.sh` (builder, host and reebe built from this repository), for the
expected shape:

```text
== 1/5 builder is up (http://127.0.0.1:8787/healthz)
ok 0.7.1

== 2/5 reebe is reachable (http://127.0.0.1:8080)
ok

== 3/5 build and sign the check-stock worker
wasm/examples/order-fulfilment/check-stock: build 82afaadfc4a7335d queued
check-stock published, digest f652ca447b26740c215937c29aaee5e3c12f7d208749f958825f7ccc26b9e32a

== 4/5 deploy smoke.bpmn
deployed wasm-smoke

== 5/5 start an instance and wait for it to complete
instance 2251799813685253
instance 2251799813685253 COMPLETED

smoke: OK
```

## 3. Operate

- Logs: `fly logs -a bpmnkit-wasm`. A worker version that fails verification is logged and the
  previous one keeps serving.
- Reebe: `fly proxy 8080 -a bpmnkit-wasm`, then use the REST API on `127.0.0.1:8080`.
- Auto-stop: Fly stops an idle machine, which also pauses the host and reebe's timers. For
  long-running work set `min_machines_running = 1` in `fly.toml`.
- Rotate secrets: `fly secrets unset` the three, then run `deploy.sh` again.
- Your own workers: `BPMNKIT_BUILDER_URL=https://<app>.fly.dev ../order-fulfilment/submit.sh <worker-dir>`.
