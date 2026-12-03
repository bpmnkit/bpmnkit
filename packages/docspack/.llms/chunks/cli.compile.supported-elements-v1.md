# bpmnkit compile — Supported elements (v1)

| Element | Support |
|---------|---------|
| None start and end events, terminate end event | Yes |
| Sequence flows with conditions and default flows; loops | Yes |
| Exclusive, parallel and inclusive gateways | Yes |
| Event-based gateway | Yes |
| Service, send and script tasks; message throw and end events | Yes |
| Business rule task (`zeebe:calledDecision`) | Yes, with `--dmn` |
| User and manual tasks | Yes (stdin or HTTP) |
| Receive tasks, message catch events, message start events | Yes |
| Timer catch and start events (duration, date, cycle) | Yes |
| Boundary timer, message and error events (interrupting and non-interrupting) | Yes |
| Embedded sub-processes | Yes |
| Multi-instance tasks (sequential and parallel) | Yes |
| I/O mappings and task headers | Yes |
| Call activities | No (compile error) |
| Cron timers | No (compile error) |
| Compensation, transactions, ad-hoc sub-processes, conditional events, complex gateways, listeners | No (compile error) |

---
Source: https://bpmnkit.com/docs/cli/compile
