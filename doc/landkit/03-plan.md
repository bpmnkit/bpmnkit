# landkit — round 3: implementation plan (v1)

Date: 2026-12-12. Base: `02-design.md` (round 3 state; section numbers below refer to it).
Result: ONE pull request `claude/eloquent-davinci-9te00v` → `main` with landkit v1.

## 1. How the work runs

- Integration branch: `claude/eloquent-davinci-9te00v` ("trunk" below). No stream pushes to `main`.
- Each stream is one dedicated session on its own branch `claude/landkit-<stream>`, cut from the
  trunk head at the start of its wave, merged back with `git merge --no-ff` (never rebase, never
  force-push). The orchestrator merges; on conflict the stream session merges trunk into its branch.
- A stream changes only the files in its "Files" row. `lib.rs`, `Cargo.toml`, `package.json` and the
  fixtures belong to S0; a stream that needs a change there asks the orchestrator (one small commit
  on trunk, then every open stream merges trunk).
- Every stream: TDD (test first, see it fail, then code), ≤ ~1500 changed lines including tests
  (generated files and `Cargo.lock` not counted), stream gate (section 6) green before hand-back,
  report ≤ 10 lines.
- Models follow `.bosun/limits.toml` `[models]`: haiku = read, sonnet = build, opus = hard.
- The final PR is far above the 300-line one-off cap: the orchestrator registers this plan with
  `bosun intake` before the PR opens. If `bosun risk-check --local` still reports `R-oneoff-size` or
  `R-deps` (four new workspace crates, no new external crate), that is one owner question, asked once
  at the end with `<pr>@<head sha>`.
- No file under root `scripts/**`, `.github/**` or `.bosun/**` changes (no `R-ci`, no `R-gov`).

### Waves

```text
wave 0   S0 contracts
wave 1   S1 syntax      S7 layout     S8 svg      S9 viewer        (all need S0 only)
wave 2   S2 model                                                  (needs S1)
wave 3   S3 views       S4 query      S5 edit     S6 bpmn          (all need S2)
wave 4   S10 cli                                                   (needs S3–S8)
wave 5   S11 serve+mcp+html                                        (needs S9, S10)
wave 6   S12 docs + PR                                             (needs all)
```

`max_children = 3`, `max_live_sessions = 4`: run wave 1 as S1 + S7 + S8, start S9 when one ends;
wave 3 as three, then the fourth. S7, S8, S9 may still run during waves 2 and 3.

| Stream | Branch | Model | Needs | Est. lines |
|---|---|---|---|---|
| S0 contracts | `claude/landkit-contracts` | opus | — | 1100 |
| S1 syntax | `claude/landkit-syntax` | sonnet | S0 | 1400 |
| S2 model | `claude/landkit-model` | opus | S1 | 1500 |
| S3 views | `claude/landkit-views` | sonnet | S2 | 900 |
| S4 query | `claude/landkit-query` | sonnet | S2 | 1200 |
| S5 edit | `claude/landkit-edit` | opus | S2 | 1500 |
| S6 bpmn | `claude/landkit-bpmn` | sonnet | S2 | 900 |
| S7 layout | `claude/landkit-layout` | opus | S0 | 1500 |
| S8 svg | `claude/landkit-svg` | sonnet | S0 | 900 |
| S9 viewer | `claude/landkit-viewer` | sonnet | S0 | 1500 |
| S10 cli | `claude/landkit-cli` | sonnet | S3–S8 | 1300 |
| S11 serve, MCP, HTML | `claude/landkit-serve` | sonnet | S9, S10 | 1100 |
| S12 docs, PR | `claude/landkit-docs` | haiku (sonnet for review fixes) | all | 600 |

## 2. Shared contracts (owned by S0, frozen after wave 0)

A contract change after wave 0 is an orchestrator commit on trunk plus a note to every open stream.

### 2.1 Crates and modules

S0 creates every file below (module files hold only a `//!` line until their stream fills them), so
no later stream edits a `lib.rs`.

```text
crates/landkit-core/     deps: serde, serde_json (preserve_order), indexmap. No std::fs, no clock.
  src/lib.rs             pub mod + re-exports
  src/source.rs    S0    SourceFile, Workspace, Span
  src/diag.rs      S0    Code, Severity, Diagnostic, Fix
  src/model.rs     S0    Model and parts (2.3)
  src/graph.rs     S0    ViewGraph, VNode, VEdge (2.5)
  src/ops.rs       S0    EditOp (2.6)
  src/lex.rs  src/cst.rs  src/parse.rs  src/fmt.rs               S1
  src/resolve.rs  src/check.rs  src/select.rs                    S2
  src/views.rs  src/mermaid.rs                                   S3
  src/query.rs  src/answer.rs                                    S4
  src/edit.rs  src/edit/{place.rs,rename.rs,diff.rs}             S5
  schema/landkit.schema.json                                     S0
  tests/fixtures/                                                S0 (2.8)
crates/landkit-layout/   deps: landkit-core
  src/geometry.rs  S0    Layout, NodeBox, EdgePath, LabelBox, sizes (2.5)
  src/text.rs      S0    mono_width; S8 adds wrap
  src/layered.rs  src/compound.rs  src/route.rs                  S7
  src/svg.rs  src/shapes.rs  src/css.rs                          S8
crates/landkit-bpmn/     deps: landkit-core, bpmnkit-bpmn (workspace)
  src/lib.rs  src/bind.rs  src/links.rs  src/scan.rs             S6
crates/landkit/          deps: the three above, clap 4.5 (derive), serde_json; dev: assert_cmd, insta, tempfile
  src/main.rs  S0 (prints version)   bins: `landkit`, `bpmnkit-land` (same main.rs)
  src/load.rs  src/cli.rs  src/cmd/{read.rs,write.rs,export.rs,bpmn.rs,misc.rs}   S10
  src/html.rs  src/serve.rs  src/mcp.rs                          S11
  assets/guide.md  S10        assets/viewer.js, assets/viewer.css  S9 (generated)
packages/landkit-viewer/ `@bpmnkit/landkit-viewer`, "private": true; deps: @bpmnkit/ui, @bpmnkit/canvas
  src/contract.ts  S0    TS types of 2.3, 2.7
  src/*.ts, scripts/, tests/                                     S9
```

All four crates: `version.workspace`, `edition.workspace`, `license.workspace`,
`rust-version.workspace`, `publish = false` with the comment "format not stable yet". Add to root
`[workspace.dependencies]`: `landkit-core`, `landkit-layout`, `landkit-bpmn` (path only, no version).

### 2.2 Source and diagnostics (Rust, `landkit-core`)

```rust
pub struct SourceFile { pub path: String, pub text: String }        // path relative to root, `/` separators
pub struct Workspace { pub files: Vec<SourceFile> }                 // sorted by path; index = file id
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span { pub file: u32, pub start: u32, pub end: u32 }     // byte offsets

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)] #[serde(rename_all = "lowercase")]
pub enum Severity { Error, Warning, Info }
pub enum Code { L001, L002, L003, L004, L101, L102, L103, L104, L110, L111, L112, L201, L202, L203,
               L204, L205, L210, L301, L302, L303, L304, L305, L401, L402, L403, L404, L405, L406,
               L407, L501, L502, L503 }
impl Code { pub fn name(self) -> &'static str; pub fn default_severity(self) -> Severity; }
pub struct Fix { pub file: String, pub range: [u32; 4], pub text: String }   // 1-based line/col, end exclusive
pub struct Diagnostic { pub code: Code, pub name: &'static str, pub severity: Severity,
    pub file: String, pub line: u32, pub col: u32, pub end_line: u32, pub end_col: u32,
    pub message: String, pub hint: Option<String>, pub fix: Option<Fix> }    // serde camelCase = §3 JSON
pub struct Report { pub ok: bool, pub counts: Counts, pub diagnostics: Vec<Diagnostic> }
```

Names and severities of all codes: §3 table; S0 writes them into `Code::name` / `default_severity`
with one test per code range. Order of diagnostics: file, line, col, code.

### 2.3 Model (Rust `model.rs` = JSON of §4 = `contract.ts`)

Serde output must equal §4 byte for byte (camelCase, maps are `IndexMap` sorted by key before
output, arrays in source order). `schema/landkit.schema.json` (draft 2020-12) describes it; a test
validates the three fixture models against it with a hand-written minimal check (required keys and
types; no schema crate).

```rust
pub enum Kind { Group, Actor, System, Component, Store, Queue, Feature }
pub enum Status { Planned, Live, Deprecated, Retired }
pub type Src = (String, u32);                                       // file, line
pub struct Model { pub landkit: u32 /* 1 */, pub landscape: Landscape,
    pub teams: IndexMap<String, Team>, pub elements: IndexMap<String, Element>,
    pub relations: Vec<Relation>, pub processes: IndexMap<String, Process>,
    pub views: IndexMap<String, ViewDef>, pub diagnostics: Vec<Diagnostic> }
pub struct Landscape { pub title: Option<String>, pub strict: bool, pub require: Vec<String> }
pub struct Team { pub title: String, pub contact: Option<String>, pub desc: Option<String>,
    pub tags: Vec<String>, pub links: Vec<String>, pub meta: Meta, pub src: Src }
pub struct Element { pub kind: Kind, pub title: String, pub parent: Option<String>,
    pub children: Vec<String>, pub desc: Option<String>, pub tech: Option<String>,
    pub owner: Option<String>, pub owner_from: Option<String>, pub tags: Vec<String>,
    pub status: Status, pub external: bool, pub implicit: bool, pub job: Vec<String>,
    pub links: Vec<String>, pub repo: Option<String>, pub meta: Meta, pub src: Src }
pub struct Relation { pub id: String, pub from: String, pub to: String, pub label: Option<String>,
    pub is_async: bool /* "async" */, pub tech: Option<String>, pub tags: Vec<String>,
    pub desc: Option<String>, pub derived: Option<String> /* process id */, pub src: Src }
pub struct Process { pub title: String, pub owner: Option<String>, pub desc: Option<String>,
    pub tags: Vec<String>, pub bpmn: Option<BpmnRef>, pub steps: Vec<Step>, pub meta: Meta, pub src: Src }
pub struct BpmnRef { pub file: String, pub process_id: String, pub found: bool }
pub struct Step { pub element: String, pub name: Option<String>, pub r#type: Option<String>,
    pub order: Option<u32>, pub uses: Vec<String>, pub note: Option<String>, pub origin: Origin }
pub enum Origin { Land, Job, Bpmn }
pub struct ViewDef { pub auto: bool, pub title: String, pub of: Option<String>,
    pub include: Vec<String>, pub exclude: Vec<String>, pub depth: u32, pub direction: Direction,
    pub elements: Vec<String> /* visible FQNs, filled by resolve via views::visible */ }
pub enum Direction { Down, Right }
pub type Meta = IndexMap<String, serde_json::Value>;
```

Rules every stream relies on:

- Relation id: `"{from}->{to}"` plus `"#{slug(label)}"` when a label exists; slug = lowercase, runs
  of non `[a-z0-9]` become `-`, trimmed. Process ids as endpoints are `process:<id>`.
- Automatic view ids: `index`, the element FQN, `process:<id>`.
- Feature endpoints: the relation is stored as written; `graph` consumers call
  `Model::structural(fqn) -> &str` (nearest non-feature ancestor) when they need the box.
- `ViewDef.elements` for S2 before S3 exists: S2 ships `views::visible` as a stub that returns the
  root elements for `index` and `[]` otherwise, marked `// S3`; S3 replaces it. This is the one
  shared function body.

### 2.4 Function signatures

```rust
// S1  landkit_core::{parse, cst, fmt}
pub fn parse(file: u32, text: &str) -> Parsed;
pub struct Parsed { pub root: cst::Node, pub diagnostics: Vec<Diagnostic> }   // L0xx only
// cst: lossless. Node { kind: SyntaxKind, span: Span, children: Vec<Child> }, Child = Node | Token
//      Token { kind: TokenKind, span: Span }; concatenating all tokens (trivia included) = text.
// SyntaxKind: File, Landscape, Team, Element, Process, View, Relation, Step, Property, Meta, Block,
//             Path, Refs, Value, List, Error.   TokenKind: Ident, String, Bare, Arrow, BiArrow,
//             Colon, Comma, Dot, LBrace, RBrace, LBracket, RBracket, Newline, Whitespace, Comment, Error
pub fn format(text: &str) -> String;                                          // idempotent

// S2  landkit_core::{resolve, check, select}
pub fn analyze(ws: &Workspace) -> Analysis;
pub struct Analysis { pub files: Vec<Parsed>, pub model: Model }    // model.diagnostics = L0xx–L3xx, L5xx
pub fn report(model: &Model, strict: bool) -> Report;
pub fn select(model: &Model, items: &[String]) -> Result<Vec<String>, Diagnostic>;  // FQNs, model order

// S3  landkit_core::{views, mermaid}
pub fn visible(model: &Model, view: &ViewDef) -> Vec<String>;
pub fn view_graph(model: &Model, view_id: &str) -> Option<ViewGraph>;
pub fn to_mermaid(g: &ViewGraph) -> String;

// S4  landkit_core::{query, answer}
pub fn summary(m: &Model, depth: u32) -> Answer;      pub fn describe(m: &Model, id: &str) -> Result<Answer, QueryError>;
pub fn find(m: &Model, q: &str) -> Answer;            pub fn deps(m: &Model, id: &str, dir: Dir, depth: u32) -> Result<Answer, QueryError>;
pub fn impact(m: &Model, id: &str) -> Result<Answer, QueryError>;
pub fn path(m: &Model, a: &str, b: &str) -> Result<Answer, QueryError>;
pub fn process(m: &Model, id: &str) -> Result<Answer, QueryError>;
pub struct Answer { pub head: String, pub lines: Vec<Line>, pub json: serde_json::Value }
pub struct Line { pub text: String /* valid .land */, pub note: Option<String> /* becomes `# note` */, pub key: String /* cursor */ }
pub fn render(a: &Answer, max_tokens: u32, after: Option<&str>, next_cmd: &str) -> String;   // §5 text
pub enum QueryError { Unknown { id: String, suggest: Option<String> } }
pub struct ImpactSet { pub hard: Vec<String>, pub soft: Vec<String>, pub processes: Vec<String>, pub teams: Vec<String> }
pub fn impact_set(m: &Model, id: &str) -> ImpactSet;                          // shared with the viewer fixture

// S5  landkit_core::edit
pub fn apply(ws: &Workspace, ops: &[EditOp], opts: &ApplyOptions) -> Result<EditResult, EditError>;
pub struct ApplyOptions { pub dry_run: bool, pub force: bool, pub file: Option<String> }
pub struct EditResult { pub changed: bool, pub files: Vec<SourceFile> /* new text of changed files */,
    pub diff: String /* unified */, pub before: Counts, pub after: Counts, pub diagnostics: Vec<Diagnostic> }
pub enum EditError { Unknown { id: String, suggest: Option<String> }, Referenced { id: String, by: Vec<String> },
    AddsErrors { diagnostics: Vec<Diagnostic> }, Invalid { message: String } }

// S6  landkit_bpmn
pub fn bind(a: &mut Analysis, ws: &Workspace, read: &dyn Fn(&str) -> Option<String>);  // fills steps, derived relations, L4xx
pub fn links(model: &Model, bpmn_path: &str, xml: &str) -> serde_json::Value;          // { process, tasks: [{ id, name, type, uses, origin }] }
pub fn scan(model: &Model, files: &[(String, String)]) -> String;                      // suggested `process` blocks, valid .land

// S7  landkit_layout
pub fn layout(g: &ViewGraph) -> Layout;
// S8  landkit_layout
pub fn render_svg(g: &ViewGraph, l: &Layout, opts: &SvgOptions) -> String;
pub struct SvgOptions { pub standalone: bool }   // true: xmlns + <style>VIEW_CSS</style> inside the svg
pub const VIEW_CSS: &str;
pub fn layout_json(g: &ViewGraph, l: &Layout) -> serde_json::Value;                    // §4 last paragraph
```

Derived relations (S6): for each process step target, `Relation { from: "process:<id>", to: target,
derived: Some(id), label: None }`, deduplicated; S4 and S3 treat them like written relations.

### 2.5 View graph and layout

```rust
// landkit_core::graph
pub struct ViewGraph { pub id: String, pub title: String, pub direction: Direction,
    pub nodes: Vec<VNode>, pub edges: Vec<VEdge> }      // nodes: parents before children, then source order
pub struct VNode { pub id: String, pub parent: Option<String> /* visible parent */, pub kind: Kind,
    pub title: String, pub tech: Option<String>, pub desc: Option<String>, pub owner: Option<String>,
    pub status: Status, pub external: bool, pub implicit: bool, pub compound: bool /* drawn expanded */,
    pub drill: Option<String> /* view id opened by double-click */, pub features: u32, pub processes: u32 }
pub struct VEdge { pub id: String /* relation id, or "{from}=>{to}" when lifted or merged */,
    pub from: String, pub to: String, pub label: Option<String>, pub is_async: bool /* all merged are async */,
    pub count: u32, pub rels: Vec<String> }
// Features are never nodes; they count into `features` of their parent. Process views: no process node.

// landkit_layout::geometry — integers only
pub struct Layout { pub width: i32, pub height: i32, pub nodes: Vec<NodeBox>, pub edges: Vec<EdgePath> }
pub struct NodeBox { pub id: String, pub x: i32, pub y: i32, pub w: i32, pub h: i32 }   // absolute, top-left
pub struct EdgePath { pub id: String, pub points: Vec<(i32, i32)>, pub label: Option<LabelBox> }
pub struct LabelBox { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
pub const LEAF: (i32, i32) = (240, 120);  pub const SYSTEM: (i32, i32) = (280, 140);
pub const PAD: i32 = 32;  pub const TITLE_BAND: i32 = 40;  pub const RANK_GAP: i32 = 96;  pub const NODE_GAP: i32 = 48;
pub fn leaf_size(kind: Kind) -> (i32, i32);
// landkit_layout::text
pub fn mono_width(chars: usize, px: i32) -> i32;        // ceil(chars * px * 6 / 10)
pub fn label_size(text: &str) -> (i32, i32);            // 12 px mono, + 8 px padding each side, height 20, max 28 chars then "…"
```

Layout order: `nodes` and `edges` in `ViewGraph` order. Origin (0, 0), 24 px outer margin.

### 2.6 Edit operations (`ops.rs`; JSON lines of `apply`, `land_edit.ops`)

```rust
#[derive(Serialize, Deserialize)] #[serde(tag = "op", rename_all = "lowercase")]
pub enum EditOp {
  Add { kind: String, id: String, title: Option<String>, #[serde(default)] props: Props },  // kind: element kinds, team, process
  Set { id: String, props: Props },          Unset { id: String, keys: Vec<String> },
  Connect { from: String, to: String, label: Option<String>, #[serde(default)] props: Props },
  Disconnect { from: String, to: String, label: Option<String> },
  Link { process: String, element: String, targets: Vec<String>, note: Option<String> },
  Unlink { process: String, element: String, targets: Option<Vec<String>> },
  Rename { id: String, to: String },         Move { id: String, parent: Option<String> },
  Remove { id: String, #[serde(default)] cascade: bool },
}
pub type Props = IndexMap<String, serde_json::Value>;   // string, bool, number or array of strings; "meta.k" sets a meta key
```

`id` in `Set`/`Unset`: element FQN, team id, `process:<id>`, or a relation id (2.3).

### 2.7 SVG / DOM contract (S8 writes, S9 and S11 read)

```html
<svg class="lk-view" data-view="{view id}" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-label="{title}">
  <g class="lk-compounds">   <!-- depth ascending -->
    <g class="lk-node lk-compound lk-kind-{kind} lk-status-{status} [lk-external] [lk-implicit]"
       data-id="{fqn}" data-kind="{kind}" data-owner="{team}" tabindex="0" role="button" aria-label="{kind} {title}">
      <rect class="lk-shape" x y width height rx="6"/> <text class="lk-eyebrow">…</text> <text class="lk-title">…</text>
    </g>
  </g>
  <g class="lk-edges">
    <g class="lk-edge [lk-async]" data-id="{edge id}" data-from="{fqn}" data-to="{fqn}" data-count="{n}">
      <path class="lk-edge-line" d="M…"/> <path class="lk-edge-hit" d="M…"/>   <!-- hit: 12 px transparent -->
      <g class="lk-edge-label"><rect/><text>label[ ×n]</text></g>
    </g>
  </g>
  <g class="lk-nodes">
    <g class="lk-node lk-kind-{kind} lk-status-{status} [lk-external] [lk-implicit]" data-id data-kind data-owner
       [data-drill="{view id}"] tabindex="0" role="button" aria-label>
      <rect|path class="lk-shape"/> <text class="lk-eyebrow"/> <text class="lk-title"><tspan/>…</text>
      <text class="lk-tech"/> <text class="lk-desc"><tspan/>…</text> <text class="lk-foot"/>
    </g>
  </g>
</svg>
```

- One arrowhead `<marker id="lk-arrow-{view id slug}">` per svg in `<defs>`; the slug keeps ASCII letters, digits and `-` and writes every other char as `_<hex>_`, so distinct view ids never share a marker id.
- All colour comes from `VIEW_CSS` on these classes with `var(--bpmnkit-*, <hex>)` (§9 table); no
  `style=` or `fill=` attribute for brand colours. Attribute values are XML-escaped.
- State classes, set only by the viewer and styled in `VIEW_CSS`: `lk-selected`, `lk-dim`,
  `lk-hover`, `lk-lens-hard`, `lk-lens-soft`, `lk-lens-step`, `lk-lens-hue-{0..7}` (owner lens).
- Same input gives the same bytes; numbers are integers; attributes in the order shown.

Page payload (S11 writes, S9 reads; `contract.ts` type `Payload`):

```html
<div id="lk-app"></div>
<script type="application/json" id="lk-data">
{ "landkit": 1, "live": false, "model": { …§4… },
  "views": { "<view id>": { "title": "…", "svg": "<svg …>", "nodes": ["fqn"], "edges": [{ "id": "…", "from": "…", "to": "…", "rels": ["…"] }] } } }
</script>
```

`<` inside the JSON is written `<`. Viewer entry: `mount(el: HTMLElement, payload: Payload): Viewer`,
auto-called on `#lk-app` + `#lk-data` when both exist. With `live: true` the viewer opens
`EventSource("/events")`; on `reload` it fetches `/data.json` (same `Payload`) and keeps the URL state.
URL state: `#view=<id>&select=<fqn>&lens=<owner|status|tag:<t>|process:<id>|impact>` (URL-encoded).

### 2.8 Fixtures (S0, `crates/landkit-core/tests/fixtures/`)

| File | Content | Used by |
|---|---|---|
| `tiny.land`, `mid.land`, `detailed.land` | the §2.1 examples, verbatim | all |
| `detailed/processes/order-to-cash.bpmn` | 5 tasks: `Task_PlaceOrder`, `Task_Review` (user task), `Task_Charge` (job `charge-card`), `Task_Invoice` (job `create-invoice`), `Task_Ship`; one `landkit:uses` property on `Task_Ship` = `wms.ship` | S6, S10 |
| `writers/*.land` | the four `.land` variants from the round-3 experiment (quoted values, ` : ` spacing, feature as source) | S1, S2 |
| `errors/*.land` + `errors/*.json` | one small file per code L001–L503 (BPMN codes: S6 adds) with the expected diagnostics | S1, S2, S6 |
| `detailed.model.json` | expected `export json` (hand-written by S0 without BPMN binding; S6 adds `detailed.bound.model.json`) | S2, S9 |
| `lens-cases.json` | `[{ "impact": "psp", "hard": [...], "soft": [...], "processes": [...], "teams": [...] }, …]` for `detailed` (5 cases) | S4, S9 |
| `sample-view.svg`, `sample-payload.json` | hand-written to 2.7 for the `mid` index view | S8 (shape check), S9 |

### 2.9 S0 decisions and deviations (2026-12-12, frozen with the contracts)

| Topic | Decision |
|---|---|
| JSON output | `None` omitted, lists and maps always written (the §4 example abbreviates teams, processes and views); maps and `meta` sorted by key; `Model::to_json` = serde pretty, 2-space indent, trailing newline. `Diagnostic` deserialises by hand (`name` derived from `code`) |
| `ownerFrom` | only when the owner is inherited; absent when declared on the element |
| Columns | 1-based, counted in chars (`SourceFile::line_col`) |
| Codes | `Code::ALL`, `name()` kebab names (L4xx: `bpmn-unreadable`, `bpmn-process-missing`, `step-id-unknown`, `step-target-unknown`, `service-task-unlinked`, `job-type-conflict`, `links-differ`); `L407` warning, `L406` error |
| `landkit` crate | `src/lib.rs` is the crate root (all modules, `run()`); `src/main.rs` and `src/bin/bpmnkit-land.rs` call it, since one `main.rs` in two `[[bin]]` targets makes cargo warn. S10/S11 add modules under `lib.rs` and `cmd.rs` (S0 files hold the `mod` lines) |
| Helpers added | `Diagnostic::new/with_hint/with_fix`, `sort_diagnostics`, `Counts::of`, `Report::new(diags, strict)`, `Kind::{ALL, as_str, parse}`, `graph::lifted_edge_id`, `geometry::MARGIN`, `text::{clamp_label, LABEL_MAX_CHARS}` (cut = 27 chars + `…`); `leaf_size(Group)` = `SYSTEM` |
| Automatic element views | only for elements with a non-feature child (detailed: `commerce`, `commerce.shop`); visible = scope, its children, then outside neighbours collapsed to the child of the lowest common ancestor, each block in source order; features never listed. Index title = landscape title, else `index` |
| Explicit view `depth` | counts levels from the scope (root level = 1); `payments-scope` = `[commerce.shop, commerce.billing, psp]`, no added ancestors |
| `require` (L301) | applies to `system component store queue` at the root or directly in a group; not to `group`/`actor` (else §2.1 detailed fails its own strict mode) |
| L303 | an element counts as related when it or a descendant is a relation endpoint or a step target |
| `detailed.model.json` | no BPMN binding: `bpmn.found = false`, steps `origin: land` without name/type/order, no derived relations, no L4xx; `diagnostics: []`. S2 compares with `views.*.elements` of non-index views blanked until S3 lands; message/hint text of `tiny.model.json` (two L101) may be reworded by S2, code and position may not |
| `errors/*.json` | `[{ code, severity, line, col }]` (position of the start; no message). Choices: L202 = a root-level name that matches several nested elements and no root element; L102 replaces L101 for the same id; L002 at the opening keyword; L210 at the first element's keyword; L205 = relation to a team |
| `writers/*.land` | the round-3 outputs were not kept; four variants reconstructed from the §12.1 notes (`quoted`, `spacing`, `feature-source`, `flat`) |
| `lens-cases.json` | over the unbound `detailed.model.json`; all arrays sorted; descendants count for the impacted element; edges inside the impacted subtree ignored; soft = reached through at least one async edge; processes = steps touching any impacted/affected subtree; teams = owners of the element and of hard + soft |
| `contract.ts` | JSON imports widen string unions, so the Vitest check validates `sample-payload.json` at runtime against the exported enum arrays (`KINDS`, `STATUSES`, …) instead of a compile-time assignment |
| `detailed.land` | also copied to `detailed/main.land` (test asserts equal) so `processes/order-to-cash.bpmn` resolves relative to it |

## 3. CLI and MCP surface (S10, S11)

Exactly §7. Details the design leaves open:

```text
landkit [--root <dir>=.] [--json] [--max-tokens <n>=2000] <command>
  check [--strict]                 exit 0 ok, 1 diagnostics at failing level, 2 usage or IO
  fmt [--check] [files…]           --check: exit 1 and list files that would change
  summary [--depth n=1] | describe <id> | find <selector|text> | deps <id> [--in|--out|--both] [--depth n=1] [--after <cursor>]
  impact <id> | path <a> <b> | process <id>
  add <kind> <fqn> ["Title"] [k=v…] | set <id> k=v… | unset <id> k… | connect <a> <b> [--label t] [k=v…] | disconnect <a> <b> [--label t]
  link <process> <bpmnElementId> <target…> [--note t] | unlink <process> <bpmnElementId> [target…]
  rename <id> <new-id> | move <id> <new-parent|-> | remove <id> [--cascade] | apply   (JSON lines on stdin)
      write flags: --dry-run  --force  --file <path>
  views | layout <view> --json | export json|svg|html|mermaid [--view <id>=index] [-o <file|dir>]
  bpmn links <file.bpmn> | bpmn scan
  serve [--port n=4270] | guide | schema | init [--ai] | mcp
```

- Workspace loading (`load.rs`): all `*.land` under `--root`, recursive, skipping dot-directories,
  `node_modules`, `target`; sorted by path. No `.land` file: exit 2 with a hint to `landkit init`.
- stdout = result, stderr = human diagnostics; with `--json` every command prints one JSON document.
- `k=v` values: `[a,b]` is a list, `true`/`false` booleans, everything else a string.
- `init`: writes `main.land` with the `mid` example as comments plus `A -> B`; `--ai` appends a
  5-line "landkit" block (run `landkit guide`) to `AGENTS.md`, else `CLAUDE.md`, else creates `AGENTS.md`; idempotent.
- MCP: JSON-RPC 2.0 over stdio, one message per line; methods `initialize`, `tools/list`,
  `tools/call`, `resources/list`, `resources/read`, `ping`. Protocol version `2025-06-18`.

| Tool | Input schema (all optional unless marked) |
|---|---|
| `land_summary` | `{ depth, max_tokens }` |
| `land_describe` | `{ id* , max_tokens }` |
| `land_find` | `{ query*, max_tokens }` |
| `land_deps` | `{ id*, direction: "in"\|"out"\|"both", depth, after, max_tokens }` |
| `land_impact` | `{ id*, max_tokens }` |
| `land_path` | `{ from*, to*, max_tokens }` |
| `land_process` | `{ id*, max_tokens }` |
| `land_check` | `{ text, strict }` → the §3 report |
| `land_edit` | `{ ops*: EditOp[], dry_run, force }` → `EditResult` JSON |
| `land_view` | `{ view, format: "land"\|"svg" }`; no `view` → list |

Tool results: one `text` content item (landkit text; JSON for `land_check`, `land_edit`);
`isError: true` with the diagnostic JSON on failure. Root: `--root`, else the process cwd.

## 4. Streams

Each stream reads: CLAUDE.md, `02-design.md` (the sections named), this file's sections 1, 2, 6 and
its own block. "Tests" lists the minimum; write each before its code.

### S0 — contracts (opus)

- **Goal:** everything in section 2 exists, compiles and is tested, so waves 1–3 never touch shared files.
- **Files:** root `Cargo.toml` (3 workspace deps), `Cargo.lock`, the four `Cargo.toml`, all `lib.rs`
  and empty module files, `source.rs diag.rs model.rs graph.rs ops.rs geometry.rs text.rs`, schema,
  fixtures (2.8), `packages/landkit-viewer/{package.json,tsconfig.json,vitest.config.ts,src/contract.ts,src/index.ts}`.
- **Tests:** `Code` name/severity table complete (32 codes, no duplicates); `Diagnostic` JSON equals the
  §3 example; `detailed.model.json` deserialises into `Model` and serialises back to the same bytes;
  fixture models pass the schema check; `EditOp` round-trips one JSON line per variant; relation id
  slug cases; `mono_width`, `label_size`, `leaf_size`; TS: `sample-payload.json` type-checks as `Payload`.
- **Accept:** `cargo test -p landkit-core -p landkit-layout` green; `landkit --version` prints; `pnpm
  --filter @bpmnkit/landkit-viewer typecheck` green; fixtures `tiny/mid/detailed.land` equal §2.1.
- **Needs:** nothing.

### S1 — syntax: lexer, lossless tree, formatter (sonnet)

- **Goal:** §2.2 grammar with the round-3 notes; error recovery per line; `fmt` (D35).
- **Files:** `lex.rs cst.rs parse.rs fmt.rs`, `tests/syntax.rs`, `tests/fmt.rs`.
- **Tests:** losslessness (tokens concatenate to the input) for every fixture and for the `errors/`
  files; `A -> B`; lists and chains; sourceless `-> b` in a block; one-line block with commas; flat
  dotted declaration; `team -> x` is a relation; `#` comment rules (`file.bpmn#Id` and `"#payments"`
  are not comments); bare URL value; ` : ` spacing; ids with `-`; CRLF; L001–L004 with spans, L003
  fix for single quotes; an error line does not hide the next statement; unclosed block at EOF;
  `fmt` idempotent, keeps comments, statement order and chosen quotes, rewrites aliases and
  indentation (2 spaces), `fmt(detailed) == detailed`; no panic on 200 random byte strings (fixed seed
  table in the test, no RNG crate).
- **Accept:** all four `writers/*.land` parse with zero diagnostics.
- **Needs:** S0.

### S2 — model: resolve, check, selectors (opus)

- **Goal:** `analyze` builds the §4 model from one or many files; diagnostics L1xx, L2xx, L3xx, L5xx;
  selectors (§2.3).
- **Files:** `resolve.rs check.rs select.rs`, `views.rs` (only the `visible` stub of 2.3),
  `tests/model.rs`, `tests/check.rs`, `tests/select.rs`.
- **Tests:** `detailed.land` → `detailed.model.json` byte-equal; tiny → two implicit systems + L101;
  lexical resolution (block, enclosing, root) and L202; forward references; flat = nested;
  re-declaration merge across two files and L103; containment table and L104; owner inheritance and
  `ownerFrom`; `<->` gives two relations; chain and list fan-out carry label and props; feature
  endpoints kept as written, `structural()`; L102 near-miss (distance ≤ 2) with fix; L110 with
  did-you-mean fix; L111, L112, L203 (quoted = bare label), L204, L205, L210 info; `strict` turns
  L101 into an error; `require: [owner]` → L301; L302–L305; view statements → `ViewDef`, L501–L503;
  selectors: path, `.*`, `.**`, each `key=value`, union, unknown key; every `errors/*.land` gives
  exactly its `errors/*.json`; a broken file still yields the rest of the model.
- **Accept:** `report()` JSON for the fixtures is stable (insta snapshot); no `HashMap` iteration in output paths.
- **Needs:** S1.

### S3 — views and Mermaid (sonnet)

- **Goal:** `visible`, `view_graph` for automatic and explicit views (§2.3 Views), edge lifting and
  merging, `to_mermaid`.
- **Files:** `views.rs` (replaces the stub), `mermaid.rs`, `tests/views.rs`.
- **Tests:** `index` of `detailed` (3 root boxes + actor, lifted edges with counts); element view =
  children + outside neighbours collapsed to the highest ancestor outside the scope; `process:<id>`
  view; explicit view with `of`, `include`, `exclude`, `depth: 2`, `direction`; merged edge is async
  only when all parts are; edge ids (single = relation id, merged = `a=>b`); `drill` set only when the
  element has a view; `features`/`processes` counts; node order parents first; Mermaid snapshot for `mid`.
- **Accept:** `view_graph` snapshots (insta, JSON) for every view of the three fixtures.
- **Needs:** S2.

### S4 — queries and budgeted text (sonnet)

- **Goal:** §5 read path: seven queries, `render` with `--max-tokens` and cursor, `impact_set`.
- **Files:** `query.rs answer.rs`, `tests/query.rs`.
- **Tests:** each query on `detailed` as an insta text snapshot; every text output parses with zero
  L0xx (output is valid landkit); `impact psp` equals the §5 example; all `lens-cases.json` cases;
  hard before soft; derived process relations cross into `impact` and `deps`; `path` shortest and
  none; unknown id → `QueryError::Unknown` with suggestion; budget: cut is deterministic, the
  trailer names the count and the next command, `--after` continues with no overlap and no gap;
  `json` field holds the same items as the lines.
- **Accept:** snapshots reviewed for token economy (no line over 100 chars, no repeated prefixes).
- **Needs:** S2.

### S5 — edits (opus)

- **Goal:** §6 write path on the lossless tree: all ten ops, atomic `apply`, minimal diffs.
- **Files:** `edit.rs`, `edit/place.rs`, `edit/rename.rs`, `edit/diff.rs`, `tests/edit.rs`.
- **Tests:** each op applied twice = second is `changed: false`; `add` into an existing block, as a
  flat dotted statement, into a new file with `--file`; placement rules of §6 (after the last
  relation with the same source, …); `set` replaces in place, adds a block to a block-less statement,
  `meta.k`; `unset`; `connect` identity (from, to, label); `disconnect`; `link`/`unlink`; `rename`
  updates declarations, relation endpoints (relative and dotted), steps, view selectors, `owner:` for
  teams; `move` rewrites paths; `remove` refused with `Referenced`, `--cascade` removes relations and
  steps; untouched lines and comments byte-identical; diff is a valid unified diff; a write that adds
  an error → `AddsErrors` and no file change, `force` overrides; `dry_run` returns the diff and no
  files; batch of 5 ops where the 4th fails changes nothing; result re-parses and `fmt` leaves it unchanged.
- **Accept:** building `mid.land` from an empty workspace with 12 ops yields a model equal to `mid`'s.
- **Needs:** S2.

### S6 — BPMN bridge (sonnet)

- **Goal:** D20, D21: bind processes to `.bpmn` files, L4xx, `links`, `scan`.
- **Files:** `crates/landkit-bpmn/src/*`, `tests/bind.rs`, fixtures `errors/L40x*`, `detailed.bound.model.json`.
- **Interfaces used:** `bpmnkit_bpmn::parse_bpmn`, `ZeebeExtensions.task_definition`, `.properties`.
- **Tests:** `detailed` bound: 5 steps with name, type, `order` (flow order: BFS from the start
  events, ties by document order), origins `land`/`job`/`bpmn`; `job: [a, b]` binds both; step
  target unknown L404; file missing → L401 and steps kept; L402, L403 with a rename hint when a task
  name matches; L405 info, warning in strict; L406; L407 when `.land` and `landkit:uses` disagree;
  derived relations added once; path relative to the `.land` file; `links` JSON for the fixture;
  `scan` output parses with zero diagnostics and skips processes already declared.
- **Accept:** `detailed.bound.model.json` byte-equal.
- **Needs:** S2.

### S7 — layout engine (opus)

- **Goal:** §8: recursive layered layout, integer output, deterministic and stable.
- **Files:** `layered.rs compound.rs route.rs`, `tests/layout.rs`, `tests/graphs/*.json` (hand-built `ViewGraph`s; no dependency on S2/S3).
- **Tests:** single node; `A -> B` down and right; ranks follow edge direction; cycle broken in source
  order; long edge gets dummy nodes and a straight segment; label box sits on its edge and overlaps
  no node; compound sized by content + `PAD` + `TITLE_BAND`; nested 3 levels; edge crossing a
  compound border enters through the border (no pass through a sibling box); invariants on 30
  generated graphs (table-driven seeds): no two sibling boxes overlap, children inside parents, all
  coordinates ≥ 0, every edge has ≥ 2 points and starts/ends on its node borders; determinism: two
  runs byte-equal; stability: appending a node to container X leaves boxes outside X's ancestors
  unchanged; 200 nodes / 400 edges under 200 ms in a release-mode test marked `#[ignore]`.
- **Accept:** insta snapshots of `Layout` for 8 graphs; crossing count on the fixture graphs recorded in the snapshot (regressions visible).
- **Needs:** S0.

### S8 — SVG renderer (sonnet)

- **Goal:** `render_svg` to contract 2.7, `VIEW_CSS` to the §9 aesthetics table, text wrapping, `layout_json`.
- **Files:** `svg.rs shapes.rs css.rs`, `text.rs` (adds `wrap`), `tests/svg.rs`. Tests build `ViewGraph` + `Layout` by hand.
- **Tests:** structure equals 2.7 (group order, classes, data attributes; compare the class/attribute
  skeleton with `sample-view.svg`); shape per kind (rect, cylinder path, pill, actor head, dashed
  compound); status and external classes; async edge class; merged count `×n`; title wraps to ≤ 2
  lines, desc ≤ 3, ellipsis; XML escaping of `<&"` in titles and ids; `standalone` adds xmlns and
  the style block, otherwise none; no hex colour outside `var(--bpmnkit-…, #hex)` except the semantic
  status colours; `VIEW_CSS` has every state class of 2.7 and a `prefers-reduced-motion` rule;
  output parses with `bpmnkit-xml` (dev-dependency) ; byte-stable.
- **Accept:** standalone SVG of the sample graph opens in a browser and matches §9 (screenshot in the hand-back).
- **Needs:** S0.

### S9 — viewer package (sonnet)

- **Goal:** §9 interactions over the 2.7 payload; bundle + CSS generated into `crates/landkit/assets/`.
- **Files:** `packages/landkit-viewer/src/{mount,state,url,views,select,search,lens,details,keys,chrome,live,style}.ts`,
  `scripts/build.mjs` (esbuild → `dist/viewer.min.js`, `dist/viewer.css`, copies both to
  `crates/landkit/assets/`), `tests/*.test.ts` (happy-dom), `README` not needed (private).
- **Rules:** no framework; state in one plain store module (no Zustand: not a Preact app); never
  creates or restyles nodes, only swaps the view SVG and toggles the 2.7 state classes; chrome
  follows `--bpmnkit-ds-*` rules (CLAUDE.md brand tokens); `UI_TOKENS_CSS` from `@bpmnkit/ui` is
  prepended to `viewer.css`; pan/zoom via `ViewportController` from `@bpmnkit/canvas`, bundle ≤ 60 KB
  minified (test), else an own pan/zoom module.
- **Tests:** mount renders the `index` view from `sample-payload.json`; click selects and dims
  unrelated nodes and edges; double-click / Enter on `data-drill` switches view and pushes history;
  breadcrumb; Esc goes up; URL round-trip (`view`, `select`, `lens`); search ranks id > title > tag >
  tech and jumps; each lens sets the expected classes; impact lens equals every `lens-cases.json`
  case; process lens step walk with arrow keys; details panel content and the copyable command;
  arrow keys move along edges; `live: true` refetches on `reload` and keeps state; drift test:
  building in memory equals the checked-in `crates/landkit/assets/viewer.{js,css}`; a11y: nodes
  focusable, panel has headings, focus visible.
- **Accept:** `pnpm --filter @bpmnkit/landkit-viewer build typecheck check test` green; screenshot light + dark of the sample page.
- **Needs:** S0.

### S10 — CLI (sonnet)

- **Goal:** section 3 command set except `serve`, `mcp`, `export html`; `guide`, `schema`, `init`.
- **Files:** `crates/landkit/src/{main.rs,load.rs,cli.rs,cmd/*}`, `assets/guide.md`, `tests/cli.rs` (assert_cmd + insta + tempfile).
- **Tests:** one test per command on a temp copy of the fixtures: exit codes of `check` (0/1/2,
  `--strict`); `--json` shapes; `fmt --check`; read commands equal the S4 snapshots; write commands
  change files, `--dry-run` does not, `apply` from stdin; `views`; `layout index --json` integers
  only; `export json` equals `detailed.bound.model.json`; `export svg -o dir` writes one file per
  view; `export mermaid`; `bpmn links`, `bpmn scan`; `guide` ≤ 1200 tokens (bytes / 4) and its three
  examples pass `check`; `schema` equals the schema file; `init` and `init --ai` idempotent; no
  `.land` file → exit 2 with hint; loader skips `node_modules`, `target`, dot-directories;
  `bpmnkit-land` bin runs the same commands.
- **Accept:** from an empty directory: `init`, 6 edit commands, `check`, `export svg` works end to end in one test.
- **Needs:** S3, S4, S5, S6, S7, S8 merged.

### S11 — HTML export, serve, MCP (sonnet)

- **Goal:** `export html` (single file, opens from `file://`), `serve` (std only: `TcpListener`, mtime
  poll every 300 ms, SSE), `mcp` (section 3 table).
- **Files:** `crates/landkit/src/{html.rs,serve.rs,mcp.rs}`, `tests/{html.rs,mcp.rs,serve.rs}`, `packages/landkit-viewer/tests/e2e.test.ts`.
- **Tests:** HTML contains tokens CSS + `VIEW_CSS` + viewer CSS + script + payload, no external URL,
  `</script>` in a title cannot close the block; payload validates against `Payload` (JSON test
  shared with S9: the Rust test writes it, the TS e2e test mounts it in happy-dom and finds every
  view); byte-stable export; `serve`: `GET /` page with `live: true`, `/data.json`, `/events` sends
  `reload` after a file change, binds 127.0.0.1 only, `--port 0` picks a free port; MCP:
  `initialize`, `tools/list` = 10 tools with schemas, each tool called once, `land_edit` dry run
  and real, unknown tool and malformed JSON give JSON-RPC errors, resources `landkit://guide` and
  `landkit://schema`; one Playwright smoke (`pnpm --filter @bpmnkit/landkit-viewer smoke`, not in the
  default test run): open the exported `detailed` page, click a node, drill, switch lens, no console errors.
- **Accept:** screenshots of the `detailed` export (index, shop view, process lens; light and dark) in the hand-back.
- **Needs:** S9, S10 merged.

### S12 — docs and the PR (haiku; sonnet for review fixes)

- **Goal:** docs, final gates, the one PR.
- **Files:** `apps/landing/src/content/docs/guides/landkit.md` (what it is, the three examples,
  agent loop, BPMN links, viewer) and `…/cli/landkit.md` (commands, MCP tools, codes); `doc/features.md`
  (new "landkit" section); `doc/roadmap.md` (new section "landkit — system landscapes": v1 items
  ticked, the v1.x list of §13 open); `README.md` (one paragraph + link); `doc/progress.md` (one dated
  entry for v1; stream entries were added by each stream); `examples/landkit/` (the `detailed`
  model + BPMN, ready for `landkit serve`); regenerated docspack.
- **Steps:** `pnpm --filter @bpmnkit/docspack build`; `npx bpmnkit-docs ask "landkit impact"` returns
  the new chunk; full gate (section 6); `bosun risk-check --local`; open the PR (template headings,
  summary per stream, screenshots from S8/S9/S11); `bosun review-loop <pr>` until green.
- **Accept:** `pnpm verify` green on the trunk head; PR open against `main`; no file outside the lists of this plan changed.
- **Needs:** all streams merged.

## 5. Decisions taken for the plan

| Topic | Decision |
|---|---|
| Diagnostics home | `Model.diagnostics`; BPMN codes are appended by `landkit_bpmn::bind` (core has no file access) |
| Lens parity | `lens-cases.json` is the shared truth for Rust `impact_set` and the TS lens (design §12 risk) |
| Viewer assets in the crate | generated, checked in, drift-tested by Vitest in the viewer package; `verify:rust` unchanged |
| `bpmnkit land` | second bin `bpmnkit-land`; `bpmnkit-cli` untouched |
| New external crates | none (clap, serde, serde_json, indexmap, quick-xml via `bpmnkit-bpmn`, assert_cmd, insta, tempfile are in `Cargo.lock`) |
| New devDependencies | none (esbuild, vitest, happy-dom, playwright are in the root `package.json`) |
| Published packages | none in v1: no entry in `scripts/published-packages.mjs`, no generated README/LICENSE |
| WASM | `landkit-core` and `landkit-layout` stay free of `std::fs`, time and threads; `cargo check --target wasm32-unknown-unknown -p landkit-layout` is run by S7 when the target is installed, not a CI gate |
| Layout quality check | S7 snapshots carry crossing counts; the comparison with LikeC4 on real landscapes moves to v1.x (needs real models) |

## 6. Verification gates

Cloud sessions: `bash scripts/agent-setup.sh --gates` first.

| Gate | When | Commands |
|---|---|---|
| Stream (Rust) | before hand-back | `cargo fmt --check` · `cargo clippy -p <crates touched> --all-targets --locked -- -D warnings` · `cargo test -p <crates touched> --locked` |
| Stream (TS) | before hand-back | `pnpm --filter @bpmnkit/landkit-viewer build typecheck check test` · `pnpm biome check packages/landkit-viewer` |
| Stream (docs) | every stream | one dated entry at the top of `doc/progress.md` (stream name, what exists now) |
| Merge | orchestrator, after each merge into trunk | `cargo fmt --check` · `cargo clippy --workspace --all-targets --locked -- -D warnings` · `cargo test --workspace --locked` · `pnpm biome check .` |
| Final | S12, on the trunk head | `pnpm verify` (build, typecheck, check, test, `verify:rust`) · `pnpm --filter @bpmnkit/docspack build` · docs of S12 present · `bosun risk-check --local` · `bosun gate <name>` for each configured gate |
| PR | after every push | `bosun review-loop <pr>`, one step at a time |

Done for v1 = the Final gate is green, zero Biome warnings, zero type errors, no skipped test, and
the §13 "In v1" column is covered by a test named in section 4.

## 7. Risks for the run

| Risk | Handling |
|---|---|
| S2 or S5 exceeds 1500 lines | split by file: S2 → `resolve` then `check` (two sessions, same branch order); S5 → `rename.rs` + `move` as a follow-up session |
| Contract gap found mid-wave | stream reports it; orchestrator commits the fix on trunk; no stream edits S0 files itself |
| Layout looks poor on `detailed` | S7 accept needs the snapshots; the orchestrator views S8's SVG of `detailed` after wave 4 and may spawn one opus follow-up on `claude/landkit-layout` |
| `ViewportController` pulls `@bpmnkit/core` into the bundle | the 60 KB test fails → own pan/zoom (≈ 120 lines), no contract change |
| `Cargo.lock` conflicts between streams | only S0 changes dependencies; later streams must not add any |
| Owner questions | at most one, at the end (PR size / new crates), per section 1 |
