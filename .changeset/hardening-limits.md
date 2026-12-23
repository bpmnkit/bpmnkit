---
"@bpmnkit/core": patch
"@bpmnkit/feel": patch
"@bpmnkit/engine": minor
---

Limits far above real processes. Engine: `maxCallDepth` (default 1,000) and `maxLoopInstances` (default 100,000) in `EngineOptions`; an instance past them fails with an error that names the limit. FEEL: `for`/`some`/`every` values that lead to no combination count towards the iteration limit, and numbers with an exponent beyond ±13,000 print in short form. Process text: at most 10,000 flows are drawn in place of flows into boundary events.
