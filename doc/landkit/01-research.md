# landkit — round 1: prior-art research

Date: 2026-12-12. Scope: tools that describe a system landscape as text or as a model, their
viewers, their agent surface, plus layout options for a Rust core and what makes a DSL easy for an
LLM to write. No design decisions here; section 9 lists takeaways for round 2.

**landkit in one line:** text DSL (`A -> B`, growing to systems, containers, features, owners,
data flows) → Rust parser/validator/query/CLI (+ WASM) → auto-rendered viewer; agents are the
primary author and reader; BPMN processes and tasks (bpmnkit) link to systems and features.

**Evidence level.** Gathered by four research subagents from vendor docs and search results on
2026-12-12. `(u)` = unverified: from model memory, a third-party page, or a page that could not be
fetched. Star counts, bundle sizes and prices are indicative only. Sources: section 10.

## 1. Landscape at a glance

| Tool | Form | Model ≠ views | Typed kinds | Nesting | Layout | Agent surface | Licence |
|---|---|---|---|---|---|---|---|
| LikeC4 | custom DSL (`.c4`) | yes | user-defined | any depth | Graphviz dot (WASM) + manual snapshots | CLI `validate --json`, JSON export, MCP (22 read tools) | MIT |
| Structurizr DSL | custom DSL | yes | fixed C4 (+ archetypes) | C4 levels | dagre `(u)` / Graphviz on export; manual in JSON | official MCP (validate/parse/inspect/export), workspace JSON | Apache-2.0 (consolidated `structurizr/structurizr` repo, verified); paid server use `(u)` |
| D2 | custom DSL | no (diagram only) | no (shapes, classes) | containers | dagre, ELK, TALA (MPL-2.0 since D2 0.9, Sept 2026) | located errors, `d2 fmt`, third-party MCP; no CLI model export found, Go packages only `(u)` | MPL-2.0 |
| Mermaid C4 | macro syntax | no | C4 macros | boundaries | position by statement order | native render in GitHub etc.; no model | MIT |
| Mermaid `architecture-beta` | line syntax | no | group/service/junction | groups | fcose (seeded) | same as above | MIT |
| C4-PlantUML | macros | no | C4 macros | boundaries | Graphviz + manual `Rel_D`/`Lay_*` hints | none; errors rendered into image `(u)` | PlantUML GPL (LGPL/Apache/EPL/MIT builds exist), macros MIT |
| Backstage catalog | YAML, one entity each | inventory only | fixed 7 kinds | Domain > System > Component | auto (graph plugin) | REST JSON, schema at ingest, MCP actions backend | Apache-2.0 |
| ArchiMate / Archi | XML (GUI authored) | yes (viewpoints) | ~60 elements, 11 relations | layers | manual | none (jArchi scripts) | spec free to read; Archi MIT |
| Ilograph | YAML | yes (perspectives) | no | resource tree | auto, closed | public spec; no official MCP (community docs/validation MCP exists) | proprietary |
| IcePanel | SaaS database | yes | C4-ish objects | levels | manual + assist | REST, official remote MCP (paid) | proprietary |
| CALM (FINOS) | JSON + JSON Schema | partly | node types, 4 relation types | composed-of / deployed-in | ELK in CALM Studio | CLI validate/diff/docify/`init-ai`, hub MCP (experimental) | Apache-2.0 |

## 2. LikeC4 (closest prior art; study in detail)

"Architecture as code". Inspired by C4 and Structurizr DSL, but kinds, notation and nesting depth
are user-defined. TypeScript monorepo, Langium grammar (`packages/language-server/src/like-c4.langium`), ~6.5k stars, MIT. All `.c4` /
`.likec4` files in a workspace merge into one model.

### 2.1 Model concepts

| Concept | Facts |
|---|---|
| `specification` | `element <kind>` (default title/technology/notation/tags/`style{}`); `relationship <kind>` (line, color, technology, `multiple`); `tag <name>` (optional colour); `color <name> <hex>` → full palette (fill, stroke, text, edge) derived from one base colour |
| `model` | `id = kind 'Title' { … }`, any depth. FQN = dotted path (`cloud.backend.api`). Sibling ids unique; no dots, no leading digit |
| Element props | title, description, technology, tags (`#tag`), `metadata {}` (string, bool, string[]; repeated keys merge), `link` (URL or relative path + label), `style {}` |
| Relations | `a -> b 'label'`, `a -[kind]-> b`, sourceless form inside an element block (`-> x`), tags and props on relations |
| `extend` | add tags, links, metadata, children, relations to an element from another file (by FQN) |
| `views` | element view (`view`, `view of X`, `view v extends w`), dynamic view, deployment view (exact keyword not confirmed `(u)`) |
| deployment | separate model: `specification { deploymentNode environment }`, `deployment { environment prod { zone eu { instanceOf cloud.api } } }` |
| `global` | `predicateGroup`, `dynamicPredicateGroup`, `style`, `styleGroup`; used as `global predicate X` / `global style X` |
| multi-project | `--project`, `list-projects`; config `likec4.config.json` / `.likec4rc` / `.ts|.js` (name, title, include, exclude, styles, manualLayouts, implicitViews, …) |

### 2.2 DSL samples

```likec4
specification {
  element actor { style { shape person } }
  element system
  element component
  element queue { style { shape queue } }
  relationship async { technology 'Kafka'  line dotted }
  tag deprecated
  color brand #3b82f6
}
model {
  customer = actor 'Customer'
  cloud = system 'Cloud' {
    backend = system 'Backend' {
      api = component 'API' { technology 'Node'  metadata { version '2.1.0' }  link https://wiki/api }
      emails = queue 'Emails'
    }
    ui = component 'UI'
  }
  customer -> cloud.ui 'opens in browser'
  cloud.ui -> cloud.backend.api 'POST'
  cloud.backend.api -[async]-> cloud.backend.emails
}
views {
  view index { include *  autoLayout LeftRight 120 110 }
  view of cloud.backend {
    include *, cloud.ui
    include cloud.backend.* where kind is component and tag is not #deprecated
    include customer -> cloud with { title 'uses' }
    exclude cloud.ui
    rank same { cloud.backend.api, cloud.backend.emails }
    style cloud.backend.* { color amber }
  }
  dynamic view signin {
    customer -> cloud.ui 'opens'
    cloud.ui -> cloud.backend.api 'POST /login'
    cloud.ui <- cloud.backend.api 'JSON'
  }
}
```

### 2.3 Views and predicates

- Wildcards: `*`, `x.*` (children), `x.**` (descendants), `x._` (children only if related).
- Relation predicates: `a -> b`, `a <-> b`, `-> b`, `a ->`, `* -[kind]-> b`.
- Filters: `where kind|tag|metadata.k is …`, `source.` / `target.` prefixes, `and/or/not`.
- Overrides: `with { color, title, navigateTo view }`. `group 'label' { … }` draws a visual box.
- Order matters: `exclude` only removes what was included before it.
- `view of X` scopes names and makes the view the default drill-down target of X. Unscoped
  `include *` = top-level elements only. `extends` chains inherit predicates and styles.
- Dynamic views: ordered steps, `<-` replies, experimental `parallel/alt/opt/loop`, per-step notes
  and `navigateTo`, `variant sequence` (leaf elements only). No `exclude`.

### 2.4 Layout

- Graphviz `dot`, compiled to WASM by default (`@likec4/layouts` → `@hpcc-js/wasm-graphviz`); `--use-dot`
  for the system binary. Edges are the Graphviz b-spline points drawn as beziers. Defaults: direction
  TopBottom, nodeSep 110, rankSep 120. Sequence views use a separate layouter.
- `autoLayout <TopBottom|BottomTop|LeftRight|RightLeft> [rankSep] [nodeSep]`; `routing ortho|spline`;
  `rank same|min|max|source|sink { … }`.
- Manual layout: drag nodes and edge control points in the web editor or VS Code; saved as a
  snapshot `<viewId>.likec4.snap` (JSON5) in `.likec4/`. `likec4 validate` reports **layout drift** (view
  changed after its manual layout was saved). Open bug: `gen react` ignores manual layouts (#2553).
- v1.60 adds a "Graph" mode: leaf elements as circles in a physics simulation, no compounds.
- The need for manual snapshots and the drift check signals that auto layout alone is not stable
  enough across edits (inference).

### 2.5 Viewer and aesthetics (what to match)

| Area | Detail |
|---|---|
| Palette | Named colours: `primary` (blue, default), `secondary`, `muted`, `amber`, `blue`, `gray`, `green`, `indigo`, `red`, `sky`, `slate`. Each is a coordinated set (fill, stroke, text, edge). Custom colour → same derivation |
| Shapes | rectangle, component, storage, cylinder, browser, mobile, person, queue, bucket, document, agent |
| Card anatomy | icon + title (bold), technology line (small), description (muted, wraps). Kind shown via notation/legend. Size, padding, text size scales xs–xl; `sizing fixed` |
| Icons | URL, file, bundled packs (`aws:`, `azure:`, `gcp:`, `tech:`, `bootstrap:`, `md:`); position and colour settable |
| Compound nodes | nested translucent boxes with title in the top-left; border dashed/dotted/solid/none; opacity; `muted` dims context elements |
| Edges | dashed by default, solid/dotted; arrowheads normal, onormal, diamond, odiamond, crow, vee, open, none; label on the edge; `multiple true` un-merges parallel relations |
| Interaction | pan/zoom; click element → drill down to its scoped view; back/forward; element details panel (props, links, metadata, relations in/out, views it appears in); relationship details; relationships browser with kind/tag filters; dynamic-view walkthrough (step by step, others dimmed); sequence variant; light/dark follows system |
| Search, focus mode, compare | search on `mod+k` (fuse.js), `enableFocusMode`, compare-with-manual-layout hook: confirmed in source. Walkthrough by that name not found `(u)` |
| Stack | React, `@xyflow/react` (nodes are HTML/DOM, edges SVG paths), Mantine, Panda CSS, `motion`, xstate, d3-force (graph mode). Font IBM Plex Sans Variable |
| Metrics | node sizes xs 180×100, sm 240×135, **md 320×180** (default), lg 420×234, xl 520×290; title weight 500, description 0.74×, technology 0.635× of title size; edge label 14 px, edge technology 11 px; radius 6 px; `primary` fill `#3b82f6` stroke `#2563eb`; `muted` fill `#64748b` stroke `#475569` |
| Embedding | React (`LikeC4View`, `ReactLikeC4`), web component, Vite plugin, static site (`build`, single-file option), playground |

Why it looks good (inference): a small curated style vocabulary so every diagram is uniform; one
derived palette per colour so contrast is always right; one accent plus `muted` for context; cards
with real typographic hierarchy instead of labelled boxes; layered layout with few crossings;
hierarchy shown by nesting rather than colour; consistent icon packs; drill-down keeps each view
small.

### 2.6 Tooling and MCP

| Area | Detail |
|---|---|
| CLI | `start/serve`, `build`, `export png|jpg|json|drawio|markdown`, `gen mermaid|dot|d2|plantuml|react|webcomponent|model`, `validate` (`--json`, layout drift), `format --check`, `diff list|apply|discard`, `safe-delete <el> --dry-run --json`, `lsp`, `mcp`, `list-icons` |
| Editors | VS Code (live preview with editing, completion, safe rename, hover), standalone LSP for Neovim/Zed/JetBrains/Emacs |
| Model API | `LikeC4.fromWorkspace` / `fromSource`; computed vs layouted model; `elementsOfKind`, `elementsWhere`, `element(id).incoming()`; typed codegen |
| MCP | stdio or streamable HTTP. 22 tools: `list-projects`, `read-project-summary`, `search-element`, `read-element`, `batch-read-elements`, `read-deployment`, `read-view`, `render-view`, `preview-view` (render DSL text without saving), `find-relationships`, `find-relationship-paths`, `query-graph`, `query-incomers-graph`, `query-outgoers-graph`, `query-by-metadata`, `query-by-tags`, `query-by-tag-pattern`, `subgraph-summary`, `element-diff`, `removal-impact`, `list-diffs`, `open-view` |

### 2.7 Weaknesses

- MCP is read-only; agents edit DSL text, then run `validate`. No idempotent mutation commands.
- Two steps before anything renders: model, then views. Views carry much of the token cost
  (predicates, styles, titles repeated).
- Layout: Graphviz reshuffles on small edits (no issue found; snapshots + drift check are
  circumstantial evidence) `(u)`; manual snapshots drift; PNG export needs
  Playwright.
- Node/TypeScript runtime everywhere; no single small binary.
- Behaviour is only "dynamic views". No process model; BPMN can only be a generic `link` or
  `metadata` value. No features/capabilities or ownership as first-class concepts (kinds and tags
  can emulate them, nothing validates them).
- Evidence on large-model performance is thin: issue #613 is about view-navigation frame rate, gives
  no model size, and was closed in 2024.

## 3. Structurizr DSL / C4

- **Model:** `workspace { model { … } views { … } }`. Fixed C4 kinds: person, softwareSystem,
  container, component; deployment environment/node/instance. Archetypes add user-named types with
  default tags and technology. Tags drive styles and filtered views.
- **Identifiers:** flat by default; `!identifiers hierarchical` scopes them. **No forward
  references**: an element must be declared before a relationship uses it.
- **Implied relationships:** `!impliedRelationships` lifts child relations to parents.
- **Views:** systemLandscape, systemContext, container, component, filtered, dynamic, deployment,
  custom, image. `autoLayout [tb|bt|lr|rl] rankSep nodeSep`.
- **Directives:** `!include`, `!docs`, `!adrs`, `!script` (Groovy/Kotlin/Ruby/JS), `!plugin` (Java).
- **Export:** PlantUML, C4-PlantUML, Mermaid, static site, PNG/SVG, workspace JSON (round trip,
  includes view geometry).
- **State 2026:** CLI repo archived Feb 2026; lite/cli/on-premises end of life, merged into one
  `structurizr/structurizr` tool. Local use free; server use needs a paid licence. Cloud service
  ends with no replacement (date from a third party `(u)`).
- **MCP (official):** validate, parse to JSON, inspect, export Mermaid/PlantUML, workspace CRUD on
  a server. Hosted at `mcp.structurizr.com`. Needs Java 21 or Docker.

```
workspace {
  !identifiers hierarchical
  model {
    u = person "User"
    shop = softwareSystem "Shop" {
      web = container "Web" "SPA" "React"
      db = container "DB" "" "Postgres" { tags "Db" }
      web -> db "reads/writes"
    }
    u -> shop.web "uses"
  }
  views {
    systemContext shop "ctx" { include * autoLayout lr }
    container shop "cont" { include * autoLayout }
  }
}
```

Agent view: relations are short, but positional string arguments (`"name" "description"
"technology"`) are easy to misorder; wrapper boilerplate is large; diffable; line-numbered errors
`(u)`. Weaknesses: Java runtime, C4 only, no forward references, flat landscape view, product
transition risk.

## 4. Diagram-only languages

### 4.1 D2

```d2
direction: right
users: Users { shape: person }
shop: Shop {
  web: Web
  db: DB { shape: cylinder }
  web -> db: reads
}
users -> shop.web: HTTPS
```

- A graph of shapes and connections; containers via braces or dotted keys; `classes` for style
  reuse; `vars`, imports, globs; boards (`layers`, `scenarios`, `steps`) for multiple views.
- Layout: dagre (default), ELK, TALA (built for architecture diagrams, closed/paid `(u)`).
- Tooling: Go binary, `d2 fmt` canonical formatter, `--watch`, located compile errors, themes,
  sketch mode, WASM JS bindings. Third-party MCP servers (`compile-d2`, `render-d2`).
- Lesson: the terse `a -> b: label` and `x: Label { … }` shapes are the best authoring ergonomics
  in the field, and a canonical formatter ships in the box. But there is no semantic model: no
  kinds, no queries, no validation beyond syntax, implicit node creation hides typos
  (`shop.wbe -> db` silently creates a node).

### 4.2 Mermaid

```mermaid
architecture-beta
  group api(cloud)[API]
  service db(database)[DB] in api
  service srv(server)[Server] in api
  db:L -- R:srv
```

- `flowchart` (`A --> B`): the syntax LLMs know best. Subgraphs, `classDef`. Layout dagre, ELK
  optional `(u)`. Breaks on special characters and reserved words.
- C4 diagrams: PlantUML-macro syntax (`Person()`, `System()`, `Rel()`), experimental; layout
  follows statement order; no tags, sprites or legend.
- `architecture-beta` (v11.1+): groups, services, junctions; edges name sides (`db:L -- R:srv`);
  fcose layout needs a `seed` to be stable; group ids can't be edge endpoints; ids must be declared
  before use.
- Lesson: reach (renders in GitHub, GitLab, Notion) makes Mermaid the right **export** target, not
  a model. Making the author pick edge sides is a layout leak into the source.

### 4.3 C4-PlantUML

```plantuml
@startuml
!include <C4/C4_Container>
Person(u, "User")
System_Boundary(s, "Shop") {
  Container(web, "Web", "React")
  ContainerDb(db, "DB", "Postgres")
}
Rel_D(web, db, "reads")
@enduml
```

- Macros over PlantUML components. Layout by Graphviz, fixed by hand with `Rel_U/D/L/R`, `Lay_*`,
  `LAYOUT_LEFT_RIGHT()`. Errors appear inside the rendered image `(u)`. Java + Graphviz runtime, GPL.
- Lesson: layout hints in the model source are fragile and interact; kind encoded in the macro name
  (`ContainerDb`, `System_Ext`) explodes the vocabulary.

## 5. Catalogs and enterprise-architecture models

### 5.1 Backstage software catalog

```yaml
apiVersion: backstage.io/v1alpha1
kind: Component
metadata: { name: checkout, annotations: { github.com/project-slug: org/checkout } }
spec:
  type: service
  lifecycle: production
  owner: group:payments
  system: orders
  providesApis: [orders-api]
  consumesApis: [payment-api]
  dependsOn: [resource:orders-db]
```

- Kinds: Component, API, Resource, System, Domain, Group, User (+ Location, Template; newer
  AI-related kinds). Hierarchy Domain > System > Component/API/Resource.
- Relations are typed pairs derived from spec fields: `ownedBy/ownerOf`, `dependsOn/dependencyOf`,
  `providesApi/apiProvidedBy`, `consumesApi/apiConsumedBy`, `partOf/hasPart`, `memberOf/hasMember`.
- `spec.owner` is required on most kinds; `lifecycle` is standard; annotations link to source,
  CI, docs.
- AI: MCP actions backend exposes plugin actions as tools; catalog can register MCP servers.
- Weaknesses: needs a running portal (Node, Postgres); ~10 lines of boilerplate per entity; an
  inventory, not an architecture narrative; no behaviour or process concept; flat relations.
- Lesson: a small closed kind set, **mandatory owner**, typed inverse relations and entity refs
  (`group:payments`) scale to thousands of entries and are easy to validate.

### 5.2 ArchiMate 3.x

| Layer | Elements (subset) |
|---|---|
| Strategy | Capability, Resource, Value Stream |
| Business | Actor, Role, **Process**, Function, Service, Object |
| Application | Component, **Service**, Interface, Function, Data Object |
| Technology | Node, System Software, Artifact |

Relationships: composition, aggregation, assignment, realization, serving, access, influence,
association, triggering, flow, specialization.

**How ArchiMate links process to system — the pattern landkit needs:**

```
Capability  ◄─realizes──  Business Process  ◄─serves──  Application Service  ◄─realizes──  Application Component  ◄─(runs on)── Node
                          Business Process  ─accesses─►  Business Object  ◄─realizes──  Data Object
```

- The **Application Service** is the indirection: the process uses a named service (≈ feature),
  not a component. Swapping the component leaves the process link intact.
- BPMN mapping (spec appendix): BPMN process ↔ business process, sequence flow ↔ triggering,
  lane ↔ role/actor. ArchiMate → BPMN is easy; the reverse loses detail. In practice the link
  stays at whole-process level, not per task.
- Weaknesses: ~60 element types and a relationship validity matrix; XML with GUIDs and diagram
  coordinates mixed in; GUI authored (Archi); noisy merges; no query language. High token cost.

### 5.3 Ilograph

```yaml
resources:
  - name: Web App
    children: [{ name: Checkout Service }, { name: Orders DB }]
perspectives:
  - name: Data Flow
    relations: [{ from: Web App, to: Checkout Service, label: places order }]
```

- One resource tree; many **perspectives** (each a lens with its own relations or a `sequence`);
  `contexts` (saved focus); `walkthrough` slides (`select`, `expand`, `highlight`, `hide`).
- Relations belong to a perspective, not to the model: "depends on", "data flow", "deploys to"
  are separate lenses over the same tree. No manual coordinates at all.
- Proprietary renderer; resources addressed by display name (ambiguity, rename breaks refs).
- Lesson: perspectives and guided walkthroughs are the strongest storytelling idea in the field.

### 5.4 IcePanel

- SaaS C4: model objects (actor, system, app, store, component), connections, diagrams as views,
  **flows** (step sequences over connections), tags, technology catalogue, domains, teams, versions.
- Official remote MCP (OAuth, paid plans): objects, connections, diagrams, flows, teams, tags.
- Not text, not in git, proprietary. Lesson: flows as named stories over the same model; "reality
  vs. draft" versions.

## 6. Agent-oriented architecture tooling (2025–2026)

| Tool | What agents get | Gap |
|---|---|---|
| LikeC4 MCP | 22 read/query tools over the resolved model, DSL preview, removal impact | no writes; Node runtime |
| Structurizr MCP | validate, parse to JSON, inspect, export | Java; C4 only |
| CALM (FINOS) | JSON Schema model (nodes; relationships connects/interacts/composed-of/deployed-in; flows; controls; interfaces), **patterns** (schemas that constrain or generate architectures), CLI `validate`, `diff`, `docify`, `init-ai` (writes agent instructions into the repo); adopters include Morgan Stanley | JSON is verbose to write; governance focus; viewer secondary; no BPMN |
| IcePanel MCP | read the SaaS model | closed, paid |
| Backstage MCP | catalog entities as tools | needs portal |
| D2 / Mermaid / draw.io / AWS-diagram MCP servers | render or validate a diagram | no queryable model |
| Eraser DiagramGPT etc. | prompt → picture | no model, no git `(u)` |

Winning pattern: **text model in git + validator CLI with JSON diagnostics + MCP over the resolved
model**. Nobody yet offers: writes through validated edit commands, token-budgeted reads, a single
static binary, or process links.

**BPMN ↔ architecture in industry:** SAP Signavio ↔ LeanIX (process fact sheets synced to
applications), GBTEC BIC ↔ LeanIX, Celonis ↔ LeanIX, Bizzdesign (ArchiMate beside BPMN). All SaaS,
GUI-managed, linked at whole-process level by shared ids. LikeC4 has `sync leanix` but no process
concept. No Camunda-native link to an architecture model was found (absence not proven).
**Task-level links (BPMN element id → system/feature) in plain text are an open niche.**

## 7. Layout options for a Rust core

Requirements: compound (nested) nodes, edges between any levels, edge labels, deterministic and
stable under small edits, runs in Rust and WASM, permissive licence.

| Option | Compound | Edge labels | Routing | Stable/deterministic | Size / runtime | Licence | Verdict |
|---|---|---|---|---|---|---|---|
| Own Rust layered (Sugiyama), recursive per container | yes (by design) | yes (label as dummy node) | polyline → orthogonal later | full control | tens of KB WASM | ours | **default engine** |
| elkjs (ELK layered) | best (`hierarchyHandling: INCLUDE_CHILDREN`), ports | yes | orthogonal, polyline, splines | deterministic; `considerModelOrder` | 1.46 MB JS, 447 KB gzip (0.13.0); JS only | EPL-2.0 | optional adapter / quality reference |
| Graphviz WASM (`@hpcc-js/wasm`; LikeC4's choice) | clusters (edge-to-cluster awkward) | yes | splines; ortho weak with labels | reshuffles on small edits `(u)` | 811 KB JS, wasm inlined (1.32.1) | wrapper Apache-2.0, Graphviz EPL-2.0 | not for core |
| `rust-sugiyama` | none documented | no | none (coordinates only) | yes | small | MIT | reference for phases |
| `layout-rs` (DOT → SVG) | none documented | basic | straight/bezier | yes | pure Rust | MIT | reference |
| dagre ports (`dagre`, `dagre-rs`) / dagre JS | weak (no edges to clusters) | yes | polyline | yes | small | MIT | no |
| libavoid-js (routing only) | n/a | no | strong orthogonal | yes | ~0.5–1 MB `(u)` | LGPL-2.1 | no (licence, size) |
| fcose / WebCoLa / force | fcose yes | weak | straight | seed-dependent, drifts | JS | MIT | no |
| TALA | good | yes | orthogonal-ish | — | Go, bundled in D2 ≥ 0.9 | MPL-2.0 (since Sept 2026) | no (Go; file-level copyleft) |
| `elk-layout` (openedges/elk-rs), other ELK ports | hierarchy support not confirmed `(u)` | yes | orthogonal | claims parity with Java ELK | pure Rust | **EPL-2.0 OR GPL-3.0-or-later** | no (licence vs MIT/Apache core) |

Rust ports of ELK exist (`elk-layout`, `elkrs`, `merman-elk-layered`, `d2-rs-elk`) but carry ELK's
EPL/GPL terms. `bpmnkit-layout` (crates/) is an own layered engine, but its layering and routing
modules take BPMN model types; only `orthogonal.rs` (geometry-only router) looks reusable.

**Own engine, effort estimate** (subagent estimate, not measured):

| Phase | Effort | Note |
|---|---|---|
| Cycle removal | 1–2 days | DFS/greedy; restore direction when routing |
| Layering | 1 day (longest path) → 1–2 weeks (network simplex) | start simple |
| Compound handling | recursive, inner first: days; global hierarchy-aware (ELK style): 3–6 weeks | recursive is stable and cacheable per subtree; cross-container edges are less optimal |
| Crossing minimisation | 1–2 weeks | barycentre/median sweeps, fixed tie-breaks |
| Coordinates (Brandes–Köpf) | 1 week | use the erratum version |
| Edge labels | 1 week | dummy node per label |
| Orthogonal routing | 2–4 weeks | channel routing; later phase |
| **Total** | useful v1 ≈ 3–4 weeks; ELK-level ≈ 2–3 months | |

**Stability techniques:** sort by stable id, never by hash order; `f64::total_cmp`; no RNG; seed the
crossing sweep with model (source) order so a small edit moves little; cache layout per container
subtree hash; optional constraint hints (direction per container, same-rank) kept in views, not in
the model; optional sidecar pins keyed by stable id, with stale ids reported by `check`.

## 8. What makes a DSL easy for LLMs

Evidence found (papers, 2024–2026):

| Finding | Source |
|---|---|
| JSON and YAML generate about equally well; XML is far worse | arXiv 2407.03387 |
| Validate-and-repair loops beat stricter constrained decoding; constrained decoding has coverage gaps and can hurt reasoning when applied from the first token | NeurIPS 2025 "Good-Enough Structured Generation"; arXiv 2501.10868; 2603.03305 |
| Grammar/tokenizer misalignment lowers accuracy; shipping an EBNF grammar helps (SynCode, XGrammar) | arXiv 2403.06988; 2403.01632; 2411.15100 |
| Very terse tabular formats (TOON) save 18–40 % tokens on reads but cost accuracy on generation; gains vanish on nested, non-uniform data | TOON README; arXiv 2603.03306; 2605.29676 |
| On PlantUML, strong models make almost no syntax errors; the errors are **relational** (wrong or missing links) | arXiv 2604.06683; 2404.11376 |
| Small models fail on unfamiliar DSLs as length grows | arXiv 2404.05499 |

Not found: a controlled comparison of D2/Mermaid/PlantUML error rates, or a study of "did you
mean" diagnostics for agents. Rules marked `(j)` are design judgement, to be measured.

| # | Rule | Basis |
|---|---|---|
| 1 | Look like what the model has seen: `a -> b: label`, `id: Label { … }`, `//` comments. No new sigils | 2404.05499, `(j)` |
| 2 | Braces, not significant indentation | `(j)` |
| 3 | One statement per line; no commas, no semicolons, quotes only where needed | `(j)` |
| 4 | Named properties (`tech: Postgres`), never positional string lists | Structurizr misorder risk `(j)` |
| 5 | Forward references allowed; undeclared ids are errors (no implicit nodes in strict mode) | D2 typo trap, Structurizr ordering pain |
| 6 | Stable human-readable ids (slugs), dotted FQNs; display names separate | diff, sidecar keys, BPMN links |
| 7 | Small closed vocabulary of kinds and relation verbs; extension by `kind`/`tag`, not new syntax | Backstage, ArchiMate overload |
| 8 | Semantic validation is the main value: errors are relational, so check refs, owners, orphans, cycles, dangling BPMN ids | 2604.06683 |
| 9 | Parser recovers and reports all errors in one pass, returns a partial model | repair-loop results |
| 10 | Diagnostics as JSON: `code`, `severity`, `file`, `line`, `col`, `end`, `message`, `hint`, `fix {range, text}`; "did you mean" by edit distance over declared ids | `(j)` |
| 11 | Canonical formatter (`fmt`, `fmt --check`) with stable ordering | D2, LikeC4 |
| 12 | Lossless JSON form of the resolved model (`export --json`), plus JSON Schema | Structurizr, CALM |
| 13 | Partial reads with a token budget: `show <id>`, `deps <id>`, `path a b`, `find`, `summary --depth 1` | LikeC4 MCP tool set |
| 14 | Idempotent edit commands (`add`, `connect`, `set`, `rename`, `remove --dry-run`) that validate before writing; whole-file writes still allowed | LikeC4 gap `(j)` |
| 15 | One-page cheat sheet with grammar (EBNF), three examples, error codes: `landkit help --llm`, `llms.txt`, repo `init-ai` | CALM `init-ai`, SynCode |
| 16 | Do not use XML; do not chase TOON-level terseness for authoring | 2407.03387, 2603.03306 |

To measure in a later round: tokens for one real landscape in landkit vs LikeC4 vs Structurizr vs
YAML vs JSON; syntax and relational error rate of 3 models over ~20 tasks with 0/1/2 repair rounds.

## 9. Takeaways for landkit

### Adopt

| From | What |
|---|---|
| D2 / Mermaid | `a -> b: label` core; `id: Label { … }` nesting; a one-line file is a valid landscape (no wrapper blocks) |
| LikeC4 | model ≠ views; user-definable kinds; dotted FQNs; tags + metadata + links; `view of X` with default drill-down; `where` predicates; derived colour palette, card anatomy, compound boxes, `muted` context, details panel, relationship browser, walkthrough; `validate --json`, `format --check`, `removal-impact`, `preview-view`; MCP query tool set |
| Structurizr | implied (lifted) relationships to parents; workspace JSON round trip; export to Mermaid/PlantUML/D2 |
| Backstage | mandatory-capable `owner`; `lifecycle`; typed entity refs; typed inverse relations; annotations to source repos |
| ArchiMate | capability → process → **service/feature** → component chain; relation semantics `serves` / `realizes` / `accesses` / `flow`, reduced to a handful of verbs |
| Ilograph | perspectives (lenses over one tree); walkthrough slides; zero manual coordinates as the default |
| IcePanel | flows as named stories; draft vs. current state |
| CALM | `init-ai`; `diff`; patterns as reusable constraints (later); JSON Schema for the model |
| ELK | model-order stability; hierarchy-aware layered layout as the quality bar |

### Avoid

- Wrapper boilerplate and a mandatory spec/model/views split before first render (LikeC4,
  Structurizr). Default view must exist with zero view code.
- Positional string arguments; kind encoded in macro names; declare-before-use ordering.
- Implicit node creation on typo (D2). Addressing by display name (Ilograph).
- Layout hints in the model (`Rel_D`, edge sides, `Lay_*`). Force-directed layout. Manual
  coordinates as the normal path; snapshots that drift.
- Large fixed vocabulary (ArchiMate) and per-entity boilerplate (Backstage YAML, CALM JSON), XML.
- JVM or Node as a hard runtime; headless browser for image export; GPL/EPL/LGPL in the core.
- A read-only agent surface. A viewer that needs a server.
- Predicate order semantics that surprise (`exclude` only after `include`); keep view rules
  declarative.

### Gaps to exploit

1. **BPMN linking, to task level.** No text tool does it. `process` and task refs by BPMN id →
   feature/system; lint both ways (task names unknown system; system unused by any process; BPMN id
   missing in the file); queries such as "which processes and tasks break if X is down", "which
   systems does process P touch". bpmnkit parses BPMN already, so ids can be verified, and service
   task metadata (job types, connectors) can seed links.
2. **Features/capabilities as first-class**, between system and process (ArchiMate's service
   indirection, without ArchiMate's weight). LikeC4 and C4 only have structure.
3. **Ownership as first-class and validated** (teams, people), queryable ("what does team T own,
   and which processes depend on it").
4. **Agent write path:** idempotent, validated edit commands and MCP mutation tools with dry-run
   and diff output. Nobody ships this.
5. **Token-budgeted reads:** summaries by depth, neighbourhood queries, `--max-tokens`, compact
   output mode. LikeC4 has summaries but no budgets.
6. **Deterministic, stable layout in Rust**, same result in CLI and browser (WASM), SVG export
   without a browser. Every competitor depends on Graphviz, dagre, ELK or manual positions.
7. **One static binary** (parser, validator, query, fmt, render, LSP, MCP) plus a WASM build for
   the viewer. Competitors need Node or Java.
8. **Progressive detail:** `A -> B` is a complete file; kinds, owners, features, data flows and
   views are added without restructuring. Others need ceremony up front.
9. **Diagnostics built for repair loops:** JSON, stable error codes, fix suggestions, all errors in
   one pass.
10. **Data flows as typed relations** (what data, classification) enabling queries like "where
    does customer PII go" — present only in heavy EA tools.
11. **Licensing and continuity:** Structurizr is in a commercial transition, IcePanel and Ilograph
    are closed; an MIT tool with a LikeC4-class viewer and importers (Structurizr DSL, LikeC4,
    Backstage YAML) can pick up users.

### Open questions for round 2

- Syntax: `id: Label { … }` (D2-like) vs `id = kind 'Label' { … }` (LikeC4-like) — measure tokens
  and error rate.
- Where relations live: in the model (LikeC4) vs per perspective (Ilograph) vs typed verbs with
  views filtering by verb.
- How the BPMN link is stored: in landkit files (refs to `file.bpmn#TaskId`), in BPMN extension
  elements, or both with a sync check.
- Layout: own engine from day one vs elkjs adapter for the first viewer; reuse of bpmnkit layout.
- Viewer stack inside bpmnkit (Preact + cascivo, brand tokens) while matching LikeC4's look.

## 10. Sources

LikeC4: likec4.dev (`/dsl/intro`, `/dsl/specification`, `/dsl/model`, `/dsl/relationships`,
`/dsl/extend`, `/dsl/styling`, `/dsl/views`, `/dsl/views/predicates`, `/dsl/views/layout`,
`/dsl/views/dynamic`, `/tooling/cli`, `/tooling/mcp`, `/tooling/vscode`, `/tooling/model-api`,
`/tooling/react`), github.com/likec4/likec4 (issues #613, #2553), playground.likec4.dev.

Structurizr: docs.structurizr.com (`/dsl/language`, `/dsl/identifiers`, `/dsl/faq`, `/export`,
`/ai/mcp`, `/eol`, `/products`), github.com/structurizr/cli.

D2: github.com/d2lang/d2, d2lang.com/tour/layers. Mermaid: mermaid.js.org/syntax/architecture.html,
mermaid.js.org/syntax/c4.html. PlantUML: github.com/plantuml-stdlib/C4-PlantUML,
plantuml.com/license, plantuml.com/elk.

Backstage: backstage.io/docs/features/software-catalog/well-known-relations,
backstage.io/docs/ai/ai-in-the-catalog,
developers.redhat.com/articles/2025/11/10/mcp-red-hat-developer-hub-chat-your-catalog.

ArchiMate: pubs.opengroup.org/architecture/archimate31-doc/apdxd.html,
pubs.opengroup.org/architecture/archimate31-exchange-file-format-guide,
bizzdesign.com/blog/combining-archimate-3-0-with-other-standards-bpmn.

Ilograph: ilograph.com/docs/spec. IcePanel: docs.icepanel.io/integrations/mcp-server.
CALM: calm.finos.org/working-with-calm/cli, calm.finos.org/calm-studio/adrs/use-elk-for-auto-layout,
infoq.com/news/2026/03/morgan-stanley-apis-mcp-calm, thoughtworks.com/radar (CALM).
BPMN ↔ EA: leanix.net (SAP Signavio integration), gbtec.com (BIC for LeanIX), docs.celonis.com
(LeanIX integration).

Layout: docs.rs/rust-sugiyama, github.com/xenon/layout-rs, docs.rs/dagre, github.com/kieler/elkjs,
npmjs.com/package/@likec4/layouts, lib.rs/crates/ascii-dag, jsr.io/@graphviz-pure/wasm.

LLM/DSL: arXiv 2407.03387, 2501.10868, 2403.06988, 2404.05499, 2403.01632, 2411.15100, 2603.03305,
2603.03306, 2605.29676, 2511.14967, 2404.11376, 2604.06683; nips.cc/virtual/2025/131662; TOON README.

## 11. Round-2 verification log (2026-12-12)

Checked against LICENSE files, package manifests and a clone of likec4 v1.61.1; corrections are
applied inline above.

- **Confirmed:** Mermaid MIT; Backstage, CALM, `structurizr/structurizr`, `@hpcc-js/wasm` Apache-2.0;
  Graphviz and elkjs EPL-2.0; D2 MPL-2.0; C4-PlantUML, `rust-sugiyama`, `layout-rs` MIT; libavoid-js
  LGPL-2.1; LikeC4 uses Langium, React Flow with HTML nodes, Graphviz WASM, `.likec4.snap` JSON5
  snapshots, 22 read-only MCP tools.
- **Corrected:** TALA is open source (MPL-2.0) since September 2026; Rust ELK ports exist
  (EPL/GPL); PlantUML has permissive builds; LikeC4 default direction is TopBottom; issue #613 is
  not a layout or model-size report.
- **Still `(u)`:** Structurizr browser layout engine and paid-server terms; D2 model export; LikeC4
  Graphviz instability on small edits, canvas background and edge colour, lifted relationships in
  compute-view; hierarchy support in `elk-layout`.
- **Effect on decisions:** none of the permissive options handles compound graphs, and the capable
  ones are EPL/GPL/MPL or JS-only, so the own-engine verdict in section 7 stands.
