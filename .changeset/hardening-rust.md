---
"@crates/bpmnkit": minor
"@bpmnkit/core": patch
"@bpmnkit/reebe": minor
"@bpmnkit/desktop": patch
---

Limits and stricter output in the Rust crates. XML nests at most 128 levels, FEEL expressions 256 and DMN requirement chains 256; deeper documents are errors instead of ending the process. Long documents are read, checked and laid out in near-linear time. DI colours must be plain colours, ASCII output drops terminal control characters, and generated Rust and Java keep document text inside comments and strings. reebe: gRPC needs the same credentials as REST, a config file that does not parse stops the start, and extreme values no longer end the engine. Desktop: a content security policy, and the AI server stops with the app. Process text: `lane` and `msg` lines written before their nodes resolve to them.
