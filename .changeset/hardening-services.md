---
"@bpmnkit/proxy": minor
"@bpmnkit/cli-legacy": patch
"@bpmnkit/api": patch
"@bpmnkit/connector-gen": patch
"@bpmnkit/casen-report": patch
---

Hardening. API client: one token refresh per request on 401, then `CamundaAuthError`; credentials stay out of the debug log. CLI: credential headers are hidden in error details, control characters in values are replaced on the terminal, and `build` refuses form ids that are not plain file names. Connector generator: names from the spec stay in their FEEL position, and the base URL is added once in URLs with path parameters. Reports escape every value. Proxy: the CLI worker passes `{{var}}` values as environment variables instead of shell text, `BPMNKIT_CLI_ALLOWED` applies to every command, `{{secrets.*}}` resolves only in task headers, the JS worker runs in `isolated-vm`, and a failed request no longer ends the process. Copilot runs disable the MCP servers in the user's `mcp-config.json`, and Gemini runs allow none.
