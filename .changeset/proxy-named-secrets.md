---
"@bpmnkit/proxy": minor
---

Behaviour change: `/secrets/*`, which Studio uses to resolve `{{secrets.NAME}}`, serves only the environment variables named in `BPMNKIT_SECRETS` (comma-separated).
