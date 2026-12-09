---
"@crates/bpmnkit-c8-types": minor
"@crates/bpmnkit-process-rt": minor
"@crates/bpmnkit-codegen": minor
"@crates/bpmnkit-cli": minor
"@crates/bpmnkit": minor
---

BPMN → Rust: `bpmnkit compile` lowers a BPMN process to a standalone Rust app on the new `bpmnkit-process-rt` runtime, optionally behind a Camunda 8 REST v2 subset (`bpmnkit-c8-types`). The `bpmnkit` facade re-exports both behind the `process-rt` and `c8-types` features.
