---
"@bpmnkit/proxy": patch
"@bpmnkit/profiles": patch
"@bpmnkit/cli-legacy": patch
"@bpmnkit/drop": patch
"@bpmnkit/landing": patch
"@bpmnkit/learn": patch
"@bpmnkit/demo": patch
"@bpmnkit/studio": patch
---

Calls to a cluster, the npm registry and Turnstile end after a time limit, so a server that never answers cannot hold a worker or a command. `worker start` runs npm without a shell. The hosted sites send security headers.
