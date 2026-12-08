# Deploy a compiled process — 3. Bundle and deploy

- **Plain process:** `PORT=8080 BPMNKIT_STATE_DIR=./state ./order serve`. `BPMNKIT_PARTITION_ID` (default 1)
  is part of every key.
- **Image:** `bpmnkit compile order.bpmn --image` builds a static musl release binary and a
  `FROM scratch` image (needs docker).
- **Several processes:** run one service per process definition, each with its own partition id, behind
  `bpmnkit-gateway` (`BPMNKIT_BACKENDS=http://order:8080,http://payment:8080`). The gateway is the single C8
  endpoint: it routes by process id and by the partition bits of a key, and fans out job activation and
  messages. `tools/compiled-showcase/docker-compose.yml` is a working example.
- **Fly.io:** one Machine and one volume per partition; see `tools/compiled-showcase/fly.toml`.

`bpmnkit deploy` against a compiled app is a verify: it succeeds when the process id matches the compiled
process, and answers 400 otherwise. A new BPMN version is a new build.

---
Source: https://bpmnkit.com/docs/guides/deploy-compiled-process
