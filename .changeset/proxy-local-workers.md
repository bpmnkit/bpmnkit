---
"@bpmnkit/proxy": minor
---

Behaviour change: the built-in `io.bpmnkit:*` workers and the file-watch trigger serve only a cluster with a loopback base URL. Set `BPMNKIT_WORKERS_REMOTE=true` to serve a cluster on another machine.
