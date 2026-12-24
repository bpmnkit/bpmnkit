# @crates/bpmnkit-process-rt

## 0.11.0

### Minor Changes

- 5f1d59a: Document input is bounded and checked: nesting depth, value sizes and scan times have limits, long documents are processed in near-linear time, and values written to generated code, SVG and HTML are validated.

### Patch Changes

- 5f1d59a: Engine: `maxProcessInstances` (10,000) and `maxElementActivations` (500,000) in `EngineOptions` bound the instances and element activations that follow from one started instance; past them the instance fails. reebe: call activities nest at most 1,000 deep, then an incident. Compiled process `serve`: state-changing requests from another browser origin get 403. Studio: a run in the browser simulates requests that use secrets.

## 0.10.0

### Minor Changes

- 3848d0e: BPMN → Rust: `bpmnkit compile` lowers a BPMN process to a standalone Rust app on the new `bpmnkit-process-rt` runtime, optionally behind a Camunda 8 REST v2 subset (`bpmnkit-c8-types`). The `bpmnkit` facade re-exports both behind the `process-rt` and `c8-types` features.
