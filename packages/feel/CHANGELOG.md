# @bpmnkit/feel

## 2.1.2

### Patch Changes

- 5f1d59a: Long and unusual documents read, validate, lay out and diff in near-linear time. FEEL: context entries and names are own entries only (`toString` works as a key), and nested filters, far-apart exponents and distinct values of long lists are fast. SVG export takes only plain colours from the diagram. Markdown docs and generated types escape names fully. Engine: decision ids and variable names match as text. Profiles: any name is safe to store, and the invalid-store error no longer quotes the file.
- 5f1d59a: Limits far above real processes. Engine: `maxCallDepth` (default 1,000) and `maxLoopInstances` (default 100,000) in `EngineOptions`; an instance past them fails with an error that names the limit. FEEL: `for`/`some`/`every` values that lead to no combination count towards the iteration limit, and numbers with an exponent beyond ±13,000 print in short form. Process text: at most 10,000 flows are drawn in place of flows into boundary events.
- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.

## 2.1.1

### Patch Changes

- b8999e6: A `{` in a regex that does not start a counted repetition (`{}`, `{,2}`, `a{a}`) makes `matches`, `replace` and `extract` return null, as in Java and the Rust twin; whitespace inside `{ 2 , 3 }` is ignored. Days-time duration seconds are now split, added and subtracted exactly: `string(76.542 * @"PT36H")` is `P114DT19H30M43.2S`, and time/date-time differences and time shifts keep fractional seconds exact.
- d323491: `list contains` compares lists, contexts and dates by value, like `index of` and the Rust evaluator: `list contains([[1]], [1])` is now `true` (was `false`).
- 8711af9: `sum([])` (and `sum()`) now returns null, as DMN 1.5 (Table 75) and Camunda 8 do, instead of 0. `sum([0])` is still 0.
- deea32f: Four DMN TCK cases now match (#365): `list replace(list, position, newItem)` and `list replace(list, match, newItem)` exist (1-based, negative positions count from the end, an out-of-range position is null); `range("[18..21]")` parses a range string, so it equals the `[18..21]` literal and works as an `in` test (`2 in range("[1..3]")`), takes FEEL-literal endpoints (`1e3`, `-5`) and treats an open null or omitted end as unbounded (`1000 in range("[1..null)")`), in both engines; and subtracting two date-times resolves named zones to real offsets, so `@"2021-01-02T10:10:10@Europe/Paris" - @"2021-01-01T10:10:10@Asia/Dhaka"` is `P1DT5H` (and is null when one side is local).

## 2.1.0

### Minor Changes

- d9376af: Ranges and `for` / `some` / `every` stop at 1,000,000 items (`MAX_ITERATIONS`); past it the expression is null instead of running for minutes. Rust reports a new `WarningKind::IterationLimitExceeded` (`ITERATION_LIMIT_EXCEEDED`). Camunda has no such bound.

### Patch Changes

- 159cc21: `date and time + duration` keeps fractional seconds exact: `@"2023-12-31T23:59:59" + 0.001 * @"P1D"` is `2024-01-01T00:01:25.4`, not `…25.40000009536743`. The fraction was added at epoch magnitude, where float64 keeps only about 1e-7 s; it is now added apart and rounded to nanoseconds.
- 2622741: `extract` with an empty match no longer splits a surrogate pair; a `]` right after `[` or `[^` is a literal (so `[]` is an invalid pattern, as in Java); a scaled years-months duration past i64 months is null; dates and date-times before year 1 no longer come out 400 years early.

## 2.0.0

### Major Changes

- 5639dcd: FEEL numbers are DMN Decimal128 (34 significant digits, rounded half to even, Java `BigDecimal` semantics as in Camunda 8), not float64 (#320). `0.1 + 0.2 = 0.3` is now `true`, `100 * 1.1` is `110.0`, `1 / 3` has 34 digits and integers past 2^53 stay exact.

  Breaking changes:
  - A number in a FEEL value is a `FeelNumber`, never a JS `number`: `evaluate` returns one, list and context results hold them, and the `number` AST node's `value` is one. Use `toJs(value)` for plain JS data (every `FeelNumber` becomes the nearest JS number, deeply), or `FeelNumber#toNumber()` / `toString()`.
  - `FeelValue` no longer includes `number`. Code that builds FEEL values by hand (functions passed in `vars`, custom `FeelFunction`s) must return `FeelNumber`s; `fromJs(value)` converts plain JS data.
  - `string()` keeps a number's scale (`string(1.50)` is `"1.50"`, `string(decimal(1, 2))` is `"1.00"`), and the rounding functions round with Java's `setScale`.
  - `10 ** 400` and rounding at scales past float64's range now give exact numbers instead of `null`.

  `evaluate` and `evaluateUnaryTests` still accept plain JS numbers (and bigints) in `vars` and as the input, deeply inside arrays and objects. New exports: `FeelNumber`, `isFeelNumber`, `RoundingMode`, `toJs`, `fromJs`, `formatFeelValue` (prints a value with nested numbers exact).

## 1.1.4

### Patch Changes

- e7cde10: FEEL: TS and Rust agree on context equality (key sets and kind), decimal modulo, huge-scale rounding, fractional `substring` start, `sublist`/time integer args, `index of` and list positions.

## 1.1.3

### Patch Changes

- 65901c8: `formatFeel` keeps the parentheses the printed text needs, so formatting a parsed expression no longer changes its value or breaks re-parsing (`(1 + 2) * 3`, `x in (1, 2)`, …). New Rust `bpmnkit_feel::format()` (and `Expression::format()`, `UnaryTests::format()`) gives the same output.

## 1.1.2

### Patch Changes

- d2c39e6: FEEL fixes found by differential fuzzing against the Rust twin: `**` returns `null` instead of `NaN` or `Infinity` (`(-8) ** (1/3)`, `10 ** 400`), as do `exp()` overflow and scaling a duration by zero; a list never equals a context (`[] in [{}]` was `true`); `decimal()` with a scale past ±300 rounds instead of returning its input (`decimal(1, -301)` is `0`); scaling a years-and-months duration gives whole months, rounded half away from zero (`@"P1Y2M" * 0.1` is `P1M`, not `P1.4M`); `union()` and `distinct values()` drop repeated dates, lists and contexts; `count`, `sum`, `product`, `mean`, `median`, `stddev`, `mode`, `all`, `any`, `min` and `max` no longer unwrap a one-item list of lists twice (`sum([[1, 2]])` is `null`, `count([[1, 2]])` is `1`, as the DMN spec has it); a long `for` no longer slows down quadratically when its body does not read `partial`.

## 1.1.1

### Patch Changes

- 4d8207c: The repository moved to github.com/bpmnkit/bpmnkit. Republished so each package's `repository`, `bugs` and `homepage` metadata and its npm provenance point at the new repository.

## 1.1.0

### Minor Changes

- 56ad670: Camunda 8's FEEL built-ins, and a parity suite against Camunda's documentation.
  - New built-ins from Camunda's engine: `assert`, `is empty`, `partition`, `duplicate values`,
    `is blank`, `trim`, `extract`, `uuid`, `to base64`, `from base64`, `to json`, `from json`,
    `fromAi`, and `date and time(value, timezone)`, which moves an instant to another zone's
    clock.
  - **Behaviour change:** `last day of month` now returns the date of the month's last day, as
    Camunda defines it. It used to return the day number, so `last day of month(date("2022-10-01"))`
    was `31` and is now `date("2022-10-31")`. Use `last day of month(d).day` for the number.
  - `time + duration`, `time - duration`, `time - time` and `duration / duration` evaluate instead
    of returning `null`.
  - `time("T23:59:00")` and date-times in Java's `+02:00[Europe/Berlin]` form parse.
  - `overlaps before` and `overlaps after` no longer report an overlap where ranges only touch at
    an open end, following DMN's definition. Two more DMN TCK cases pass: 1,941 of 2,053.
  - The package matches 375 of the 378 runnable examples in Camunda 8's FEEL documentation;
    `tests/camunda-parity.test.ts` checks them and lists the three differences with reasons.

### Patch Changes

- 56ad670: A boolean literal in a unary test now compares with a boolean input, as Camunda documents ("the input value is equal to that value"): the input entry `true` no longer matches `false`, and `false` now matches `false`. Tests that read `?` are unchanged. A variable named like a built-in (`count`, `sum`) now resolves to the variable; calls such as `count(xs)` still reach the built-in.
- 56ad670: Descriptions and READMEs now say what each package does, with the numbers that back it.
  - `@bpmnkit/feel` states its conformance — 1,939 of the DMN TCK's 2,053 FEEL cases (94.4%) —
    instead of calling itself complete.
  - `@bpmnkit/engine` is described as a simulator for tests and demos, and its README lists the
    elements it executes and the ones it completes without their semantics.
  - `@bpmnkit/plugins` counts its 34 plugins and documents the seven the README left out.
  - `@bpmnkit/cli` declares `mcpName`, so `casen proxy mcp` can be listed in the MCP Registry.
  - `@bpmnkit/astro-shared`'s `Seo` component loads Cloudflare Web Analytics when a build sets
    `PUBLIC_CF_WEB_ANALYTICS_TOKEN`, and nothing otherwise.
  - The desktop app is named BPMN Kit, ships icons for every platform, finds its bundled AI
    server on Windows, and builds again: the proxy-rs build script still filtered on the
    pre-rename `@bpmn-sdk/proxy` package. Installers are attached to GitHub Releases.
  - The VS Code extension is packaged on every release and attached to GitHub Releases, and
    published to the Visual Studio Marketplace and Open VSX once their tokens are configured.

- 56ad670: Each README now shows the package's product tier (Core, Tools or Experimental) and what that tier promises. The `@bpmnkit/reebe-wasm` README and description say that Reebe is a dev/test engine, not for production: a clean-room implementation of the Zeebe API, not affiliated with Camunda.

## 1.0.0

### Major Changes

- 0ba6ef6: **1.0.0.** These twelve packages now carry the stability promise at
  https://bpmnkit.com/docs/getting-started/stability.

  A 1.0.0 is not a rewrite, it is a commitment: from here, `^1` means an upgrade will not move
  your code, and anything that would — a removed export, a narrowed return type, a generated
  document whose `semanticHash` shifts for the same input — waits for a 2.0.

  The bar was three things: a test suite that would catch the package's own breakage, a
  documentation page, and an API worth defending for a year. Twelve of the twenty-six published
  packages clear it. The other fourteen stay on 0.x deliberately — most are short of the first
  two conditions, and the rest are worked examples, scaffolders or generated builds with no API
  of their own to freeze. Joining later costs nothing, since 0.x → 1.0 breaks no one, so the bar
  was applied strictly rather than generously.

  Membership is not only prose: it lives in `STABLE` in `scripts/published-packages.mjs`, and
  `check-packages.mjs` enforces both directions — nothing on the list may lack tests or a
  documentation page, and nothing at 1.0.0 or above may be missing from the list. `api-surface.json`
  records every export of every package in the set, and CI fails a pull request that removes or
  renames one without saying so.

  ### Breaking
  - **`@bpmnkit/core`** — `BuildOptions.strict` is removed. It had been a deprecated alias for
    `explicitJoins` since that option was renamed; rename the call and the behaviour is
    identical. Deliberately taken now rather than carried into 1.0, where it would have been
    stuck until a 2.0. (`applyBpmnOperations`' unrelated `strict` option is untouched.)

  ### Fixed
  - **`@bpmnkit/core`** — parse failures now throw `ParseError`, as the package has always
    documented. They threw a bare `Error` at 35 of the 36 throw sites across the BPMN, DMN and
    Form parsers, so the `if (err instanceof ParseError)` branch `errors.ts` tells callers to
    write never ran. Additive: `ParseError extends BpmnSdkError extends Error`, so code that
    caught `Error` is unaffected and the documented check starts working.
  - **`@bpmnkit/feel`** — the README's Quick Start could not run. `evaluate` takes an
    `EvalContext` (`{ vars }`), not a bare object; `highlightFeel` returns an HTML string rather
    than tokens to iterate; `formatFeel` takes a parsed node, not source text; `annotate` returns
    classified tokens, not an AST; and `ParseError` is `{ message, start, end }`. Four of eight
    rows in its API table were wrong.

  ### Added
  - **`@bpmnkit/feel`** — `builtinNames()` and `getBuiltin()` are exported, so an editor can
    enumerate the 88 built-in functions without reaching into `dist/`.
  - Documentation pages for `@bpmnkit/plugins`, `@bpmnkit/feel`, `@bpmnkit/connectors` and
    `@bpmnkit/ascii`, which had none.
  - `engines.node` on every package in the set; only two declared one before.

## 0.1.0

### Minor Changes

- c8ceaaa: FEEL conformance: 1,939 of the DMN TCK's 2,053 FEEL cases, up from 1,282

  The package was compared expression by expression against `@bpmn-io/feelin`, and then
  against the DMN TCK itself, which now runs from a dmn-tck checkout via
  `pnpm --filter @bpmnkit/feel tck` and weekly in CI.

  **This release changes what existing expressions evaluate to.** Where the package was
  wrong, it was usually wrong by answering confidently rather than by failing, so expect
  results to move:
  - String literals decode every escape FEEL defines. `"a\nb"` was the six characters
    `a`, `\`, `n`, `b` and is now a string with a newline in it. Only `\"` and `\\` were
    decoded before.
  - Named arguments bind by parameter name instead of by the order they were written, so
    `replace(replacement: "x", pattern: "b", input: "abc")` is `"axc"` rather than `"x"`.
    An argument name the built-in does not declare is now null.
  - `and` and `or` follow DMN's ternary logic: a non-boolean operand leaves the result
    unknown, so `true and 123` is null where it was true. Equality across two different
    types is null, so `false = 0` is null where it was false. A condition that used to
    come back true or false may now come back null, which an engine reads as not true.
  - Numeric built-ins no longer coerce their arguments, so `sqrt("4")` is null; `number()`
    is the way to convert. Calling a built-in with an argument count no signature accepts
    is null rather than quietly ignoring the extras.
  - `**` is left-associative, as FEEL specifies for every infix operator, so `2 ** 3 ** 2`
    is 64 rather than 512.
  - `date()` and `time()` reject values no calendar or clock has, and adding months clamps
    the day: `date("2020-01-31") + duration("P1M")` is 2020-02-29, not a February 31st.
  - `string(null)` is null rather than the text "null", `count(null)` is null, and
    `string()` renders lists and contexts.

  What the package could not do before, and now can: `in` takes a unary test
  (`1 in <= 10`, `10 in (1, < 5, >= 10)`); `is()` exists; context entries see the entries
  before them (`{a: 1, b: a + 1}`); `for`/`some`/`every` take a range domain
  (`for i in 1..3`), each binding's domain sees the bindings to its left, and the body sees
  the results so far as `partial`; a function-valued expression can be invoked
  (`{f: function(a) a}.f(1)`); a filter condition sees a context element's entries
  (`[{a: 1}, {a: 2}][a >= 2]`); time zones resolve to the offset they are on that day;
  and names are not limited to ASCII.

  Two additions to the API:
  - `parseExpression(input, { names })` and `parseUnaryTests(input, { names })` take the
    names in scope, so a variable called `total order amount` parses as one name rather
    than three. Without it, only multi-word built-in names are recognized, as before.
  - A `call-expr` AST node represents invoking a function-valued expression. Code that
    switches exhaustively over `FeelNode["kind"]` needs a case for it; `@bpmnkit/core`'s
    FEEL identifier extractor has one.

  The 114 TCK cases that remain are listed in the package's `tests/tck.test.ts` with the
  reason each is held back. The largest groups belong to the decision model rather than the
  expression language — typeRef coercion and external Java functions — followed by XPath
  regular expression features V8 does not have. Numbers are compared to a relative 1e-9:
  DMN specifies decimal arithmetic to 34 significant digits and this package computes in
  float64, which is a deliberate trade for its parse-and-evaluate speed.

## 0.0.21

### Patch Changes

- 9d412da: Coordinated release of every published package

  `@bpmnkit/core` carries fixes that have been on `main` since the last release but never
  shipped — `compactify()`/`expand()` keeping `<bpmn:documentation>` through the operations
  API (#150) among them, which is still reported as reproducing because the newest artifact
  on npm predates the fix. Bumping every publishable package releases the workspace as one
  set, so no consumer resolves a core that a sibling package was never built against.

  Nothing here changes behaviour beyond what each package's own changesets describe.

## 0.0.20

### Patch Changes

- 9cd1942: Improvements around AI integration

## 0.0.19

### Patch Changes

- dcf850a: Improvements
- d6d1860: Several bugfixes and feature implementations

## 0.0.18

### Patch Changes

- [#89](https://github.com/bpmnkit/monorepo/pull/89) [`d576e97`](https://github.com/bpmnkit/monorepo/commit/d576e97736b9056c7e6c8cbac585957dc4cd297c) Thanks [@urbanisierung](https://github.com/urbanisierung)! - docs

## 0.0.17

### Patch Changes

- [#81](https://github.com/bpmnkit/monorepo/pull/81) [`d79affd`](https://github.com/bpmnkit/monorepo/commit/d79affda9b61f5edc400e00b23c54ab037f9ce40) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

## 0.0.16

### Patch Changes

- [`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Minor fixes.

## 0.0.15

### Patch Changes

- [#76](https://github.com/bpmnkit/monorepo/pull/76) [`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

## 0.0.14

### Patch Changes

- [#74](https://github.com/bpmnkit/monorepo/pull/74) [`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Test suites, simulation mode, improved reebe-wasm

## 0.0.13

### Patch Changes

- [#53](https://github.com/bpmnkit/monorepo/pull/53) [`e9c16e0`](https://github.com/bpmnkit/monorepo/commit/e9c16e0e8f1d786feb10293a8abb2489846402db) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Introduction of CLI plugins, support for more services.

## 0.0.12

### Patch Changes

- [#47](https://github.com/bpmnkit/monorepo/pull/47) [`89e73af`](https://github.com/bpmnkit/monorepo/commit/89e73af16532adb580a338eb8e4996d29b361283) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design, AI, OpenAPI

## 0.0.11

### Patch Changes

- [#44](https://github.com/bpmnkit/monorepo/pull/44) [`da36cc5`](https://github.com/bpmnkit/monorepo/commit/da36cc54f36abaf0bebd686d4996d516037fd36b) Thanks [@urbanisierung](https://github.com/urbanisierung)! - New logo

## 0.0.10

### Patch Changes

- [#42](https://github.com/bpmnkit/monorepo/pull/42) [`adb60ed`](https://github.com/bpmnkit/monorepo/commit/adb60ed90f675b3565edb7d82d937acce518c837) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Proper README

## 0.0.9

### Patch Changes

- [#39](https://github.com/bpmnkit/monorepo/pull/39) [`0b7e74b`](https://github.com/bpmnkit/monorepo/commit/0b7e74ba66e35ef5361ac35dccf695f4f0671d6a) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Renamed from @bpmn-sdk/_ to @bpmnkit/_. Update your imports.

## 0.0.8

### Patch Changes

- [#34](https://github.com/bpmnkit/monorepo/pull/34) [`a918a93`](https://github.com/bpmnkit/monorepo/commit/a918a93d3d57f69c93c963da1b2710a3467a1b19) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design changes

## 0.0.7

### Patch Changes

- [#32](https://github.com/bpmnkit/monorepo/pull/32) [`1120205`](https://github.com/bpmnkit/monorepo/commit/11202057baaf25f9a29c9a3a90b1f1f1fc002b64) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate and CLI improvements

## 0.0.6

### Patch Changes

- [#30](https://github.com/bpmnkit/monorepo/pull/30) [`42ddd02`](https://github.com/bpmnkit/monorepo/commit/42ddd0255759ce35a14533cbc7667542ba9dac2e) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate, CLI, api

## 0.0.5

### Patch Changes

- [#28](https://github.com/bpmnkit/monorepo/pull/28) [`42455c0`](https://github.com/bpmnkit/monorepo/commit/42455c00033f3526a5cffdd0f68b973a5d556fec) Thanks [@urbanisierung](https://github.com/urbanisierung)! - SDK improvements, operate, editor UX improvements

## 0.0.4

### Patch Changes

- [#26](https://github.com/bpmnkit/monorepo/pull/26) [`454f119`](https://github.com/bpmnkit/monorepo/commit/454f1192d919ad0397f2e1d2f24de5acb1a38156) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Docs, Logo, AI improvements

## 0.0.3

### Patch Changes

- [`ee1610b`](https://github.com/bpmnkit/monorepo/commit/ee1610b2c310e8ae9e063632a53479656309920a) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Fix package.json

## 0.0.2

### Patch Changes

- [#22](https://github.com/bpmnkit/monorepo/pull/22) [`7470bd9`](https://github.com/bpmnkit/monorepo/commit/7470bd92c37b13ab9895a784ae667e933aa4b072) Thanks [@urbanisierung](https://github.com/urbanisierung)! - First ready features.
