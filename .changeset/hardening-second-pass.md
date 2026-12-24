---
"@bpmnkit/feel": patch
"@bpmnkit/core": patch
"@bpmnkit/engine": patch
"@bpmnkit/plugins": patch
"@bpmnkit/markdown": patch
"@bpmnkit/proxy": patch
"@bpmnkit/cli-legacy": patch
"@bpmnkit/reebe": patch
"@bpmnkit/docspack": patch
"@crates/bpmnkit-feel": patch
"@crates/bpmnkit-connector-runtime": patch
---

Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.
