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

- Kinds: `group actor system component store queue feature secret`; teams own elements.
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

`landkit mcp` serves eleven tools on stdio: `land_summary`, `land_describe`, `land_find`, `land_deps`,
`land_impact`, `land_path`, `land_process`, `land_secrets`, `land_view`, `land_check` and `land_edit`
(the single, idempotent write tool). The resources `landkit://guide` and `landkit://schema` hold the guide and schema.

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

## Secrets

A `secret` inside a system or component describes a credential the system needs. It never holds the
value: it says where the value lives, under which name the system reads it, and how to create it.

```land
system vault "Secrets vault" { external: true, owner: payments }
system billing "Billing" {
  secret stripe-key "Stripe API key" {
    in: vault                     # element that stores it; must resolve
    path: kv/billing/stripe       # location in that store
    env: STRIPE_API_KEY           # env var or mount name the system reads
    create: "Stripe dashboard > Developers > API keys"
    rotate: 90d
  }
  charge -> stripe-key            # a relation to a secret means "uses"
}
```

- `owner` is inherited; `desc`, `tags`, `links` and `status` work as on other elements.
- `check`: an unknown `in` is `L201`; strict mode requires `in` and `create` (`L307`); one `env` twice in a
  system is `L308`. Anything in a `.land` or BPMN file that looks like a real credential (`sk_live_…`,
  `ghp_…`, `xoxb-…`, `AKIA…`, PEM blocks, JWTs, long high-entropy tokens), in a value, title, label or
  comment, is error `L306` (escaped or entity-encoded forms included); it is masked as `REDACTED…` in
  every output: CLI, export, MCP result, `serve` and the viewer. No write, even with `--force` or MCP
  `force: true`, puts such a value into a `.land` file. The detector is a heuristic: a short password
  or a custom token format is not recognised.
- BPMN: connector refs `{{secrets.NAME}}` and FEEL `secrets.NAME` bind to the secret whose `env` (or id)
  is `NAME`, so `landkit impact stripe-key` lists the process steps; an unknown name is `L408`.
- `landkit secrets [selector] [--format text|json|env]` prints the checklist per system (env, store,
  create, owner, rotation, users, BPMN refs); `--format env` writes a `.env.example` with empty values.
  Over MCP: `land_secrets`.
- The viewer draws secrets as small key cards, lists them in a "Secrets" panel section and has a
  `secrets` lens that marks who uses and who stores the selected secret.

## Viewer and export

- `landkit serve [--port 4270]` serves a viewer on 127.0.0.1 that reloads when a `.land` or `.bpmn` file changes.
- `landkit export html -o landscape.html` writes one self-contained page; `export svg -o out/` one SVG per view; `export json`; `export mermaid --view index`.
- `landkit views` lists views; `landkit layout <view>` prints a layout.

The viewer (`@bpmnkit/landkit-viewer`, in this repository, not published) swaps pre-rendered SVG
views, lenses and detail panels over the embedded model.

See it running: the [landkit page](/landkit) embeds the viewer export of the "Acme retail" fixture
(`crates/landkit-core/tests/fixtures/detailed`). A Rust test keeps that file fresh.
