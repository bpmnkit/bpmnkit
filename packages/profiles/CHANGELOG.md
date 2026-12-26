# @bpmnkit/profiles

## 0.2.2

### Patch Changes

- 072001d: Calls to a cluster, the npm registry and Turnstile end after a time limit, so a server that never answers cannot hold a worker or a command. `worker start` runs npm without a shell. The hosted sites send security headers.

## 0.2.1

### Patch Changes

- 5f1d59a: Long and unusual documents read, validate, lay out and diff in near-linear time. FEEL: context entries and names are own entries only (`toString` works as a key), and nested filters, far-apart exponents and distinct values of long lists are fast. SVG export takes only plain colours from the diagram. Markdown docs and generated types escape names fully. Engine: decision ids and variable names match as text. Profiles: any name is safe to store, and the invalid-store error no longer quotes the file.
- 054686f: Engine runs sequential paths of 5 000+ elements (no stack overflow past ~700). Editor `V`/`H` tool keys work; the dead `Ctrl+E` help row is gone. API client never replays a sent POST/PATCH on 5xx or timeout, reads `Retry-After` from the header, and errors read `<status> <title>: <detail> (<METHOD> <path>)`. Lint plugin: the chip opens a problems list with `onSelect`, F8 / Shift+F8 step through problems. CLI: `deploy <file>` works, lazier command loading. Profiles: the no-profile hint names `bpmnkit reebe`.
- Updated dependencies [5f1d59a]
- Updated dependencies [054686f]
  - @bpmnkit/api@1.1.1

## 0.2.0

### Minor Changes

- b638979: The profile store moves to the `bpmnkit` config directory. A store that only exists under `casen` is copied (not moved) on first use and marked `migrated_from`; if the copy fails, the old directory is used.

## 0.1.0

### Minor Changes

- fbd45f8: Deploying to Camunda 8 SaaS works again.
  - `@bpmnkit/profiles`: `clusterApiUrl(baseUrl, path)` joins a profile's base URL and an API path, with or without `/v2` on the base URL. `casen deploy deploy --target camunda8`, the proxy's worker daemon, its webhook, timer and file-watch triggers, run-history re-runs and the MCP deploy all use it. Before, they added `/v2` to base URLs that already end in it (every profile `casen profile import` writes), so they called `/v2/v2/…` and failed.
  - `@bpmnkit/api`: multipart operations take their body. `resource.createDeployment(form)`, `document.createDocument(form, query?)` and `document.createDocuments(form, query?)` take a `FormData` and send it as is. Before, they took no body and sent an empty request, which the cluster rejects; code that called them must now pass the files.
  - `@bpmnkit/api`: search queries have their `filter` and `sort`, and search results have their `items`. The types used to drop the properties a schema adds to its `allOf` members, so `searchProcessInstances({ filter })` did not type-check and needed a cast.
  - `@bpmnkit/cli`: `casen resource create-deployment <file...>`, `casen document create <file>` and `casen document create-2 <file...>` upload the files they are given.
  - Docs: the quick start, the Camunda 8 deployment guide and the `@bpmnkit/api` page use the real API (they called `client.process.deploy`, which does not exist, against the Console API URL) and show the CLI path from a Hub credentials file to a running instance. The READMEs list the CLI's real commands: `casen profile add`, `casen deploy <file>` and `casen instances list` do not exist.
  - `@bpmnkit/api`: the XML endpoints return the XML. `processDefinition.getProcessDefinitionXML(key)` resolves to `string | undefined` (undefined when the definition has no XML), `getDecisionDefinitionXML` and `getDecisionRequirementsXML` to `string`. They were typed `Promise<void>` and parsed the XML as JSON, which threw.
  - `@bpmnkit/cli`: a string result (process XML, resource content) prints as is in table output, so `casen pd get-x-m-l <key> > order.bpmn` writes the file.
  - `@bpmnkit/proxy`: the timer trigger is removed. Camunda 8 and Reebe fire timer start events themselves, so it started a second instance of each. The file-watch trigger now finds its `watchPath` service tasks: it read process XML by ID and as JSON, so it never found any.

### Patch Changes

- Updated dependencies [fbd45f8]
  - @bpmnkit/api@1.1.0

## 0.0.22

### Patch Changes

- 4d8207c: The repository moved to github.com/bpmnkit/bpmnkit. Republished so each package's `repository`, `bugs` and `homepage` metadata and its npm provenance point at the new repository.
- Updated dependencies [4d8207c]
  - @bpmnkit/api@1.0.2

## 0.0.21

### Patch Changes

- 56ad670: Each README now shows the package's product tier (Core, Tools or Experimental) and what that tier promises. The `@bpmnkit/reebe-wasm` README and description say that Reebe is a dev/test engine, not for production: a clean-room implementation of the Zeebe API, not affiliated with Camunda.
- 56ad670: A profile store that is not valid JSON (or not a JSON object) now raises an error that names the file, instead of being read as empty — the next save used to overwrite every profile in it. A store with missing keys (`profiles`, `active`, `meta`) is read with those keys empty instead of throwing a `TypeError`.
- 56ad670: The profile store (`config.json`), which holds client secrets and passwords, is now written readable by its owner only (`0600`, in a `0700` directory on first creation). A store written by an earlier release is tightened the next time it is saved.

  Deleting a profile now deletes its metadata too, so a new profile saved under the same name no longer inherits the old description, tags and creation date.

  `getAuthHeader` caches OAuth2 tokens per token URL, client id, audience and scope instead of per client id alone, so two profiles that share a client id — one cluster's Zeebe and Operate audiences, or two clusters behind one identity provider — no longer receive each other's token.

- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
  - @bpmnkit/api@1.0.1

## 0.0.20

### Patch Changes

- 0ba6ef6: Depend on sibling packages by caret range instead of an exact version.

  Every internal dependency was `workspace:*`, which publishes as an **exact** pin —
  `@bpmnkit/plugins` depended on `@bpmnkit/core` at exactly `0.4.0`, not `^0.4.0`. In a
  lockstep 0.x that is invisible. It stops being invisible the moment two BPMN Kit
  packages in one dependency tree disagree about which version of a third they want: npm
  and pnpm both satisfy that by installing **two copies**, and a second copy of
  `@bpmnkit/core` is not a duplicate of the first. Class identity, `instanceof`, module-level
  registries and TypeScript's structural-but-nominal-at-the-boundary types all quietly stop
  matching across the seam.

  `workspace:^` publishes `^0.4.0`, so a consumer resolves one copy. The change has to land
  before 1.0.0 rather than with it: widening a published range is itself a change to every
  manifest, and doing it as part of the 1.0 tag would mean the first stable release is also
  the one that moves everyone's dependency graph.

  The private apps in the workspace keep `workspace:*`. They are never published, so the
  range has no consumer to reach.

- Updated dependencies [0ba6ef6]
  - @bpmnkit/api@1.0.0

## 0.0.19

### Patch Changes

- 9d412da: Coordinated release of every published package

  `@bpmnkit/core` carries fixes that have been on `main` since the last release but never
  shipped — `compactify()`/`expand()` keeping `<bpmn:documentation>` through the operations
  API (#150) among them, which is still reported as reproducing because the newest artifact
  on npm predates the fix. Bumping every publishable package releases the workspace as one
  set, so no consumer resolves a core that a sibling package was never built against.

  Nothing here changes behaviour beyond what each package's own changesets describe.

- Updated dependencies [9d412da]
  - @bpmnkit/api@0.0.21

## 0.0.18

### Patch Changes

- 9cd1942: Improvements around AI integration
- Updated dependencies [9cd1942]
  - @bpmnkit/api@0.0.20

## 0.0.17

### Patch Changes

- dcf850a: Improvements
- d6d1860: Several bugfixes and feature implementations
- Updated dependencies [dcf850a]
- Updated dependencies [d6d1860]
  - @bpmnkit/api@0.0.19

## 0.0.16

### Patch Changes

- [#89](https://github.com/bpmnkit/monorepo/pull/89) [`d576e97`](https://github.com/bpmnkit/monorepo/commit/d576e97736b9056c7e6c8cbac585957dc4cd297c) Thanks [@urbanisierung](https://github.com/urbanisierung)! - docs

- Updated dependencies [[`d576e97`](https://github.com/bpmnkit/monorepo/commit/d576e97736b9056c7e6c8cbac585957dc4cd297c)]:
  - @bpmnkit/api@0.0.18

## 0.0.15

### Patch Changes

- [#81](https://github.com/bpmnkit/monorepo/pull/81) [`d79affd`](https://github.com/bpmnkit/monorepo/commit/d79affda9b61f5edc400e00b23c54ab037f9ce40) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

- Updated dependencies [[`d79affd`](https://github.com/bpmnkit/monorepo/commit/d79affda9b61f5edc400e00b23c54ab037f9ce40)]:
  - @bpmnkit/api@0.0.17

## 0.0.14

### Patch Changes

- [`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Minor fixes.

- Updated dependencies [[`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2)]:
  - @bpmnkit/api@0.0.16

## 0.0.13

### Patch Changes

- [#76](https://github.com/bpmnkit/monorepo/pull/76) [`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

- Updated dependencies [[`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af)]:
  - @bpmnkit/api@0.0.15

## 0.0.12

### Patch Changes

- [#74](https://github.com/bpmnkit/monorepo/pull/74) [`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Test suites, simulation mode, improved reebe-wasm

- Updated dependencies [[`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08)]:
  - @bpmnkit/api@0.0.14

## 0.0.11

### Patch Changes

- [#65](https://github.com/bpmnkit/monorepo/pull/65) [`58adc33`](https://github.com/bpmnkit/monorepo/commit/58adc33d1818367a68c27cc02aabec7e68aca002) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Profile improvements

## 0.0.10

### Patch Changes

- [#53](https://github.com/bpmnkit/monorepo/pull/53) [`e9c16e0`](https://github.com/bpmnkit/monorepo/commit/e9c16e0e8f1d786feb10293a8abb2489846402db) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Introduction of CLI plugins, support for more services.

- Updated dependencies [[`e9c16e0`](https://github.com/bpmnkit/monorepo/commit/e9c16e0e8f1d786feb10293a8abb2489846402db)]:
  - @bpmnkit/api@0.0.13

## 0.0.9

### Patch Changes

- [#47](https://github.com/bpmnkit/monorepo/pull/47) [`89e73af`](https://github.com/bpmnkit/monorepo/commit/89e73af16532adb580a338eb8e4996d29b361283) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design, AI, OpenAPI

- Updated dependencies [[`89e73af`](https://github.com/bpmnkit/monorepo/commit/89e73af16532adb580a338eb8e4996d29b361283)]:
  - @bpmnkit/api@0.0.12

## 0.0.8

### Patch Changes

- [#44](https://github.com/bpmnkit/monorepo/pull/44) [`da36cc5`](https://github.com/bpmnkit/monorepo/commit/da36cc54f36abaf0bebd686d4996d516037fd36b) Thanks [@urbanisierung](https://github.com/urbanisierung)! - New logo

- Updated dependencies [[`da36cc5`](https://github.com/bpmnkit/monorepo/commit/da36cc54f36abaf0bebd686d4996d516037fd36b)]:
  - @bpmnkit/api@0.0.11

## 0.0.7

### Patch Changes

- [#42](https://github.com/bpmnkit/monorepo/pull/42) [`adb60ed`](https://github.com/bpmnkit/monorepo/commit/adb60ed90f675b3565edb7d82d937acce518c837) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Proper README

- Updated dependencies [[`adb60ed`](https://github.com/bpmnkit/monorepo/commit/adb60ed90f675b3565edb7d82d937acce518c837)]:
  - @bpmnkit/api@0.0.10

## 0.0.6

### Patch Changes

- [#39](https://github.com/bpmnkit/monorepo/pull/39) [`0b7e74b`](https://github.com/bpmnkit/monorepo/commit/0b7e74ba66e35ef5361ac35dccf695f4f0671d6a) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Renamed from @bpmn-sdk/_ to @bpmnkit/_. Update your imports.

- Updated dependencies [[`0b7e74b`](https://github.com/bpmnkit/monorepo/commit/0b7e74ba66e35ef5361ac35dccf695f4f0671d6a)]:
  - @bpmnkit/api@0.0.9

## 0.0.5

### Patch Changes

- [#34](https://github.com/bpmnkit/monorepo/pull/34) [`a918a93`](https://github.com/bpmnkit/monorepo/commit/a918a93d3d57f69c93c963da1b2710a3467a1b19) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Design changes

- Updated dependencies [[`a918a93`](https://github.com/bpmnkit/monorepo/commit/a918a93d3d57f69c93c963da1b2710a3467a1b19)]:
  - @bpmnkit/api@0.0.8

## 0.0.4

### Patch Changes

- [#32](https://github.com/bpmnkit/monorepo/pull/32) [`1120205`](https://github.com/bpmnkit/monorepo/commit/11202057baaf25f9a29c9a3a90b1f1f1fc002b64) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate and CLI improvements

- Updated dependencies [[`1120205`](https://github.com/bpmnkit/monorepo/commit/11202057baaf25f9a29c9a3a90b1f1f1fc002b64)]:
  - @bpmnkit/api@0.0.7

## 0.0.3

### Patch Changes

- [#30](https://github.com/bpmnkit/monorepo/pull/30) [`42ddd02`](https://github.com/bpmnkit/monorepo/commit/42ddd0255759ce35a14533cbc7667542ba9dac2e) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Operate, CLI, api

- Updated dependencies [[`42ddd02`](https://github.com/bpmnkit/monorepo/commit/42ddd0255759ce35a14533cbc7667542ba9dac2e)]:
  - @bpmnkit/api@0.0.6

## 0.0.2

### Patch Changes

- [#28](https://github.com/bpmnkit/monorepo/pull/28) [`42455c0`](https://github.com/bpmnkit/monorepo/commit/42455c00033f3526a5cffdd0f68b973a5d556fec) Thanks [@urbanisierung](https://github.com/urbanisierung)! - SDK improvements, operate, editor UX improvements

- Updated dependencies [[`42455c0`](https://github.com/bpmnkit/monorepo/commit/42455c00033f3526a5cffdd0f68b973a5d556fec)]:
  - @bpmnkit/api@0.0.5
