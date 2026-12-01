---
"@bpmnkit/engine": patch
---

Inclusive gateways with several incoming flows now join: the gateway waits until no other token in its scope can still reach an incoming flow without a token, then fires once per wave (#340).
