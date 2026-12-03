# bpmnkit compile — Options

| Option | Meaning |
|--------|---------|
| `--out DIR` | Output crate directory. Default `./<process-id>`. |
| `--process ID` | The process to compile. Required when the input has several executable processes; without it the command exits 2 and lists the ids. |
| `--dmn FILE` | A DMN file that business rule tasks call. Repeat the option for several files. |
| `--rt-path DIR` | Use path dependencies on the runtime crates in `DIR` instead of published version dependencies. |
| `--check` | Do not write. Compare the generated files with `DIR` and report drift. |

---
Source: https://bpmnkit.com/docs/cli/compile
