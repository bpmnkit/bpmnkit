# landkit guide

landkit keeps a system landscape in `.land` files (nouns: teams, elements, relations, processes).
Ask the tool; do not read files. Every command takes `--json`.

## Read

    landkit summary                  # roots and counts; --depth 2 for more
    landkit describe shop.api        # one element: props, relations, owner
    landkit find kind=component      # selector (kind tag owner status process external tech, shop.**) or text
    landkit deps shop.api --out      # --in | --out | --both, --depth n
    landkit impact psp               # who breaks if psp breaks (hard = sync, soft = async)
    landkit path shop.web psp        # shortest relation paths
    landkit process order-to-cash    # steps and what they use
    landkit secrets [shop]           # secrets checklist per system; --format env for .env.example

Long answers end with `# truncated: N more; next: … --after <key>`; run that command.
`--max-tokens n` sets the budget.

## Write

    landkit add component shop.cart "Cart" tech=Rust owner=payments
    landkit connect shop.cart shop.api --label reads async=true
    landkit set shop.cart tags=[pci,core]       # [a,b] list, true/false bool
    landkit link order-to-cash Task_Ship wms.ship
    landkit rename shop.cart shop.basket        # also move, remove [--cascade], unset, unlink
    landkit apply < ops.jsonl                   # one JSON op per line

Add `--dry-run` to see the diff first. Edits that add errors are refused unless `--force`.
Run `landkit check --json` after editing: exit 0 ok, 1 errors, 2 usage. Fix by `fix` of each diagnostic.

## Language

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

Kinds: group actor system component store queue feature secret. Relation `a -> b: label { async: true }`,
`a <-> b`, `a -> b, c`. Props: `owner tech status tags external description`; `meta.k` for others.
Names resolve lexically; `shop.api` works from anywhere. `#` starts a comment.

```land
landscape "Shop" { strict: true, require: [owner] }
team ops "Operations"
system psp "Payment provider" { external: true, owner: ops }
system shop "Web shop" {
  owner: ops
  component api "Shop API" { tech: Rust }
  component cart "Cart" { tech: Rust }
  api -> psp: charge { async: true }
  cart -> api, psp
}
view payments "Payments" { include: [shop.api, psp] }
```

Processes bind a BPMN file; a step names a BPMN element and what it uses:

```text
process order-to-cash "Order to cash" {
  bpmn: processes/order.bpmn#Process_1
  step Task_Ship -> wms.ship
}
```

Job types (`job: charge-card` on an element) and `landkit:uses` bind steps automatically:
`landkit bpmn links <file>`, `landkit bpmn scan`.

```land
actor customer "Customer"
system shop "Web shop" { feature checkout "Checkout" }
customer -> shop.checkout: buys
```

Secrets describe what a system needs, never the value (anything that looks like a key, in any value, title or label, is error L306 and is masked):

```land
system vault "Vault" { external: true }
system shop "Web shop" {
  secret stripe-key "Stripe key" { in: vault, path: kv/shop/stripe, env: STRIPE_API_KEY, create: "Stripe dashboard", rotate: 90d }
}
```

Connector refs `{{secrets.STRIPE_API_KEY}}` in BPMN bind to the secret with that `env` (or id).

Export: `landkit export svg -o out/`, `export json`, `export mermaid --view index`, `views`.
