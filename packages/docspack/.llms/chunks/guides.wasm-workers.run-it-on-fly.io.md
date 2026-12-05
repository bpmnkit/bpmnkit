# Wasm Job Workers — Run it on Fly.io

[`wasm/examples/fly`](https://github.com/bpmnkit/bpmnkit/tree/main/wasm/examples/fly) packs the
appliance into one Fly app: one machine, one volume (`/data`: registry, warm cargo target, reebe
data) and three processes under `start.sh`: `reebe-server`, `bpmnkit-wasm-builder serve` and
`bpmnkit-wasm-host run`. If one of them dies, the machine restarts.

```sh
wasm/examples/fly/deploy.sh                 # app, volume, secrets, fly deploy; prints the builder token once
curl https://bpmnkit-wasm.fly.dev/healthz   # ok <version>

fly proxy 8080 -a bpmnkit-wasm              # second shell: reebe has no auth, so it is not public
export BPMNKIT_BUILDER_TOKEN                  # the value deploy.sh printed
wasm/examples/fly/smoke.sh
```

`deploy.sh` creates the signing key pair and the `BPMNKIT_BUILDER_TOKEN`, `BPMNKIT_SIGNING_KEY` and
`BPMNKIT_TRUSTED_KEY` secrets on the first run and keeps them on later runs. Only the builder API
(bearer token, TLS) is public. `smoke.sh` builds the `check-stock` worker through the API, waits for
the signed registry entry, deploys `smoke.bpmn` to reebe, starts an instance and fails unless the host
hot-loads the worker and the instance completes. A machine that Fly auto-stops also pauses the host
and reebe's timers; set `min_machines_running = 1` in `fly.toml` for long-running work.

---
Source: https://bpmnkit.com/docs/guides/wasm-workers
