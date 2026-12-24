# @crates/bpmnkit-feel

## 0.11.0

### Minor Changes

- 5f1d59a: Document input is bounded and checked: nesting depth, value sizes and scan times have limits, long documents are processed in near-linear time, and values written to generated code, SVG and HTML are validated.

### Patch Changes

- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.

## 0.10.0

## 0.9.1

### Patch Changes

- 8711af9: `sum([])` (and `sum()`) now returns null, as DMN 1.5 (Table 75) and Camunda 8 do, instead of 0. `sum([0])` is still 0.
- deea32f: Four DMN TCK cases now match (#365): `list replace(list, position, newItem)` and `list replace(list, match, newItem)` exist (1-based, negative positions count from the end, an out-of-range position is null); `range("[18..21]")` parses a range string, so it equals the `[18..21]` literal and works as an `in` test (`2 in range("[1..3]")`), takes FEEL-literal endpoints (`1e3`, `-5`) and treats an open null or omitted end as unbounded (`1000 in range("[1..null)")`), in both engines; and subtracting two date-times resolves named zones to real offsets, so `@"2021-01-02T10:10:10@Europe/Paris" - @"2021-01-01T10:10:10@Asia/Dhaka"` is `P1DT5H` (and is null when one side is local).

## 0.9.0

### Minor Changes

- d9376af: Ranges and `for` / `some` / `every` stop at 1,000,000 items (`MAX_ITERATIONS`); past it the expression is null instead of running for minutes. Rust reports a new `WarningKind::IterationLimitExceeded` (`ITERATION_LIMIT_EXCEEDED`). Camunda has no such bound.

### Patch Changes

- 159cc21: Rounding looks at every dropped digit, as `BigDecimal` does: `decimal(850.01, -2)` is `900` (was `800`), `decimal(0.2501, 1)` is `0.3`, `round half down(8.5001, 0)` is `9`, and a 34-digit result just past a tie rounds up (`1 + 0.00000000000000000000000000000000050001`). `fastnum`'s `rescale` decided half-even/half-down from the first dropped digit alone; it now only truncates.

## 0.8.0

### Minor Changes

- 5639dcd: FEEL numbers are DMN Decimal128 (34 significant digits, rounded half to even, Java `BigDecimal` semantics as in Camunda 8) instead of `rust_decimal`'s 28 digits (#320). Breaking: `Value::Number` holds the crate's own `bpmnkit_feel::Decimal` (a `fastnum::D256` wrapper), not `rust_decimal::Decimal`. `string()` keeps a number's scale, and `10 ** 400` or `exp(-67)` are numbers instead of `null` or `0`. The workspace MSRV rises from 1.85 to 1.94 (`fastnum` needs it).

## 0.7.2

## 0.7.1

## 0.7.0

## 0.6.1

### Patch Changes

- e7cde10: FEEL: TS and Rust agree on context equality (key sets and kind), decimal modulo, huge-scale rounding, fractional `substring` start, `sublist`/time integer args, `index of` and list positions.

## 0.6.0

## 0.5.0

### Minor Changes

- 65901c8: `formatFeel` keeps the parentheses the printed text needs, so formatting a parsed expression no longer changes its value or breaks re-parsing (`(1 + 2) * 3`, `x in (1, 2)`, …). New Rust `bpmnkit_feel::format()` (and `Expression::format()`, `UnaryTests::format()`) gives the same output.

## 0.4.0

## 0.3.0

## 0.2.1

### Patch Changes

- 4d89511: Releases are now driven by Changesets; the .crate no longer can pick up package.json.

  Security: `quick-xml` 0.41 (was 0.36; RUSTSEC-2026-0194 quadratic duplicate-attribute check, RUSTSEC-2026-0195 `NsReader` namespace memory growth) and `resvg` 0.49 for the `png` feature (drops the unmaintained `rustybuzz`/`ttf-parser`). XML output is unchanged.
