---
"@bpmnkit/core": patch
---

`optimize()` and `parseProcessText()` take linear time on long condition and title text. A condition list without commas between its items, such as `=[1 2]`, is no longer reported as a literal condition.
