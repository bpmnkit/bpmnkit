# Deploy a compiled process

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

---
Source: https://bpmnkit.com/docs/guides/deploy-compiled-process
