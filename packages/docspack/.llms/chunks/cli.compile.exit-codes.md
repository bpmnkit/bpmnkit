# bpmnkit compile — Exit codes

| Code | Meaning |
|------|---------|
| `0` | The crate was written (or, with `--check`, matches the generated files). |
| `1` | `--check` found drift: the generated files in `DIR` differ from what the compiler would write. |
| `2` | Diagnostics or a usage error. The compiler prints every diagnostic and writes nothing, so an unsupported model never produces a half-working crate. |


## Running the binary

The generated binary has a `run` command and a `resume` command.

```sh
cargo run -- run [--vars <json>|@file] [--trace] [--state-dir DIR] [--id ID]
cargo run -- resume <id> --state-dir DIR
```

| Flag | Meaning |
|------|---------|
| `--vars` | Initial process variables as a JSON object, or `@file` to read them from a file. |
| `--trace` | Include the sequence of visited nodes in the output. |
| `--state-dir` | Directory where the instance is saved. Needed to `resume` a waiting instance. |
| `--id` | Instance id to use for a new run. |

### Waiting for people and messages

When the process reaches a user task or a message catch, the run stops with status `waiting`. The
pending user tasks are listed on stderr and the binary reads one line from stdin:

```json
{"task": "ReviewOrder", "vars": {"approved": true}}
{"message": "payment-received", "key": "order-42", "vars": {"paid": true}}
```

End of input (EOF) ends the run with status `waiting`. Resume it later with `resume <id>`.

### Output

Each run prints one JSON object to stdout:

```json
{
  "status": "completed",
  "vars": { "amount": 10, "approved": true },
  "trace": ["Start_1", "Gateway_1", "Task_charge", "End_1"]
}
```

| Field | Meaning |
|-------|---------|
| `status` | `completed`, `terminated`, `waiting` or `failed`. |
| `vars` | The process variables at the end of the run. |
| `trace` | Element ids in the order visited. Present only with `--trace`. |
| `error` | Present when `status` is `failed`. |

`run` and `resume` exit `0` for every status except `failed` (exit `1`). A usage error exits `2`.

---
Source: https://bpmnkit.com/docs/cli/compile
