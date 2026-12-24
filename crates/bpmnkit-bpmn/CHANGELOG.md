# @crates/bpmnkit-bpmn

## 0.11.0

### Minor Changes

- 5f1d59a: Document input is bounded and checked: nesting depth, value sizes and scan times have limits, long documents are processed in near-linear time, and values written to generated code, SVG and HTML are validated.

## 0.10.0

## 0.9.1

## 0.9.0

## 0.8.0

## 0.7.2

## 0.7.1

## 0.7.0

## 0.6.1

## 0.6.0

## 0.5.0

### Patch Changes

- 3582cc4: Lanes and pools: write support and round-trip fixes (Flowable Modeler files included).

## 0.4.0

## 0.3.0

## 0.2.1

### Patch Changes

- 4d89511: Releases are now driven by Changesets; the .crate no longer can pick up package.json.

  Security: `quick-xml` 0.41 (was 0.36; RUSTSEC-2026-0194 quadratic duplicate-attribute check, RUSTSEC-2026-0195 `NsReader` namespace memory growth) and `resvg` 0.49 for the `png` feature (drops the unmaintained `rustybuzz`/`ttf-parser`). XML output is unchanged.
