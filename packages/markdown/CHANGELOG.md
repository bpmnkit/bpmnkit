# @bpmnkit/markdown

## 0.2.1

### Patch Changes

- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.
- 5f1d59a: Stricter handling of document content in output. Form HTML components and template descriptions keep formatting only (no scripts, frames, form controls or positioning), and documentation links must be http(s). `bpmnkit-md` output paths written in a document must be relative `.svg` paths inside the working directory, the Markdown file's directory or `--out-dir`. DI colours must be plain colours. ASCII output drops terminal control characters. Large or unfinished Markdown and HTML input is scanned in linear time.
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
- Updated dependencies [5f1d59a]
  - @bpmnkit/core@1.19.0

## 0.2.0

### Minor Changes

- 1a7b461: Render `bpmnkit-text` fences (BPMN Kit Text) to static SVG; parse problems fail the render.

## 0.1.2

### Patch Changes

- e57db77: A `bpmn-compact` / `bpmn-json` block that would not deploy on Camunda 8 (a service task without a job type, a message without a key) renders again: drawing a sketch is not a deployment, so it expands without the deploy gate.
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [e57db77]
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [d2c39e6]
- Updated dependencies [e57db77]
- Updated dependencies [e57db77]
  - @bpmnkit/core@1.10.0

## 0.1.1

### Patch Changes

- 4d8207c: The repository moved to github.com/bpmnkit/bpmnkit. Republished so each package's `repository`, `bugs` and `homepage` metadata and its npm provenance point at the new repository.
- Updated dependencies [4d8207c]
  - @bpmnkit/core@1.4.1

## 0.1.0

### Minor Changes

- 56ad670: New package: real BPMN diagrams in Markdown. Fenced ` ```bpmn ` (BPMN 2.0 XML, laid out
  automatically when it has no DI) and ` ```bpmn-compact ` / ` ```bpmn-json ` (compact JSON) blocks
  render to inline SVG at build time — themed from the page's `--bpmnkit-*` tokens or the reader's
  colour scheme, labelled for screen readers with the process name and its steps, and drawn as a
  readable error box instead of breaking the build when a block does not parse.

  One function, `renderBpmnBlock()`, with thin adapters over it: `remarkBpmn` (Astro, Docusaurus,
  Next.js MDX — it emits hast, so MDX renders it too), `markdownItBpmn` (VitePress),
  `renderBpmnInHtml` for plain HTML pipelines, and the `bpmnkit-md` CLI, which pre-renders the
  blocks of a README to committed SVG files between markers, idempotently, with `--check` for CI.
  No dependencies beyond `@bpmnkit/core`.

### Patch Changes

- 56ad670: Each README now shows the package's product tier (Core, Tools or Experimental) and what that tier promises. The `@bpmnkit/reebe-wasm` README and description say that Reebe is a dev/test engine, not for production: a clean-room implementation of the Zeebe API, not affiliated with Camunda.
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
- Updated dependencies [56ad670]
  - @bpmnkit/core@1.1.0
