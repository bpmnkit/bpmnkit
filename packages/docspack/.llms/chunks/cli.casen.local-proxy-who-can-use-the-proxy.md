# bpmnkit CLI — Local proxy — Who can use the proxy

The proxy acts with your Camunda credentials and reads and writes files. Any web page open in
your browser can send requests to `localhost`, so the proxy checks every request:

- **Origin.** A browser request must come from `https://bpmnkit.com`,
  `https://bpmnkit-studio.pages.dev`, the desktop app
  (`tauri://localhost`, `http(s)://tauri.localhost`), any `localhost`, `127.0.0.1` or
  `[::1]` origin on any port, or an origin you allow with `--allow-origin`. Other origins get
  `403` and no CORS headers. Cross-site browser requests without an `Origin` header, such as
  an image tag, are also refused. Programs that send no `Origin` (the CLI, the MCP server,
  `curl`) are served.
- **Host.** A request must name the proxy as `localhost`, `127.0.0.1` or `[::1]`, or as a
  host you allow with `--allow-host`. This stops DNS-rebinding pages.
- **Files.** The `/fs/*` routes and `/element-templates` work only inside workspace roots:
  folders you pass with `--root`, and project folders Studio opens. The proxy does not open
  the filesystem root, your home directory, a folder that contains your home directory, or a
  hidden folder such as `~/.ssh` unless you pass it with `--root`. Inside a root, only
  `.bpmn`, `.dmn`, `.form` and `.md` files (and their `.bpmnkit` metadata) can be read,
  written, moved or deleted. Paths with `..`, and symlinks that lead out of the root, are
  refused.
- **AI CLIs.** The AI routes (`/chat`, `/improve`, `/operate/chat`,
  `/operate/incident-assist`, `/operate/ai-search`), the `io.bpmnkit:llm:1` worker and
  `bpmnkit ask` start `claude`, `copilot` or `gemini` with permission checks on and no
  built-in tools: the model cannot run commands, read or write files, or open URLs. Each run
  starts in an empty temporary folder and loads none of your own MCP servers, settings,
  plugins or extensions. `copilot` is the exception, because it has no switch for that: it keeps
  its read-only tools for the empty folder, the MCP servers in your `mcp-config.json` are
  disabled by name, and servers from plugins can still start, but their tools are refused. A `/chat` run that edits a diagram gets only the proxy's diagram
  tools (`get_diagram`, `compose_diagram`, `add_elements`, `remove_elements`,
  `update_element`, `set_condition`, `add_http_call`, `find_connectors`, `add_connector`,
  `replace_diagram`); they change the diagram in the MCP server's memory, and
  `compose_diagram` runs the model's code in an isolated V8 isolate. The connector tools also
  read the bundled connector catalog and API index, and nothing else. Chat text, diagrams,
  incident details and variable values reach the model fenced as untrusted data.
- **Built-in workers.** The `io.bpmnkit:*` workers and the file-watch trigger run commands and
  use files on your machine for processes deployed to the active profile's cluster. They serve
  only a cluster with a loopback base URL, such as local Reebe. To serve a cluster on another
  machine, set `BPMNKIT_WORKERS_REMOTE=true`: everyone who can deploy there can then run
  commands on yours. `BPMNKIT_WORKERS=false` and `BPMNKIT_TRIGGERS=false` turn them off.
- **Secrets.** Studio resolves `{{secrets.NAME}}` through the proxy, which serves only the
  environment variables named in `BPMNKIT_SECRETS`, for example
  `BPMNKIT_SECRETS=STRIPE_TOKEN,SLACK_TOKEN`. A run in the browser does not send a request
  that uses a secret; it is shown as simulated, since the diagram chooses where it goes.

| CLI | Flags the proxy passes |
|---|---|
| `claude` | `-p --system-prompt … --tools "" --strict-mcp-config --setting-sources "" --permission-mode dontAsk --disable-slash-commands --no-session-persistence`, plus `--mcp-config <run config> --allowedTools mcp__bpmn__…` for diagram edits. The conversation goes on stdin. |
| `copilot` | `-p … --deny-tool=shell --deny-tool=write --deny-tool=url --disable-builtin-mcps --no-custom-instructions --no-ask-user --disallow-temp-dir`, `--disable-mcp-server=<name>` per server in your `mcp-config.json`, plus `--additional-mcp-config @<run config> --allow-tool=bpmn(<tool>)` per diagram tool. |
| `gemini` | `--prompt … --approval-mode default --admin-policy <deny-all> --policy <deny-all> --extensions none --allowed-mcp-server-names bpmnkit-allows-none --skip-trust`, where the policy denies every tool and trust covers only the empty run folder. |

---
Source: https://bpmnkit.com/docs/cli/casen
