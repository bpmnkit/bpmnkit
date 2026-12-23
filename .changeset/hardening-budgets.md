---
"@bpmnkit/engine": minor
"@bpmnkit/reebe": patch
"@bpmnkit/studio": patch
"@bpmnkit/docspack": patch
"@crates/bpmnkit-process-rt": patch
---

Engine: `maxProcessInstances` (10,000) and `maxElementActivations` (500,000) in `EngineOptions` bound the instances and element activations that follow from one started instance; past them the instance fails. reebe: call activities nest at most 1,000 deep, then an incident. Compiled process `serve`: state-changing requests from another browser origin get 403. Studio: a run in the browser simulates requests that use secrets.
