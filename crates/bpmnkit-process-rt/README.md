# bpmnkit-process-rt

Tiny runtime for BPMN processes compiled to Rust by `bpmnkit compile`: token scheduler, scopes, joins, timers, messages, boundaries, multi-instance and snapshots. It is not an engine and has no process model: the generated code drives it.

## Install

You normally do not add it by hand: `bpmnkit compile` writes a Cargo project that depends on it.

```sh
cargo add bpmnkit-process-rt
# The Camunda 8 REST v2 subset (`serve`):
cargo add bpmnkit-process-rt --features http
```

## Features

- `http`: the compiled process behind a Camunda 8 REST v2 subset (`http::router`, `http::serve`, `Engine`).

MIT OR Apache-2.0.
