# landkit — round 2: design

Date: 2026-12-12. Base: `01-research.md` (facts re-checked, see its section 11). This document
decides every open question. No code yet. Decisions were taken by the worker session without owner
input; each has its rationale, and section 12 lists what round 3 must measure or confirm.

**One line:** a `.land` text file (`A -> B` is a complete one) → Rust core (parse, check, query,
edit, fmt, layout, SVG) → one binary `landkit` (CLI + MCP) → a static HTML viewer. Agents read and
write through the same small language; BPMN processes and tasks link to systems and features.

## 1. Decisions

| # | Question | Decision | Why |
|---|---|---|---|
| D1 | File extension | `.land`; all `*.land` under the root merge into one model | short, unused by known tools, names the product |
| D2 | Configuration | none; optional `landscape { … }` statement in any file | zero files before first render; settings diff like the model |
| D3 | Statement form | `kind id "Title" { … }`, keyword first | the shape of `class X {}`, `message X {}`, HCL: first token decides the statement, so recovery is per line and `grep '^system '` works. One positional string only, so nothing to misorder |
| D4 | Relations | `a -> b: label { props }`; lists `a -> b, c`; chains `a -> b -> c`; sourceless `-> b` in a block | D2/Mermaid prior; fan-out without repeating the source |
| D5 | Properties | `key: value`, lists `[a, b]`, one per line or comma-separated in a one-line block | YAML/JSON-flow prior; brackets keep the comma unambiguous |
| D6 | Comments, strings | `#` comments (line start or after a space); `"…"` strings only | `//` would break bare URLs; `file.bpmn#Id` stays legal |
| D7 | Undeclared ids | sketch mode: endpoint creates an implicit element (info `L101`); near-miss of a declared id is a warning (`L102`); `strict` turns `L101` into an error | keeps `A -> B` valid and still catches D2's typo trap |
| D8 | Ids | `[A-Za-z_][A-Za-z0-9_-]*`, case-sensitive, kebab-case by convention; FQN = dotted path; no reserved words | stable keys for diff, edit commands, BPMN links |
| D9 | Declaration order | free; forward references allowed; flat dotted form `component shop.api` equals nesting; re-declaring the same kind + FQN merges | append-only edits, multi-file models, no ordering errors |
| D10 | Element kinds | closed set: `group actor system component store queue feature`, plus `team`, `process` | small vocabulary, each kind has checks and a shape; user kinds deferred (D27) |
| D11 | Levels | nesting depth, not kind (`system` in `system` is fine) | no C4 level police; any depth |
| D12 | Features | `feature` is a child of a system/component and a valid relation and step target | ArchiMate's service indirection: processes bind to what a system offers, not to the box |
| D13 | Owners | `team` elements; `owner: team-id`; inherited down the tree; `require: [owner]` makes it mandatory | Backstage's rule, opt-in so sketches stay light |
| D14 | Tags, status, metadata | `tags: [..]`, `status: planned\|live\|deprecated\|retired`, `external: true`, free keys only inside `meta { }` | unknown top-level keys are errors with a did-you-mean fix, so invented keys surface |
| D15 | Relation semantics | arrow = "initiator depends on target"; `async: true` marks a soft dependency; identity = (from, to, label) | one meaning makes `impact` computable; identity makes `connect` idempotent |
| D16 | Where relations live | in the model, anywhere; names resolve lexically (enclosing blocks outward, then root) | one graph for all views and queries; perspectives become lenses (D18) |
| D17 | Views | automatic: `index`, one per element with children, one per process; explicit `view` is optional and declarative (`include` minus `exclude`, no order semantics) | default render with zero view code |
| D18 | Lenses | viewer overlays on any view: owner, tag, status, process, impact | Ilograph's perspectives without a second relation set |
| D19 | Behaviour | no dynamic-view language; BPMN is the behaviour model | the repo already owns BPMN; avoids a weaker duplicate |
| D20 | BPMN link, forward | `process id { bpmn: file.bpmn#ProcessId; step <bpmnElementId> -> target }` in `.land` | text, diffable, verifiable against the parsed BPMN |
| D21 | BPMN link, reverse | derived, never required in the BPMN: (a) `job: <type>` on a system/feature binds service tasks by `zeebe:taskDefinition` type, (b) optional `zeebe:property name="landkit:uses"` in the BPMN is read as a second source, (c) `landkit bpmn links file.bpmn --json` serves editors | `.land` is the single written source; job types give links that cannot rot |
| D22 | Validation | all errors in one pass, partial model always returned, JSON diagnostics with stable codes and machine fixes | repair loops; errors are mostly relational |
| D23 | Agent read path | `summary describe find deps impact path process`; text output is valid landkit; `--json`; `--max-tokens` with a deterministic cut and a continuation hint | agents read the language they write |
| D24 | Agent write path | ensure-style edit commands on the lossless syntax tree, `--dry-run` diff, refuse writes that add errors; batch `apply` is atomic | the gap no competitor fills |
| D25 | MCP | stdio, 10 tools mirroring the CLI, one write tool (`land_edit`) | tool lists cost tokens; LikeC4's 22 is too many |
| D26 | JSON model | `export json`: resolved, FQN-keyed, versioned (`"landkit": 1`), with JSON Schema; DSL stays the source | integration surface; JSON is not for authoring |
| D27 | Deferred to v1.x | user-defined kinds, `capability` tree, `data` entities on relations, JSON → DSL import, WASM build, LSP, BPMN pane in the viewer, BPMN push/pull | scope cut, grammar words reserved |
| D28 | Layout | own Rust engine, recursive layered (Sugiyama) per container, integer coordinates, no RNG, source order as tie-break; no manual positions | only option that is compound-capable, permissive and Rust (research §7, §11) |
| D29 | Node size | fixed size classes; text wrapped by the core with a width table | layout never depends on browser font metrics, so CLI and viewer agree |
| D30 | Rendering | Rust emits the SVG per view; the viewer injects it and adds interaction on `data-id` | one renderer; SVG export needs no browser; mirrors `bpmnkit-render` / `bpmnkit-viewer` |
| D31 | Viewer stack | framework-free TypeScript package on `@bpmnkit/ui` tokens and theme, pan/zoom from `@bpmnkit/canvas`; Preact only where an app (studio) hosts it | matches `packages/canvas` and `packages/ui`; embeds in a single HTML file |
| D32 | Viewer delivery | `export html` (single file, all views precomputed, no WASM, no server) and `serve` (watch + reload) | "a viewer that needs a server" was an avoid |
| D33 | Repo layout | `crates/landkit-core`, `-layout`, `-bpmn`, `landkit` (bin); `packages/landkit-viewer`; all `publish = false` / private in v1 | follows the root Cargo workspace; publishing waits for a stable format |
| D34 | CLI entry | binary `landkit`; `bpmnkit land …` forwards to the same library | own identity, one implementation |
| D35 | Formatter | `fmt` fixes whitespace, quoting and aliases; never reorders statements | source order is author intent and seeds layout |

## 2. Language

### 2.1 Examples

Tiny. A complete file; two implicit systems, one relation, one automatic view:

```land
A -> B
```

Mid. No wrapper blocks; kinds, nesting, fan-out, a team:

```land
team payments "Payments team"

actor customer "Customer"
system shop "Web shop" {
  owner: payments
  component web "Storefront" { tech: Next.js }
  component api "Shop API" { tech: Rust }
  store db "Orders DB" { tech: Postgres }
  web -> api: place order
  api -> db
}
system psp "Payment provider" { external: true }

customer -> shop.web: browses
shop.api -> psp: charge card { tech: REST }
```

Detailed. Features, status, async, metadata, BPMN links, a view:

```land
landscape "Acme retail" {
  strict: true
  require: [owner]
}

team payments "Payments" { contact: "#payments" }
team logistics "Logistics"

group commerce "Commerce" {
  system shop "Web shop" {
    owner: payments
    tags: [pci]
    repo: https://github.com/acme/shop
    component api "Shop API" {
      tech: Rust
      feature place-order "Place order"
      feature refund "Refund order" { status: planned }
    }
    store db "Orders DB" { tech: Postgres }
    queue events "Order events" { tech: Kafka }
    api -> db
    api -> events: OrderPlaced { async: true }
  }
  system billing "Billing" {
    owner: payments
    feature charge "Charge card" { job: charge-card }
    feature invoice "Create invoice" { job: [create-invoice, send-invoice] }
    -> psp: charge { tech: REST }
  }
}

system wms "Warehouse" {
  owner: logistics
  status: deprecated
  meta { replaced-by: wms2, sunset: 2027-06 }
  feature ship "Create shipment"
  -> commerce.shop.events: consumes { async: true }
}
system psp "Payment provider" { external: true, owner: payments }
actor backoffice "Back office"

process order-to-cash "Order to cash" {
  bpmn: processes/order-to-cash.bpmn#Process_OrderToCash
  owner: payments
  step Task_PlaceOrder -> commerce.shop.api.place-order
  step Task_Review -> backoffice: manual check above 1000 EUR
  step Task_Ship -> wms.ship
  # Task_Charge and Task_Invoice bind through their job types (billing.charge, billing.invoice)
}

view payments-scope "What payments owns" {
  include: [owner=payments, psp]
  exclude: [status=retired]
  depth: 2
  direction: right
}
```

### 2.2 Grammar (EBNF)

Line-oriented: a statement ends at the newline; `{` stays on the header line; `}` closes a block.
Inside a one-line block, `,` separates properties.

```ebnf
file       = { NL | top NL } ;
top        = landscape | team | element | process | view | relation ;

landscape  = "landscape" [ STRING ] block ;
team       = "team" ID [ STRING ] [ block ] ;
element    = ekind path [ STRING ] [ ebody ] ;
ekind      = "group" | "actor" | "system" | "component" | "store" | "queue" | "feature" ;
ebody      = "{" { NL } [ eitem { sep eitem } ] { NL } "}" ;
eitem      = property | meta | element | relation ;
process    = "process" ID [ STRING ] "{" { NL } [ pitem { sep pitem } ] { NL } "}" ;
pitem      = property | meta | step | relation ;
step       = "step" ( ID | STRING ) "->" refs [ ":" TEXT ] ;
view       = "view" ID [ STRING ] block ;

relation   = [ refs ] arrow refs { arrow refs } [ ":" TEXT ] [ block ] ;
arrow      = "->" | "<->" ;
refs       = path { "," path } ;
path       = ID { "." ID } ;

block      = "{" { NL } [ bitem { sep bitem } ] { NL } "}" ;
bitem      = property | meta ;
meta       = "meta" block ;
property   = KEY ":" value ;
value      = scalar | "[" [ scalar { "," scalar } ] "]" ;
scalar     = STRING | BARE ;
sep        = NL { NL } | "," ;

ID         = ( LETTER | "_" ) { LETTER | DIGIT | "_" | "-" } ;   (* "-" only before LETTER, DIGIT or "_" *)
KEY        = ID ;
STRING     = '"' { CHAR | '\"' | '\\' | '\n' } '"' ;
BARE       = (* run of characters up to "," "]" "}" " #" or NL, trimmed; may contain spaces *) ;
TEXT       = STRING | (* run up to "{" " #" or NL, trimmed *) ;
COMMENT    = "#" (* at line start or after whitespace, to NL *) ;
NL         = "\n" | "\r\n" ;
```

Disambiguation: a line whose first token is a keyword followed by an id, string or `{` is that
statement; a line whose first path is followed by `,`, `->` or `<->` is a relation, so `team -> x`
works and no word is reserved. Reserved for v1.x as leading keywords: `kind`, `capability`, `data`.

### 2.3 Semantics

**Containment.** `group` holds any structural kind; `system` holds `system component store queue
feature`; `component` holds `component feature`; `actor`, `store`, `queue`, `feature` are leaves.
`team`, `process`, `view`, `landscape` are top-level only.

**Names.** A path resolves by its first segment: children of the current block, then each enclosing
block outward, then the root. JSON output and edit commands always use the FQN. `component shop.api`
at any level declares `api` inside `shop` (D9). Implicit elements (D7) are `system` at the root and
`component` below a parent.

**Properties.**

| Key | On | Value |
|---|---|---|
| `desc` (alias `description`) | all | text |
| `tech` (alias `technology`) | structural, relation | text |
| `owner` | structural, feature, process | team id; inherited from the nearest ancestor |
| `tags` | all, relation | list of ids |
| `status` | structural, feature | `planned` `live` (default) `deprecated` `retired` |
| `external` | structural | `true` = outside the organisation; drawn muted |
| `links`, `repo` | all | URL or relative path |
| `job` | system, component, feature | Zeebe job type(s) its workers handle |
| `async` | relation | `true` = message/event; soft dependency |
| `contact` | team | text |
| `bpmn` | process | `relative/path.bpmn#ProcessId`, relative to the `.land` file |
| `strict`, `require` | landscape | `true`; list of mandatory keys on top-level structural elements |
| `of`, `include`, `exclude`, `depth`, `direction` | view | see below |
| `meta { k: v }` | all | free keys, scalar or list values |

Aliases are accepted and rewritten by `fmt`. Any other key is `L110` with a fix.

**Relations.** `a -> b` means a initiates and depends on b. `<->` is two relations. A label and
props on a chain or list apply to every edge it creates. A relation whose target is a feature also
counts as a relation to the feature's parent. Two relations with the same (from, to, label) are a
duplicate (`L203`). Endpoints: structural elements, features, processes.

**Processes.** `step X -> t1, t2` says BPMN element `X` of the referenced process uses the targets
(feature, structural element, or actor for human work). Derived links: a service task whose
`zeebe:taskDefinition` type equals a `job` value links to that element; a `landkit:uses`
`zeebe:property` in the BPMN (comma-separated FQNs) links likewise. Every link carries
`origin: land | job | bpmn`. A process derives a relation to each element its steps touch, so
`deps` and `impact` cross from processes to systems without extra statements. Without a readable
BPMN file the declared steps still load; the id checks are skipped with one info (`L401`).

**Selectors** (views, `find`, lenses): a list whose items are a path, `path.*` (children), `path.**`
(descendants), or `key=value` with keys `kind tag owner status process external`. Items in a list
are a union; `include` minus `exclude` is the result; order never matters.

**Views.** Automatic: `index` (root level), `<fqn>` for every element with children (its children
plus outside neighbours collapsed to their highest ancestor outside the scope), `process:<id>`
(touched elements, grouped by owner system). Explicit `view`: `of` (scope root), `include`,
`exclude`, `depth` (levels expanded below the scope, default 1), `direction` (`down` default,
`right`). Relations between hidden descendants are lifted to the visible ancestors and merged, with
a count. Layout hints exist only here, never in the model.

## 3. Diagnostics

```json
{ "ok": false, "counts": { "error": 1, "warning": 1, "info": 0 },
  "diagnostics": [
    { "code": "L201", "name": "unknown-ref", "severity": "error",
      "file": "main.land", "line": 14, "col": 13, "endLine": 14, "endCol": 20,
      "message": "unknown element `shop.apo`",
      "hint": "did you mean `shop.api`?",
      "fix": { "file": "main.land", "range": [14, 13, 14, 20], "text": "shop.api" } } ] }
```

| Range | Area | Codes (v1) |
|---|---|---|
| L0xx | syntax | `L001` unexpected token, `L002` unclosed block, `L003` bad string (single quotes get a fix), `L004` unquoted value needs quotes |
| L1xx | declarations | `L101` implicit element, `L102` implicit id near a declared id, `L103` conflicting re-declaration, `L104` kind not allowed in parent, `L110` unknown property, `L111` bad value, `L112` duplicate property |
| L2xx | references | `L201` unknown ref, `L202` ambiguous ref, `L203` duplicate relation, `L204` self relation, `L205` endpoint kind not allowed, `L210` dependency cycle (info) |
| L3xx | policy | `L301` required property missing, `L302` unknown team, `L303` element without relations (info), `L304` live element depends on a retired one, `L305` team owns nothing (info) |
| L4xx | BPMN | `L401` file not readable, `L402` process id not in file, `L403` step id not in process, `L404` step target unknown, `L405` service task with no link (info; warning in strict), `L406` job type bound by two elements, `L407` `.land` and in-BPMN links differ |
| L5xx | views | `L501` empty view, `L502` unknown selector key, `L503` view id clashes with an automatic view |

`check` exits 1 on errors; `--strict` also on warnings. Codes are stable and never reused.

## 4. JSON model (`landkit export json`)

Resolved model, keys sorted by FQN, deterministic bytes. Schema published by `landkit schema`.

```json
{
  "landkit": 1,
  "landscape": { "title": "Acme retail", "strict": true, "require": ["owner"] },
  "teams": { "payments": { "title": "Payments", "contact": "#payments", "src": ["main.land", 6] } },
  "elements": {
    "commerce.shop.api": {
      "kind": "component", "title": "Shop API", "parent": "commerce.shop",
      "children": ["commerce.shop.api.place-order", "commerce.shop.api.refund"],
      "tech": "Rust", "owner": "payments", "ownerFrom": "commerce.shop",
      "tags": [], "status": "live", "external": false, "implicit": false,
      "job": [], "links": [], "meta": {}, "src": ["main.land", 15]
    }
  },
  "relations": [
    { "id": "commerce.shop.api->commerce.shop.events#orderplaced",
      "from": "commerce.shop.api", "to": "commerce.shop.events",
      "label": "OrderPlaced", "async": true, "tags": [], "src": ["main.land", 23] }
  ],
  "processes": {
    "order-to-cash": {
      "title": "Order to cash", "owner": "payments",
      "bpmn": { "file": "processes/order-to-cash.bpmn", "processId": "Process_OrderToCash", "found": true },
      "steps": [
        { "element": "Task_Charge", "name": "Charge card", "type": "serviceTask", "order": 3,
          "uses": ["commerce.billing.charge"], "origin": "job" }
      ]
    }
  },
  "views": { "index": { "auto": true, "title": "Acme retail", "elements": ["commerce", "wms", "psp"] } },
  "diagnostics": []
}
```

`landkit layout <view> --json` adds geometry: `nodes[{ id, x, y, w, h, lines }]`,
`edges[{ id, points, label: { x, y, w, h, text }, count }]`, integers only.

## 5. Agent read path

| Command | Returns |
|---|---|
| `summary [--depth n]` | counts, root elements, teams, processes, diagnostic counts |
| `describe <id>` | one element: properties, children, features, relations in and out, processes and steps that touch it, owner |
| `find <selector or text>` | matching ids with kind and title |
| `deps <id> [--in\|--out\|--both] [--depth n]` | neighbourhood as relation lines |
| `impact <id>` | transitive dependents (hard, then soft via `async`), affected processes and steps, owning teams |
| `path <a> <b>` | shortest dependency paths |
| `process <id>` | steps in BPMN flow order with their targets; unlinked tasks listed |

Default output is landkit text, so a result can be pasted back into a file:

```text
$ landkit impact psp --max-tokens 300
# impact psp: 2 elements, 1 process, 1 team
commerce.billing -> psp: charge            # hard, owner payments
process order-to-cash                      # step Task_Charge via commerce.billing.charge
commerce.shop.api -> psp: charge card      # hard, owner payments
# truncated: 0 more
```

`--json` gives the same content in the section 4 shapes. `--max-tokens N` (default 2000, estimated
as bytes / 4) cuts in breadth-first, source order and ends with
`# truncated: 37 more; next: landkit deps shop --depth 2 --after <cursor>`.
`landkit guide` prints the one-page cheat sheet (grammar, three examples, codes, commands);
`landkit init --ai` writes a pointer to it into the repo's agent instructions.

## 6. Agent write path

| Command | Effect (all are "ensure": repeating one is a no-op) |
|---|---|
| `add <kind> <fqn> ["Title"] [k=v …]` | element exists with these properties |
| `set <id> k=v …` / `unset <id> k …` | property values on an existing element or relation id |
| `connect <a> <b> [--label t] [k=v …]` / `disconnect …` | relation exists / is gone |
| `link <process> <bpmnElementId> <target …>` / `unlink …` | step link |
| `rename <id> <new-id>` / `move <id> <new-parent>` | updates every reference, step and view |
| `remove <id> [--cascade]` | refuses while referenced unless `--cascade`; prints the impact first |
| `apply` | JSON-lines operations on stdin, all or nothing |

Rules: edits work on the lossless syntax tree, so comments and layout of untouched lines survive and
the diff is minimal. Placement is deterministic: inside the parent's block when it has one, else
as a flat dotted statement after the last statement for the same parent, in the parent's file;
relations go after the last relation with the same source; `--file` overrides. `--dry-run` prints
the unified diff and the change in diagnostics. A write that would add an error is refused unless
`--force`. Result: `{ "changed": true, "files": ["main.land"], "diff": "…", "diagnostics": [...] }`.
Editing files directly and running `check` stays a first-class path.

## 7. CLI and MCP

```text
landkit init [--ai]            check [--strict] [--json]        fmt [--check]
        summary | describe | find | deps | impact | path | process
        add | set | unset | connect | disconnect | link | unlink | rename | move | remove | apply
        views                  layout <view> --json             export json | svg | html | mermaid
        bpmn links <file.bpmn> bpmn scan                        serve [--port]
        guide                  schema                           mcp
global: --root <dir>  --json  --max-tokens <n>
```

`bpmn scan` lists processes and tasks found in `.bpmn` files with suggested `process` blocks.
`export mermaid` emits a flowchart for places that render Mermaid.

MCP (`landkit mcp`, stdio, hand-rolled JSON-RPC as in `apps/proxy-rs`):

| Tool | Maps to |
|---|---|
| `land_summary`, `land_describe`, `land_find`, `land_deps`, `land_impact`, `land_path`, `land_process` | the read commands; each takes `max_tokens` |
| `land_check` | `check --json`; optional `text` checks unsaved source |
| `land_edit` | `apply`: `{ ops: [...], dry_run }`; the only tool that writes |
| `land_view` | view list, or one view as landkit text or SVG, plus the `serve` URL when running |

Resources: `landkit://guide`, `landkit://schema`.

## 8. Layout

Input: one view (visible nodes, containment, lifted edges). Output: integer rectangles and polylines.

1. Bottom-up over the containment tree; each container is laid out alone and then becomes one node
   of fixed size in its parent. An edge that crosses a container border is ranked at the level of
   the lowest common ancestor and gets a port on each border it crosses.
2. Per container: break cycles (DFS in source order) → longest-path layering → dummy nodes for long
   edges and for edge labels → crossing reduction (barycentre sweeps, fixed count, ties by source
   order) → coordinates (median alignment, then compaction).
3. Edges: polylines through the dummy nodes with rounded bends; orthogonal channel routing comes
   after v1, starting from `bpmnkit-layout`'s `orthogonal.rs` if it proves generic.

Determinism: integer arithmetic for positions, `total_cmp` where floats remain, no RNG, no hash
iteration, no clock. The same input gives the same bytes natively and in WASM, which a test asserts.
Stability: source order seeds every tie-break; adding an element moves only its own container and
the ancestors that must grow. Node sizes: `component store queue actor` 240×120, `system` 280×140,
`group`/expanded containers sized by content with 32 px padding and a 40 px title band; rank gap 96,
node gap 48. No manual positions and no pins in v1 (non-goal).

## 9. Viewer

**Delivery.** `export html`: one file holding the JSON model, one SVG per view and the viewer
script; opens from `file://`. `serve`: same page, recomputed on file change and reloaded over SSE.

**Structure.** `packages/landkit-viewer`: TypeScript, no framework, depends on `@bpmnkit/ui` (tokens,
`applyTheme`, theme switcher) and the viewport controller of `@bpmnkit/canvas`. It never draws
nodes; it swaps SVGs and toggles classes on `[data-id]`. Lenses run small graph walks over the
embedded JSON in TypeScript; shared fixtures keep them equal to the Rust queries.

**Screen.**

```text
┌ breadcrumb: index / commerce / shop ───────────── search (/) ── lens ▾ ── theme ┐
│                                                           │ DETAILS             │
│   diagram (pan, zoom, fit)                                │ kind · id · owner   │
│                                                           │ features, relations │
│                                                           │ processes, links    │
├ views ▾ ──────────────────────────────── status: 42 elements · 0 errors ────────┤
```

| Interaction | Behaviour |
|---|---|
| Click node | select; details panel; unrelated nodes and edges dim (focus) |
| Double-click or Enter on a node with children | open its view; breadcrumb, browser back/forward |
| Hover edge | highlight both ends; show label, tech and merged count |
| Search (`/` or mod+k) | fuzzy over id, title, tag, tech; Enter jumps to the best view |
| Lens | owner (one hue step per team), status, tag, process (touched elements; step list in BPMN order, arrow keys walk the steps), impact of the selection (hard vs soft) |
| Details panel | properties, owner, features, relations in/out, processes and steps, links, source `file:line`, and the matching command (`landkit describe commerce.shop.api`) with a copy button |
| URL | `#view=…&select=…&lens=…` restores the state; links are shareable |
| Keyboard | arrows move the selection along edges, `f` fit, `Esc` up one level |

**Aesthetics (the LikeC4 qualities, in bpmnkit's palette).**

| Part | Spec |
|---|---|
| Cards | filled, flat, 6 px radius, 1 px darker stroke, no shadow or gradient. Mono uppercase kind eyebrow (10 px), title 16 px weight 600, tech line mono 11 px, description 12 px at 80 % opacity, at most 3 lines. Bottom row: owner, feature count, process count |
| Colour | internal = `var(--bpmnkit-accent, #1a56db)` with white text; `external` = muted (`--bpmnkit-fg-muted`-based fill); `actor` = `var(--bpmnkit-teal, #0d9488)`. Strokes and tints derive by `color-mix()`; no new brand tokens |
| Status | `planned` dashed outline on surface colour; `deprecated` warn-coloured corner mark; `retired` 40 % opacity (semantic colours, exempt from the brand rule) |
| Shapes | by kind only: rectangle (`system`, `component`), cylinder (`store`), horizontal pill (`queue`), person head on the card (`actor`), dashed compound (`group`) |
| Compounds | `--bpmnkit-surface-2` at 60 %, 1 px `--bpmnkit-border`, mono uppercase title top-left; depth shown by nesting, never by colour |
| Edges | 1.5 px `--bpmnkit-fg-muted`; solid = sync, dashed = `async`; small filled arrowhead; label 12 px on a `--bpmnkit-bg` pill; merged edges show `×n` |
| Focus and lenses | dimming to 25 % opacity; selection is a dashed accent halo around the shape, as in the editor |
| Chrome | follows the `--bpmnkit-ds-*` rules: square corners, 1 px hairlines, mono labels, one accent, no shadow or blur; light and dark through `@bpmnkit/ui` theme |
| Motion | 150 ms opacity transitions only; none with `prefers-reduced-motion` |

No style language in the DSL: a landscape looks the same in every repo, which is the point.

## 10. Repository layout

| Path | Content | Depends on |
|---|---|---|
| `crates/landkit-core` | lexer, lossless tree, model, check, diagnostics, selectors, queries, edits, fmt, JSON model; no file or clock access, builds for `wasm32-unknown-unknown` | serde, serde_json, indexmap |
| `crates/landkit-layout` | view computation, layout, SVG | landkit-core |
| `crates/landkit-bpmn` | reads `.bpmn`, resolves steps, job types, `landkit:uses` | landkit-core, bpmnkit-bpmn |
| `crates/landkit` | binary: workspace loading, CLI (clap, as `bpmnkit-cli`), MCP, `serve`, HTML export | the three above |
| `packages/landkit-viewer` | viewer script (section 9); its bundle is generated into the binary crate with a drift check | @bpmnkit/ui, @bpmnkit/canvas |
| later: `crates/landkit-wasm` + `packages/landkit-wasm` | in-browser parse/check/layout, built like `packages/compile-wasm` | — |

Workspace `version`, `edition`, `license` are inherited; `publish = false` until the format is
declared stable, so the crates stay out of the lockstep release group, like `conformance` and
`fuzz`. Docs go to `apps/landing` when v1 ships.

## 11. Non-goals

- Manual coordinates, pins, layout hints in the model.
- A style language (colours, shapes, icons per element).
- Dynamic or sequence views in the DSL; BPMN covers behaviour.
- Deployment and infrastructure modelling (nodes, regions, instances).
- Full ArchiMate or C4 conformance; importers from other tools (after v1).
- Editing in the viewer; a hosted service; versions or drafts beyond git and `status`.
- Writing to BPMN files in v1.

## 12. Risks and open checks

| Risk | Mitigation / round 3 action |
|---|---|
| Own layout looks worse than Graphviz or ELK on dense graphs | views stay small through drill-down and lifting; compare against LikeC4 on three real landscapes before the viewer is built |
| A new DSL raises LLM error rates | prior-shaped syntax, `guide`, fixes in diagnostics; **measure** tokens and error rate against LikeC4, Structurizr and YAML (research §8) |
| BPMN element ids change when a model is redrawn | `L403` with a rename hint by task name; prefer `job` binding, which survives |
| Text width estimates differ from the browser font | fixed card sizes with slack; mono for every label; clamp with ellipsis |
| Lens logic exists in Rust and TypeScript | shared fixtures now; replace with the WASM build in v1.x |
| Viewer bundle embedded in a Rust crate couples two builds | checked-in generated file plus `--check` script (a CI change: own PR, owner approval) |
| Scope creep toward an EA suite | closed kind set, section 11, v1 cut below |
| Unverified assumptions | `ViewportController` is BPMN-independent; `orthogonal.rs` is reusable; `bpmnkit-bpmn` exposes `zeebe:properties`; the names `landkit` (crates.io, npm) are free |

## 13. v1 scope

| In v1 | After v1 |
|---|---|
| Grammar of section 2 complete; multi-file merge; sketch and strict mode | `kind` (user kinds), `capability`, `data` on relations |
| `check` with the codes of section 3; `fmt` | LSP, VS Code extension |
| Read commands, token budget, `guide`, `init --ai` | JSON → DSL import; importers (LikeC4, Structurizr, Backstage) |
| Edit commands and `apply` | BPMN push/pull of `landkit:uses` |
| BPMN: `process`, `step`, job-type binding, reading `landkit:uses`, `bpmn links`, `bpmn scan` | BPMN pane in the viewer; system badges in studio and editor |
| JSON model + schema; `export json|svg|html|mermaid` | PNG export; orthogonal routing |
| Layout of section 8; automatic views and explicit `view` | WASM build, playground, live editing |
| Viewer of section 9; `serve` | studio integration (Preact host) |
| MCP with the 10 tools | HTTP transport |

Build order: core (parse, model, check, fmt) → queries → edits → BPMN bridge → layout + SVG →
viewer + HTML export → MCP. Each step is usable alone, and agents gain value from step one.
