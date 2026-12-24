# @crates/bpmnkit-connector-runtime

## 0.11.0

### Minor Changes

- 5f1d59a: Document input is bounded and checked: nesting depth, value sizes and scan times have limits, long documents are processed in near-linear time, and values written to generated code, SVG and HTML are validated.

### Patch Changes

- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.

## 0.10.0

## 0.9.1

## 0.9.0

## 0.8.0

## 0.7.2

## 0.7.1

## 0.7.0

### Minor Changes

- b638979: New crates: `bpmnkit-cli` (the native `bpmnkit` binary, alias `casen`), `bpmnkit-jobspec` (job-type classification), `bpmnkit-codegen` (deterministic Java/Rust worker generation), `bpmnkit-connectors` and `bpmnkit-connector-runtime` (REST connector templates and a local runner), `bpmnkit-profiles` (the shared profile store). The `bpmnkit` facade re-exports each behind a feature of the same name.
