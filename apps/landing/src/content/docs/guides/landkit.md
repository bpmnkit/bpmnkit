---
title: System landscapes with landkit
description: Describe teams, systems and processes in .land files, query them with token-budgeted commands, link BPMN tasks to the systems they use and view the result in a live viewer or from an agent over MCP.
sidebar:
  order: 26
---

`landkit` keeps a system landscape in plain `.land` files. Every `*.land` under the workspace root is
merged into one model. You and your agent ask the tool; nobody reads the files to find an answer.

## The language

```land
team payments "Payments team"
actor customer "Customer"
system shop "Web shop" {
  owner: payments
  component api "Shop API" { tech: Rust }
  store db "Orders DB"
  api -> db
}
customer -> shop.api: orders
```

- Kinds: `group actor system component store queue feature`; teams own elements.
- Relations: `a -> b: label { async: true }`, `a <-> b`, `a -> b, c`. Sync relations are hard dependencies, async ones soft.
- Props: `owner tech status tags external description`; `meta.k` for others. `#` starts a comment.
- Names resolve lexically, and `shop.api` works from anywhere.
- `landscape "Shop" { strict: true, require: [owner] }` sets the rules `check` enforces; `view id "Title" { include: [...] }` declares a view next to the automatic ones.

## The CLI

```sh
landkit init --ai                   # starter main.land, AGENTS.md block
landkit check --json                # exit 0 ok, 1 errors, 2 usage or IO
landkit fmt
landkit summary                     # roots and counts
landkit find kind=component tech=Rust
landkit impact psp                  # who breaks if psp breaks
landkit deps shop.api --out --depth 2
landkit add component shop.cart "Cart" tech=Rust owner=payments --dry-run
landkit connect shop.cart shop.api --label reads
```

Long answers end with `# truncated: N more; next: … --after <key>`; run that command. `--max-tokens`
sets the budget and `--json` gives one JSON document. Edits that add errors are refused unless
`--force`; `--dry-run` shows the diff. `landkit --help` and `<command> --help` list every command and
argument; `landkit guide` prints the agent guide and `landkit schema` the JSON schema.

## MCP

`landkit mcp` serves ten tools on stdio: `land_summary`, `land_describe`, `land_find`, `land_deps`,
`land_impact`, `land_path`, `land_process`, `land_view`, `land_check` and `land_edit` (the single,
idempotent write tool). The resources `landkit://guide` and `landkit://schema` hold the guide and schema.

```json
{ "mcpServers": { "landkit": { "command": "landkit", "args": ["mcp", "--root", "."] } } }
```

## BPMN links

A process binds a BPMN file, and each step names a BPMN element and what it uses:

```land
process order-to-cash "Order to cash" {
  bpmn: processes/order.bpmn#Process_1
  step Task_Ship -> wms.ship
}
```

Set `job: charge-card` on an element and service tasks with that job type bind automatically. An
optional `zeebe:property name="landkit:uses"` in the BPMN is read as a second source.
`landkit bpmn links order.bpmn` lists a file's links and whether they resolve; `landkit bpmn scan`
does it for every `.bpmn` below the root. `landkit link` and `unlink` edit steps.

## Viewer and export

- `landkit serve [--port 4270]` serves a viewer on 127.0.0.1 that reloads when a `.land` or `.bpmn` file changes.
- `landkit export html -o landscape.html` writes one self-contained page; `export svg -o out/` one SVG per view; `export json`; `export mermaid --view index`.
- `landkit views` lists views; `landkit layout <view>` prints a layout.

The viewer (`@bpmnkit/landkit-viewer`, in this repository, not published) swaps pre-rendered SVG
views, lenses and detail panels over the embedded model.

See it running: the [landkit page](/landkit) embeds the viewer export of the "Acme retail" fixture
(`crates/landkit-core/tests/fixtures/detailed`). A Rust test keeps that file fresh.
