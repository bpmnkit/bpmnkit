---
title: Deploy a compiled process
description: Take a BPMN from a text spec to a running Camunda 8 compatible service. Generate the Rust app, build a static image, run it with a gateway and workers, and start instances with unchanged C8 clients.
sidebar:
  order: 12
---

A compiled process is a Rust binary that serves the Camunda 8 REST v2 subset itself. Existing C8
clients, workers and the `bpmnkit` CLI talk to it unchanged. The `tools/compiled-showcase` folder in the
repository runs the whole flow.

## 1. Create the BPMN

```sh
bpmnkit build order.txt -o order.bpmn
```

`order.txt` is a one-line [text spec](/docs/guides/process-text): start, service task
`charge-payment`, a message catch event, a user task, end.

## 2. Generate the Rust project

```sh
bpmnkit compile order.bpmn --http --build
```

`--http` adds `serve`. Handler stubs return `job.external().await`, so job tasks wait for a C8 worker and
you write no Rust. Overriding a handler in `handlers.rs` runs that job type in-process instead.

## 3. Bundle and deploy

- **Plain process:** `PORT=8080 BPMNKIT_STATE_DIR=./state ./order serve`. `BPMNKIT_PARTITION_ID` (default 1)
  is part of every key.
- **Image:** `bpmnkit compile order.bpmn --image` builds a static musl release binary and a
  `FROM scratch` image (needs docker).
- **Several processes:** run one service per process definition, each with its own partition id, behind
  `bpmnkit-gateway` (`BPMNKIT_BACKENDS=http://order:8080,http://payment:8080`). The gateway is the single C8
  endpoint: it routes by process id and by the partition bits of a key, and fans out job activation and
  messages. `tools/compiled-showcase/docker-compose.yml` is a working example.
- **Fly.io:** one Machine and one volume per partition; see `tools/compiled-showcase/fly.toml`.

`bpmnkit deploy` against a compiled app is a verify: it succeeds when the process id matches the compiled
process, and answers 400 otherwise. A new BPMN version is a new build.

## 4. Start instances

```sh
bpmnkit profile create local --base-url http://localhost:8080/v2 --auth-type none
bpmnkit process-instance create -p local --data '{"processDefinitionId":"order","variables":{"orderId":"o-1"}}'
```

Workers use `@bpmnkit/worker-client` (or any C8 REST worker) against the same address:

```js
const client = createWorkerClient({ address: "http://localhost:8080" })
for await (const job of client.poll("charge-payment")) await job.complete({ charged: true })
```

Publish messages with `POST /v2/messages/publication` and complete user tasks with
`POST /v2/user-tasks/search` then `POST /v2/user-tasks/{key}/completion`.

## Limits

No auth and no tenants (put the platform's auth in front), JSON-file state on a volume, one replica per
partition, gRPC is not served.
