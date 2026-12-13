# System landscapes with landkit — Secrets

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

---
Source: https://bpmnkit.com/docs/guides/landkit
