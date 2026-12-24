# @bpmnkit/engine — Installation

```sh
pnpm add @bpmnkit/engine
```


## API Reference

### `new Engine(options?)`

Creates a new engine instance. Each instance has its own process registry and running instances.

Four options limit what one process can start. An instance that goes past a limit fails with an
error that names it.

| Option | Default | Limits |
|---|---|---|
| `maxCallDepth` | 1,000 | How deep call activities nest, for example in a process that calls itself |
| `maxLoopInstances` | 100,000 | How many instances one multi-instance activity runs |
| `maxProcessInstances` | 10,000 | How many process instances follow from one started instance, itself included: called by call activities or started by the signals it throws |
| `maxElementActivations` | 500,000 | How many times that instance and the ones that follow from it enter an element; each multi-instance iteration counts |

The last two count over the whole life of the started instance, also for instances that already
ended. Raise them for a process that restarts itself with a signal, or that calls a process for
each item of a very large collection.

### `engine.deploy(options)`

Deploys one or more process and decision definitions:

```typescript
await engine.deploy({
  bpmn: bpmnXmlString,         // required
  forms: [formSchemaJson],     // optional: Camunda form schemas
  decisions: [dmnXmlString],   // optional: DMN decision tables
});
```

### `engine.start(processId, variables?, options?)`

Starts a new process instance:

```typescript
const instance = engine.start("my-process", {
  orderId: "ord-123",
  amount: 99.99,
});
```

**`StartOptions`:**

```typescript
type StartOptions = {
  beforeComplete?: (elementId: string) => Promise<void>;
};
```

The `beforeComplete` hook fires after a task has been executed but before the process
advances. Use it to pause for step-by-step execution or to inspect state mid-run.

### `engine.registerJobWorker(type, handler)`

Register a synchronous or asynchronous handler for service tasks of a given type:

```typescript
engine.registerJobWorker("send-email", async (job) => {
  await mailer.send({
    to: job.variables.recipient,
    subject: job.variables.subject,
  });

  // Complete the job (advances the process)
  await job.complete({ sent: true });

  // Or fail it (retries depending on retry config)
  // await job.fail("SMTP connection refused");
});
```

### `engine.broadcastSignal(name, variables?)`

Delivers a signal to every running instance of this engine, call-activity children included,
and starts an instance of every deployed process whose top-level signal start event matches.
`name` matches the signal's `name`, or its id when it has none. Returns the instances it
started. A signal throw or end event inside an instance broadcasts the same way.

```typescript
engine.broadcastSignal("shutdown", { reason: "maintenance" });
```

### `engine.getDeployedProcesses()`

Returns metadata about all deployed process definitions:

```typescript
const processes = engine.getDeployedProcesses();
// [{ id: "my-process", name: "My Process", version: 1 }]
```

---
Source: https://bpmnkit.com/docs/packages/engine
