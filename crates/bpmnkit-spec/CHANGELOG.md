# @crates/bpmnkit-spec

## 0.11.0

## 0.10.0

## 0.9.1

### Patch Changes

- deea32f: Four DMN TCK cases now match (#365): `list replace(list, position, newItem)` and `list replace(list, match, newItem)` exist (1-based, negative positions count from the end, an out-of-range position is null); `range("[18..21]")` parses a range string, so it equals the `[18..21]` literal and works as an `in` test (`2 in range("[1..3]")`), takes FEEL-literal endpoints (`1e3`, `-5`) and treats an open null or omitted end as unbounded (`1000 in range("[1..null)")`), in both engines; and subtracting two date-times resolves named zones to real offsets, so `@"2021-01-02T10:10:10@Europe/Paris" - @"2021-01-01T10:10:10@Asia/Dhaka"` is `P1DT5H` (and is null when one side is local).

## 0.9.0

## 0.8.0

## 0.7.2

## 0.7.1

## 0.7.0

## 0.6.1

## 0.6.0

## 0.5.0

## 0.4.0

## 0.3.0

## 0.2.1

### Patch Changes

- 4d89511: Releases are now driven by Changesets; the .crate no longer can pick up package.json.

  Security: `quick-xml` 0.41 (was 0.36; RUSTSEC-2026-0194 quadratic duplicate-attribute check, RUSTSEC-2026-0195 `NsReader` namespace memory growth) and `resvg` 0.49 for the `png` feature (drops the unmaintained `rustybuzz`/`ttf-parser`). XML output is unchanged.
