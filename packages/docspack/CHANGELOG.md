# @bpmnkit/docspack

## 1.3.4

### Patch Changes

- 5f1d59a: Engine: `maxProcessInstances` (10,000) and `maxElementActivations` (500,000) in `EngineOptions` bound the instances and element activations that follow from one started instance; past them the instance fails. reebe: call activities nest at most 1,000 deep, then an incident. Compiled process `serve`: state-changing requests from another browser origin get 403. Studio: a run in the browser simulates requests that use secrets.
- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.
- 5f1d59a: Stricter handling of document content in output. Form HTML components and template descriptions keep formatting only (no scripts, frames, form controls or positioning), and documentation links must be http(s). `bpmnkit-md` output paths written in a document must be relative `.svg` paths inside the working directory, the Markdown file's directory or `--out-dir`. DI colours must be plain colours. ASCII output drops terminal control characters. Large or unfinished Markdown and HTML input is scanned in linear time.

## 1.3.3

### Patch Changes

- 1ce4bd7: Index the `bpmnkit worker wasm` CLI reference and the CLI 2.0 install instructions.

## 1.3.2

### Patch Changes

- b638979: The Node CLI is now `@bpmnkit/cli-legacy` (bin `bpmnkit-legacy`), the fallback behind the native `bpmnkit` binary that `@bpmnkit/cli` 2.0 installs. Help text, docs and examples say `bpmnkit`; `casen` is an alias. `@bpmnkit/cli-sdk` exports `BpmnkitPlugin` (`CasenPlugin` stays as an alias), and `@bpmnkit/create-bpmnkit-plugin` is the new name of the plugin scaffolder.

## 1.3.1

### Patch Changes

- e57db77: The docs pack includes the new deploy gate guide (API, error format, placeholders, opt-outs, every entry point) and the updated CLI, AI and agent-card pages.

## 1.3.0

### Minor Changes

- 1ab40d0: Agent cards: `casen agent-card bpmn|dmn|form` prints a ~1–1.5k-token cheat sheet per file type (runnable create/export/edit/validate script, top options, traps). The cards are also docs pages, ranked first in `@bpmnkit/docspack`, whose `llms.txt` now opens with a "Start here" entry (new `docspack.startHere` build option). `casen skills install` adds `/dmn` and `/form`.

### Patch Changes

- f6cc4ac: Camunda 8.10 is now the default target: the BPMN builder stamps `executionPlatformVersion` `8.10.0` (was `8.9.0`), the form builder `8.10.0` (was `8.7.0`), the DMN builders `8.10.0` (was `8.5.0`) and the Camunda 7 migration `8.10.0` (was `8.8.0`). `.executionPlatformVersion("8.8.0")` and the migration's `executionPlatformVersion` option still override it. The agent cards no longer warn that 8.10 is not the default.

## 1.2.2

### Patch Changes

- 1ecde83: Zeebe coverage and agent edits.
  - `@bpmnkit/core`:
    - The builder now covers call-activity I/O mappings and variable propagation, multi-instance on every task type, execution and task listeners, user-task form keys, external references and embedded forms, and conditional events.
    - `applyBpmnOperations` update patches set user-task assignment, schedule, priority, properties and message correlation keys; an empty string clears a value.
    - `getZeebeExtensions` now reads everything the writer emits.
    - `applyTemplates` takes `omitDefaults`.
    - Annotations inside sub-processes get diagram shapes.
    - Multi-instance `completionCondition` is no longer dropped.
  - `@bpmnkit/proxy`: the MCP `update_element` tool applies these patches and reports unknown or misplaced keys.
  - `@bpmnkit/docspack`: `bpmnkit-docs` works in a fresh source checkout, and recipe pages are added.
  - `@bpmnkit/plugins`: the BPMN config panel handles user tasks that use a form key or an external reference.

## 1.2.1

### Patch Changes

- fbd45f8: Deploying to Camunda 8 SaaS works again.
  - `@bpmnkit/profiles`: `clusterApiUrl(baseUrl, path)` joins a profile's base URL and an API path, with or without `/v2` on the base URL. `casen deploy deploy --target camunda8`, the proxy's worker daemon, its webhook, timer and file-watch triggers, run-history re-runs and the MCP deploy all use it. Before, they added `/v2` to base URLs that already end in it (every profile `casen profile import` writes), so they called `/v2/v2/…` and failed.
  - `@bpmnkit/api`: multipart operations take their body. `resource.createDeployment(form)`, `document.createDocument(form, query?)` and `document.createDocuments(form, query?)` take a `FormData` and send it as is. Before, they took no body and sent an empty request, which the cluster rejects; code that called them must now pass the files.
  - `@bpmnkit/api`: search queries have their `filter` and `sort`, and search results have their `items`. The types used to drop the properties a schema adds to its `allOf` members, so `searchProcessInstances({ filter })` did not type-check and needed a cast.
  - `@bpmnkit/cli`: `casen resource create-deployment <file...>`, `casen document create <file>` and `casen document create-2 <file...>` upload the files they are given.
  - Docs: the quick start, the Camunda 8 deployment guide and the `@bpmnkit/api` page use the real API (they called `client.process.deploy`, which does not exist, against the Console API URL) and show the CLI path from a Hub credentials file to a running instance. The READMEs list the CLI's real commands: `casen profile add`, `casen deploy <file>` and `casen instances list` do not exist.
  - `@bpmnkit/api`: the XML endpoints return the XML. `processDefinition.getProcessDefinitionXML(key)` resolves to `string | undefined` (undefined when the definition has no XML), `getDecisionDefinitionXML` and `getDecisionRequirementsXML` to `string`. They were typed `Promise<void>` and parsed the XML as JSON, which threw.
  - `@bpmnkit/cli`: a string result (process XML, resource content) prints as is in table output, so `casen pd get-x-m-l <key> > order.bpmn` writes the file.
  - `@bpmnkit/proxy`: the timer trigger is removed. Camunda 8 and Reebe fire timer start events themselves, so it started a second instance of each. The file-watch trigger now finds its `watchPath` service tasks: it read process XML by ID and as JSON, so it never found any.

## 1.2.0

### Minor Changes

- 276b8db: Search: a chunk's tags now count as a field of their own, scored after the prose instead of saturated into it, so the page a tag names (`incidents`) ranks above pages that only mention its words. Filler words of a question (`should`, `need`, `happen`, `my`) no longer count towards a match. On the Camunda pack, 17 of 18 eval questions now find their answer in the returned chunks, up from 15.

## 1.1.1

### Patch Changes

- 4d8207c: The repository moved to github.com/bpmnkit/bpmnkit. Republished so each package's `repository`, `bugs` and `homepage` metadata and its npm provenance point at the new repository.

## 1.1.0

### Minor Changes

- bf2d38d: Better ranking. A line repeated in at least 5% of a pack's chunks no longer counts towards a match: API digest metadata such as `Consistency: eventual.` had made "consistency" almost unsearchable. Sections merged into one chunk now keep their headings as tags. `ask` lists the next five matches by id, and `ask <chunk-id>` returns that one chunk. `answer()` returns them as `more`.

## 1.0.1

### Patch Changes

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

### Patch Changes

- 0ba6ef6: Index the new Stability and Versioning page.

  `docs/getting-started/stability` states the contract each package takes on at 1.0.0: that
  public API is what the `exports` entry points export minus `@internal`, how type-level changes
  are graded in each direction, and — the part no general semver policy covers — that a change to
  generated BPMN is breaking when it moves `semanticHash` and not when it only moves the bytes.

  The pack grows from 191 to 198 chunks.

## 0.0.6

### Patch Changes

- 191d4d2: Discover a vendor's second pack. The docspack spec names one pack per npm scope, `@<vendor>/docspack`, so `@bpmnkit/camunda-docspack` was published, documented and never found — every `--pack @bpmnkit/camunda-docspack` command answered `No documentation matches`, which reads as an answer rather than a failure. `discoverPacks` now reads `@<vendor>/<name>-docspack` as well: still a pure name check, still inside a scope the vendor owns, still no registry call.

  `--pack` naming a package that is not installed is now an error listing the packages that are, in both the CLI and `search()`. An empty result meant "the documentation does not cover this", which is a different claim and the wrong one to hand a model.

  `--pack` also narrows before the index is built rather than after. Indexing reads every chunk of every pack off disk, so a question scoped to one pack no longer pays for the others — roughly 150ms against 650ms with both packs installed.

## 0.0.5

### Patch Changes

- 677e58a: Add `@bpmnkit/camunda-docspack`: the Camunda 8.10 documentation — best practices, the BPMN and FEEL references, engine concepts and 227 Orchestration Cluster API operations — as an offline docspack pack, searchable with `bpmnkit-docs ask`. Embedded BPMN diagrams are rendered as text flow descriptions rather than dropped, and links are rewritten to absolute `docs.camunda.io` URLs. Licensed CC BY-SA 3.0, as ShareAlike requires for an adaptation of camunda-docs.

  `@bpmnkit/docspack`: a chunk's heading trail no longer keeps an empty level when a short preamble is merged into the section after it (`Title —  — Section`).

## 0.0.4

### Patch Changes

- 9d412da: Coordinated release of every published package

  `@bpmnkit/core` carries fixes that have been on `main` since the last release but never
  shipped — `compactify()`/`expand()` keeping `<bpmn:documentation>` through the operations
  API (#150) among them, which is still reported as reproducing because the newest artifact
  on npm predates the fix. Bumping every publishable package releases the workspace as one
  set, so no consumer resolves a core that a sibling package was never built against.

  Nothing here changes behaviour beyond what each package's own changesets describe.

## 0.0.3

### Patch Changes

- f990c94: Documentation moved from `docs.bpmnkit.com` to `bpmnkit.com/docs`.
  - `astro-shared`: `SITE.docsUrl` is now `https://bpmnkit.com/docs`.
  - `docspack`: the pack is built from `apps/landing/src/content/docs` with
    `siteUrl: https://bpmnkit.com/docs`, and each chunk's `Source:` link no longer ends in a
    trailing slash — the site serves extensionless URLs without one.
  - `plugins`: the command palette's default `docsBaseUrl` and its doc paths follow the new URLs.

- 00a65f5: Rebuilt the pack against the corrected round-trip documentation.

  The docs claimed "the parser preserves all attributes, extensions, and vendor-specific
  elements", which 11 of 12 measured blueprints contradicted, and the parsing example used
  `definitions.rootElements` rather than `definitions.processes`. `concepts.md`, `guides/ai.md`
  and `packages/core.md` now state what survives and what is dropped, and the chunks agents
  retrieve say the same.

## 0.0.2

### Patch Changes

- 1c5e32d: New `@bpmnkit/docspack` package: the BPMN Kit documentation shipped as an offline, version-locked [docspack](https://docspack.dev/spec) package, with a `bpmnkit-docs` CLI so an AI agent can search it without a server or a network call.
