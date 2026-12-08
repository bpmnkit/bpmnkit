# bpmnkit compile

`bpmnkit compile` turns an executable BPMN process into a complete Rust crate. `cargo run` then
executes the process. The process graph is Rust code: there is no engine, and no BPMN or XML parsing
happens at runtime.

```sh
bpmnkit compile order.bpmn --run -- run --vars '{"amount":10}' --trace
```

One command: it generates `./<process-id>/`, builds it and runs the binary (arguments after `--` go to
the binary). Generating alone takes a few milliseconds; builds share one dependency cache, so only the
first project on a machine pays for compiling dependencies.

---
Source: https://bpmnkit.com/docs/cli/compile
