---
"@bpmnkit/plugins": patch
"@bpmnkit/markdown": patch
"@bpmnkit/canvas": patch
"@bpmnkit/editor": patch
"@bpmnkit/ascii": patch
"@bpmnkit/viewer-lite": patch
"@bpmnkit/docspack": patch
---

Stricter handling of document content in output. Form HTML components and template descriptions keep formatting only (no scripts, frames, form controls or positioning), and documentation links must be http(s). `bpmnkit-md` output paths written in a document must be relative `.svg` paths inside the working directory, the Markdown file's directory or `--out-dir`. DI colours must be plain colours. ASCII output drops terminal control characters. Large or unfinished Markdown and HTML input is scanned in linear time.
