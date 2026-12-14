# System landscapes with landkit — Viewer and export

- `landkit serve [--port 4270]` serves a viewer on 127.0.0.1 that reloads when a `.land` or `.bpmn` file changes.
- `landkit export html -o landscape.html` writes one self-contained page; `export svg -o out/` one SVG per view; `export json`; `export mermaid --view index`.
- `landkit views` lists views; `landkit layout <view>` prints a layout.

The viewer (`@bpmnkit/landkit-viewer`, in this repository, not published) swaps pre-rendered SVG
views, lenses and detail panels over the embedded model.

See it running: the [landkit page](/landkit) embeds the viewer export of the "Acme retail" fixture
(`crates/landkit-core/tests/fixtures/detailed`). A Rust test keeps that file fresh.

---
Source: https://bpmnkit.com/docs/guides/landkit
