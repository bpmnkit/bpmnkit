# @crates/bpmnkit

## 0.11.0

### Minor Changes

- 5f1d59a: Limits and stricter output in the Rust crates. XML nests at most 128 levels, FEEL expressions 256 and DMN requirement chains 256; deeper documents are errors instead of ending the process. Long documents are read, checked and laid out in near-linear time. DI colours must be plain colours, ASCII output drops terminal control characters, and generated Rust and Java keep document text inside comments and strings. reebe: gRPC needs the same credentials as REST, a config file that does not parse stops the start, and extreme values no longer end the engine. Desktop: a content security policy, and the AI server stops with the app. Process text: `lane` and `msg` lines written before their nodes resolve to them.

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

## 0.6.1

## 0.6.0

## 0.5.0

## 0.4.0

## 0.3.0

### Minor Changes

- 086acf7: New crate `bpmnkit-viewer` (facade feature `viewer`, in `full`): `to_html` writes a self-contained HTML BPMN viewer page, byte-identical to `toHtml` of `@bpmnkit/viewer-lite`; `parts` returns the `head`, `body` and `scripts` to embed the viewer in your own page; `VIEWER_JS`, `LOADER_JS` and `CSS` are the raw assets. `bpmnkit::Error` gains a `Viewer` variant.

## 0.2.1

### Patch Changes

- 4d89511: Releases are now driven by Changesets; the .crate no longer can pick up package.json.

  Security: `quick-xml` 0.41 (was 0.36; RUSTSEC-2026-0194 quadratic duplicate-attribute check, RUSTSEC-2026-0195 `NsReader` namespace memory growth) and `resvg` 0.49 for the `png` feature (drops the unmaintained `rustybuzz`/`ttf-parser`). XML output is unchanged.
