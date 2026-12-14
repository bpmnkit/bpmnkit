# System landscapes with landkit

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

---
Source: https://bpmnkit.com/docs/guides/landkit
