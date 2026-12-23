# @crates/bpmnkit-codegen

## 0.10.0

### Minor Changes

- 3848d0e: BPMN → Rust: `bpmnkit compile` lowers a BPMN process to a standalone Rust app on the new `bpmnkit-process-rt` runtime, optionally behind a Camunda 8 REST v2 subset (`bpmnkit-c8-types`). The `bpmnkit` facade re-exports both behind the `process-rt` and `c8-types` features.

## 0.9.1

## 0.9.0

## 0.8.0

## 0.7.2

## 0.7.1

## 0.7.0

### Minor Changes

- b638979: New crates: `bpmnkit-cli` (the native `bpmnkit` binary, alias `casen`), `bpmnkit-jobspec` (job-type classification), `bpmnkit-codegen` (deterministic Java/Rust worker generation), `bpmnkit-connectors` and `bpmnkit-connector-runtime` (REST connector templates and a local runner), `bpmnkit-profiles` (the shared profile store). The `bpmnkit` facade re-exports each behind a feature of the same name.
