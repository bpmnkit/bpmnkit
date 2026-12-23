---
"@bpmnkit/engine": patch
"@bpmnkit/editor": patch
"@bpmnkit/api": patch
"@bpmnkit/profiles": patch
"@bpmnkit/plugins": minor
"@bpmnkit/cli-legacy": patch
---

Engine runs sequential paths of 5 000+ elements (no stack overflow past ~700). Editor `V`/`H` tool keys work; the dead `Ctrl+E` help row is gone. API client never replays a sent POST/PATCH on 5xx or timeout, reads `Retry-After` from the header, and errors read `<status> <title>: <detail> (<METHOD> <path>)`. Lint plugin: the chip opens a problems list with `onSelect`, F8 / Shift+F8 step through problems. CLI: `deploy <file>` works, lazier command loading. Profiles: the no-profile hint names `bpmnkit reebe`.
