# @bpmnkit/reebe

## 0.2.0

### Minor Changes

- 5f1d59a: Limits and stricter output in the Rust crates. XML nests at most 128 levels, FEEL expressions 256 and DMN requirement chains 256; deeper documents are errors instead of ending the process. Long documents are read, checked and laid out in near-linear time. DI colours must be plain colours, ASCII output drops terminal control characters, and generated Rust and Java keep document text inside comments and strings. reebe: gRPC needs the same credentials as REST, a config file that does not parse stops the start, and extreme values no longer end the engine. Desktop: a content security policy, and the AI server stops with the app. Process text: `lane` and `msg` lines written before their nodes resolve to them.
- 5f1d59a: reebe-server listens on `127.0.0.1` by default instead of `0.0.0.0`, and answers browser pages only from bpmnkit.com, Studio, the desktop app and `localhost`. Set `REEBE_HOST=0.0.0.0` (or `--host`, or `host` in the config file) to let other machines in, `REEBE_ALLOWED_ORIGINS` for more browser origins and `REEBE_ALLOWED_HOSTS` for more host names. The Docker image sets the open address itself, and the Compose files publish their ports on `127.0.0.1`.

### Patch Changes

- 5f1d59a: Engine: `maxProcessInstances` (10,000) and `maxElementActivations` (500,000) in `EngineOptions` bound the instances and element activations that follow from one started instance; past them the instance fails. reebe: call activities nest at most 1,000 deep, then an incident. Compiled process `serve`: state-changing requests from another browser origin get 403. Studio: a run in the browser simulates requests that use secrets.
- 5f1d59a: Second hardening pass. FEEL: one evaluation does at most 10,000,000 steps across its loops, filters and function calls, and is `null` past that (TypeScript and Rust); the TypeScript evaluator also bounds value size, nesting and string length, and its regex functions use a linear-time matcher for costly patterns. Engine: an exception while an element runs fails the instance. Proxy: custom headers are not forwarded to another origin on a redirect, request bodies stop at 16 MiB, file watchers stop with their trigger. reebe: OIDC tokens need the configured audience, unknown `[auth]` keys stop the start, cancelling an instance ends the instances it called. Connector runtime: a redirect to another origin fails a request that carries credentials.

## 0.1.5

### Patch Changes

- 862aa57: Reebe: accept the Camunda 8 v2 `processDefinitionId` when creating an instance and `name` when publishing or correlating a message; the embedded (SQLite) server now opens message subscriptions, creates user tasks without candidate groups or users, and expires messages, resolves incidents and completes batch operations (it used `NOW()`, which SQLite lacks); new `--grpc-port` / `REEBE_GRPC_PORT` so REST can take 26500. `casen reebe start` passes `--grpc-port` through, and its missing-binary hint builds the embedded server.

## 0.1.4

### Patch Changes

- dcf850a: Improvements
- d6d1860: Several bugfixes and feature implementations

## 0.1.3

### Patch Changes

- [`802e1dd`](https://github.com/bpmnkit/monorepo/commit/802e1dde53dfda07371e6a83dcf0e05e2650d0a2) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Minor fixes.

## 0.1.2

### Patch Changes

- [#76](https://github.com/bpmnkit/monorepo/pull/76) [`8d1a978`](https://github.com/bpmnkit/monorepo/commit/8d1a978e0b8c321106d95226134cbba6433ab4af) Thanks [@urbanisierung](https://github.com/urbanisierung)! - AI preparation

## 0.1.1

### Patch Changes

- [#74](https://github.com/bpmnkit/monorepo/pull/74) [`e356b98`](https://github.com/bpmnkit/monorepo/commit/e356b98a6b281f825e757cb6e480e50369789d08) Thanks [@urbanisierung](https://github.com/urbanisierung)! - Test suites, simulation mode, improved reebe-wasm
