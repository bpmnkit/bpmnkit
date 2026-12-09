# bpmnkit compile — v1 limits

- **Call activities** are not supported. The runtime cannot call another process.
- **Cron timers** are not supported.
- **Timer and message start events** only start the instance. The trigger itself is not awaited.
- **Handlers run at least once.** See [Handlers](#handlers).
- **One process per crate.** Use `--process` to choose one when the input has several.

Unsupported elements are reported as `Unsupported` diagnostics with the element id and kind.

---
Source: https://bpmnkit.com/docs/cli/compile
