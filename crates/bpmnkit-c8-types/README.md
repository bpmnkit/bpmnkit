# bpmnkit-c8-types

Camunda 8 REST v2 request and response types (jobs, process instances, messages, user tasks, deployments, topology, RFC 7807 problem details) and the Zeebe key layout (partition id in the high bits). Shared by the reebe engine and compiled BPMN apps, with an identical wire format.

## Install

```sh
cargo add bpmnkit-c8-types
```

## Example

```rust
use bpmnkit_c8_types::{key, problem::ProblemDetail};

let k = key::encode(1, 1);
assert_eq!(k, 2251799813685249);
assert_eq!(key::partition_of(k), 1);
let _ = ProblemDetail::new(404, "NOT_FOUND", "no such job");
```

MIT OR Apache-2.0.
