# bpmnkit compile — Handlers

Each service task, send task, and message throw or end event becomes one `async fn` on the
`Handlers` trait. The name is the job type in `snake_case`. Return the variables to merge into the
process, or a `JobError` to fail the job, which then follows the task's retries (from
`zeebe:taskDefinition retries`, default 3).

```rust
// src/handlers.rs (yours to edit)
impl Handlers for App {
    async fn charge_card(&self, job: Job) -> Result<Vars, JobError> {
        // Call the payment API with the job's inputs, then return the
        // variables to merge into the process.
        Ok(Vars::new())
    }
}
```

A handler can run more than once for the same job, because a failed attempt is retried. Make
handlers idempotent: use the process instance and job as the key for the external side effect.

---
Source: https://bpmnkit.com/docs/cli/compile
