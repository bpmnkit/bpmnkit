---
"@bpmnkit/reebe": minor
---

reebe-server listens on `127.0.0.1` by default instead of `0.0.0.0`, and answers browser pages only from bpmnkit.com, Studio, the desktop app and `localhost`. Set `REEBE_HOST=0.0.0.0` (or `--host`, or `host` in the config file) to let other machines in, `REEBE_ALLOWED_ORIGINS` for more browser origins and `REEBE_ALLOWED_HOSTS` for more host names. The Docker image sets the open address itself, and the Compose files publish their ports on `127.0.0.1`.
