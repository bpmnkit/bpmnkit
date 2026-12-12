# System landscapes with landkit — The CLI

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

---
Source: https://bpmnkit.com/docs/guides/landkit
